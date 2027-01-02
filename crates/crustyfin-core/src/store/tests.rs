//! The store against two fake servers that share a film: staged loading, servers going away and
//! coming back, expired sign-ins, switching profiles, and changes to titles.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{Notify, mpsc};

use super::*;
use crate::library::{HomeRow, PoolView, RESUME_LIMIT, UserChange};
use crate::playback::DeviceCaps;

#[path = "offline_tests.rs"]
mod offline;
#[path = "play_tests.rs"]
mod play;
#[path = "remote_tests.rs"]
mod remote;

#[derive(Clone)]
enum Rule {
    Status(&'static str),
    /// Answer once this is notified.
    Hold(Arc<Notify>),
    /// Close the connection, as a server that is down does.
    Drop,
}

/// The ids of a server's YouTube libraries. Only such ids are asked for.
const KIDS: &str = "11111111111111111111111111111111";
const ARCHIVE: &str = "22222222222222222222222222222222";

type Reaction = Box<dyn FnMut(&str, &mut Value) + Send>;

/// Jellyfin as the store sees it. Server "a" has the ids `a-…`, accepts `tok-a` from the user
/// `u-a`, and so on.
struct Fake {
    key: &'static str,
    url: String,
    /// "METHOD path" of each request.
    seen: Mutex<Vec<String>>,
    /// The same with the JSON sent, for those that have some.
    bodies: Mutex<Vec<(String, Value)>>,
    /// Files are never played as they are.
    convert: AtomicBool,
    /// It would have to draw every subtitle, and never does.
    no_drawing: AtomicBool,
    /// Films have a Ukrainian dub in a file beside them, track 5, which never plays as it is.
    dub: AtomicBool,
    /// The account may have nothing converted.
    no_converting: AtomicBool,
    /// It may have no video converted. Jellyfin offers it all the same, and sends the full size.
    no_video_converting: AtomicBool,
    /// The account may not download.
    no_downloads: AtomicBool,
    /// It also has the libraries YouTube Kids and YouTube Archive.
    youtube: AtomicBool,
    /// The first rule whose text a request's "METHOD path" contains applies.
    rules: Mutex<Vec<(String, Rule)>>,
    /// The devices it lists.
    sessions: Mutex<Value>,
    /// What those do when they are sent something. It is given the path.
    reacts: Mutex<Option<Reaction>>,
    /// Where titles were left, in seconds, by id.
    left_at: Mutex<HashMap<String, i64>>,
    /// The fourth episode was left halfway, so it is in Continue Watching and not in Next Up.
    halfway: AtomicBool,
    /// Everything was taken out of its collection.
    emptied: AtomicBool,
    /// It has a Collections library.
    collections: AtomicBool,
    /// It knows of a third episode and a third season that haven't come out yet.
    waits: AtomicBool,
    movies: Vec<Value>,
}

fn movie(id: &str, name: &str, tmdb: &str) -> Value {
    json!({
        "Id": id, "Name": name, "Type": "Movie", "ProviderIds": { "Tmdb": tmdb },
        "BackdropImageTags": ["b"], "ProductionYear": 2016, "RunTimeTicks": 72_000_000_000_i64,
        "UserData": { "PlaybackPositionTicks": 0, "Played": false, "IsFavorite": false },
        "MediaSources": [{ "Id": format!("src-{id}"), "Name": "1080p", "Container": "mkv", "MediaStreams": [
            { "Type": "Subtitle", "Index": 0, "Codec": "subrip", "Language": "eng", "IsExternal": true },
            { "Type": "Audio", "Index": 1, "Codec": "aac", "Language": "eng" },
            { "Type": "Audio", "Index": 2, "Codec": "aac", "Language": "jpn" },
            { "Type": "Subtitle", "Index": 3, "Codec": "ass", "Language": "jpn" },
            { "Type": "Video", "Index": 4, "Height": 1080, "Width": 1920 }
        ] }],
    })
}

/// A film both servers have, which only a person's page lists.
fn short(key: &str) -> Value {
    movie(&format!("{key}-short"), "The Short", "77")
}

fn set(key: &str) -> Value {
    json!({ "Id": format!("{key}-set"), "Name": "The Set", "Type": "BoxSet", "ProviderIds": { "Tmdb": "555" } })
}

fn episode(key: &str, season: i32, number: i32) -> Value {
    let id = format!("{key}-s{season}e{number}");
    let mut episode = movie(&id, &format!("Episode {number}"), "");
    let own = json!({
        "Type": "Episode", "ProviderIds": {}, "SeriesId": format!("{key}-show"), "SeriesName": "The Show",
        "SeasonId": format!("{key}-s{season}"), "ParentIndexNumber": season, "IndexNumber": number, "RunTimeTicks": 72_000_000_000_i64,
    });
    episode
        .as_object_mut()
        .unwrap()
        .extend(own.as_object().unwrap().clone());
    episode
}

/// Adds the dub file to every list of tracks in `value`.
fn with_dub(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            if let Some(Value::Array(tracks)) = fields.get_mut("MediaStreams") {
                tracks.push(json!({ "Type": "Audio", "Index": 5, "Codec": "ac3", "Language": "ukr", "IsExternal": true }));
            }
            fields.values_mut().for_each(with_dub);
        }
        Value::Array(values) => values.iter_mut().for_each(with_dub),
        _ => {}
    }
}

/// Whether the headers and the whole body are in: closing earlier resets the connection.
fn whole_request(buf: &[u8]) -> bool {
    let text = String::from_utf8_lossy(buf).to_ascii_lowercase();
    text.split_once("\r\n\r\n").is_some_and(|(head, body)| {
        let length = head.lines().find_map(|l| l.strip_prefix("content-length:"));
        body.len() >= length.map_or(0, |v| v.trim().parse().unwrap())
    })
}

impl Fake {
    /// A server with the film both have, plus `extra` of its own.
    async fn start(key: &'static str, base: &str, extra: usize) -> Arc<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut movies = vec![movie(&format!("{key}-arrival"), "Arrival", "329865")];
        movies.extend((0..extra).map(|n| {
            movie(
                &format!("{key}-{n}"),
                &format!("Film {key} {n:04}"),
                &format!("{key}{n}"),
            )
        }));
        let fake = Arc::new(Self {
            key,
            url: format!("http://{}{base}", listener.local_addr().unwrap()),
            seen: Mutex::default(),
            bodies: Mutex::default(),
            convert: AtomicBool::new(false),
            no_drawing: AtomicBool::new(false),
            dub: AtomicBool::new(false),
            no_converting: AtomicBool::new(false),
            no_video_converting: AtomicBool::new(false),
            no_downloads: AtomicBool::new(false),
            youtube: AtomicBool::new(false),
            rules: Mutex::default(),
            sessions: Mutex::new(json!([])),
            reacts: Mutex::default(),
            left_at: Mutex::default(),
            halfway: AtomicBool::new(false),
            emptied: AtomicBool::new(false),
            collections: AtomicBool::new(false),
            waits: AtomicBool::new(false),
            movies,
        });
        let (server, base) = (fake.clone(), base.to_owned());
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let (server, base) = (server.clone(), base.clone());
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    while !whole_request(&buf) {
                        if sock.read_buf(&mut buf).await.unwrap_or(0) == 0 {
                            return;
                        }
                    }
                    let request = String::from_utf8_lossy(&buf).to_string();
                    let mut words = request.split_whitespace();
                    let method = words.next().unwrap_or_default();
                    let path = words.next().unwrap_or_default();
                    let Some(path) = path.strip_prefix(&base) else {
                        return;
                    };
                    let line = format!("{method} {path}");
                    let sent = request.split_once("\r\n\r\n").map_or("", |(_, body)| body);
                    if let Ok(sent) = serde_json::from_str(sent) {
                        server.bodies.lock().unwrap().push((line.clone(), sent));
                    }
                    server.seen.lock().unwrap().push(line.clone());
                    let rule = server.rule_for(&line);
                    // What it refuses changes nothing on it.
                    let (mut status, mut body) = match rule {
                        Some(Rule::Status(_)) => ("", Value::Null),
                        _ => server.answer(&request, path),
                    };
                    if server.dub.load(Ordering::Relaxed) {
                        with_dub(&mut body);
                    }
                    match rule {
                        Some(Rule::Drop) => return,
                        Some(Rule::Status(s)) => (status, body) = (s, Value::Null),
                        Some(Rule::Hold(gate)) => gate.notified().await,
                        None => {}
                    }
                    let body = match body {
                        Value::Null => String::new(),
                        Value::String(playlist) => playlist,
                        body => body.to_string(),
                    };
                    let head = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = sock.write_all((head + &body).as_bytes()).await;
                });
            }
        });
        fake
    }

    fn rule_for(&self, line: &str) -> Option<Rule> {
        let rules = self.rules.lock().unwrap();
        rules
            .iter()
            .find(|(text, _)| line.contains(text.as_str()))
            .map(|(_, rule)| rule.clone())
    }

    fn set(&self, rules: &[(&str, Rule)]) {
        *self.rules.lock().unwrap() = rules
            .iter()
            .map(|(text, rule)| (text.to_string(), rule.clone()))
            .collect();
    }

    /// What Jellyfin does with a stop: in the first 5 % of a film of two hours it forgets it.
    fn note_stop(&self, stop: &Value) {
        let secs = stop["PositionTicks"].as_i64().unwrap() / 10_000_000;
        let kept = if secs < 360 { 0 } else { secs };
        let id = stop["ItemId"].as_str().unwrap().to_owned();
        self.left_at.lock().unwrap().insert(id, kept);
    }

    /// Whether the fourth episode is halfway.
    fn is_halfway(&self) -> bool {
        let left = self.left_at.lock().unwrap();
        let left = left.get(&format!("{}-s1e4", self.key)).copied();
        self.halfway.load(Ordering::Relaxed) && left != Some(0)
    }

    /// Wait for one more request like `text` than `before`.
    async fn until_asked(&self, text: &str, before: usize) {
        let wait = async {
            while self.saw(text) == before {
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        };
        let asked = tokio::time::timeout(Duration::from_secs(20), wait).await;
        asked.expect("it was never asked");
    }

    fn saw(&self, text: &str) -> usize {
        let seen = self.seen.lock().unwrap();
        seen.iter().filter(|line| line.contains(text)).count()
    }

    fn answer(&self, request: &str, path: &str) -> (&'static str, Value) {
        let key = self.key;
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        let user = json!({ "Id": format!("u-{key}"), "Name": "viewer" });
        let sign_in = json!({ "AccessToken": format!("tok-{key}"), "ServerId": format!("jf-{key}"), "User": user });
        let body = match route {
            "/System/Info/Public" => {
                json!({ "ServerName": format!("Server {key}"), "Version": "12.4.0", "Id": format!("jf-{key}") })
            }
            "/Users/AuthenticateByName" | "/Users/AuthenticateWithQuickConnect" => sign_in,
            "/QuickConnect/Initiate" => json!({ "Code": "123456", "Secret": "s" }),
            "/QuickConnect/Connect" => {
                json!({ "Code": "123456", "Secret": "s", "Authenticated": true })
            }
            _ if !request.contains(&format!("Token=\"tok-{key}\"")) => {
                return ("401 Unauthorized", Value::Null);
            }
            "/Users/Me" => {
                let converts = !self.no_video_converting.load(Ordering::Relaxed);
                let mut user = user;
                user["Policy"] = json!({
                    "EnableVideoPlaybackTranscoding": converts,
                    "EnableContentDownloading": !self.no_downloads.load(Ordering::Relaxed),
                });
                user
            }
            _ if route.ends_with("/master.m3u8") => {
                json!(format!(
                    "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1\nmain.m3u8?{query}\n"
                ))
            }
            _ if route.ends_with("/main.m3u8") => {
                json!(format!(
                    "#EXTM3U\n#EXTINF:3,\nhls1/main/0.ts?{query}\n#EXTINF:3,\nhls1/main/1.ts?{query}\n"
                ))
            }
            _ if route.ends_with(".ts") => json!("video"),
            "/Sessions" => self.sessions.lock().unwrap().clone(),
            "/Shows/NextUp" if query.contains(&format!("{key}-show")) => {
                json!({ "Items": [episode(key, 1, 2)] })
            }
            "/Shows/NextUp" if self.is_halfway() => json!({ "Items": [] }),
            "/Shows/NextUp" => json!({ "Items": [episode(key, 1, 4)] }),
            _ if route.ends_with("/PlaybackInfo") => self.playback_info(request, route),
            _ if route.starts_with("/UserItems/") => {
                let id = route.split('/').nth(2).unwrap().to_owned();
                let mut left = self.left_at.lock().unwrap();
                if let Some((_, sent)) = request.split_once("\r\n\r\n")
                    && let Ok(sent) = serde_json::from_str::<Value>(sent)
                {
                    let ticks = sent["PlaybackPositionTicks"].as_i64().unwrap();
                    left.insert(id.clone(), ticks / 10_000_000);
                }
                let secs = left.get(&id).copied().unwrap_or(0);
                // Jellyfin dates a title as soon as it is begun.
                let begun = self.sent("/Sessions/Playing");
                let is_begun = begun.iter().any(|b| b["ItemId"] == id.as_str());
                let date = is_begun.then(|| chrono::Utc::now().to_rfc3339());
                json!({ "PlaybackPositionTicks": secs * 10_000_000, "Played": false,
                    "LastPlayedDate": date })
            }
            _ if route.starts_with("/Sessions/") || route == "/Videos/ActiveEncodings" => {
                if route == "/Sessions/Playing/Stopped" {
                    let sent = request.split_once("\r\n\r\n").unwrap().1;
                    self.note_stop(&serde_json::from_str(sent).unwrap());
                }
                if let Some(react) = &mut *self.reacts.lock().unwrap() {
                    react(path, &mut self.sessions.lock().unwrap());
                }
                return ("204 No Content", Value::Null);
            }
            _ if route == format!("/Shows/{key}-show/Seasons") => json!({ "Items": [
                { "Id": format!("{key}-s1"), "Name": "Season 1", "IndexNumber": 1 },
                { "Id": format!("{key}-s2"), "Name": "Season 2", "IndexNumber": 2 },
            ] }),
            _ if route == format!("/Shows/{key}-show/Episodes") => {
                let second = query.contains(&format!("{key}-s2"));
                let season = if second {
                    vec![episode(key, 2, 1)]
                } else {
                    vec![episode(key, 1, 1), episode(key, 1, 2)]
                };
                json!({ "Items": season })
            }
            "/Shows/Upcoming" if self.waits.load(Ordering::Relaxed) => {
                let coming = [(1, 3, 2), (3, 1, 40)].map(|(season, number, days)| {
                    let mut episode = episode(key, season, number);
                    episode["LocationType"] = json!("Virtual");
                    episode["PremiereDate"] = json!(crate::upcoming::in_days(days));
                    episode
                });
                json!({ "Items": coming })
            }
            _ if route.ends_with("/Items/a-s3e1") => {
                let mut episode = episode(key, 3, 1);
                episode["LocationType"] = json!("Virtual");
                episode
            }
            _ if route.starts_with("/MediaSegments/") => json!({ "Items": [
                { "Type": "Intro", "StartTicks": 100_000_000, "EndTicks": 900_000_000 },
            ] }),
            "/Items" if query.contains("Fields=Chapters") => json!({ "Items": [{ "Chapters": [
                { "Name": "Opening Credits", "StartPositionTicks": 0 },
                { "Name": "Part 1", "StartPositionTicks": 900_000_000 },
                { "Name": "Ending Credits", "StartPositionTicks": 65_000_000_000_i64 },
            ] }] }),
            "/Items" if query.contains("Fields=Trickplay") => {
                let id = query
                    .split('&')
                    .find_map(|p| p.strip_prefix("ids="))
                    .unwrap();
                json!({ "Items": [{ "Id": id, "Trickplay": { format!("src-{id}"): { "320": {
                    "Width": 320, "Height": 180, "TileWidth": 10, "TileHeight": 10, "ThumbnailCount": 250, "Interval": 10_000,
                } } } }] })
            }
            _ => {
                let path = route.trim_start_matches(&format!("/Users/u-{key}"));
                match path {
                    "/Views" if self.youtube.load(Ordering::Relaxed) => json!({ "Items": [
                        { "Id": format!("{key}-movies"), "Name": "Movies", "CollectionType": "movies" },
                        { "Id": KIDS, "Name": "YouTube Kids", "CollectionType": "homevideos" },
                        { "Id": ARCHIVE, "Name": "YouTube Archive", "CollectionType": "homevideos" },
                    ] }),
                    "/Items" if query.contains("IncludeItemTypes=Movie%2CVideo&") => {
                        let kids = query.contains(&format!("ParentId={KIDS}"));
                        let name = if kids { "A cartoon" } else { "An old clip" };
                        json!({ "Items": [{ "Id": name, "Name": name, "Type": "Video" }] })
                    }
                    "/Views" => {
                        let mut views = vec![
                            json!({ "Id": format!("{key}-movies"), "Name": "Movies", "CollectionType": "movies" }),
                        ];
                        if self.collections.load(Ordering::Relaxed) {
                            views.push(json!({ "Id": format!("{key}-sets"), "Name": "Collections", "CollectionType": "boxsets" }));
                        }
                        json!({ "Items": views })
                    }
                    "/Items/Resume" => {
                        let mut left = Vec::new();
                        let film = &self.movies[0];
                        let at = self.left_at.lock().unwrap();
                        if at.get(film["Id"].as_str().unwrap()) != Some(&0) {
                            left.push(film.clone());
                        }
                        drop(at);
                        if self.is_halfway() {
                            left.push(episode(key, 1, 4));
                        }
                        for title in &mut left {
                            title["UserData"]["PlaybackPositionTicks"] =
                                json!(600 * 10_000_000_i64);
                        }
                        json!({ "Items": left })
                    }
                    "/Items" if query.contains("IncludeItemTypes=BoxSet") => {
                        json!({ "Items": [set(key)], "TotalRecordCount": 1 })
                    }
                    "/Items" if query.contains("IncludeItemTypes=Movie&SortBy=SortName") => {
                        let get = |name: &str| {
                            query
                                .split('&')
                                .find_map(|p| p.strip_prefix(name)?.strip_prefix('=')?.parse().ok())
                        };
                        let start: usize = get("StartIndex").unwrap_or(0);
                        let limit = get("Limit").unwrap_or(usize::MAX);
                        let page: Vec<_> = self.movies.iter().skip(start).take(limit).collect();
                        json!({ "Items": page, "TotalRecordCount": self.movies.len() })
                    }
                    "/Items" if query.contains("IncludeItemTypes=Series&SortBy=SortName") => {
                        json!({ "Items": [
                        { "Id": format!("{key}-show"), "Name": "The Show", "Type": "Series", "ProviderIds": { "Tvdb": "9" } },
                    ], "TotalRecordCount": 1 })
                    }
                    // Each time another one.
                    "/Items" if query.contains("SortBy=Random") => {
                        let nth = self.saw("SortBy=Random") - 1;
                        json!({ "Items": [self.movies[nth % self.movies.len()]] })
                    }
                    _ if path == format!("/Items/{key}-show") => {
                        json!({ "Id": format!("{key}-show"), "Name": "The Show", "Type": "Series", "ProviderIds": { "Tvdb": "9" } })
                    }
                    // The short is in no library that is loaded with the others.
                    "/Items"
                        if query.contains(&format!("PersonIds={key}-ana"))
                            || query.contains("Person=Ana") =>
                    {
                        json!({ "Items": [self.movies[0], short(key)] })
                    }
                    _ if path == format!("/Items/{key}-ana") => json!({
                        "Id": format!("{key}-ana"), "Name": "Ana", "Type": "Person", "Overview": "An actor.",
                    }),
                    _ if path == format!("/Items/{key}-short") => short(key),
                    _ if path == format!("/Items/{key}-set") => set(key),
                    // Asked recursively, Jellyfin lists the show's episodes too.
                    "/Items"
                        if query.contains(&format!("ParentId={key}-set"))
                            && self.emptied.load(Ordering::Relaxed) =>
                    {
                        json!({ "Items": [] })
                    }
                    "/Items" if query.contains(&format!("ParentId={key}-set")) => {
                        assert!(!query.contains("Recursive"));
                        let mut seen = short(key);
                        seen["UserData"] = json!({ "Played": true });
                        json!({ "Items": [seen, self.movies[0],
                            { "Id": format!("{key}-show"), "Name": "The Show", "Type": "Series" }] })
                    }
                    _ => match path.strip_prefix("/Items/") {
                        Some(id) => match self.movies.iter().find(|m| m["Id"] == id) {
                            Some(film) => film.clone(),
                            None => return ("404 Not Found", Value::Null),
                        },
                        None => json!({ "Items": [] }),
                    },
                }
            }
        };
        ("200 OK", body)
    }

    /// Plays the file as it is unless the request, or `convert`, says otherwise.
    fn playback_info(&self, request: &str, route: &str) -> Value {
        let asked: Value = serde_json::from_str(request.split_once("\r\n\r\n").unwrap().1).unwrap();
        let id = route
            .trim_start_matches("/Items/")
            .trim_end_matches("/PlaybackInfo");
        let burn = asked["DeviceProfile"]["SubtitleProfiles"] == json!([]);
        let dub = self.dub.load(Ordering::Relaxed) && asked["AudioStreamIndex"] == 5;
        // Its files are bigger than any limit.
        let limited = asked["DeviceProfile"]["MaxStreamingBitrate"].as_i64() < Some(1_000_000_000);
        let direct = asked["EnableDirectPlay"] == true
            && !limited
            && !burn
            && !dub
            && !self.convert.load(Ordering::Relaxed);
        let inside = match (burn, direct) {
            (true, _) => json!({ "Type": "Subtitle", "Index": 3, "DeliveryMethod": "Encode" }),
            (_, true) => json!({ "Type": "Subtitle", "Index": 3, "DeliveryMethod": "Embed" }),
            _ => {
                json!({ "Type": "Subtitle", "Index": 3, "DeliveryMethod": "External", "DeliveryUrl": "/s/3/Stream.ass" })
            }
        };
        let nth = self.saw("/PlaybackInfo");
        if self.no_drawing.load(Ordering::Relaxed) && asked["SubtitleStreamIndex"] != -1 {
            return json!({ "PlaySessionId": format!("session-{nth}"), "MediaSources": [{ "Id": asked["MediaSourceId"] }] });
        }
        if !direct && self.no_converting.load(Ordering::Relaxed) {
            return json!({ "PlaySessionId": format!("session-{nth}"), "MediaSources": [{
                "Id": asked["MediaSourceId"], "SupportsDirectPlay": false, "SupportsTranscoding": false, "MediaStreams": [],
            }] });
        }
        json!({ "PlaySessionId": format!("session-{nth}"), "MediaSources": [{
            "Id": asked["MediaSourceId"], "SupportsDirectPlay": direct,
            "TranscodingUrl": (!direct).then(|| format!("/videos/{id}/master.m3u8?PlaySessionId=session-{nth}&ApiKey=secret")),
            "MediaStreams": [
                { "Type": "Subtitle", "Index": 0, "DeliveryMethod": "External", "DeliveryUrl": "/s/0/Stream.subrip?ApiKey=secret" },
                { "Type": "Audio", "Index": 1 }, { "Type": "Audio", "Index": 2 }, inside,
            ],
        }] })
    }
}

type Seen = mpsc::UnboundedReceiver<StoreEvent>;

fn store_with(cache: Arc<CacheManager>) -> (LibraryStore, Seen) {
    let (tx, rx) = mpsc::unbounded_channel();
    let store = LibraryStore::new(Arc::new(JellyfinService::new()), cache, 7, move |event| {
        let _ = tx.send(event);
    });
    (store, rx)
}

fn memory_cache() -> CacheManager {
    let secrets = Arc::new(crate::secrets::PlainStore);
    CacheManager::new_in_memory_with_secrets(std::env::temp_dir(), secrets).unwrap()
}

fn new_store() -> (LibraryStore, Seen) {
    store_with(Arc::new(memory_cache()))
}

/// Read events until `pick` accepts one.
async fn until<R>(events: &mut Seen, mut pick: impl FnMut(&StoreEvent) -> Option<R>) -> R {
    let wait = async {
        loop {
            let event = events.recv().await.expect("the store is still there");
            if let Some(found) = pick(&event) {
                return found;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(20), wait)
        .await
        .expect("the event never came")
}

/// Wait until the store looks a certain way, passing over the events on the way there.
async fn until_store(
    store: &LibraryStore,
    events: &mut Seen,
    ready: impl Fn(&LibraryStore) -> bool,
) {
    let mut changed = store.0.changed.subscribe();
    let wait = async {
        while !ready(store) {
            tokio::select! {
                _ = events.recv() => {}
                _ = changed.changed() => {}
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(20), wait)
        .await
        .expect("the store never got there");
}

fn loaded(store: &LibraryStore) -> bool {
    !store.home_loading() && !store.catalogs_loading()
}

async fn toast(events: &mut Seen) -> (String, Option<u64>) {
    until(events, |event| match event {
        StoreEvent::Toast { message, undo, .. } => Some((message.clone(), *undo)),
        _ => None,
    })
    .await
}

async fn sign_in(store: &LibraryStore, fake: &Fake, link: bool) -> String {
    let server = store.add_server(&fake.url, "", "").await.unwrap();
    store
        .sign_in(&server.id, "viewer", "pw", link)
        .await
        .unwrap();
    server.id
}

/// Signed in to `a`, with `b` in the Unified Library, and everything loaded.
async fn unified(a: &Fake, b: &Fake) -> (LibraryStore, Seen, [String; 2]) {
    let (store, mut events) = new_store();
    let first = sign_in(&store, a, false).await;
    let second = sign_in(&store, b, true).await;
    store.set_unified_library(true).unwrap();
    until_store(&store, &mut events, loaded).await;
    assert_eq!(store.members().len(), 2);
    (store, events, [first, second])
}

fn titles(store: &LibraryStore) -> Vec<String> {
    store.with_library(|lib| lib.movies.iter().map(|m| m.title.clone()).collect())
}

/// The film both servers have, as the merged list shows it.
fn shared(store: &LibraryStore) -> MediaItem {
    store.with_library(|lib| {
        lib.movies
            .iter()
            .find(|m| m.title == "Arrival")
            .unwrap()
            .clone()
    })
}

fn copy_on(item: &MediaItem, server_id: &str) -> ItemRef {
    let origin = crate::federation::item_origins(item)
        .into_iter()
        .find(|o| o.server_id == server_id)
        .unwrap();
    ItemRef {
        server_id: origin.server_id,
        user_id: origin.user_id.unwrap_or_default(),
        item_id: origin.item_id,
        series_id: None,
        season_id: None,
    }
}

#[tokio::test]
async fn a_linked_profile_that_leaves_is_told_like_a_sign_out() {
    let (a, b) = (Fake::start("a", "", 0).await, Fake::start("b", "", 0).await);
    let (store, mut events, [_, second]) = unified(&a, &b).await;
    let user = store.unified_library().members[0].user_id.clone();
    let mut told = || {
        let all = std::iter::from_fn(|| events.try_recv().ok());
        all.filter(|e| *e == StoreEvent::AccountChanged).count()
    };
    told();
    store.link_profile(&second, None).unwrap();
    assert_eq!(told(), 1);
    store.link_profile(&second, Some(&user)).unwrap();
    assert_eq!(told(), 0, "nobody left");
    store.forget_profile(&second, &user, false).unwrap();
    assert_eq!(told(), 1);
}

#[tokio::test]
async fn home_is_there_at_the_next_launch_before_the_server_answers() {
    let a = Fake::start("a", "", 30).await;
    let cache = Arc::new(memory_cache());
    let (store, mut events) = store_with(cache.clone());
    let server = sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    store.save_homes();
    let ahead = store.next_launch_title().unwrap().id;
    drop(store);

    let gate = Arc::new(Notify::new());
    a.set(&[("/Users/Me", Rule::Hold(gate.clone()))]);
    let (store, mut events) = store_with(cache.clone());
    store.start();
    let picture = format!("{}/Items/1/Images/Primary", a.url);
    let header = store.auth_header_for(&picture);
    assert_eq!(header, None, "it hasn't shown yet that it is the server");
    let (film, spotlight) = store.with_library(|lib| {
        assert_eq!(lib.views.len(), 1);
        assert_eq!(lib.next_up.len(), 1);
        assert!(lib.movies.is_empty(), "the library waits for the server");
        let spotlight: Vec<_> = lib.hero.iter().map(|m| m.id.clone()).collect();
        (ItemRef::of(&lib.continue_watching[0]), spotlight)
    });
    assert_eq!(spotlight[0], ahead);

    // What is done meanwhile waits for the server instead of failing.
    let marking = tokio::spawn({
        let store = store.clone();
        async move { store.set_favorite(&film, true).await }
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert!(!marking.is_finished());
    a.set(&[]);
    gate.notify_one();
    marking.await.unwrap();
    until_store(&store, &mut events, loaded).await;
    assert!(store.auth_header_for(&picture).is_some());
    store.with_library(|lib| {
        assert_eq!(lib.movies.len(), 31);
        let now: Vec<_> = lib.hero.iter().map(|m| m.id.clone()).collect();
        assert_eq!(now, spotlight, "it doesn't change under someone's eyes");
    });

    // Nothing stays behind for an account that signed out, not even a save that comes late.
    let late = cache.saved_home(&server, "u-a").unwrap();
    let turn = cache.home_turn();
    cache.forget_home(&server, "u-a").unwrap();
    cache.save_home(&server, "u-a", &late, turn).unwrap();
    assert!(cache.saved_home(&server, "u-a").is_none());
    let turn = cache.home_turn();
    cache.save_home(&server, "u-a", &late, turn).unwrap();
    assert!(cache.saved_home(&server, "u-a").is_some());
    store.sign_out(false).unwrap();
    assert!(cache.saved_home(&server, "u-a").is_none());
    let turn = cache.home_turn();
    cache.save_home(&server, "u-a", &late, turn).unwrap();
    assert!(cache.saved_home(&server, "u-a").is_none());
}

/// The request for a whole movie library, not the few newest that Home asks for.
const CATALOG: &str = "IncludeItemTypes=Movie&SortBy=SortName";
const REFUSED: Rule = Rule::Status("401 Unauthorized");

#[tokio::test]
async fn home_shows_before_the_catalog_and_search_says_so() {
    let a = Fake::start("a", "", 1200).await;
    let gate = Arc::new(Notify::new());
    a.set(&[(CATALOG, Rule::Hold(gate.clone()))]);
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, |s| !s.home_loading()).await;
    store.with_library(|lib| {
        assert_eq!(lib.continue_watching.len(), 1);
        assert_eq!(lib.next_up.len(), 1);
    });
    let (found, more) = store.search("Film a 1100", 18);
    assert!(found.is_empty() && more, "the library hasn't arrived");

    a.set(&[]);
    gate.notify_waiters();
    until_store(&store, &mut events, loaded).await;
    let (found, more) = store.search("Film a 1100", 18);
    assert_eq!(found.len(), 1);
    assert!(!more);
    assert_eq!(titles(&store).len(), 1201);
}

/// The copy that would play for a screen drawn under `generation`.
fn copy_to_play(
    store: &LibraryStore,
    card: &MediaItem,
    generation: u64,
) -> anyhow::Result<PlaybackCopy> {
    items::copy_among(&store.pool_at(generation)?, card, None)
}

#[tokio::test]
async fn a_server_that_goes_down_keeps_its_titles_and_comes_back() {
    let (a, b) = (
        Fake::start("a", "", 1).await,
        Fake::start("b", "/jf", 1).await,
    );
    let (store, mut events, [first, second]) = unified(&a, &b).await;
    assert_eq!(titles(&store), ["Arrival", "Film a 0000", "Film b 0000"]);
    let film = shared(&store);
    assert_eq!(film.server_count(), 2);
    let generation = store.generation();
    let copy = |item: &MediaItem| copy_to_play(&store, item, generation);
    assert_eq!(copy(&film).unwrap().session.token, "tok-a");

    a.set(&[("", Rule::Drop)]);
    store.check_servers(true);
    assert_eq!(toast(&mut events).await.0, "Server a is unavailable");
    let health = |id: &str| {
        store
            .members()
            .iter()
            .find(|m| m.tag.server_id == id)
            .unwrap()
            .health
    };
    assert_eq!(
        (health(&first), health(&second)),
        (Health::Offline, Health::Online)
    );
    assert_eq!(titles(&store).len(), 3, "its titles stay");
    // The shared film plays from the server that answers, with that server's ids.
    let playing = copy(&film).unwrap();
    assert_eq!(
        (playing.item.id.as_str(), playing.session.token.as_str()),
        ("b-arrival", "tok-b")
    );
    let own = store.with_library(|lib| lib.movies[1].clone());
    assert!(copy(&own).is_err());

    // Down: asked again only after a while. The state is changed so the test needn't wait.
    a.set(&[]);
    store.check_servers(false);
    assert_eq!(health(&first), Health::Offline);
    store.update(|st, _| st.members[0].last_probe = None);
    store.check_servers(false);
    until_store(&store, &mut events, |s| {
        loaded(s) && s.members().iter().all(|m| m.health == Health::Online)
    })
    .await;
    assert_eq!(copy(&film).unwrap().session.token, "tok-a");
}

#[tokio::test]
async fn a_sign_in_that_expires_on_the_second_page_is_noticed() {
    let a = Fake::start("a", "", 1200).await;
    let (store, mut events) = new_store();
    a.set(&[("StartIndex=500", REFUSED)]);
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, |s| {
        loaded(s) && s.members()[0].incomplete && s.lock().confirming.is_empty()
    })
    .await;
    // The sign-in still works when asked again, so one refused request isn't the end of it.
    assert_eq!(a.saw("GET /Users/Me"), 2);
    assert!(!store.session_expired());

    let gate = Arc::new(Notify::new());
    a.set(&[(CATALOG, Rule::Hold(gate.clone()))]);
    store.refresh();
    until_store(&store, &mut events, |s| !s.home_loading()).await;
    a.set(&[("StartIndex=500", REFUSED), ("GET /Users/Me", REFUSED)]);
    gate.notify_waiters();
    until(&mut events, |e| {
        (*e == StoreEvent::SessionExpired).then_some(())
    })
    .await;
    assert!(store.session_expired());
    assert!(titles(&store).is_empty());
    assert!(store.active_session().is_some(), "who to sign in again");
}

#[tokio::test]
async fn a_second_servers_expired_sign_in_takes_only_its_titles() {
    // Found while opening the shared film's page, then while marking it.
    for marking in [false, true] {
        let (a, b) = (Fake::start("a", "", 1).await, Fake::start("b", "", 1).await);
        let (store, mut events, [first, _]) = unified(&a, &b).await;
        let film = shared(&store);
        b.set(&[("u-b/", REFUSED), ("/Users/Me", REFUSED)]);
        if marking {
            store.set_favorite(&copy_on(&film, &first), true).await;
        } else {
            let page = store
                .details(&copy_on(&film, &first), None, true)
                .await
                .unwrap();
            assert_eq!(page.item.id, "a-arrival");
        }
        let signed_out = "Server b requires sign-in. Open Profiles to reconnect.";
        until(&mut events, |e| {
            matches!(e, StoreEvent::Toast { message, .. } if message == signed_out).then_some(())
        })
        .await;
        assert_eq!(
            titles(&store),
            ["Arrival", "Film a 0000"],
            "marking: {marking}"
        );
        assert!(!store.session_expired());
        assert_eq!(store.members()[1].health, Health::NeedsSignIn);
        assert_eq!(store.auth_header_for(&format!("{}/Items", b.url)), None);
    }
}

#[tokio::test]
async fn a_late_refusal_for_the_previous_profile_changes_nothing() {
    let (a, b) = (Fake::start("a", "", 1).await, Fake::start("b", "", 1).await);
    let (store, mut events, [first, second]) = unified(&a, &b).await;
    let film = shared(&store);
    let generation = store.generation();
    let gate = Arc::new(Notify::new());
    b.set(&[("FavoriteItems", Rule::Hold(gate.clone()))]);
    let marking = {
        let (store, copy) = (store.clone(), copy_on(&film, &first));
        tokio::spawn(async move { store.set_favorite(&copy, true).await })
    };
    while b.saw("FavoriteItems") == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }

    store.switch_profile(&second, "u-b").unwrap();
    until_store(&store, &mut events, loaded).await;
    assert_ne!(store.generation(), generation);
    // The same server is now the signed-in one. The old request's refusal isn't about it.
    let old = store.sink(generation);
    let refused = {
        b.set(&[("/Users/Me", REFUSED), ("/Views", REFUSED)]);
        let jf = JellyfinService::new();
        jf.get_user_views(&b.url, "u-b", "tok-b").await.unwrap_err()
    };
    let checks = b.saw("GET /Users/Me");
    old.report(&second, &refused);
    gate.notify_waiters();
    marking.await.unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(b.saw("GET /Users/Me"), checks, "nothing was even asked");
    assert!(!store.session_expired());
    assert_eq!(titles(&store), ["Arrival", "Film b 0000"]);

    // A screen drawn for the old profile can't start playback for the new one.
    let film = shared(&store);
    assert!(copy_to_play(&store, &film, generation).is_err());
    assert!(copy_to_play(&store, &film, store.generation()).is_ok());

    store.sink(store.generation()).report(&second, &refused);
    until(&mut events, |e| {
        (*e == StoreEvent::SessionExpired).then_some(())
    })
    .await;
}

#[tokio::test]
async fn a_collections_page_lists_what_is_in_it() {
    let (a, b) = (
        Fake::start("a", "", 0).await,
        Fake::start("b", "/jf", 0).await,
    );
    let (store, _events, [first, _]) = unified(&a, &b).await;
    let mut set = copy_on(&shared(&store), &first);
    set.item_id = "a-set".into();

    let page = store.details(&set, None, false).await.unwrap();
    assert!(page.item.is_collection());
    let titles = |page: &DetailsPage| -> Vec<_> {
        let titles = page.titles.iter();
        titles
            .map(|m| (m.title.clone(), m.is_played.unwrap_or(false)))
            .collect()
    };
    let named = |played: [bool; 3]| {
        let names = ["The Short", "Arrival", "The Show"];
        names
            .map(String::from)
            .into_iter()
            .zip(played)
            .collect::<Vec<_>>()
    };
    assert_eq!(titles(&page), named([true, false, false]));
    assert!(
        page.titles
            .iter()
            .all(|m| m.origin_server_id == Some(first.clone()))
    );

    // Its titles can be opened, though the short is in no list.
    let short = store.known_details(&ItemRef::of(&page.titles[0])).unwrap();
    assert_eq!(short.item.title, "The Short");

    // Marking the collection marks what is in it, as the server does.
    store.set_watched(&set, true).await;
    let page = store.known_details(&set).unwrap();
    assert_eq!(titles(&page), named([true, true, true]));
}

/// The collection both servers have, on `server`.
fn set_on(store: &LibraryStore, server: &str) -> ItemRef {
    let mut set = copy_on(&shared(store), server);
    set.item_id = if set.item_id.starts_with('a') {
        "a-set"
    } else {
        "b-set"
    }
    .into();
    set
}

#[tokio::test]
async fn a_collection_on_two_servers_is_one_collection() {
    let (a, b) = (
        Fake::start("a", "", 0).await,
        Fake::start("b", "/jf", 0).await,
    );
    a.collections.store(true, Ordering::Relaxed);
    b.collections.store(true, Ordering::Relaxed);
    let (store, _events, [first, second]) = unified(&a, &b).await;
    let view = store.with_library(|l| {
        let view = l.views.iter().find(|v| v.name == "Collections").unwrap();
        view.id.clone()
    });
    store.load_tab(&view).await.unwrap();
    let cards = store.with_tab(&view, |tab| tab.items.to_vec()).unwrap();
    assert_eq!(cards.len(), 1);
    assert_eq!(cards[0].merged_origins.len(), 2);

    // Its page asks one server first, then both.
    let set = set_on(&store, &first);
    let page = store.details(&set, None, false).await.unwrap();
    assert!(page.more_copies);
    assert_eq!(b.saw("ParentId=b-set"), 0);
    let page = store.details(&set, None, true).await.unwrap();
    assert_eq!(page.item.merged_origins.len(), 2);
    let film = page.titles.iter().find(|m| m.title == "Arrival").unwrap();
    assert!(film.has_origin(Some(&second), "b-arrival"));

    // Play looks on both servers too, and a mark reaches both copies.
    let before = b.saw("ParentId=b-set");
    let card = store.known_details(&set).unwrap().item;
    let next = store.pool().0.next_to_play(&store.0.jf, &card).await;
    assert_eq!(next.unwrap().title, "Arrival");
    assert_eq!(b.saw("ParentId=b-set"), before + 1);
    store.set_watched(&set, true).await;
    assert_eq!(b.saw("PlayedItems/b-set"), 1);
    assert_eq!(a.saw("PlayedItems/a-set"), 1);
}

#[tokio::test]
async fn marking_a_collection_marks_its_titles_everywhere() {
    let (a, b) = (
        Fake::start("a", "", 0).await,
        Fake::start("b", "/jf", 0).await,
    );
    // Its show's fourth episode is in Continue Watching too.
    a.halfway.store(true, Ordering::Relaxed);
    // Once with its page open, and once from its card.
    for opened in [true, false] {
        let (store, _events, [first, second]) = unified(&a, &b).await;
        let set = set_on(&store, &first);
        if opened {
            store.details(&set, None, false).await.unwrap();
        } else {
            let mut card = shared(&store);
            card.media_type = Some("BoxSet".into());
            card.id = "a-set".into();
            card.merged_origins.clear();
            store.lock().tabs.insert("sets".into(), vec![card]);
        }
        store.set_watched(&set, true).await;
        let film = shared(&store);
        let played = |server: &str, id: &str| film.state_for(Some(server), id).played;
        assert_eq!(played(&first, "a-arrival"), Some(true), "opened: {opened}");
        assert_eq!(played(&second, "b-arrival"), Some(false));
        let saved = store.lock().snapshots[&first].clone();
        assert_eq!(saved.movies[0].is_played, Some(true));
        assert_eq!(saved.shows[0].is_played, Some(true));
        assert!(saved.continue_watching.is_empty());
        let shown = store.with_library(|l| l.continue_watching.clone());
        assert!(!shown.iter().any(|m| m.id == "a-s1e4"));
        // The other server's copy was left somewhere still.
        assert_eq!(store.lock().snapshots[&second].continue_watching.len(), 1);
    }
}

#[tokio::test]
async fn only_what_is_in_a_collection_is_marked_with_it() {
    let (a, b) = (
        Fake::start("a", "", 0).await,
        Fake::start("b", "/jf", 0).await,
    );
    // The film was taken out of it elsewhere, or the server doesn't say what is in it.
    for emptied in [true, false] {
        a.emptied.store(false, Ordering::Relaxed);
        a.set(&[]);
        let (store, _events, [first, _]) = unified(&a, &b).await;
        let set = set_on(&store, &first);
        let page = store.details(&set, None, false).await.unwrap();
        assert_eq!(page.titles.len(), 3);
        store.0.progress.mark(&first, "u-a", "a-arrival", false, None);
        if emptied {
            a.emptied.store(true, Ordering::Relaxed);
        } else {
            a.set(&[("ParentId=a-set", Rule::Status("500 Internal Server Error"))]);
        }
        store.set_watched(&set, true).await;
        let played = shared(&store).state_for(Some(&first), "a-arrival").played;
        assert_eq!(played, Some(!emptied));
        // Where it was left is only forgotten when the server said that the film is in it.
        assert_eq!(store.0.progress.waiting(&first, "u-a"), 1, "emptied: {emptied}");
    }
}

#[tokio::test]
async fn play_says_why_a_collection_has_nothing_to_play() {
    let a = Fake::start("a", "", 0).await;
    let (store, mut events) = new_store();
    let first = sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let card = store.details(&set_on(&store, &first), None, false).await;
    let card = card.unwrap().item;
    let why = async |pool: &PoolView| {
        let next = pool.next_to_play(&store.0.jf, &card).await;
        next.unwrap_err().to_string()
    };
    a.emptied.store(true, Ordering::Relaxed);
    let nothing = why(&store.pool().0).await;
    assert_eq!(nothing, "There is no video in this collection");
    let offline = why(&PoolView::new(Vec::new(), true)).await;
    assert_eq!(offline, "The server this title is on isn't connected");
}

#[tokio::test]
async fn a_collections_page_opens_without_its_titles() {
    let (a, b) = (
        Fake::start("a", "", 0).await,
        Fake::start("b", "/jf", 0).await,
    );
    let (store, _events, [first, _]) = unified(&a, &b).await;
    let set = set_on(&store, &first);
    let broken = [("ParentId=a-set", Rule::Status("500 Internal Server Error"))];
    a.set(&broken);
    let page = store.details(&set, None, false).await.unwrap();
    assert_eq!(page.item.title, "The Set");
    assert!(page.titles.is_empty() && page.titles_failed);
    assert!(store.known_details(&set).unwrap().titles_failed);

    a.set(&[]);
    let page = store.details(&set, None, false).await.unwrap();
    assert!(page.titles.len() == 3 && !page.titles_failed);
    // What was listed before stays when it can't be asked again.
    a.set(&broken);
    let page = store.details(&set, None, false).await.unwrap();
    assert!(page.titles.len() == 3 && !page.titles_failed);
}

#[tokio::test]
async fn a_page_from_before_another_library_came_has_more_copies() {
    let (a, b) = (Fake::start("a", "", 0).await, Fake::start("b", "", 0).await);
    let (store, _events, [first, second]) = unified(&a, &b).await;
    let film = copy_on(&shared(&store), &first);
    store.details(&film, None, false).await.unwrap();
    // As it was when only the first server's library was there.
    store.lock().pages.last_mut().unwrap().more_copies = false;
    assert!(store.known_details(&film).unwrap().more_copies);
    // The copy that was opened fails. It was asked, so it isn't another one, and the page is its
    // page all the same.
    a.set(&[("Items/a-arrival", Rule::Status("500 Error"))]);
    store.details(&film, None, true).await.unwrap();
    let known = store.known_details(&film).unwrap();
    assert!(!known.more_copies && known.item.has_origin(Some(&second), "b-arrival"));
    a.set(&[]);
    let page = store.details(&film, None, true).await.unwrap();
    assert_eq!(page.item.merged_origins.len(), 2);

    // A season kept from one copy isn't what two have.
    let season = |origins: &[&str]| {
        let raw = json!({ "Id": "a-s2", "Name": "Season 2", "IndexNumber": 2 });
        let seasons = origins.iter().map(|id| {
            let mut season = crate::normalizer::normalize_season_item(&raw, "http://a");
            season.id = (*id).to_owned();
            season.origin_server_id = Some(id.to_string());
            vec![season]
        });
        federation::merge_seasons(seasons.collect()).remove(0)
    };
    let (one, two) = (season(&["a"]), season(&["a", "b"]));
    assert_eq!(one.key(), two.key());
    let mut st = store.lock();
    st.remember_season(&one, &[page.item]);
    assert!(st.fresh_season(&one).is_some() && st.fresh_season(&two).is_none());
}

#[tokio::test]
async fn a_page_opens_on_one_copy_then_adds_the_others() {
    let (a, b) = (
        Fake::start("a", "", 0).await,
        Fake::start("b", "/jf", 0).await,
    );
    let (store, _events, [first, second]) = unified(&a, &b).await;
    let film = copy_on(&shared(&store), &second);
    let known = store.known_details(&film).unwrap();
    assert!(known.more_copies);
    let before = a.saw("Items/a-arrival");
    let page = store.details(&film, None, false).await.unwrap();
    assert_eq!(page.item.id, "b-arrival");
    assert_eq!(page.item.media_sources.as_ref().unwrap().len(), 1);
    assert!(page.more_copies);
    assert_eq!(
        a.saw("Items/a-arrival"),
        before,
        "the other server isn't asked yet"
    );

    let page = store.details(&film, None, true).await.unwrap();
    assert_eq!(page.item.media_sources.as_ref().unwrap().len(), 2);
    assert!(!page.more_copies);
    // The version of the copy that was opened stays chosen.
    assert_eq!(page.source.unwrap().item_id.as_deref(), Some("b-arrival"));

    store.set_watched(&copy_on(&page.item, &first), true).await;
    assert_eq!(
        (
            a.saw("POST /Users/u-a/PlayedItems"),
            b.saw("POST /Users/u-b/PlayedItems")
        ),
        (1, 1)
    );
    assert_eq!(
        store.known_details(&film).unwrap().item.is_played,
        Some(true)
    );
    assert_eq!(shared(&store).is_played, Some(true));
}

#[tokio::test]
async fn marks_stay_on_one_server_when_the_profile_wants_that() {
    let (a, b) = (Fake::start("a", "", 0).await, Fake::start("b", "", 0).await);
    let (store, mut events, [first, _]) = unified(&a, &b).await;
    store.set_sync(false, true).unwrap();
    let film = copy_on(&shared(&store), &first);
    store.set_watched(&film, true).await;
    assert_eq!(toast(&mut events).await.0, "Marked as watched");
    assert_eq!((a.saw("PlayedItems"), b.saw("PlayedItems")), (1, 0));
    b.set(&[("FavoriteItems", Rule::Status("500 Internal Server Error"))]);
    store.set_favorite(&film, true).await;
    assert_eq!(
        toast(&mut events).await.0,
        "Updated 1 of 2 copies. Check server connections and sign-ins."
    );
}

#[tokio::test]
async fn a_film_marked_on_one_server_is_watched_in_the_others_rows() {
    // Marked itself, then along with its collection.
    for collection in [false, true] {
        let (a, b) = (Fake::start("a", "", 0).await, Fake::start("b", "", 0).await);
        let (store, _events, [first, second]) = unified(&a, &b).await;
        store.set_sync(false, false).unwrap();
        // Only the second server still counts the film among its recent ones.
        let film = shared(&store);
        let mut row = store.lock().snapshots[&second].movies.clone();
        row.retain(|m| m.title == "Arrival");
        assert_eq!((row.len(), row[0].server_count()), (1, 1));
        store.update(|st, _| st.lib.recent = row.clone());

        let marked = match collection {
            true => set_on(&store, &first),
            false => copy_on(&film, &first),
        };
        store.details(&marked, None, false).await.unwrap();
        store.set_watched(&marked, true).await;
        assert_eq!(b.saw("PlayedItems"), 0);
        let shown = || store.with_library(|lib| lib.recent[0].clone());
        assert_eq!(shown().is_played, Some(true), "collection: {collection}");
        // It is still the second server's film, and plays from there.
        assert_eq!(shown().origin_server_id, Some(second.clone()));
        let keys = |m: &MediaItem| m.media_sources.iter().flatten().map(|s| s.key()).collect();
        let (now, before): (Vec<_>, Vec<_>) = (keys(&shown()), keys(&row[0]));
        assert_eq!(now, before);

        store.set_watched(&copy_on(&film, &first), false).await;
        assert_eq!(shown().is_played, Some(false));
    }
}

#[tokio::test]
async fn titles_leave_a_row_and_come_back() {
    let a = Fake::start("a", "", 0).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let rows = || store.with_library(|l| (l.continue_watching.len(), l.next_up.len()));
    let (film, episode) = store.with_library(|l| {
        (
            ItemRef::of(&l.continue_watching[0]),
            ItemRef::of(&l.next_up[0]),
        )
    });
    assert_eq!(rows(), (1, 1));

    store
        .remove_from_row(&film, HomeRow::ContinueWatching)
        .await
        .unwrap();
    let (message, undo) = toast(&mut events).await;
    assert_eq!(message, "Removed Arrival from Continue Watching");
    assert_eq!((rows(), a.saw("/UserData")), ((0, 1), 1));
    store.undo(undo.unwrap()).await;
    assert_eq!((rows(), a.saw("/UserData")), ((1, 1), 2));
    let secs = store.with_library(|l| l.continue_watching[0].playback_position_seconds);
    assert_eq!(secs, Some(600));

    store
        .remove_from_row(&episode, HomeRow::NextUp)
        .await
        .unwrap();
    let (message, undo) = toast(&mut events).await;
    assert_eq!(message, "Removed The Show from Next Up");
    assert_eq!(rows(), (1, 0));
    // It stays off after a refresh, while the server still offers the same episode.
    store.refresh();
    until_store(&store, &mut events, loaded).await;
    assert_eq!(rows(), (1, 0));
    store.undo(undo.unwrap()).await;
    assert_eq!(rows(), (1, 1));

    // The server refused: the card goes back and the toast says why.
    a.set(&[("/UserData", Rule::Status("500 Internal Server Error"))]);
    store
        .remove_from_row(&film, HomeRow::ContinueWatching)
        .await
        .unwrap();
    let (message, undo) = toast(&mut events).await;
    assert!(
        message.starts_with("Couldn't remove Arrival from Continue Watching: "),
        "{message}"
    );
    assert!(undo.is_none());
    assert_eq!(rows(), (1, 1));
}

#[tokio::test]
async fn an_episode_is_in_one_row_whatever_happens_to_it() {
    let a = Fake::start("a", "", 0).await;
    a.halfway.store(true, Ordering::Relaxed);
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let rows = || {
        store.with_library(|l| {
            let has = |row: &[MediaItem]| row.iter().any(|m| m.id == "a-s1e4");
            (has(&l.continue_watching), has(&l.next_up))
        })
    };
    let episode = store.with_library(|l| {
        let mut row = l.continue_watching.iter();
        ItemRef::of(row.find(|m| m.id == "a-s1e4").unwrap())
    });
    assert_eq!(rows(), (true, false));

    // The episode is the show's next one again, without waiting for a refresh.
    let remove = || store.remove_from_row(&episode, HomeRow::ContinueWatching);
    remove().await.unwrap();
    let (_, undo) = toast(&mut events).await;
    assert_eq!(rows(), (false, true));
    store.undo(undo.unwrap()).await;
    assert_eq!(rows(), (true, false));
    store.refresh();
    until_store(&store, &mut events, loaded).await;
    assert_eq!(rows(), (true, false));

    // Undo comes before the rows are there: they are out of date then.
    let held = || {
        let gate = Arc::new(Notify::new());
        a.set(&[("/Items/Resume", Rule::Hold(gate.clone()))]);
        (gate, a.saw("/Items/Resume"))
    };
    let (gate, asked) = held();
    tokio::join!(async { remove().await.unwrap() }, async {
        let (_, undo) = toast(&mut events).await;
        a.until_asked("/Items/Resume", asked).await;
        a.set(&[]);
        store.undo(undo.unwrap()).await;
        assert_eq!(rows(), (true, false));
        gate.notify_one();
    });
    assert_eq!(rows(), (true, false));

    // The same, and the server refuses to put it back: it is in Next Up then.
    let (gate, asked) = held();
    tokio::join!(async { remove().await.unwrap() }, async {
        let (_, undo) = toast(&mut events).await;
        a.until_asked("/Items/Resume", asked).await;
        a.set(&[NO_POINTS]);
        store.undo(undo.unwrap()).await;
        assert_eq!(rows(), (false, true));
        gate.notify_one();
    });
    assert_eq!(rows(), (false, true));

    // The server refuses while Next Up has it already, as when another device cleared it.
    a.set(&[]);
    a.left_at.lock().unwrap().remove("a-s1e4");
    store.refresh();
    until_store(&store, &mut events, |s| {
        loaded(s) && s.with_library(|l| l.continue_watching.len()) == 2
    })
    .await;
    while events.try_recv().is_ok() {}
    let mut next = store.with_library(|l| l.continue_watching.clone());
    next.retain(|m| m.id == "a-s1e4");
    next[0].playback_position_seconds = None;
    store.lock().lib.next_up = next;
    let gate = Arc::new(Notify::new());
    a.set(&[NO_POINTS, ("/Items/Resume", Rule::Hold(gate.clone()))]);
    tokio::join!(async { remove().await.unwrap() }, async {
        toast(&mut events).await;
        // Before the rows are asked for again.
        assert_eq!(rows(), (true, false));
        gate.notify_one();
    });
}

const NO_POINTS: (&str, Rule) = ("/UserData", Rule::Status("500 Internal Server Error"));

#[tokio::test]
async fn two_titles_removed_at_once_both_stay_away() {
    let a = Fake::start("a", "", 0).await;
    a.halfway.store(true, Ordering::Relaxed);
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let row = || store.with_library(|l| l.continue_watching.clone());
    let named = |id: &str| ItemRef::of(row().iter().find(|m| m.id == id).unwrap());
    let (film, episode) = (named("a-arrival"), named("a-s1e4"));
    let remove = async |item: &ItemRef| {
        let removed = store.remove_from_row(item, HomeRow::ContinueWatching);
        removed.await.unwrap()
    };

    // The film's takes long, so the server still lists it when the episode's is done. That answer
    // takes longer yet, and is the last to come.
    let (writing, old) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    a.set(&[
        ("UserItems/a-arrival", Rule::Hold(writing.clone())),
        ("/Items/Resume", Rule::Hold(old.clone())),
    ]);
    tokio::join!(remove(&film), async {
        a.until_asked("UserItems/a-arrival", 0).await;
        a.left_at.lock().unwrap().remove("a-arrival");
        tokio::join!(remove(&episode), async {
            toast(&mut events).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            a.left_at.lock().unwrap().insert("a-arrival".into(), 0);
            a.set(&[]);
            writing.notify_one();
            toast(&mut events).await;
            tokio::time::sleep(Duration::from_millis(100)).await;
            old.notify_one();
        });
    });
    assert_eq!(row().len(), 0);
    // Nor is the show's next episode forgotten.
    assert_eq!(store.with_library(|l| l.next_up.len()), 1);
}

#[tokio::test]
async fn undo_leaves_no_more_than_a_row_holds() {
    let a = Fake::start("a", "", 0).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let film = store.with_library(|l| l.continue_watching[0].clone());
    let item = ItemRef::of(&film);
    let removed = store.remove_from_row(&item, HomeRow::ContinueWatching);
    removed.await.unwrap();
    let (_, undo) = toast(&mut events).await;
    // The row was filled up meanwhile.
    store.lock().lib.continue_watching = (0..RESUME_LIMIT)
        .map(|n| MediaItem {
            id: format!("other-{n}"),
            merged_origins: Vec::new(),
            ..film.clone()
        })
        .collect();
    let gate = Arc::new(Notify::new());
    a.set(&[("/Items/Resume", Rule::Hold(gate.clone()))]);
    tokio::join!(store.undo(undo.unwrap()), async {
        let is_back = |s: &LibraryStore| s.with_library(|l| l.continue_watching[0].id == film.id);
        until_store(&store, &mut events, is_back).await;
        let shown = store.with_library(|l| l.continue_watching.len());
        assert_eq!(shown, RESUME_LIMIT);
        gate.notify_one();
    });
}

#[tokio::test]
async fn an_older_refresh_does_not_bring_a_removed_title_back() {
    let a = Fake::start("a", "", 0).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let row = || store.with_library(|l| l.continue_watching.clone());
    let film = ItemRef::of(&row()[0]);
    while events.try_recv().is_ok() {}

    // The refresh asked before the removal, and is told after it.
    let hold = |path| {
        let gate = Arc::new(Notify::new());
        a.set(&[(path, Rule::Hold(gate.clone()))]);
        gate
    };
    let old = hold("/Items/Resume");
    let asked = a.saw("/Items/Resume");
    store.refresh();
    a.until_asked("/Items/Resume", asked).await;
    a.set(&[]);
    let removed = store.remove_from_row(&film, HomeRow::ContinueWatching);
    removed.await.unwrap();
    let (_, undo) = toast(&mut events).await;
    assert_eq!(row().len(), 0);
    let asked = a.saw("/Items/Resume");
    old.notify_one();
    until_store(&store, &mut events, loaded).await;
    assert_eq!(row().len(), 0);
    // What the refresh would have brought is asked for again.
    a.until_asked("/Items/Resume", asked).await;

    // The same with Undo: the title stays.
    let old = hold("/Items/Resume");
    let asked = a.saw("/Items/Resume");
    store.refresh();
    a.until_asked("/Items/Resume", asked).await;
    a.set(&[]);
    store.undo(undo.unwrap()).await;
    assert_eq!(row().len(), 1);
    old.notify_one();
    until_store(&store, &mut events, loaded).await;
    assert_eq!(row().len(), 1);
}

#[tokio::test]
async fn a_removal_under_way_does_not_hold_up_the_next_profile() {
    let a = Fake::start("a", "", 0).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let row = || store.with_library(|l| l.continue_watching.clone());
    let film = ItemRef::of(&row()[0]);
    let writing = Arc::new(Notify::new());
    a.set(&[("UserItems/a-arrival", Rule::Hold(writing.clone()))]);
    let removed = store.remove_from_row(&film, HomeRow::ContinueWatching);
    tokio::join!(async { drop(removed.await) }, async {
        a.until_asked("UserItems/a-arrival", 0).await;
        a.left_at.lock().unwrap().remove("a-arrival");
        sign_in(&store, &a, false).await;
        until_store(&store, &mut events, loaded).await;
        assert_eq!(row().len(), 1);
        // Cleared on another device.
        a.left_at.lock().unwrap().insert("a-arrival".into(), 0);
        store.refresh();
        until_store(&store, &mut events, loaded).await;
        assert_eq!(row().len(), 0);
        writing.notify_one();
    });
}

#[tokio::test]
async fn undo_leaves_no_more_than_next_up_holds() {
    let a = Fake::start("a", "", 0).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let episode = store.with_library(|l| l.next_up[0].clone());
    let item = ItemRef::of(&episode);
    let removed = store.remove_from_row(&item, HomeRow::NextUp);
    removed.await.unwrap();
    let (_, undo) = toast(&mut events).await;
    // The row was filled up meanwhile.
    store.lock().lib.next_up = (0..RESUME_LIMIT)
        .map(|n| MediaItem {
            id: format!("other-{n}"),
            merged_origins: Vec::new(),
            ..episode.clone()
        })
        .collect();
    store.undo(undo.unwrap()).await;
    let shown = store.with_library(|l| l.next_up.clone());
    assert_eq!((shown.len(), &shown[0].id), (RESUME_LIMIT, &episode.id));
}

#[tokio::test]
async fn a_restarted_app_picks_up_where_it_was() {
    let a = Fake::start("a", "/jf", 0).await;
    let cache = Arc::new(memory_cache());
    let film = {
        let (store, mut events) = store_with(cache.clone());
        let server = store.add_server(&a.url, "", "Home").await.unwrap();
        let request = store.quick_connect_start(&server.id).await.unwrap();
        assert_eq!(request.code, "123456");
        store.quick_connect_finish(&request, false).await.unwrap();
        until_store(&store, &mut events, loaded).await;
        ItemRef::of(&shared(&store))
    };
    let (store, _events) = store_with(cache);
    assert_eq!(store.active_session().unwrap().username, "viewer");
    // The page asks for its title at once, before the server has answered.
    store.refresh();
    assert_eq!(store.members()[0].health, Health::Connecting);
    let page = store.details(&film, None, false).await.unwrap();
    assert_eq!(page.item.title, "Arrival");

    store.sign_out(false).unwrap();
    assert!(store.active_session().is_none() && store.profiles().is_empty());
    assert_eq!(store.servers().len(), 1, "the server stays saved");
}

#[tokio::test]
async fn headers_go_only_to_the_server_they_are_for() {
    let (a, b) = (
        Fake::start("a", "", 0).await,
        Fake::start("b", "/jf", 0).await,
    );
    let (store, _events, _) = unified(&a, &b).await;
    let token = |url: String| {
        let header = store.auth_header_for(&url)?;
        let token = header.split("Token=\"").nth(1)?.trim_end_matches('"');
        Some(token.to_owned())
    };
    assert_eq!(
        token(format!("{}/Items/1/Images/Primary", a.url)).as_deref(),
        Some("tok-a")
    );
    assert_eq!(
        token(format!("{}/Items/1/Images/Primary", b.url)).as_deref(),
        Some("tok-b")
    );
    let host = b.url.trim_end_matches("/jf");
    for elsewhere in [
        format!("{host}/Items"),
        format!("{host}/JF/Items"),
        format!("{host}/jfx/Items"),
        format!("{host}/jf/../Items"),
        format!("{}@example.com/", a.url),
        a.url.replace("http://", "https://"),
        a.url.replace("http://", "http://user@"),
        "not a url".into(),
    ] {
        assert_eq!(token(elsewhere.clone()), None, "{elsewhere}");
    }
    let shouted = format!("{host}/JF");
    let refused = store.add_server(&shouted, "", "").await.unwrap_err();
    assert!(
        refused.to_string().contains("upper and lower case"),
        "{refused}"
    );
}

#[tokio::test]
async fn a_persons_page_lists_titles_that_can_be_opened_and_marked() {
    let (a, b) = (Fake::start("a", "", 0).await, Fake::start("b", "", 0).await);
    let (store, _events, [first, second]) = unified(&a, &b).await;
    let ana = PersonRef {
        server_id: first.clone(),
        person_id: "a-ana".into(),
        name: "Ana".into(),
    };
    assert!(store.known_person(&ana).is_none());
    let page = store.person(&ana).await.unwrap();
    assert_eq!(page.about.unwrap().overview, "An actor.");
    let short = page.titles.iter().find(|m| m.title == "The Short").unwrap();
    assert_eq!((page.titles.len(), short.server_count()), (2, 2));

    // Only this page knows the short is on both servers.
    let opened = copy_on(short, &first);
    assert!(store.known_details(&opened).unwrap().more_copies);
    let details = store.details(&opened, None, true).await.unwrap();
    assert_eq!(details.item.media_sources.as_ref().unwrap().len(), 2);
    store.set_watched(&copy_on(short, &second), true).await;
    assert_eq!((a.saw("PlayedItems"), b.saw("PlayedItems")), (1, 1));
    let known = store.known_person(&ana).unwrap();
    let played = |m: &MediaItem| m.is_played == Some(true);
    assert_eq!(known.titles.iter().filter(|m| played(m)).count(), 1);

    // Another profile's page isn't shown.
    store.switch_profile(&second, "u-b").unwrap();
    assert!(store.known_person(&ana).is_none());
}

#[tokio::test]
async fn combining_choices_are_kept_and_count_only_together() {
    let (a, b) = (Fake::start("a", "", 0).await, Fake::start("b", "", 0).await);
    let (store, mut events, _) = unified(&a, &b).await;
    let generation = store.generation();
    store.set_combining(true, false).unwrap();
    assert_ne!(
        store.generation(),
        generation,
        "the library is loaded again"
    );
    until_store(&store, &mut events, loaded).await;
    let links = store.unified_library();
    assert!(links.combine_libraries_by_type && !links.best_copy_only);
    assert_eq!(store.views().len(), 1);

    store.set_unified_library(false).unwrap();
    let generation = store.generation();
    store.set_combining(false, false).unwrap();
    assert_eq!(store.generation(), generation, "nothing to load again");
    assert!(!store.unified_library().combine_libraries_by_type);
}

#[tokio::test]
async fn a_choice_for_home_is_kept_and_home_is_drawn_again() {
    let a = Fake::start("a", "", 0).await;
    let (store, mut events) = new_store();
    assert!(store.set_home_prefs(&store.home_prefs()).is_err());
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    while events.try_recv().is_ok() {}
    let mut prefs = store.home_prefs();
    prefs.home_card_size_pct = 70;
    store.set_home_prefs(&prefs).unwrap();
    assert_eq!(store.home_prefs().home_card_size_pct, 70);
    let event = events.try_recv().unwrap();
    assert!(matches!(event, StoreEvent::LibraryUpdated { .. }));
}

#[tokio::test]
async fn rows_for_libraries_are_loaded_once_home_has_them() {
    let a = Fake::start("a", "", 0).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let rows = || store.with_library(|lib| lib.recent_libraries.len());
    assert_eq!(rows(), 1, "settings can list it already");
    let asked = || a.saw("SortBy=DateCreated&");
    assert_eq!(asked(), 3);
    let mut prefs = store.home_prefs();
    let set = |prefs: &mut UserHomePreferences, on: bool| {
        for s in &mut prefs.sections {
            if s.kind == crate::models::HomeSectionKind::RecentlyAddedLibraries {
                s.enabled = on;
            }
        }
        store.set_home_prefs(prefs).unwrap();
    };
    set(&mut prefs, true);
    until_store(&store, &mut events, |s| loaded(s) && asked() == 7).await;
    set(&mut prefs, false);
    assert!(loaded(&store), "nothing is missing");
    prefs.hide_watched_recent = true;
    store.set_home_prefs(&prefs).unwrap();
    until_store(&store, &mut events, |s| loaded(s) && asked() == 10).await;
}

#[tokio::test]
async fn each_youtube_library_opens_its_own_videos() {
    let a = Fake::start("a", "", 0).await;
    a.youtube.store(true, Ordering::Relaxed);
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let shown = |library| {
        let read = |tab: LibraryTab| {
            let titles: Vec<_> = tab.items.iter().map(|m| m.title.clone()).collect();
            (titles, tab.loading)
        };
        store.with_tab(library, read).unwrap()
    };
    for (library, video) in [(KIDS, "A cartoon"), (ARCHIVE, "An old clip")] {
        assert_eq!(shown(library), (vec![], true), "not another one's");
        store.load_tab(library).await.unwrap();
        assert_eq!(shown(library), (vec![video.to_owned()], false));
    }
}

#[test]
fn a_library_that_fails_keeps_its_row() {
    let film = |id: &str| crate::normalizer::normalize_jellyfin_item(&movie(id, id, "1"), "");
    let mut rows = vec![
        ("films".to_owned(), vec![film("old")]),
        ("gone".to_owned(), vec![film("other")]),
    ];
    let arrived = vec![
        ("new".to_owned(), Ok(vec![film("new")])),
        ("films".to_owned(), Err(anyhow::anyhow!("HTTP 500"))),
    ];
    assert!(!load::keep_rows(&mut rows, arrived));
    let shown: Vec<_> = rows.iter().map(|(id, l)| (&**id, &*l[0].id)).collect();
    assert_eq!(shown, [("new", "new"), ("films", "old")]);
}

#[tokio::test]
async fn the_spotlight_is_another_one_after_a_refresh() {
    let a = Fake::start("a", "", 3).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let hero = || store.with_library(|l| l.hero.iter().map(|m| m.id.clone()).collect::<Vec<_>>());
    let before = hero();
    assert_eq!(before.len(), 1, "{before:?}");
    store.refresh();
    assert_eq!(hero(), before, "it stays until there is another");
    until_store(&store, &mut events, |s| loaded(s) && hero() != before).await;
    assert_eq!(hero().len(), 1);
}

#[tokio::test]
async fn a_server_is_reached_at_the_address_that_was_chosen() {
    // One server at two addresses.
    let (home, away) = (Fake::start("a", "", 0).await, Fake::start("a", "", 0).await);
    let (store, mut events) = new_store();
    let server = store.add_server(&home.url, &away.url, "").await.unwrap();
    store
        .sign_in(&server.id, "viewer", "pw", false)
        .await
        .unwrap();
    until_store(&store, &mut events, loaded).await;
    let row = || store.servers().remove(0);
    assert_eq!(row().chosen_address, None);
    for chosen in [&away, &home] {
        store.choose_address(&server.id, Some(&chosen.url)).unwrap();
        assert_eq!(row().chosen_address.as_ref(), Some(&chosen.url));
        until_store(&store, &mut events, |s| {
            loaded(s) && s.servers()[0].address.as_ref() == Some(&chosen.url)
        })
        .await;
    }
    assert!(
        store
            .choose_address(&server.id, Some("http://127.0.0.1:1"))
            .is_err()
    );
    store.choose_address(&server.id, None).unwrap();
    assert_eq!(row().chosen_address, None);
}

#[tokio::test]
async fn a_shows_episodes_come_before_the_rest_and_other_seasons_are_loaded_ahead() {
    let a = Fake::start("a", "", 0).await;
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let show = store.with_library(|l| ItemRef::of(&l.shows[0]));
    let gate = Arc::new(Notify::new());
    a.set(&[("/Items/a-show", Rule::Hold(gate.clone()))]);
    let opening = tokio::spawn({
        let (store, show) = (store.clone(), show.clone());
        async move { store.details(&show, None, false).await }
    });
    let known = || store.known_details(&show).unwrap();
    until(&mut events, |e| {
        let here = matches!(e, StoreEvent::PageArrived { item_id, .. } if *item_id == show.item_id);
        (here && !known().episodes.is_empty()).then_some(())
    })
    .await;
    assert_eq!((known().seasons.len(), known().episodes.len()), (2, 2));
    assert!(!opening.is_finished());
    gate.notify_one();
    let page = opening.await.unwrap().unwrap();
    assert_eq!((page.seasons.len(), page.episodes.len()), (2, 2));

    let asked = a.saw("/Episodes");
    store.load_seasons_ahead(&show).await;
    assert_eq!(a.saw("/Episodes"), asked + 1);
    let page = store.select_season(&show, &page.seasons[1].key()).await;
    assert_eq!(page.unwrap().episodes.len(), 1);
    // What was just loaded isn't loaded ahead again.
    store.load_ahead(&[show]).await;
    assert_eq!(a.saw("/Episodes"), asked + 1);
}

#[tokio::test]
async fn episodes_to_come_are_shown_beside_a_shows_own_and_never_among_them() {
    let a = Fake::start("a", "", 0).await;
    a.waits.store(true, Ordering::Relaxed);
    let (store, mut events) = new_store();
    sign_in(&store, &a, false).await;
    until_store(&store, &mut events, loaded).await;
    let show = store.with_library(|l| ItemRef::of(&l.shows[0]));
    let coming = |page: &DetailsPage| -> Vec<String> {
        let shown = page.shown().episodes;
        shown.iter().map(|e| e.number()).collect()
    };

    let page = store.details(&show, None, false).await.unwrap();
    assert_eq!((page.seasons.len(), page.episodes.len()), (2, 2));
    assert_eq!(coming(&page), ["S01E03"]);
    let shown = page.shown();
    assert_eq!(shown.seasons.len(), 3);
    assert_eq!(shown.next.unwrap().0.number(), "S01E03");

    // The season nobody has anything of opens without asking a server.
    let asked = a.saw("/Episodes");
    let page = store.select_season(&show, "unreleased::3").await.unwrap();
    assert_eq!((page.seasons.len(), page.episodes.len()), (2, 0));
    assert_eq!(coming(&page), ["S03E01"]);
    assert_eq!(a.saw("/Episodes"), asked);
    assert_eq!(coming(&store.known_details(&show).unwrap()), ["S03E01"]);
    let page = store.select_season(&show, &page.seasons[0].key()).await;
    assert_eq!(coming(&page.unwrap()), ["S01E03"]);

    // A remote that names one gets nothing to play.
    let title = crate::remote::TitleAt {
        server_id: show.server_id.clone(),
        item_id: "a-s3e1".into(),
        start_secs: 0.0,
        source_id: None,
        audio: None,
        subtitle: None,
    };
    let refused = store.remote_tracks(&title).await.unwrap_err();
    assert_eq!(refused.to_string(), "There is no file to play");
    // Nor does one have a page, such as one that is opened again at launch.
    let one = ItemRef {
        item_id: "a-s3e1".into(),
        ..show
    };
    let refused = store.details(&one, None, false).await.unwrap_err();
    assert_eq!(refused.to_string(), "There is no file to play");
}
