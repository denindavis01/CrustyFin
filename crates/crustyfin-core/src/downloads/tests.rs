//! Downloads from a fake server that breaks off, changes its file and refuses.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};

use super::*;
use crate::library::TrackOverrides;
use crate::models::{JellyfinServer, MediaStreamTrack, UserMediaPreferences};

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
    look_every: Duration::from_millis(150),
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
    /// How the film is for the user.
    marks: Mutex<Value>,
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
            marks: Mutex::new(json!({ "PlaybackPositionTicks": 0, "Played": false })),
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
            "/UserItems/film/UserData" => self.marks.lock().unwrap().clone(),
            "/Items" => json!({ "Items": [{ "Id": "film", "RunTimeTicks": 72_000_000_000_i64,
                "MediaSources": self.film()["MediaSources"],
                "UserData": *self.marks.lock().unwrap(),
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
            "UserData": *self.marks.lock().unwrap(),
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
            copies: Vec::new(),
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
async fn a_whole_file_isnt_fetched_again_when_only_the_note_is_missing() {
    let s = Setup::new(300_000).await;
    let id = s.add();
    s.until_state(&id, State::Done).await;
    s.downloads.close().await;
    s.cache
        .db_lock()
        .execute(
            "UPDATE downloads SET state = '\"running\"', finished = NULL",
            [],
        )
        .unwrap();
    let (_, downloads) = open(&s.place, &s.free);
    downloads.set_accounts(vec![s.account.clone()]);
    let s = Setup { downloads, ..s };
    s.assert_whole(&s.until_state(&id, State::Done).await);
    assert_eq!(s.fake.videos_asked().len(), 1);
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
    // It looks again and again, and the server hears nothing of it.
    tokio::time::sleep(QUICK.recheck * 4).await;
    assert!(s.fake.seen.lock().unwrap().is_empty());
    s.free.store(RESERVE + 500_000, SeqCst);
    s.assert_whole(&s.until_state(&id, State::Done).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_size_that_was_wrong_doesnt_keep_it_waiting_for_room() {
    let s = Setup::new(500_000).await;
    *s.fake.source.lock().unwrap() = json!({ "Size": 900_000 });
    s.free.store(RESERVE + 600_000, SeqCst);
    let id = s.add();
    s.until_state(&id, State::Waiting).await;
    s.downloads.resume(&id);
    s.assert_whole(&s.until_state(&id, State::Done).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn an_early_end_without_a_length_isnt_taken_for_the_whole_file() {
    for no_ranges in [false, true] {
        let s = Setup::new(500_000).await;
        *s.fake.faults.lock().unwrap() = Faults {
            cuts: vec![200_000],
            no_length: true,
            no_ranges,
            ..Faults::default()
        };
        let id = s.add();
        s.assert_whole(&s.until_state(&id, State::Done).await);

        // The server is wrong about the size. It is asked once more, not for ever.
        let s = Setup::new(500_000).await;
        *s.fake.source.lock().unwrap() = json!({ "Size": 900_000 });
        *s.fake.faults.lock().unwrap() = Faults {
            no_length: true,
            no_ranges,
            ..Faults::default()
        };
        let id = s.add();
        s.assert_whole(&s.until_state(&id, State::Done).await);
        assert_eq!(s.fake.videos_asked().len(), 2);
    }
}

#[cfg(windows)]
#[tokio::test(flavor = "multi_thread")]
async fn a_video_another_program_has_open_keeps_everything() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let s = Setup::new(100_000).await;
    let id = s.add();
    let done = s.until_state(&id, State::Done).await;
    // Others may read it, but not delete it.
    let mut open = std::fs::OpenOptions::new();
    let open = open.read(true).share_mode(1).open(done.media_file());
    assert!(s.downloads.remove(&id).await.is_err());
    let extras = done.title.files().map(|f| done.file(f));
    assert!(extras.chain([done.file("title.json")]).all(|f| f.is_file()));
    assert!(s.downloads.playable(&s.account, "film-4k").is_some());
    drop(open);
    s.downloads.remove(&id).await.unwrap();
    assert!(!done.folder().exists());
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
    assert!(s.downloads.of_server("someone else's").is_empty());
    let all = s.downloads.of_server(&s.account.server_id);
    let ids = all.into_iter().map(|d| d.id).collect();
    s.downloads.remove_all(ids).await.unwrap();
    assert!(!runs.folder().exists());
    assert!(s.downloads.list(&s.account).is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn new_downloads_go_to_the_chosen_folder_and_the_others_stay() {
    let s = Setup::new(300_000).await;
    let first = s.add();
    let before = s.until_state(&first, State::Done).await;
    let chosen = Place::new();
    assert!(s.downloads.keep_in(&chosen.0.join("not there")).is_err());
    std::fs::create_dir_all(&chosen.0).unwrap();
    let root = s.downloads.keep_in(&chosen.0).unwrap();
    assert_eq!(root, chosen.0.join(FOLDER));
    // Choosing that folder itself changes nothing.
    assert_eq!(s.downloads.keep_in(&root).unwrap(), root);
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0);
    assert!(before.media_file().exists());

    s.downloads.remove(&first).await.unwrap();
    let second = s.add();
    let after = s.until_state(&second, State::Done).await;
    assert!(after.folder().starts_with(&root));
    assert!(!after.is_away());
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
async fn a_card_that_is_pulled_out_or_locked_costs_nothing() {
    let s = Setup::new(1_000_000).await;
    s.fake.faults.lock().unwrap().stalls_at = Some(300_000);
    let id = s.add();
    s.until(&id, |d| d.state == State::Running && d.folder().exists())
        .await;
    let waits = |reason: Reason| {
        move |d: &Download| d.state == State::Waiting && d.reason.as_ref() == Some(&reason)
    };

    // Pulled out halfway.
    s.downloads.close().await;
    let (root, away) = (s.place.root(), s.place.0.join("away"));
    std::fs::rename(&root, &away).unwrap();
    s.downloads.set_gate(Gate::Open);
    s.until(&id, waits(Reason::DriveMissing)).await;
    assert!(!root.exists(), "it was made on another drive");
    assert!(s.downloads.keep_right_in(root.clone()).is_err());

    // Back, but locked: nothing can be made there.
    let lock = away.join(".trial");
    std::fs::create_dir(&lock).unwrap();
    std::fs::rename(&away, &root).unwrap();
    s.until(&id, waits(Reason::Drive)).await;
    assert!(s.downloads.keep_right_in(root.clone()).is_err());

    // It goes on by itself.
    s.fake.faults.lock().unwrap().stalls_at = None;
    std::fs::remove_dir(root.join(".trial")).unwrap();
    s.assert_whole(&s.until_state(&id, State::Done).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_newer_file_takes_the_place_of_the_old_one_once_it_is_whole() {
    let s = Setup::new(300_000).await;
    let id = s.add();
    let old = s.until_state(&id, State::Done).await;
    assert_eq!(old.changed, None);
    *s.fake.file.lock().unwrap() = File {
        bytes: content(2, 400_000),
        date: "Tue, 06 Jan 2026 10:00:00 GMT",
        etag: "e2",
    };
    s.until(&id, |d| d.changed == Some(Change::Newer)).await;

    // The old one plays on while the new one comes, and is there until then.
    s.fake.faults.lock().unwrap().stalls_at = Some(200_000);
    let held = s.downloads.hold(&id);
    assert!(s.downloads.update(&id).unwrap());
    assert!(!s.downloads.update(&id).unwrap(), "it is on its way");
    let new = s.downloads.list(&s.account).pop().unwrap();
    assert!(new.is_update && new.id != id);
    s.until(&new.id, |d| d.received() > 0).await;
    let plays = |s: &Setup| s.downloads.playable(&s.account, "film-4k").unwrap().id;
    assert_eq!(plays(&s), id);
    assert_eq!(s.downloads.list(&s.account)[0].changed, None);

    let whole = s.until_state(&new.id, State::Done).await;
    s.assert_whole(&whole);
    assert_eq!(plays(&s), new.id);
    assert_eq!(s.downloads.list(&s.account).len(), 1);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(old.media_file().exists(), "it still plays");
    drop(held);
    let deadline = Instant::now() + Duration::from_secs(10);
    while old.folder().exists() {
        assert!(Instant::now() < deadline);
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    // The old one can also be deleted before the new one is here, which goes where new ones go.
    s.downloads.set_gate(Gate::Closed);
    let chosen = Place::new();
    let root = s.downloads.keep_in(&chosen.0).unwrap();
    assert!(s.downloads.update(&new.id).unwrap());
    s.downloads.remove(&new.id).await.unwrap();
    let last = s.downloads.list(&s.account).pop().unwrap();
    assert!(!last.is_update && last.folder().starts_with(&root));
    s.downloads.set_gate(Gate::Open);
    s.assert_whole(&s.until_state(&last.id, State::Done).await);

    // What the server doesn't have any more still plays.
    *s.fake.source.lock().unwrap() = json!({ "Id": "another" });
    s.until(&last.id, |d| d.changed == Some(Change::Gone)).await;
    assert_eq!(plays(&s), last.id);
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
    // So is one of somebody whose profile isn't saved.
    let theirs = place.root().join("Theirs [y]");
    std::fs::create_dir_all(&theirs).unwrap();
    let text = serde_json::to_string(&good.1).unwrap();
    let text = text.replace(&id, "y").replace(USER, "user-2");
    std::fs::write(theirs.join("title.json"), text).unwrap();
    let video = place.root().join(&good.0).join(&good.1.file);
    std::fs::copy(video, theirs.join(&good.1.file)).unwrap();
    assert_eq!(files::manifests(&place.root()).len(), 2);

    // Without its server signed in to, it isn't anyone's.
    let (_, downloads) = open(&place, &s.free);
    assert!(downloads.all().is_empty());
    let cache = Arc::new(CacheManager::new(place.0.join("db")).unwrap());
    let account = sign_in(&cache, &s.fake.url);
    let (_, downloads) = open(&place, &s.free);
    let found = downloads.playable(&account, "film-4k").unwrap();
    assert_eq!(found.id, id);
    assert_eq!(downloads.all().len(), 1);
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

/// A finished download that no server was asked for.
fn episode(s: &Setup, season: i32, number: i32, after: Option<(i32, i32)>) -> Download {
    let mut wanted = s.wanted();
    let id = |season: i32, number: i32| format!("s{season}e{number}");
    let item = &mut wanted.item;
    item.id = id(season, number);
    item.series_id = Some("show".into());
    (item.season_number, item.episode_number) = (Some(season), Some(number));
    wanted.source.id = item.id.clone();
    let extras = Extras {
        after: after.map(|(season, number)| EpisodeAfter {
            item_id: id(season, number),
            season: Some(season),
            episode: Some(number),
        }),
        ..Extras::default()
    };
    finished(&s.downloads, wanted, extras)
}

/// Put a title in `downloads` as if it had been fetched.
pub(crate) fn finished(downloads: &Downloads, wanted: Wanted, extras: Extras) -> Download {
    let cache = &downloads.0.cache;
    let (account, item_id) = (wanted.account.clone(), wanted.item.id.clone());
    downloads.set_gate(Gate::Closed);
    downloads.add(vec![wanted]).unwrap();
    let list = downloads.list(&account);
    let mut d = list.into_iter().find(|d| d.item_id == item_id).unwrap();
    d.title.extras = Some(extras);
    cache.describe_download(&d).unwrap();
    d.mark = Mark {
        committed: 4,
        total: Some(4),
        last_modified: None,
    };
    cache.note_download(&d.id, &d.mark).unwrap();
    std::fs::create_dir_all(d.folder()).unwrap();
    std::fs::write(d.media_file(), b"film").unwrap();
    cache.finish_download(&d.id, 1).unwrap();
    downloads.get(&d.id).unwrap()
}

fn next(s: &Setup, of: &Download) -> String {
    match s.downloads.next_episode(of) {
        Next::Episode(d) => d.item_id,
        Next::Missing { season, episode } => {
            format!("missing {}x{}", season.unwrap(), episode.unwrap())
        }
        Next::Nothing => "nothing".into(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_next_episode_is_never_one_too_far() {
    let s = Setup::new(1).await;
    let first = episode(&s, 1, 1, Some((1, 2)));
    let last = episode(&s, 1, 3, Some((2, 1)));
    let new_season = episode(&s, 2, 1, None);
    assert_eq!(next(&s, &first), "missing 1x2");
    assert_eq!(next(&s, &last), "s2e1");
    assert_eq!(next(&s, &new_season), "nothing");
    // Episodes that came out after it was downloaded are known by their number only.
    episode(&s, 2, 3, None);
    assert_eq!(next(&s, &new_season), "missing 2x2");
    episode(&s, 2, 2, Some((2, 3)));
    assert_eq!(next(&s, &new_season), "s2e2");
    // Its file is gone.
    let second = episode(&s, 1, 2, Some((1, 3)));
    assert_eq!(next(&s, &first), "s1e2");
    std::fs::remove_file(second.media_file()).unwrap();
    assert_eq!(next(&s, &first), "missing 1x2");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_show_goes_on_with_what_wasnt_watched() {
    let s = Setup::new(1).await;
    let special = episode(&s, 0, 1, None);
    let first = episode(&s, 1, 1, None);
    episode(&s, 1, 2, None);
    let go_on = || {
        s.downloads
            .next_in_show(&s.account, "show")
            .unwrap()
            .item_id
    };
    assert_eq!(go_on(), "s1e1");
    let watch = |d: &Download| {
        let title = (&*s.account.server_id, USER, &*d.item_id);
        s.cache.note_place(title, 0, true).unwrap();
    };
    watch(&first);
    assert_eq!(go_on(), "s1e2");
    watch(&special);
    assert_eq!(go_on(), "s1e2");
    assert!(s.downloads.next_in_show(&s.account, "other").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_title_knows_its_place_without_the_server() {
    let s = Setup::new(1000).await;
    let at = |secs: i64, played: bool| json!({ "PlaybackPositionTicks": secs * 10_000_000, "Played": played, "PlayCount": 1 });
    *s.fake.marks.lock().unwrap() = at(600, false);
    let id = s.add();
    s.until_state(&id, State::Done).await;
    let place = || {
        let item = s.downloads.get(&id).unwrap().title.item;
        (
            item.playback_position_seconds.unwrap(),
            item.is_played.unwrap(),
        )
    };
    assert_eq!(place(), (600, false));

    // Watched here while the server is away.
    let progress = crate::progress::Progress::open(s.cache.clone());
    let base = s.downloads.marks(&s.account, "film");
    assert_eq!(
        base.as_ref().unwrap().playback_position_ticks,
        6_000_000_000
    );
    let title = crate::progress::PlayedTitle {
        server_id: s.account.server_id.clone(),
        user_id: USER.into(),
        item_id: "film".into(),
        duration_secs: 7200.0,
        ..Default::default()
    };
    let playing = progress.play(title, crate::progress::Heard::Nothing(base));
    playing.at_last(900.0);
    assert_eq!(place(), (900, false));
    playing.stop(1000.0);
    assert_eq!(place(), (1000, false));

    // The server is back, but hasn't heard of it.
    let session = serde_json::from_value(json!({
        "serverUrl": s.fake.url, "userId": USER, "username": "u", "token": TOKEN,
    }));
    let session = session.unwrap();
    s.downloads.look_again(&session, &s.account).await.unwrap();
    assert_eq!(place(), (1000, false));
    progress.forget(&s.account.server_id, USER, "film");
    *s.fake.marks.lock().unwrap() = at(0, true);
    s.downloads.look_again(&session, &s.account).await.unwrap();
    assert_eq!(place(), (0, true));

    // Marked here, and gone with the download.
    progress.mark(&s.account.server_id, USER, "film", false, None);
    assert_eq!(place(), (0, false));
    s.downloads.remove(&id).await.unwrap();
    assert!(s.downloads.marks(&s.account, "film").is_none());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_downloaded_title_shows_and_plays_what_is_here() {
    let s = Setup::new(1000).await;
    let id = s.add();
    let done = s.until_state(&id, State::Done).await;
    let item = done.item("Fake", |file| format!("shown:{}", file.display()));
    assert_eq!(item.origin_server_id.as_ref(), Some(&s.account.server_id));
    assert_eq!(item.origin_user_id.as_deref(), Some(USER));
    let sources = item.media_sources.unwrap();
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0].id, "film-4k");
    assert_eq!(sources[0].origin_item_id.as_deref(), Some("film"));
    assert!(item.poster_url.starts_with("shown:"));
    assert!(item.logo_url.is_none());

    let files = done.local_files();
    assert_eq!(files.subtitles.len(), 1);
    assert_eq!(files.segments.len(), 1);
    assert!(files.video.is_file() && files.subtitles[0].1.is_file());
    assert!(files.trickplay_sheet(1).is_file());

    // A dub in its own file isn't here, and it is said only when it would have played.
    let mut with_dub = done.clone();
    let tracks = &mut with_dub.title.source.media_streams;
    let track = |index: i32, language: &str, is_external: bool| {
        let track = json!({
            "index": index, "streamType": "Audio", "codec": "aac", "language": language,
            "isExternal": is_external, "isDefault": !is_external,
        });
        serde_json::from_value::<MediaStreamTrack>(track).unwrap()
    };
    tracks.extend([track(20, "eng", false), track(21, "fre", true)]);
    let (files, item) = (
        with_dub.local_files(),
        with_dub.item("Fake", |_| String::new()),
    );
    let here = &item.media_sources.as_ref().unwrap()[0].media_streams;
    assert!(here.iter().any(|t| t.index == 20) && !here.iter().any(|t| t.index == 21));
    let prefs = UserMediaPreferences::default();
    let pick = |audio: i32| TrackOverrides {
        audio: Some(audio),
        ..TrackOverrides::default()
    };
    assert!(files.lacks_sound(&item, &prefs, pick(21)));
    assert!(!files.lacks_sound(&item, &prefs, pick(20)));

    assert_eq!(s.downloads.versions(&s.account, "film").len(), 1);
    std::fs::write(&files.video, b"cut").unwrap();
    assert!(s.downloads.versions(&s.account, "film").is_empty());
}

/// Keeps what is logged, by every test there is.
struct Kept(Mutex<String>);

static LOGGED: Kept = Kept(Mutex::new(String::new()));

impl log::Log for Kept {
    fn enabled(&self, _: &log::Metadata<'_>) -> bool {
        true
    }

    fn log(&self, record: &log::Record<'_>) {
        let mut all = self.0.lock().unwrap_or_else(|e| e.into_inner());
        *all += &format!("{} {}\n", record.target(), record.args());
    }

    fn flush(&self) {}
}

/// Every file in `folder` whose bytes have `text` in them.
fn files_with(folder: &Path, text: &str) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files_with(&path, text));
        } else {
            let bytes = std::fs::read(&path).unwrap();
            let has = bytes.windows(text.len()).any(|w| w == text.as_bytes());
            found.extend(has.then_some(path));
        }
    }
    found
}

#[tokio::test(flavor = "multi_thread")]
async fn no_sign_in_is_written_with_the_downloads() {
    log::set_logger(&LOGGED).unwrap();
    log::set_max_level(log::LevelFilter::Trace);
    let s = Setup::new(400_000).await;
    // A server that puts it where it doesn't belong.
    *s.fake.source.lock().unwrap() = json!({
        "DirectStreamUrl": format!("/videos/film/stream?ApiKey={TOKEN}"),
        "TranscodingUrl": format!("/videos/film/master.m3u8?api_key={TOKEN}"),
    });
    s.fake.faults.lock().unwrap().cuts = vec![100_000, 0];
    let id = s.add();
    let done = s.until_state(&id, State::Done).await;
    assert!(done.folder().join("title.json").is_file());
    assert_eq!(files_with(&s.place.root(), TOKEN), Vec::<PathBuf>::new());

    // Whatever goes wrong is written down without it.
    for status in [500, 403, 404] {
        s.downloads.remove(&id).await.unwrap();
        let id = s.add();
        s.fake.faults.lock().unwrap().status = Some(status);
        s.until(&id, |d| d.reason.is_some()).await;
        s.fake.faults.lock().unwrap().status = None;
        s.downloads.remove(&id).await.unwrap();
    }
    s.fake.knows_token.store(false, SeqCst);
    let id = s.add();
    s.until(&id, |d| d.reason == Some(Reason::SignIn)).await;
    let progress = crate::progress::Progress::open(s.cache.clone());
    progress.mark(&s.account.server_id, USER, "film", true, None);

    for table in ["downloads", "download_places", "progress"] {
        let db = s.cache.db_lock();
        let mut rows = db.prepare(&format!("SELECT * FROM {table}")).unwrap();
        let columns = rows.column_count();
        let mut rows = rows.query([]).unwrap();
        let mut count = 0;
        while let Some(row) = rows.next().unwrap() {
            count += 1;
            for i in 0..columns {
                let value = format!("{:?}", row.get_ref(i).unwrap());
                let text = row.get_ref(i).unwrap().as_bytes_or_null();
                let text = text.ok().flatten().map(String::from_utf8_lossy);
                assert!(!value.contains(TOKEN) && !text.is_some_and(|t| t.contains(TOKEN)));
            }
        }
        assert!(count > 0 || table == "download_places", "{table} is empty");
    }
    let logged = LOGGED.0.lock().unwrap_or_else(|e| e.into_inner());
    assert!(!logged.is_empty());
    let line = logged.lines().find(|l| l.contains(TOKEN));
    assert_eq!(line, None);
}
