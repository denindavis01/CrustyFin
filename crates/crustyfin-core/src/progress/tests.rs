use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;

use super::*;
use crate::reporter::PlaybackSessionReporter;
use crate::secrets::PlainStore;

const HOUR: i64 = 3600;
const LENGTH: f64 = 7200.0;

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct Title {
    secs: i64,
    played: bool,
    count: i64,
    date: Option<i64>,
}

impl Title {
    fn marks(self) -> ItemMarks {
        serde_json::from_value(self.json()).unwrap()
    }

    fn json(self) -> serde_json::Value {
        serde_json::json!({
            "PlaybackPositionTicks": self.secs * TICKS_PER_SECOND,
            "Played": self.played,
            "PlayCount": self.count,
            "LastPlayedDate": self.date.map(|d| DateTime::from_timestamp(d, 0).unwrap().to_rfc3339()),
        })
    }
}

#[derive(Default)]
struct State {
    titles: HashMap<String, Title>,
    /// Every request that arrived: method and path.
    seen: Vec<String>,
    /// Requests containing the text get the status. 0: it is done, but the answer is lost.
    rules: Vec<(&'static str, u16)>,
    /// Its clock is so far ahead of this device's.
    ahead: i64,
    slow: Duration,
}

/// As much of Jellyfin as keeps what was watched, with what 10.9 to 12 do.
struct Fake {
    url: String,
    state: Arc<Mutex<State>>,
}

impl Fake {
    async fn start(titles: &[(&str, Title)]) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(Mutex::new(State {
            titles: titles.iter().map(|(id, t)| (id.to_string(), *t)).collect(),
            ..Default::default()
        }));
        let shared = state.clone();
        tokio::spawn(async move {
            while let Ok((mut sock, _)) = listener.accept().await {
                let state = shared.clone();
                tokio::spawn(async move {
                    let mut buf = Vec::new();
                    let (head, body) = loop {
                        if sock.read_buf(&mut buf).await.unwrap_or(0) == 0 {
                            return;
                        }
                        let text = String::from_utf8_lossy(&buf).to_string();
                        let Some((head, body)) = text.split_once("\r\n\r\n") else {
                            continue;
                        };
                        let length = head.lines().find_map(|l| {
                            let l = l.to_ascii_lowercase();
                            l.strip_prefix("content-length: ")?.parse().ok()
                        });
                        if body.len() >= length.unwrap_or(0usize) {
                            break (head.to_owned(), body.to_owned());
                        }
                    };
                    let line = head.lines().next().unwrap().replace(" HTTP/1.1", "");
                    let slow = locked(&state).slow;
                    tokio::time::sleep(slow).await;
                    let (status, body, date) = {
                        let mut state = locked(&state);
                        let (status, body) = state.answer(&line, &body);
                        (status, body, now() + state.ahead)
                    };
                    if status == 0 {
                        return;
                    }
                    let date = DateTime::from_timestamp(date, 0).unwrap().to_rfc2822();
                    let head = format!(
                        "HTTP/1.1 {status} X\r\nDate: {date}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                        body.len()
                    );
                    let _ = sock.write_all((head + &body).as_bytes()).await;
                });
            }
        });
        Self { url, state }
    }

    fn title(&self, id: &str) -> Title {
        locked(&self.state).titles[id]
    }

    fn rules(&self, rules: &[(&'static str, u16)]) {
        locked(&self.state).rules = rules.to_vec();
    }

    /// What it was told, without the questions.
    fn told(&self) -> Vec<String> {
        let mut seen = locked(&self.state).seen.clone();
        seen.retain(|l| !l.starts_with("GET"));
        seen
    }
}

impl State {
    fn answer(&mut self, line: &str, body: &str) -> (u16, String) {
        self.seen.push(line.to_owned());
        let rule = self.rules.iter().find(|(text, _)| line.contains(text));
        let status = rule.map(|(_, status)| *status);
        if let Some(status) = status.filter(|s| *s != 0) {
            return (status, String::new());
        }
        let answer = self.done(line, body);
        if status == Some(0) {
            (0, String::new())
        } else {
            answer
        }
    }

    fn done(&mut self, line: &str, body: &str) -> (u16, String) {
        let (method, path) = line.split_once(' ').unwrap();
        let (route, query) = path.split_once('?').unwrap_or((path, ""));
        let sent: serde_json::Value = serde_json::from_str(body).unwrap_or_default();
        let parts: Vec<&str> = route.trim_start_matches('/').split('/').collect();
        let id = match parts[..] {
            ["UserItems", id, "UserData"] | ["Users", "u", "PlayedItems" | "Items", id] => id,
            _ => sent["ItemId"].as_str().unwrap(),
        };
        let now = now() + self.ahead;
        let Some(title) = self.titles.get_mut(id) else {
            return (404, String::new());
        };
        match (method, parts[0], parts.get(2)) {
            ("POST", "UserItems", _) => {
                if let Some(ticks) = sent["PlaybackPositionTicks"].as_i64() {
                    title.secs = ticks / TICKS_PER_SECOND;
                }
                title.played = sent["Played"].as_bool().unwrap_or(title.played);
                if let Some(date) = sent["LastPlayedDate"].as_str() {
                    assert!(date.ends_with('Z'), "{date}");
                    title.date = Some(DateTime::parse_from_rfc3339(date).unwrap().timestamp());
                }
            }
            ("POST", "Users", _) => {
                let date = query.strip_prefix("datePlayed=").map(|d| {
                    let at = chrono::NaiveDateTime::parse_from_str(d, "%Y%m%d%H%M%S");
                    at.unwrap().and_utc().timestamp()
                });
                *title = Title {
                    secs: 0,
                    played: true,
                    count: title.count + 1,
                    date: date.or(title.date).or(Some(now)),
                };
            }
            ("DELETE", ..) => *title = Title::default(),
            ("POST", _, None) => {
                title.count += 1;
                title.date = Some(now);
            }
            ("POST", _, Some(_)) => {
                let secs = sent["PositionTicks"].as_i64().unwrap() / TICKS_PER_SECOND;
                title.secs = if (360..6480).contains(&secs) { secs } else { 0 };
                title.played |= secs >= 6480;
            }
            (_, "Users", _) => {
                return (
                    200,
                    serde_json::json!({ "UserData": title.json() }).to_string(),
                );
            }
            _ => return (200, title.json().to_string()),
        }
        (200, title.json().to_string())
    }
}

fn cache() -> Arc<CacheManager> {
    let secrets = Arc::new(PlainStore);
    Arc::new(CacheManager::new_in_memory_with_secrets(Path::new("unused"), secrets).unwrap())
}

fn progress() -> Progress {
    Progress::open(cache())
}

fn title(id: &str) -> PlayedTitle {
    PlayedTitle {
        server_id: "s".into(),
        user_id: "u".into(),
        item_id: id.into(),
        source_id: Some("version".into()),
        duration_secs: LENGTH,
        was_played: false,
    }
}

impl Progress {
    /// Play a title without its server hearing of it, `ago` seconds ago.
    fn away(&self, id: &str, base: Option<Title>, secs: f64, ago: i64) {
        let heard = Heard::Nothing(base.map(Title::marks));
        let playing = self.play(title(id), heard);
        playing.at(1.0);
        playing.stop(secs);
        self.backdate(id, ago);
    }

    /// The last thing done to a title was `ago` seconds ago.
    fn backdate(&self, id: &str, ago: i64) {
        let mut notes = locked(&self.0.notes);
        let note = notes.iter_mut().find(|n| n.item_id == id).unwrap();
        match (&mut note.left, &mut note.mark) {
            (Some(left), _) => left.at -= ago,
            (None, Some(mark)) => mark.at -= ago,
            _ => unreachable!(),
        }
    }

    async fn reach(&self, fake: &Fake) -> bool {
        self.catch_up(&JellyfinService::new(), "s", &session(fake))
            .await
    }

    fn left(&self) -> usize {
        self.waiting("s", "u")
    }
}

fn session(fake: &Fake) -> JellyfinSession {
    serde_json::from_value(serde_json::json!({
        "serverUrl": fake.url, "userId": "u", "username": "U", "token": "tok",
    }))
    .unwrap()
}

/// `secs` from now, give or take the time a test takes.
#[track_caller]
fn dated(title: Title, secs: i64) {
    let date = title.date.expect("a date");
    assert!((date - now() - secs).abs() <= 5, "{title:?}");
}

fn begun(secs: i64, ago: i64) -> Title {
    Title {
        secs,
        played: false,
        count: 1,
        date: Some(now() - ago),
    }
}

#[tokio::test]
async fn a_position_arrives_with_the_time_it_was_reached() {
    let before = Title {
        played: true,
        ..begun(1200, 100 * HOUR)
    };
    let fake = Fake::start(&[("film", before)]).await;
    let progress = progress();
    progress.away("film", Some(before), 3000.0, 50 * HOUR);
    assert_eq!(progress.left(), 1);
    assert!(progress.reach(&fake).await);
    let after = fake.title("film");
    dated(after, -50 * HOUR);
    // Only the position is new.
    assert_eq!((after.secs, after.played, after.count), (3000, true, 1));
    assert_eq!(fake.told(), ["POST /UserItems/film/UserData?userId=u"]);
    assert_eq!(progress.left(), 0);
    assert!(!progress.reach(&fake).await);
}

#[tokio::test]
async fn an_early_position_is_kept_and_a_few_seconds_are_not() {
    let fake = Fake::start(&[("a", Title::default()), ("b", Title::default())]).await;
    let progress = progress();
    progress.away("a", Some(Title::default()), 200.0, HOUR);
    progress.away("b", Some(Title::default()), 20.0, HOUR);
    progress.reach(&fake).await;
    assert_eq!((fake.title("a").secs, fake.title("b").secs), (200, 0));
    assert_eq!((fake.told().len(), progress.left()), (1, 0));
}

#[tokio::test]
async fn watched_and_then_begun_again_are_both_sent() {
    let fake = Fake::start(&[("film", begun(600, 90 * HOUR))]).await;
    let progress = progress();
    progress.away("film", Some(begun(600, 90 * HOUR)), 7100.0, 48 * HOUR);
    progress.away("film", None, 900.0, 2 * HOUR);
    assert!(progress.reach(&fake).await);
    let after = fake.title("film");
    assert_eq!((after.secs, after.played, after.count), (900, true, 2));
    dated(after, -2 * HOUR);
    assert!(fake.told()[0].starts_with("POST /Users/u/PlayedItems/film?datePlayed="));
    assert_eq!((fake.told().len(), progress.left()), (2, 0));
}

#[tokio::test]
async fn marks_made_by_hand_arrive_and_the_last_one_counts() {
    let seen = Title {
        played: true,
        ..begun(0, 90 * HOUR)
    };
    let fake = Fake::start(&[("a", Title::default()), ("b", seen), ("c", seen)]).await;
    let progress = progress();
    progress.mark("s", "u", "a", false, Some(Title::default().marks()));
    progress.mark("s", "u", "a", true, None);
    progress.backdate("a", HOUR);
    progress.mark("s", "u", "b", false, Some(seen.marks()));
    // Watched once more, which the server can't know from its being watched.
    progress.away("c", Some(seen), 7200.0, 3 * HOUR);
    assert!(progress.reach(&fake).await);
    let a = fake.title("a");
    assert_eq!((a.played, a.count), (true, 1));
    dated(a, -HOUR);
    assert_eq!(fake.title("b"), Title::default());
    assert_eq!(fake.title("c").count, 2);
    dated(fake.title("c"), -3 * HOUR);
    assert_eq!((fake.told().len(), progress.left()), (3, 0));
}

#[tokio::test]
async fn what_happened_elsewhere_later_is_never_overwritten() {
    let base = begun(600, 90 * HOUR);
    let later = [
        // Watched further, or less far, but later.
        begun(5000, HOUR),
        begun(700, HOUR),
        // Seen to the end, or begun again.
        Title {
            played: true,
            ..begun(0, HOUR)
        },
        begun(0, HOUR),
        // At about the same time.
        begun(700, 10 * HOUR + 200),
        // Marked by hand, which keeps the date or takes it away.
        Title {
            played: true,
            ..begun(0, 90 * HOUR)
        },
        Title::default(),
    ];
    for there in later {
        for base in [Some(base), None] {
            if base.is_none() && (there == Title::default() || there.date < Some(now() - 11 * HOUR))
            {
                // Without knowing what was there, these don't look like a change.
                continue;
            }
            let fake = Fake::start(&[("film", there)]).await;
            for secs in [3000.0, 7100.0] {
                let progress = progress();
                progress.away("film", base, secs, 10 * HOUR);
                progress.reach(&fake).await;
                assert_eq!(fake.title("film"), there, "left at {secs}, base {base:?}");
                assert_eq!((fake.told().len(), progress.left()), (0, 0));
            }
        }
    }
}

#[tokio::test]
async fn what_happened_elsewhere_earlier_is_brought_up_to_date() {
    for base in [Some(begun(600, 90 * HOUR)), None] {
        let fake = Fake::start(&[("film", begun(2000, 20 * HOUR))]).await;
        let progress = progress();
        progress.away("film", base, 3000.0, 10 * HOUR);
        assert!(progress.reach(&fake).await);
        assert_eq!(fake.title("film").secs, 3000);
    }
}

#[tokio::test]
async fn a_lost_answer_doesnt_count_a_watch_twice() {
    let seen = Title {
        played: true,
        ..begun(0, 90 * HOUR)
    };
    for base in [Title::default(), seen] {
        let fake = Fake::start(&[("film", base)]).await;
        let cache = cache();
        let progress = Progress::open(cache.clone());
        progress.away("film", Some(base), 7200.0, 9 * HOUR);
        progress.away("film", None, 900.0, 2 * HOUR);
        progress.save(&("s".into(), "u".into(), "film".into()));
        fake.rules(&[("PlayedItems", 0)]);
        progress.reach(&fake).await;
        assert_eq!(progress.left(), 1);
        fake.rules(&[("POST /UserItems", 0)]);
        progress.reach(&fake).await;
        // The app is started again.
        let progress = Progress::open(cache);
        assert_eq!(progress.left(), 1);
        fake.rules(&[]);
        progress.reach(&fake).await;
        let after = fake.title("film");
        assert_eq!((after.count, after.secs), (base.count + 1, 900));
        assert_eq!((fake.told().len(), progress.left()), (2, 0));
    }
}

#[tokio::test]
async fn an_old_server_or_a_restricted_account_gets_a_stop() {
    let base = begun(600, 90 * HOUR);
    for rules in [
        &[("/UserItems/", 404)],
        &[("/UserItems/", 403)],
        &[("POST /UserItems/", 403)],
    ] {
        let fake = Fake::start(&[("same", base), ("other", begun(700, 50 * HOUR))]).await;
        fake.rules(rules);
        let progress = progress();
        progress.away("same", Some(base), 3000.0, 10 * HOUR);
        // Something happened to it there, so a stop dated today would say too much.
        progress.away("other", Some(base), 3000.0, 10 * HOUR);
        progress.reach(&fake).await;
        assert_eq!(
            (fake.title("same").secs, fake.title("other").secs),
            (3000, 700)
        );
        assert_eq!(progress.left(), 0);
    }
}

#[tokio::test]
async fn a_wrong_clock_on_this_device_is_put_right() {
    for ahead in [-5 * HOUR, 5 * HOUR] {
        let there = Title {
            date: Some(now() + ahead - 3 * HOUR),
            ..begun(700, 0)
        };
        let fake = Fake::start(&[("mine", Title::default()), ("theirs", there)]).await;
        locked(&fake.state).ahead = ahead;
        let progress = progress();
        progress.away("mine", Some(Title::default()), 3000.0, HOUR);
        progress.away("theirs", Some(begun(600, 90 * HOUR)), 3000.0, 4 * HOUR);
        progress.reach(&fake).await;
        dated(fake.title("mine"), ahead - HOUR);
        assert_eq!(fake.title("theirs"), there);
    }
    // Never in the server's future, even if the clock was put right on the way.
    let fake = Fake::start(&[("film", Title::default())]).await;
    let progress = progress();
    progress.away("film", None, 3000.0, -9 * HOUR);
    progress.reach(&fake).await;
    dated(fake.title("film"), 0);
}

#[tokio::test]
async fn trouble_with_one_title_doesnt_hold_up_the_others() {
    let blank = Title::default();
    let fake = Fake::start(&[("bad", blank), ("x", blank), ("y", blank)]).await;
    let progress = progress();
    for (id, ago) in [("y", 1), ("bad", 9), ("gone", 8), ("x", 7)] {
        progress.away(id, Some(blank), 3000.0, ago * HOUR);
    }
    fake.rules(&[("/bad/", 500)]);
    assert!(progress.reach(&fake).await);
    // The oldest first.
    let told = fake.told();
    assert!(
        told[0].contains("/x/") && told[1].contains("/y/"),
        "{told:?}"
    );
    // The one that is gone from the server is let go. The other waits.
    assert_eq!((told.len(), progress.left()), (2, 1));
    assert!(progress.take_gone() && !progress.take_gone());
    fake.rules(&[]);
    assert!(progress.reach(&fake).await);
    assert_eq!((fake.title("bad").secs, progress.left()), (3000, 0));
}

#[tokio::test]
async fn nothing_is_lost_while_a_server_cant_be_used() {
    let fake = Fake::start(&[("a", Title::default()), ("b", Title::default())]).await;
    let progress = progress();
    progress.away("a", Some(Title::default()), 3000.0, HOUR);
    progress.away("b", Some(Title::default()), 7200.0, HOUR);
    for rule in [("/", 401), ("/", 503), ("GET", 0)] {
        fake.rules(&[rule]);
        assert!(!progress.reach(&fake).await);
        assert_eq!((fake.told().len(), progress.left()), (0, 2));
    }
    // Another user, and another server.
    let other = JellyfinSession {
        user_id: "v".into(),
        ..session(&fake)
    };
    let jf = JellyfinService::new();
    fake.rules(&[]);
    assert!(!progress.catch_up(&jf, "s", &other).await);
    assert!(!progress.catch_up(&jf, "t", &session(&fake)).await);
    assert_eq!(progress.left(), 2);
    progress.forget("s", "u", "a");
    assert_eq!(progress.left(), 1);
    progress.forget_user("s", "u");
    assert_eq!(progress.left(), 0);
}

#[tokio::test]
async fn nothing_is_told_while_something_plays() {
    let fake = Fake::start(&[("a", Title::default()), ("b", Title::default())]).await;
    let progress = progress();
    progress.away("a", Some(Title::default()), 3000.0, HOUR);
    let playing = progress.play(title("b"), Heard::Nothing(None));
    playing.at(10.0);
    assert!(!progress.reach(&fake).await);
    assert!(fake.told().is_empty());
    // It never stopped, but nobody plays it any more.
    drop(playing);
    assert!(progress.reach(&fake).await);
    assert_eq!(fake.title("a").secs, 3000);
}

#[tokio::test]
async fn a_playback_that_begins_meanwhile_goes_first() {
    let fake = Fake::start(&[("a", Title::default()), ("b", Title::default())]).await;
    locked(&fake.state).slow = Duration::from_millis(150);
    let progress = progress();
    progress.away("a", Some(Title::default()), 3000.0, HOUR);
    let playing = progress.play(title("b"), Heard::Nothing(None));
    let begin = async {
        tokio::time::sleep(Duration::from_millis(60)).await;
        playing.at(1.0);
    };
    tokio::join!(progress.reach(&fake), begin);
    assert!(fake.told().is_empty());
    assert_eq!(progress.left(), 2);
}

#[tokio::test]
async fn who_leaves_waits_for_what_is_being_told() {
    let fake = Fake::start(&[("film", Title::default())]).await;
    locked(&fake.state).slow = Duration::from_millis(150);
    let (progress, jf, to) = (progress(), JellyfinService::new(), session(&fake));
    progress.away("film", Some(Title::default()), 3000.0, HOUR);
    let leave = async {
        tokio::time::sleep(Duration::from_millis(60)).await;
        progress.catch_up_whole(&jf, "s", &to).await;
        assert_eq!(progress.left(), 0);
    };
    tokio::join!(progress.reach(&fake), leave);

    // Whoever gives up halfway leaves the note to the next one.
    progress.away("film", Some(fake.title("film")), 4000.0, 0);
    let given_up = progress.catch_up_whole(&jf, "s", &to);
    let given_up = tokio::time::timeout(Duration::from_millis(60), given_up);
    assert!(given_up.await.is_err());
    progress.catch_up_whole(&jf, "s", &to).await;
    assert_eq!((progress.left(), fake.title("film").secs), (0, 4000));
}

#[tokio::test]
async fn what_is_done_while_the_server_is_told_isnt_lost() {
    let fake = Fake::start(&[("film", Title::default())]).await;
    locked(&fake.state).slow = Duration::from_millis(150);
    let progress = progress();
    progress.away("film", Some(Title::default()), 3000.0, HOUR);
    let mark = async {
        tokio::time::sleep(Duration::from_millis(220)).await;
        progress.mark("s", "u", "film", true, None);
    };
    tokio::join!(progress.reach(&fake), mark);
    // The place went out first, and the mark right after it.
    let after = fake.title("film");
    assert_eq!((after.secs, after.played, progress.left()), (0, true, 0));
    assert_eq!(fake.told().len(), 2);
}

#[tokio::test]
async fn it_outlives_the_app_whatever_its_number_and_age() {
    let cache = cache();
    let progress = Progress::open(cache.clone());
    let ids: Vec<String> = (0..50).map(|i| format!("film-{i}")).collect();
    for id in &ids {
        progress.play(title(id), Heard::Nothing(None)).stop(3000.0);
        progress.backdate(id, 400 * 24 * HOUR);
        progress.save(&("s".into(), "u".into(), id.clone()));
    }
    drop(progress);
    let titles: Vec<_> = ids
        .iter()
        .map(|id| (id.as_str(), Title::default()))
        .collect();
    let fake = Fake::start(&titles).await;
    let progress = Progress::open(cache.clone());
    assert_eq!(progress.left(), 50);
    assert!(progress.reach(&fake).await);
    dated(fake.title("film-49"), -400 * 24 * HOUR);
    assert_eq!(Progress::open(cache).left(), 0);
}

#[tokio::test]
async fn what_an_earlier_version_kept_is_taken_over_once() {
    let cache = cache();
    let old = serde_json::json!([{
        "server_id": "s", "user_id": "u", "item_id": "film", "source_id": "film",
        "play_session_id": "p", "position_secs": 3000.0, "duration_secs": LENGTH,
        "was_played": false, "noted": now() - 2 * HOUR,
    }]);
    cache
        .set_setting("unfinished_playbacks", &old.to_string())
        .unwrap();
    assert_eq!(Progress::open(cache.clone()).left(), 1);
    assert_eq!(cache.get_setting("unfinished_playbacks").unwrap(), None);
    let fake = Fake::start(&[("film", begun(2000, 3 * HOUR))]).await;
    let progress = Progress::open(cache);
    assert!(progress.reach(&fake).await);
    // The server gave up on that playback long ago, so it isn't told of a stop.
    assert_eq!(fake.told(), ["POST /UserItems/film/UserData?userId=u"]);
    assert_eq!(fake.title("film").secs, 3000);
    dated(fake.title("film"), -2 * HOUR);
}

fn live(progress: &Progress, fake: &Fake, id: &str) -> PlaybackSessionReporter {
    let meta = PlaybackReportMeta::new(id, None);
    let kept = progress.play(title(id), Heard::Live(meta.play_session_id.clone()));
    let jf = Arc::new(JellyfinService::new());
    PlaybackSessionReporter::spawn_kept(jf, fake.url.clone(), "tok".into(), meta, 0.0, Some(kept))
}

#[tokio::test]
async fn a_playback_its_server_heard_of_leaves_nothing_behind() {
    let fake = Fake::start(&[("film", Title::default())]).await;
    let progress = progress();
    let reporter = live(&progress, &fake, "film");
    reporter.report_start(0.0, false);
    assert_eq!(progress.left(), 1);
    assert!(reporter.stop_with(200.0, false).unwrap().await);
    // Jellyfin forgets a place this early.
    assert_eq!((fake.title("film").secs, progress.left()), (200, 0));
}

#[tokio::test]
async fn a_playback_whose_connection_broke_is_told_later() {
    let fake = Fake::start(&[("film", Title::default())]).await;
    let progress = progress();
    let reporter = live(&progress, &fake, "film");
    reporter.report_start(0.0, false);
    reporter.report_progress(10.0, false, "timeupdate");
    while fake.told().is_empty() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    fake.rules(&[("/", 503)]);
    reporter.report_progress(3000.0, false, "timeupdate");
    assert!(!reporter.stop_with(3100.0, false).unwrap().await);
    assert_eq!((fake.title("film").secs, progress.left()), (0, 1));
    fake.rules(&[]);
    assert!(progress.reach(&fake).await);
    let after = fake.title("film");
    assert_eq!((after.secs, after.count, progress.left()), (3100, 1, 0));
}

/// The connection breaks while a title plays, and it is marked as unwatched elsewhere.
#[tokio::test]
async fn unwatched_elsewhere_since_is_left_alone() {
    let fake = Fake::start(&[("film", Title::default())]).await;
    let progress = progress();
    let reporter = live(&progress, &fake, "film");
    reporter.report_start(0.0, false);
    reporter.report_progress(3000.0, false, "timeupdate");
    while fake.told().len() < 2 {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    fake.rules(&[("/", 503)]);
    assert!(!reporter.stop_with(3100.0, false).unwrap().await);
    fake.rules(&[]);
    locked(&fake.state)
        .titles
        .insert("film".into(), Title::default());
    progress.reach(&fake).await;
    assert_eq!((fake.title("film").secs, progress.left()), (0, 0));
    assert_eq!(fake.title("film").date, None);
}

/// Without a date a server may also never have heard of the start.
#[tokio::test]
async fn a_start_that_never_arrived_isnt_taken_for_a_mark() {
    let fake = Fake::start(&[("film", Title::default())]).await;
    fake.rules(&[("/", 503)]);
    let progress = progress();
    let reporter = live(&progress, &fake, "film");
    reporter.report_start(0.0, false);
    assert!(!reporter.stop_with(3100.0, false).unwrap().await);
    fake.rules(&[]);
    assert!(progress.reach(&fake).await);
    assert_eq!((fake.title("film").secs, progress.left()), (3100, 0));
}

#[tokio::test]
async fn a_stop_nobody_can_send_is_told_later() {
    let fake = Fake::start(&[("film", Title::default())]).await;
    let progress = progress();
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let meta = PlaybackReportMeta::new("film", None);
    let kept = progress.play(title("film"), Heard::Live(meta.play_session_id.clone()));
    let reporter = PlaybackSessionReporter::spawn_watched(
        Arc::new(JellyfinService::new()),
        fake.url.clone(),
        "tok".into(),
        meta,
        0.0,
        runtime.handle().clone(),
        None,
        Some(kept),
    );
    reporter.report_start(0.0, false);
    let ended = std::thread::spawn(move || runtime.shutdown_timeout(Duration::from_secs(5)));
    ended.join().unwrap();
    assert!(reporter.stop_with(3000.0, false).is_none());
    assert!(progress.reach(&fake).await);
    assert_eq!((fake.title("film").secs, progress.left()), (3000, 0));
}

/// Marked as unwatched while away, and the server still has a place from before.
#[tokio::test]
async fn unwatched_takes_an_older_place_away() {
    let before = begun(1200, 90 * HOUR);
    let since = begun(2400, HOUR);
    let fake = Fake::start(&[("a", before), ("b", since)]).await;
    let progress = progress();
    for id in ["a", "b"] {
        progress.mark("s", "u", id, false, Some(before.marks()));
        progress.backdate(id, 2 * HOUR);
    }
    progress.reach(&fake).await;
    assert_eq!((fake.title("a").secs, progress.left()), (0, 0));
    assert_eq!(fake.title("b").secs, 2400, "it was watched there later");
}

#[test]
fn a_server_hears_only_what_it_doesnt_know_better() {
    const NOTED: i64 = 1_800_000_000;
    let news = |at: f64, was_played, played, there: i64, since: i64| {
        let mut note = Note::about("s", "u", "i");
        note.left = Some(Left {
            source_id: None,
            play_session_id: Some("p".into()),
            begun: true,
            position_secs: at,
            duration_secs: 6000.0,
            was_played,
            at: NOTED,
        });
        let server = Title {
            secs: there,
            played,
            count: 1,
            date: Some(NOTED + since),
        };
        judge(&note, &server.marks()) == Verdict::SendLeft
    };
    // It heard of the start, or of an earlier place.
    assert!(news(400.0, false, false, 0, -400));
    assert!(news(2000.0, false, false, 1500, -500));
    // The clocks differ a little.
    assert!(news(2000.0, false, false, 1500, 200));
    assert!(!news(2000.0, false, false, 1990, -10), "it knows");
    assert!(!news(2000.0, false, false, 3000, -10), "it is further");
    assert!(
        !news(2000.0, false, false, 100, 3600),
        "begun elsewhere since"
    );
    assert!(
        !news(2000.0, false, true, 0, -10),
        "marked as watched since"
    );
    assert!(news(2000.0, true, true, 0, -10), "watched again");
    assert!(
        !news(5900.0, true, true, 0, -10),
        "watched again to the end"
    );
}

#[test]
fn a_place_shows_when_this_device_or_the_server_keeps_it() {
    // Stopped at, of a video this long: shown when the server heard of it, and when not.
    for (at, of, heard, unheard) in [
        (45.0, 600.0, 45.0, 0.0),
        (29.0, 600.0, 0.0, 0.0),
        (30.0, 7200.0, 0.0, 0.0),
        (200.0, 7200.0, 200.0, 200.0),
        (100.0, 300.0, 100.0, 0.0),
        (100.0, 299.0, 0.0, 0.0),
        (100.0, 0.0, 100.0, 100.0),
    ] {
        assert_eq!(place_to_show(at, of, true), heard, "{at} of {of}");
        assert_eq!(place_to_show(at, of, false), unheard, "{at} of {of}");
    }
}
