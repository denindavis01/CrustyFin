//! Downloads from a fake server that breaks off, changes its file and refuses.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

use super::*;
use crate::models::JellyfinServer;

const TOKEN: &str = "tok-very-secret";
const JELLYFIN_ID: &str = "jellyfin-1";
const USER: &str = "user-1";

const QUICK: Timing = Timing {
    pace: Pace {
        commit_every: 100_000,
        patience: Duration::from_millis(400),
    },
    retries: &[Duration::from_millis(5), Duration::from_millis(20)],
    recheck: Duration::from_millis(40),
    tell_every: Duration::ZERO,
};

/// Bytes that show at once when a piece is missing or in the wrong place.
fn content(seed: u32, len: usize) -> Vec<u8> {
    let word = |n: u32| (n ^ seed).wrapping_mul(2_654_435_761).to_le_bytes();
    (0..len as u32 / 4 + 1).flat_map(word).take(len).collect()
}

struct File {
    bytes: Vec<u8>,
    date: &'static str,
    etag: &'static str,
}

/// What goes wrong with the video.
#[derive(Default)]
struct Faults {
    /// Each answer ends after so many bytes, in turn.
    cuts: Vec<usize>,
    /// After that many bytes nothing more comes, but the connection stays.
    stalls_at: Option<usize>,
    /// Always send all of it.
    no_ranges: bool,
    /// Say nothing of the length.
    no_length: bool,
    /// Send this part, whatever was asked for.
    wrong_part: Option<usize>,
    status: Option<u16>,
    /// The file is replaced once this many answers were given.
    replace_after: Option<(usize, File)>,
}

struct Fake {
    url: String,
    file: Mutex<File>,
    faults: Mutex<Faults>,
    /// "path range" of each request.
    seen: Mutex<Vec<String>>,
    tokens_in_addresses: AtomicBool,
    may_download: AtomicBool,
    knows_token: AtomicBool,
    source: Mutex<Value>,
    trickplay: AtomicBool,
}

impl Fake {
    async fn start(len: usize) -> Arc<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let fake = Arc::new(Self {
            url: format!("http://{}", listener.local_addr().unwrap()),
            file: Mutex::new(File {
                bytes: content(1, len),
                date: "Mon, 05 Jan 2026 10:00:00 GMT",
                etag: "e1",
            }),
            faults: Mutex::default(),
            seen: Mutex::default(),
            tokens_in_addresses: AtomicBool::new(false),
            may_download: AtomicBool::new(true),
            knows_token: AtomicBool::new(true),
            source: Mutex::new(json!({})),
            trickplay: AtomicBool::new(true),
        });
        let server = fake.clone();
        tokio::spawn(async move {
            while let Ok((sock, _)) = listener.accept().await {
                let server = server.clone();
                tokio::spawn(async move { server.answer(sock).await });
            }
        });
        fake
    }

    fn videos_asked(&self) -> Vec<String> {
        let seen = self.seen.lock().unwrap();
        let of_video = seen.iter().filter(|s| s.contains("/Download"));
        of_video.cloned().collect()
    }

    async fn answer(&self, mut sock: TcpStream) {
        let mut buf = Vec::new();
        while !buf.windows(4).any(|w| w == b"\r\n\r\n") {
            if sock.read_buf(&mut buf).await.unwrap_or(0) == 0 {
                return;
            }
        }
        let request = String::from_utf8_lossy(&buf).to_string();
        let path = request.split_whitespace().nth(1).unwrap().to_owned();
        if path.contains(TOKEN) {
            self.tokens_in_addresses.store(true, SeqCst);
        }
        let header = |name: &str| {
            request.lines().find_map(|l| {
                let (key, value) = l.split_once(": ")?;
                key.eq_ignore_ascii_case(name).then(|| value.to_owned())
            })
        };
        let range = header("range");
        let line = format!("{path} {}", range.as_deref().unwrap_or("-"));
        self.seen.lock().unwrap().push(line);
        let signed = header("authorization").is_some_and(|a| a.contains(TOKEN))
            && self.knows_token.load(SeqCst);
        let path = path.split('?').next().unwrap();
        if path == "/System/Info/Public" {
            let info = json!({ "ServerName": "Fake", "Version": "12.4.0", "Id": JELLYFIN_ID });
            return reply(&mut sock, 200, info.to_string().as_bytes()).await;
        }
        if !signed {
            return reply(&mut sock, 401, b"").await;
        }
        if path.ends_with("/Download") {
            let if_range = header("if-range");
            return self.send_video(sock, range, if_range).await;
        }
        let body = match path {
            "/Users/Me" => json!({ "Id": USER, "Name": "u", "Policy": {
                "EnableContentDownloading": self.may_download.load(SeqCst) } }),
            "/MediaSegments/film" => json!({ "Items": [
                { "Type": "Intro", "StartTicks": 100_000_000, "EndTicks": 600_000_000 }] }),
            "/Users/user-1/Items/film" => self.film(),
            "/Items" => json!({ "Items": [{ "Id": "film", "RunTimeTicks": 72_000_000_000_i64,
                "Chapters": [{ "Name": "One", "StartPositionTicks": 0 },
                             { "Name": "Two", "StartPositionTicks": 9_000_000_000_i64 }],
                "Trickplay": if self.trickplay.load(SeqCst) { json!({ "film-4k": { "320": {
                    "Width": 320, "Height": 180, "TileWidth": 10, "TileHeight": 10,
                    "ThumbnailCount": 150, "Interval": 10000, "Bandwidth": 1 } } }) }
                    else { json!(null) } }] }),
            p if p.contains("/Images/Logo") => return reply(&mut sock, 404, b"").await,
            p if p.contains("/Images/") || p.contains("/Trickplay/") => {
                return reply(&mut sock, 200, format!("picture {p}").as_bytes()).await;
            }
            p if p.contains("/Subtitles/3/") => {
                return reply(&mut sock, 200, b"1\n00:00:01,000 --> 00:00:02,000\nHi\n").await;
            }
            _ => return reply(&mut sock, 404, b"").await,
        };
        reply(&mut sock, 200, body.to_string().as_bytes()).await;
    }

    fn film(&self) -> Value {
        let file = self.file.lock().unwrap();
        let mut source = json!({
            "Id": "film-4k", "Name": "4K", "Container": "mkv", "Path": "/media/secret place/film.mkv",
            "Size": file.bytes.len(), "ETag": file.etag, "Protocol": "File", "VideoType": "VideoFile",
            "RunTimeTicks": 72_000_000_000_i64, "MediaStreams": [
                { "Type": "Video", "Index": 0, "Codec": "hevc", "Height": 2160, "Width": 3840 },
                { "Type": "Audio", "Index": 1, "Codec": "aac", "Language": "eng" },
                { "Type": "Subtitle", "Index": 2, "Codec": "ass", "Language": "eng" },
                { "Type": "Subtitle", "Index": 3, "Codec": "subrip", "Language": "ger", "IsExternal": true }
            ] });
        let other = self.source.lock().unwrap().as_object().unwrap().clone();
        source.as_object_mut().unwrap().extend(other);
        json!({
            "Id": "film", "Name": "Face/Off", "Type": "Movie", "ProductionYear": 1997,
            "RunTimeTicks": 72_000_000_000_i64, "ImageTags": { "Primary": "p", "Logo": "l" },
            "BackdropImageTags": ["b"], "People": [{ "Id": "x", "Name": "N", "Type": "Actor", "PrimaryImageTag": "t" }],
            "UserData": { "PlaybackPositionTicks": 0, "Played": false, "IsFavorite": false },
            "MediaSources": [{ "Id": "film", "Name": "1080p", "Size": 5, "MediaStreams": [] }, source],
        })
    }

    async fn send_video(
        &self,
        mut sock: TcpStream,
        range: Option<String>,
        if_range: Option<String>,
    ) {
        let (head, body, end) = {
            let mut faults = self.faults.lock().unwrap();
            let mut file = self.file.lock().unwrap();
            if let Some((left, _)) = &mut faults.replace_after {
                if *left == 0 {
                    *file = faults.replace_after.take().unwrap().1;
                } else {
                    *left -= 1;
                }
            }
            if let Some(status) = faults.status {
                let head = format!(
                    "HTTP/1.1 {status} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                (head, Vec::new(), End::Orderly)
            } else {
                let len = file.bytes.len();
                let from = range
                    .filter(|_| !faults.no_ranges)
                    .filter(|_| if_range.is_none_or(|date| date == file.date))
                    .map(|r| r["bytes=".len()..].trim_end_matches('-').parse().unwrap());
                let from = from.map(|from: usize| faults.wrong_part.unwrap_or(from));
                let mut head = match from {
                    Some(from) if from >= len => {
                        format!(
                            "HTTP/1.1 416 X\r\nContent-Range: bytes */{len}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                        )
                    }
                    Some(from) => format!(
                        "HTTP/1.1 206 X\r\nContent-Range: bytes {from}-{}/{len}\r\nContent-Length: {}\r\n",
                        len - 1,
                        len - from
                    ),
                    None if faults.no_length => "HTTP/1.1 200 X\r\n".into(),
                    None => format!("HTTP/1.1 200 X\r\nContent-Length: {len}\r\n"),
                };
                if !head.ends_with("\r\n\r\n") {
                    head += &format!("Last-Modified: {}\r\nConnection: close\r\n\r\n", file.date);
                }
                let body = file
                    .bytes
                    .get(from.unwrap_or(0)..)
                    .unwrap_or_default()
                    .to_vec();
                let end = if !faults.cuts.is_empty() {
                    End::After(faults.cuts.remove(0))
                } else if let Some(at) = faults.stalls_at.take() {
                    End::Silence(at)
                } else {
                    End::Orderly
                };
                (head, body, end)
            }
        };
        let _ = sock.write_all(head.as_bytes()).await;
        let sent = match end {
            End::Orderly => body.len(),
            End::After(n) | End::Silence(n) => n.min(body.len()),
        };
        for piece in body[..sent].chunks(16 * 1024) {
            if sock.write_all(piece).await.is_err() {
                return;
            }
        }
        if let End::Silence(_) = end {
            tokio::time::sleep(Duration::from_secs(3)).await;
        }
        let _ = sock.shutdown().await;
        // Closing with something unread would throw away what was sent.
        let _ = sock.read(&mut [0; 64]).await;
    }
}

enum End {
    Orderly,
    After(usize),
    Silence(usize),
}

async fn reply(sock: &mut TcpStream, status: u16, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = sock.write_all(head.as_bytes()).await;
    let _ = sock.write_all(body).await;
    let _ = sock.shutdown().await;
    let _ = sock.read(&mut [0; 64]).await;
}

/// A folder that goes away with the test.
struct Place(PathBuf);

impl Place {
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let n = NEXT.fetch_add(1, SeqCst);
        let name = format!("crustyfin-downloads-{}-{n}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn root(&self) -> PathBuf {
        self.0.join("downloads")
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sign_in(cache: &CacheManager, url: &str) -> Account {
    let server = JellyfinServer {
        id: "saved-1".into(),
        name: "Fake".into(),
        url: url.into(),
        local_url: Some(url.into()),
        remote_url: None,
        last_connected: None,
        last_user_id: None,
        last_username: None,
        ping_ms: None,
        version: None,
    };
    let saved = cache.upsert_server_endpoints(&server, Some(JELLYFIN_ID), true);
    let id = saved.unwrap().id;
    let name = Some("Fake");
    cache
        .save_profile(url, USER, "u", TOKEN, name, Some(JELLYFIN_ID), None)
        .unwrap();
    Account {
        server_id: id,
        user_id: USER.into(),
    }
}

struct Setup {
    fake: Arc<Fake>,
    cache: Arc<CacheManager>,
    downloads: Downloads,
    account: Account,
    free: Arc<AtomicU64>,
    place: Place,
}

fn open(place: &Place, free: &Arc<AtomicU64>) -> (Arc<CacheManager>, Downloads) {
    let cache = Arc::new(CacheManager::new(place.0.join("db")).unwrap());
    let left = free.clone();
    let free: FreeSpace = Arc::new(move |_| Some(left.load(SeqCst)));
    let downloads = Downloads::open_with(cache.clone(), place.root(), free, QUICK).unwrap();
    (cache, downloads)
}

impl Setup {
    async fn new(len: usize) -> Self {
        let place = Place::new();
        let fake = Fake::start(len).await;
        let free = Arc::new(AtomicU64::new(1 << 50));
        let (cache, downloads) = open(&place, &free);
        let account = sign_in(&cache, &fake.url);
        downloads.set_accounts(vec![account.clone()]);
        Self {
            fake,
            cache,
            downloads,
            account,
            free,
            place,
        }
    }

    fn wanted(&self) -> Wanted {
        let item = crate::normalizer::normalize_jellyfin_item(&self.fake.film(), &self.fake.url);
        let sources = item.media_sources.clone().unwrap();
        Wanted {
            account: self.account.clone(),
            source: sources.into_iter().find(|s| s.id == "film-4k").unwrap(),
            item,
        }
    }

    fn add(&self) -> String {
        assert_eq!(self.downloads.add(vec![self.wanted()]).unwrap(), 1);
        self.downloads.list(&self.account)[0].id.clone()
    }

    async fn until(&self, id: &str, done: impl Fn(&Download) -> bool) -> Download {
        let mut changes = self.downloads.changes();
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            changes.borrow_and_update();
            let now = self.downloads.get(id).unwrap();
            if done(&now) {
                return now;
            }
            assert!(Instant::now() < deadline, "it stays at {now:?}");
            let _ = tokio::time::timeout(Duration::from_millis(100), changes.changed()).await;
        }
    }

    async fn until_state(&self, id: &str, state: State) -> Download {
        self.until(id, |d| d.state == state).await
    }

    fn assert_whole(&self, download: &Download) {
        let file = std::fs::read(download.media_file()).unwrap();
        assert!(file == self.fake.file.lock().unwrap().bytes, "another file");
        assert!(!files::part_of(&download.media_file()).exists());
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_title_comes_with_everything_that_goes_with_it() {
    let s = Setup::new(3_000_000).await;
    let id = s.add();
    let done = s.until_state(&id, State::Done).await;
    s.assert_whole(&done);
    assert_eq!(done.received(), 3_000_000);
    let name = done.media_file();
    assert_eq!(name.file_name().unwrap(), "Face Off (1997).mkv");
    assert_eq!(s.fake.videos_asked(), ["/Items/film-4k/Download -"]);

    let extras = done.title.extras.clone().unwrap();
    assert_eq!(extras.segments.len(), 1);
    assert_eq!(extras.chapters.len(), 2);
    assert_eq!(extras.trickplay.unwrap().thumbnail_count, 150);
    assert!(extras.logo.is_none(), "the server has none after all");
    let subtitle = &extras.subtitles[0];
    assert_eq!((subtitle.index, &*subtitle.file), (3, "subs/3.srt"));
    for name in ["trickplay/0.jpg", "trickplay/1.jpg"]
        .into_iter()
        .chain(done.title.files())
    {
        assert!(done.file(name).is_file(), "{name}");
    }
    assert!(!done.file("trickplay/2.jpg").exists());
    assert!(s.downloads.playable(&s.account, "film-4k").is_some());
    // It is on the list once.
    assert_eq!(s.downloads.add(vec![s.wanted()]).unwrap(), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn nothing_kept_has_the_sign_in_or_the_servers_address() {
    let s = Setup::new(200_000).await;
    let id = s.add();
    let done = s.until_state(&id, State::Done).await;
    assert!(!s.fake.tokens_in_addresses.load(SeqCst));
    let address = s.fake.url.strip_prefix("http://").unwrap().to_owned();
    let title: String = s
        .cache
        .db_lock()
        .query_row("SELECT title FROM downloads", [], |row| row.get(0))
        .unwrap();
    let manifest = std::fs::read_to_string(done.file("title.json")).unwrap();
    for text in [title, manifest] {
        for secret in [TOKEN, &address, "secret place", "http:"] {
            assert!(!text.contains(secret), "{secret} is in {text}");
        }
    }
}

/// Broken off at many points, some of them within what is written at once.
#[tokio::test(flavor = "multi_thread")]
async fn a_transfer_that_breaks_off_again_and_again_ends_up_whole() {
    let len = 2_500_000;
    for cuts in [
        vec![0, 0, 1, 99_999, 100_000, 100_001, 0, 1_048_576],
        vec![1_048_575, 1_048_577, 3, 5, 7],
        vec![len - 1],
        (1..30).map(|n| n * 3001).collect(),
    ] {
        let s = Setup::new(len).await;
        let times = cuts.len();
        s.fake.faults.lock().unwrap().cuts = cuts;
        let id = s.add();
        let done = s.until_state(&id, State::Done).await;
        s.assert_whole(&done);
        let asked = s.fake.videos_asked();
        assert_eq!(asked.len(), times + 1);
        // Nothing that was there is fetched twice.
        assert!(asked.last().unwrap().contains("bytes="), "{asked:?}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn silence_counts_as_a_break() {
    let s = Setup::new(600_000).await;
    s.fake.faults.lock().unwrap().stalls_at = Some(250_000);
    let id = s.add();
    let done = s.until_state(&id, State::Done).await;
    s.assert_whole(&done);
    let asked = s.fake.videos_asked();
    assert_eq!(asked[1], "/Items/film-4k/Download bytes=250000-");
}

/// The app is ended at some point: the file has more than what was noted, or garbage.
#[tokio::test(flavor = "multi_thread")]
async fn after_a_crash_only_what_was_noted_counts() {
    for (noted, on_disk) in [
        (300_000_u64, 420_000_usize),
        (300_000, 300_000),
        (300_000, 120_000),
    ] {
        let s = Setup::new(1_000_000).await;
        s.fake.faults.lock().unwrap().cuts = vec![300_000];
        let id = s.add();
        s.until(&id, |d| d.received() >= 300_000).await;
        s.downloads.close().await;
        let was = s.downloads.get(&id).unwrap();
        let part = files::part_of(&was.media_file());
        let mut bytes = std::fs::read(&part).unwrap();
        bytes.truncate(noted as usize);
        bytes.resize(on_disk, 0xEE);
        std::fs::write(&part, &bytes).unwrap();
        s.cache
            .note_download(
                &id,
                &Mark {
                    committed: noted,
                    ..was.mark.clone()
                },
            )
            .unwrap();
        s.cache
            .db_lock()
            .execute("UPDATE downloads SET state = '\"running\"'", [])
            .unwrap();

        // The next launch.
        let (_, downloads) = open(&s.place, &s.free);
        downloads.set_accounts(vec![s.account.clone()]);
        let s = Setup { downloads, ..s };
        let done = s.until_state(&id, State::Done).await;
        s.assert_whole(&done);
        let from = noted.min(on_disk as u64);
        let last = s.fake.videos_asked().pop().unwrap();
        assert_eq!(last, format!("/Items/film-4k/Download bytes={from}-"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_file_that_changed_on_the_server_is_never_mixed_with_the_old_one() {
    let new = |etag| File {
        bytes: content(7, 900_000),
        date: "Tue, 06 Jan 2026 10:00:00 GMT",
        etag,
    };
    // The server says so in the title's details, or only when it is asked for the rest.
    for etag in ["e2", "e1"] {
        let s = Setup::new(1_000_000).await;
        *s.fake.faults.lock().unwrap() = Faults {
            cuts: vec![400_000],
            replace_after: Some((1, new(etag))),
            ..Faults::default()
        };
        let id = s.add();
        let done = s.until_state(&id, State::Done).await;
        s.assert_whole(&done);
        assert_eq!(done.size(), Some(900_000));
        // The first answer to the second request is already the new file.
        assert_eq!(s.fake.videos_asked().len(), 2);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_without_parts_or_lengths_still_works() {
    let s = Setup::new(500_000).await;
    *s.fake.faults.lock().unwrap() = Faults {
        cuts: vec![200_000],
        no_ranges: true,
        ..Faults::default()
    };
    let id = s.add();
    s.assert_whole(&s.until_state(&id, State::Done).await);

    let s = Setup::new(500_000).await;
    s.fake.faults.lock().unwrap().no_length = true;
    let id = s.add();
    s.assert_whole(&s.until_state(&id, State::Done).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_part_that_wasnt_asked_for_is_refused() {
    let s = Setup::new(500_000).await;
    *s.fake.faults.lock().unwrap() = Faults {
        cuts: vec![200_000],
        wrong_part: Some(100_000),
        ..Faults::default()
    };
    let id = s.add();
    // It begins again from the start, which this server does right.
    s.assert_whole(&s.until_state(&id, State::Done).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_full_drive_makes_it_wait_until_there_is_room() {
    let s = Setup::new(500_000).await;
    s.free.store(RESERVE + 499_999, SeqCst);
    let id = s.add();
    let waits = s.until_state(&id, State::Waiting).await;
    let (needed, free) = (500_000, 499_999);
    assert_eq!(waits.reason, Some(Reason::Space { needed, free }));
    s.free.store(RESERVE + 500_000, SeqCst);
    s.assert_whole(&s.until_state(&id, State::Done).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_that_forbids_downloads_isnt_asked_for_the_file() {
    let s = Setup::new(1000).await;
    s.fake.may_download.store(false, SeqCst);
    let id = s.add();
    let failed = s.until_state(&id, State::Failed).await;
    assert_eq!(failed.reason, Some(Reason::NotAllowed));
    assert!(s.fake.videos_asked().is_empty());
    // It was allowed again.
    s.fake.may_download.store(true, SeqCst);
    s.downloads.resume(&id);
    s.until_state(&id, State::Done).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn what_the_server_says_decides_whether_it_waits_or_fails() {
    for (status, state, reason) in [
        (403, State::Failed, Reason::NotAllowed),
        (404, State::Failed, Reason::Gone),
        (400, State::Failed, Reason::NotAFile),
        (418, State::Failed, Reason::Server { status: Some(418) }),
        (401, State::Waiting, Reason::SignIn),
        (503, State::Waiting, Reason::Network),
    ] {
        let s = Setup::new(1000).await;
        s.fake.faults.lock().unwrap().status = Some(status);
        let id = s.add();
        let stopped = s.until(&id, |d| d.reason.is_some()).await;
        assert_eq!(
            (stopped.state, stopped.reason),
            (state, Some(reason)),
            "{status}"
        );
        if state == State::Waiting {
            s.fake.faults.lock().unwrap().status = None;
            s.until_state(&id, State::Done).await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_expired_sign_in_keeps_what_was_fetched() {
    let s = Setup::new(500_000).await;
    s.fake.faults.lock().unwrap().cuts = vec![200_000];
    s.fake.trickplay.store(false, SeqCst);
    let id = s.add();
    s.until(&id, |d| d.received() >= 200_000).await;
    s.fake.knows_token.store(false, SeqCst);
    let after = |d: &Download| d.state == State::Done || d.reason == Some(Reason::SignIn);
    let waits = s.until(&id, after).await;
    if waits.state == State::Waiting {
        assert_eq!(waits.received(), 200_000);
        s.fake.knows_token.store(true, SeqCst);
        s.downloads.set_accounts(vec![s.account.clone()]);
    }
    s.assert_whole(&s.until_state(&id, State::Done).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn discs_links_and_films_in_parts_are_refused() {
    for other in [
        json!({ "VideoType": "BluRay" }),
        json!({ "Protocol": "Http" }),
    ] {
        let s = Setup::new(1000).await;
        *s.fake.source.lock().unwrap() = other;
        let id = s.add();
        let failed = s.until_state(&id, State::Failed).await;
        assert_eq!(failed.reason, Some(Reason::NotAFile));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_pause_holds_and_the_rest_comes_later() {
    let s = Setup::new(3_000_000).await;
    s.fake.faults.lock().unwrap().stalls_at = Some(1_500_000);
    let id = s.add();
    s.until(&id, |d| d.received() > 0).await;
    s.downloads.pause(&id);
    s.downloads.at_rest(&id).await;
    let asked = s.fake.videos_asked().len();
    tokio::time::sleep(Duration::from_millis(150)).await;
    let paused = s.downloads.get(&id).unwrap();
    assert_eq!(paused.state, State::Paused);
    assert!(paused.received() > 0);
    assert_eq!(s.fake.videos_asked().len(), asked, "it went on");
    // Also after the next launch.
    let (_, downloads) = open(&s.place, &s.free);
    downloads.set_accounts(vec![s.account.clone()]);
    let s = Setup { downloads, ..s };
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(s.downloads.get(&id).unwrap().state, State::Paused);
    s.downloads.resume(&id);
    s.assert_whole(&s.until_state(&id, State::Done).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_closed_gate_and_another_profile_stop_everything() {
    let s = Setup::new(1_000_000).await;
    s.downloads.set_gate(Gate::Closed);
    let id = s.add();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(s.downloads.get(&id).unwrap().state, State::Queued);
    let other = Account {
        user_id: "someone-else".into(),
        ..s.account.clone()
    };
    s.downloads.set_accounts(vec![other.clone()]);
    s.downloads.set_gate(Gate::Open);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(s.downloads.get(&id).unwrap().state, State::Queued);
    assert!(s.downloads.list(&other).is_empty());
    assert!(s.downloads.playable(&other, "film-4k").is_none());
    assert!(s.fake.videos_asked().is_empty());

    // It stops in the middle too, and isn't paused by that.
    s.fake.faults.lock().unwrap().stalls_at = Some(400_000);
    s.downloads.set_accounts(vec![s.account.clone()]);
    s.until(&id, |d| {
        d.state == State::Running && !s.fake.videos_asked().is_empty()
    })
    .await;
    s.downloads.set_gate(Gate::Closed);
    s.downloads.at_rest(&id).await;
    assert_eq!(s.downloads.get(&id).unwrap().state, State::Queued);
    s.downloads.set_gate(Gate::Open);
    s.assert_whole(&s.until_state(&id, State::Done).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_takes_the_files_and_nothing_else() {
    let s = Setup::new(1_000_000).await;
    let id = s.add();
    let done = s.until_state(&id, State::Done).await;
    let beside = s.place.root().join("someone's own file.txt");
    std::fs::write(&beside, "x").unwrap();
    s.downloads.remove(&id).await.unwrap();
    assert!(!done.folder().exists() && beside.exists());
    assert!(s.downloads.get(&id).is_none());

    // One that runs is stopped first.
    s.fake.faults.lock().unwrap().stalls_at = Some(300_000);
    let id = s.add();
    let runs = s
        .until(&id, |d| d.state == State::Running && d.folder().exists())
        .await;
    s.downloads.remove_all(&s.account).await.unwrap();
    assert!(!runs.folder().exists());
    assert!(s.downloads.list(&s.account).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_finished_file_that_isnt_whole_any_more_is_noticed_and_fetched_again() {
    let s = Setup::new(300_000).await;
    let id = s.add();
    let done = s.until_state(&id, State::Done).await;
    std::fs::write(done.media_file(), b"short").unwrap();
    assert!(s.downloads.playable(&s.account, "film-4k").is_none());
    let damaged = s.downloads.get(&id).unwrap();
    assert_eq!(
        (damaged.state, damaged.reason),
        (State::Failed, Some(Reason::Damaged))
    );
    s.downloads.resume(&id);
    s.assert_whole(&s.until_state(&id, State::Done).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_drive_that_is_away_keeps_its_downloads() {
    let s = Setup::new(300_000).await;
    let id = s.add();
    let done = s.until_state(&id, State::Done).await;
    let away = s.place.0.join("away");
    std::fs::rename(s.place.root(), &away).unwrap();
    assert!(s.downloads.playable(&s.account, "film-4k").is_none());
    assert_eq!(s.downloads.get(&id).unwrap().state, State::Done);
    assert!(s.downloads.set_root(s.place.root()).is_err());
    std::fs::rename(&away, s.place.root()).unwrap();
    assert!(s.downloads.playable(&s.account, "film-4k").is_some());
    s.assert_whole(&done);
}

#[tokio::test(flavor = "multi_thread")]
async fn finished_downloads_are_found_again_when_the_database_was_lost() {
    let s = Setup::new(300_000).await;
    let id = s.add();
    s.until_state(&id, State::Done).await;
    s.downloads.close().await;
    let place = Place::new();
    std::fs::rename(s.place.root(), place.root()).unwrap();
    // A folder that would lead outside is left alone.
    let bad = place.root().join("Bad [x]");
    std::fs::create_dir_all(&bad).unwrap();
    let good = files::manifests(&place.root()).remove(0);
    let text = serde_json::to_string(&good.1).unwrap();
    let text = text
        .replace(&id, "x")
        .replace("Face Off (1997).mkv", "../../x.mkv");
    std::fs::write(bad.join("title.json"), text).unwrap();
    assert_eq!(files::manifests(&place.root()).len(), 1);

    // Without its server signed in to, it isn't anyone's.
    let (_, downloads) = open(&place, &s.free);
    assert!(downloads.all().is_empty());
    let cache = Arc::new(CacheManager::new(place.0.join("db")).unwrap());
    let account = sign_in(&cache, &s.fake.url);
    let (_, downloads) = open(&place, &s.free);
    let found = downloads.playable(&account, "film-4k").unwrap();
    assert_eq!(found.id, id);
    assert!(found.title.extras.is_some());
}

#[test]
fn a_temporary_database_allows_no_downloads() {
    let place = Place::new();
    let secrets = Arc::new(crate::secrets::PlainStore);
    let cache = CacheManager::new_in_memory_with_secrets(&place.0, secrets).unwrap();
    let opened = Downloads::open(Arc::new(cache), place.root(), Arc::new(|_| None));
    assert!(opened.is_err());
    assert!(!place.root().exists());
}
