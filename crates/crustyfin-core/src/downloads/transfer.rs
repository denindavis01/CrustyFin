//! Fetching one large file so that it can go on after any break: a lost connection, a full disk,
//! or the app ending in the middle of it.
//!
//! The file grows as `….part`. Every so often it is flushed to the disk and only then is its
//! length noted, so what was noted is really there. Going on starts at the noted length, whatever
//! else the file has.

use std::fs::{File, OpenOptions};
use std::io::{self, Seek as _, SeekFrom, Write as _};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use reqwest::StatusCode;
use reqwest::header::{ACCEPT_ENCODING, CONTENT_RANGE, HeaderMap, IF_RANGE, LAST_MODIFIED, RANGE};
use tokio::sync::watch;

/// How far a transfer got, as far as is certain.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Mark {
    /// So many bytes are on the disk.
    pub committed: u64,
    /// How long the whole file is, once the server said.
    pub total: Option<u64>,
    /// The file's date on the server, by which it tells whether it is still the same file.
    pub last_modified: Option<String>,
}

#[derive(Debug)]
pub(super) enum End {
    Done(Mark),
    /// It was asked to stop.
    Halted,
}

#[derive(Debug)]
pub(super) enum Trouble {
    /// No answer, or it broke off. `true` when something arrived before that.
    Network(String, bool),
    Status(StatusCode),
    /// Not enough room for what is left.
    Space {
        needed: u64,
        free: u64,
    },
    Disk(io::Error),
    /// The server sent something else than was asked for, twice.
    Nonsense(&'static str),
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Pace {
    /// Note the length after so many bytes.
    pub commit_every: u64,
    /// Silence for this long counts as a break.
    pub patience: Duration,
}

pub(super) struct Request<'a> {
    pub client: &'a reqwest::Client,
    pub url: &'a str,
    pub headers: HeaderMap,
    pub part: &'a Path,
    pub pace: Pace,
    /// How many bytes there is room for. `None` when the system doesn't say.
    pub free: &'a (dyn Fn() -> Option<u64> + Send + Sync),
    /// How long the file should be, by what the server says of the title. It can be wrong.
    pub expected: Option<u64>,
    /// Notes how far it got.
    pub note: &'a (dyn Fn(&Mark) -> anyhow::Result<()> + Send + Sync),
    /// Told the length after each write, for showing.
    pub progress: &'a (dyn Fn(u64) + Send + Sync),
}

/// What arrives is collected up to this much before it is written.
const WRITE_AT_ONCE: usize = 1024 * 1024;

/// Fetch the file, from `mark` on. A finished file is still at `request.part`, complete and
/// flushed.
pub(super) async fn fetch(
    request: Request<'_>,
    mut mark: Mark,
    halt: &mut watch::Receiver<bool>,
) -> Result<End, Trouble> {
    let file = open(request.part, &mut mark).await?;
    let mut restarted = false;
    let mut ended_at = None;
    loop {
        if *halt.borrow() {
            return Ok(End::Halted);
        }
        if mark.total.is_some_and(|total| total == mark.committed) && mark.committed > 0 {
            return Ok(End::Done(mark));
        }
        let ask = request
            .client
            .get(request.url)
            .headers(request.headers.clone())
            // Its length has to be the file's.
            .header(ACCEPT_ENCODING, "identity");
        let ask = match mark.committed {
            0 => ask,
            from => {
                let ask = ask.header(RANGE, format!("bytes={from}-"));
                match &mark.last_modified {
                    Some(date) => ask.header(IF_RANGE, date),
                    None => ask,
                }
            }
        };
        let sent = crate::http::send_checked(ask, crate::platform().host_policy.as_deref());
        let resp = tokio::select! {
            _ = halted(halt) => return Ok(End::Halted),
            resp = tokio::time::timeout(request.pace.patience * 2, sent) => resp,
        };
        let resp = match resp {
            Ok(Ok(resp)) => resp,
            Ok(Err(err)) => return Err(broken(err, false)),
            Err(_) => return Err(Trouble::Network("no answer".into(), false)),
        };
        if ended_at == Some(mark.committed) && says_whole(&resp, mark.committed) {
            mark.total = Some(mark.committed);
            note(&request, &mark)?;
            return Ok(End::Done(mark));
        }
        match place(&resp, &mark) {
            Place::At(new) => {
                if new.committed == 0 {
                    set_len(&file, 0).await?;
                }
                mark = new;
            }
            Place::StartAgain => {
                if restarted {
                    return Err(Trouble::Nonsense(
                        "the server sent another part of the file",
                    ));
                }
                restarted = true;
                mark = Mark::default();
                set_len(&file, 0).await?;
                note(&request, &mark)?;
                continue;
            }
            Place::Refused(status) => return Err(Trouble::Status(status)),
        }
        // Noted before the first byte is written: from now on the file is this one.
        note(&request, &mark)?;
        if let (Some(total), Some(free)) = (mark.total, (request.free)()) {
            let needed = total - mark.committed;
            if free < needed {
                return Err(Trouble::Space { needed, free });
            }
        }
        match receive(&request, resp, &file, mark, halt).await? {
            Received::Whole(mark) => return Ok(End::Done(mark)),
            Received::Halted => return Ok(End::Halted),
            // It ended there before: the file is that long, and the expected length is wrong.
            Received::Short(mut short) if ended_at == Some(short.committed) => {
                short.total = Some(short.committed);
                note(&request, &short)?;
                return Ok(End::Done(short));
            }
            // Ask for the rest, once. If there is any, the answer tells the length.
            Received::Short(short) if ended_at.is_none() => {
                ended_at = Some(short.committed);
                mark = short;
            }
            Received::Short(_) => {
                return Err(Trouble::Network("the file ended too early".into(), true));
            }
        }
    }
}

enum Received {
    Whole(Mark),
    Halted,
    /// An orderly end without a length, but before the expected one.
    Short(Mark),
}

async fn receive(
    request: &Request<'_>,
    mut resp: reqwest::Response,
    file: &Arc<File>,
    mut mark: Mark,
    halt: &mut watch::Receiver<bool>,
) -> Result<Received, Trouble> {
    let began_at = mark.committed;
    let mut written = mark.committed;
    let mut waiting: Vec<u8> = Vec::with_capacity(WRITE_AT_ONCE);
    let stopped = loop {
        let chunk = tokio::select! {
            _ = halted(halt) => break Ok(Received::Halted),
            chunk = tokio::time::timeout(request.pace.patience, resp.chunk()) => chunk,
        };
        let ended = match chunk {
            Err(_) => break Err(("nothing more came".to_owned(), None)),
            Ok(Err(err)) => break Err(("the connection broke".to_owned(), Some(err))),
            Ok(Ok(Some(chunk))) => {
                waiting.extend_from_slice(&chunk);
                false
            }
            Ok(Ok(None)) => true,
        };
        let so_far = written + waiting.len() as u64;
        if mark.total.is_some_and(|total| so_far > total) {
            return Err(Trouble::Nonsense("the server sent more than the file has"));
        }
        if waiting.len() >= WRITE_AT_ONCE || ended {
            waiting = write(file, waiting).await?;
            written = so_far;
            (request.progress)(written);
        }
        if ended {
            if mark.total.is_some_and(|total| written < total) {
                break Err(("the file ended too early".to_owned(), None));
            }
            if mark.total.is_none() && request.expected.is_some_and(|size| written < size) {
                break Ok(Received::Short(Mark::default()));
            }
            // Without a length, an orderly end is all there is to go by.
            mark.total = Some(written);
            break Ok(Received::Whole(Mark::default()));
        }
        if written - mark.committed >= request.pace.commit_every {
            commit(request, file, &mut mark, written).await?;
        }
    };
    // Whatever ended it, what did arrive is kept.
    if !waiting.is_empty() {
        written += waiting.len() as u64;
        write(file, waiting).await?;
        (request.progress)(written);
    }
    commit(request, file, &mut mark, written).await?;
    match stopped {
        Ok(Received::Whole(_)) => Ok(Received::Whole(mark)),
        Ok(Received::Short(_)) => Ok(Received::Short(mark)),
        Ok(Received::Halted) => Ok(Received::Halted),
        Err((what, err)) => {
            let what = err.map_or(what.clone(), |err| format!("{what}: {}", err.without_url()));
            Err(Trouble::Network(what, written > began_at))
        }
    }
}

enum Place {
    /// The answer goes into the file from here on.
    At(Mark),
    StartAgain,
    Refused(StatusCode),
}

/// Where the body of `resp` belongs, when it was asked to go on from `mark`.
fn place(resp: &reqwest::Response, mark: &Mark) -> Place {
    let headers = resp.headers();
    let last_modified = headers
        .get(LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    match resp.status() {
        // The file is another one now, or the server doesn't do parts.
        StatusCode::OK => Place::At(Mark {
            committed: 0,
            total: resp.content_length(),
            last_modified,
        }),
        StatusCode::PARTIAL_CONTENT => {
            let range = headers.get(CONTENT_RANGE).and_then(|v| v.to_str().ok());
            let Some((from, total)) = range.and_then(content_range) else {
                return Place::StartAgain;
            };
            let same_file = mark.total.is_none_or(|known| known == total)
                && (mark.last_modified.is_none() || mark.last_modified == last_modified);
            if from != mark.committed || from >= total || !same_file {
                return Place::StartAgain;
            }
            Place::At(Mark {
                committed: from,
                total: Some(total),
                last_modified,
            })
        }
        StatusCode::RANGE_NOT_SATISFIABLE if mark.committed > 0 => Place::StartAgain,
        status => Place::Refused(status),
    }
}

/// Asked to go on from `len`, the server says that nothing comes after it.
fn says_whole(resp: &reqwest::Response, len: u64) -> bool {
    let range = resp.headers().get(CONTENT_RANGE);
    let total = range.and_then(|v| v.to_str().ok()?.trim().strip_prefix("bytes */"));
    resp.status() == StatusCode::RANGE_NOT_SATISFIABLE
        && total.and_then(|n| n.trim().parse().ok()) == Some(len)
}

/// `bytes 100-199/200` starts at 100 of 200.
fn content_range(value: &str) -> Option<(u64, u64)> {
    let (range, total) = value.trim().strip_prefix("bytes ")?.split_once('/')?;
    let (from, _) = range.split_once('-')?;
    Some((from.trim().parse().ok()?, total.trim().parse().ok()?))
}

/// Returns once it is asked to stop, also when whoever could ask is gone.
pub(super) async fn halted(halt: &mut watch::Receiver<bool>) {
    let _ = halt.wait_for(|halted| *halted).await;
}

fn broken(err: reqwest::Error, had_some: bool) -> Trouble {
    // Addresses don't belong in logs.
    Trouble::Network(err.without_url().to_string(), had_some)
}

fn note(request: &Request<'_>, mark: &Mark) -> Result<(), Trouble> {
    (request.note)(mark).map_err(|err| Trouble::Disk(io::Error::other(format!("{err:#}"))))
}

async fn commit(
    request: &Request<'_>,
    file: &Arc<File>,
    mark: &mut Mark,
    written: u64,
) -> Result<(), Trouble> {
    let on_disk = file.clone();
    blocking(move || on_disk.sync_data()).await?;
    mark.committed = written;
    note(request, mark)
}

/// Open the unfinished file, cut back to what is certain to be right.
async fn open(part: &Path, mark: &mut Mark) -> Result<Arc<File>, Trouble> {
    let part = part.to_owned();
    let committed = mark.committed;
    let (file, len) = blocking(move || {
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(part)?;
        let len = file.metadata()?.len().min(committed);
        file.set_len(len)?;
        file.seek(SeekFrom::End(0))?;
        Ok((file, len))
    })
    .await?;
    if len < committed {
        // Someone took from it. Its beginning is as good as it was.
        mark.committed = len;
    }
    Ok(Arc::new(file))
}

async fn set_len(file: &Arc<File>, len: u64) -> Result<(), Trouble> {
    let file = file.clone();
    blocking(move || {
        file.set_len(len)?;
        (&*file).seek(SeekFrom::Start(len)).map(drop)
    })
    .await
}

/// Writes `bytes` and gives them back empty, to be filled again.
async fn write(file: &Arc<File>, mut bytes: Vec<u8>) -> Result<Vec<u8>, Trouble> {
    let file = file.clone();
    blocking(move || {
        (&*file).write_all(&bytes)?;
        bytes.clear();
        Ok(bytes)
    })
    .await
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> Result<T, Trouble> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(io::Error::other)
        .and_then(|done| done)
        .map_err(Trouble::Disk)
}
