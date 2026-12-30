//! What was watched, kept on this device until its server has it. A connection breaks, an app is
//! ended without a word, a downloaded title plays far from any server, and Jellyfin forgets a
//! title that was left in its first 5 %, which is minutes of a film.

mod judge;
mod records;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use chrono::{DateTime, Utc};
use reqwest::StatusCode;
use serde::{Deserialize, Serialize};

use crate::cache::CacheManager;
use crate::downloads::{Account, Download};
use crate::jellyfin::{
    HttpStatusError, ItemMarks, JellyfinService, is_unauthorized, never_arrived,
};
use crate::library::TICKS_PER_SECOND;
use crate::models::JellyfinSession;
use crate::reporter::{PlaybackReportMeta, stopped_earlier};
use judge::{Verdict, judge};

pub(crate) use records::TABLES;

/// Less than this isn't worth coming back to, and neither is a video shorter than that.
const WORTH_KEEPING_SECS: f64 = 60.0;
const SHORT_VIDEO_SECS: f64 = 300.0;
/// The server ends a playback it hears nothing of after five to ten minutes.
const SESSION_GONE_SECS: i64 = 600;

#[derive(Clone, Copy)]
struct SignIn<'a> {
    url: &'a str,
    user: &'a str,
    token: &'a str,
}

impl<'a> SignIn<'a> {
    fn of(session: &'a JellyfinSession) -> Self {
        Self {
            url: &session.server_url,
            user: &session.user_id,
            token: &session.token,
        }
    }
}

fn is_worth_keeping(position_secs: f64, duration_secs: f64) -> bool {
    position_secs >= WORTH_KEEPING_SECS && duration_secs > SHORT_VIDEO_SECS
}

/// The place to show for a title that was left at `position_secs`: 0 when neither this device nor
/// its server keeps it. A server that `heard` of the playback keeps, unless it was set up
/// otherwise, what comes after the first 5 % of a video of five minutes or more.
pub fn place_to_show(position_secs: f64, duration_secs: f64, heard: bool) -> f64 {
    let by_server =
        heard && duration_secs >= SHORT_VIDEO_SECS && position_secs >= duration_secs * 0.05;
    let is_known = duration_secs > 0.0;
    if is_known && !by_server && !is_worth_keeping(position_secs, duration_secs) {
        0.0
    } else {
        position_secs
    }
}

/// Server, user and title.
type Key = (String, String, String);

/// Where a title was left.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Left {
    source_id: Option<String>,
    /// The playback its server heard of. Without one it heard nothing.
    play_session_id: Option<String>,
    /// That server took the report of its start.
    #[serde(default)]
    begun: bool,
    position_secs: f64,
    duration_secs: f64,
    /// Whether it counted as watched when it was begun.
    #[serde(default)]
    was_played: bool,
    /// In Unix seconds, by this device's clock.
    at: i64,
}

impl Left {
    fn was_reported(&self) -> bool {
        self.play_session_id.is_some()
    }

    fn seen_through(&self) -> bool {
        self.duration_secs > 0.0 && self.position_secs >= self.duration_secs * 0.90
    }

    /// Where to go on from; 0 when it isn't worth it.
    fn resume_secs(&self) -> f64 {
        let worth_it = is_worth_keeping(self.position_secs, self.duration_secs);
        if worth_it && !self.seen_through() {
            self.position_secs
        } else {
            0.0
        }
    }

    fn resume_ticks(&self) -> i64 {
        (self.resume_secs() * TICKS_PER_SECOND as f64) as i64
    }
}

/// Watched or not, by hand or by seeing it to the end while the server didn't hear of it.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Mark {
    watched: bool,
    at: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Stage {
    Playing,
    /// Its server is being told.
    Telling,
    /// Its server doesn't know yet. So it is with all that an earlier run of the app left here.
    #[default]
    Waiting,
}

/// All that a server hasn't heard about one title. The mark came before the place it was left.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Note {
    server_id: String,
    user_id: String,
    item_id: String,
    left: Option<Left>,
    mark: Option<Mark>,
    /// What the server had before any of this. It shows whether the title changed there since.
    base: Option<ItemMarks>,
    #[serde(skip)]
    stage: Stage,
    /// Another one after each thing someone does, so that work on an older state can tell.
    #[serde(skip)]
    run: u64,
}

impl Note {
    fn about(server_id: &str, user_id: &str, item_id: &str) -> Self {
        Self {
            server_id: server_id.into(),
            user_id: user_id.into(),
            item_id: item_id.into(),
            left: None,
            mark: None,
            base: None,
            stage: Stage::Waiting,
            run: 0,
        }
    }

    fn key(&self) -> Key {
        (
            self.server_id.clone(),
            self.user_id.clone(),
            self.item_id.clone(),
        )
    }

    fn is_about(&self, server_id: &str, user_id: &str, item_id: &str) -> bool {
        self.is_of(server_id, user_id) && self.item_id == item_id
    }

    fn is_of(&self, server_id: &str, user_id: &str) -> bool {
        self.server_id == server_id && self.user_id == user_id
    }

    /// Seen to the end without the server hearing of it: that is a mark, and it stays one when
    /// the title is started again.
    fn note_end(&mut self) {
        if let Some(left) = &self.left
            && !left.was_reported()
            && left.seen_through()
        {
            let at = left.at;
            self.mark = Some(Mark { watched: true, at });
            self.left = None;
        }
    }

    /// Where the title is after all this, in seconds, and whether it counts as watched.
    fn place(&self) -> (i64, bool) {
        let marked = self.mark.is_some_and(|m| m.watched);
        match &self.left {
            Some(left) => (
                left.resume_secs() as i64,
                marked || left.seen_through() || left.was_played && self.mark.is_none(),
            ),
            None => (0, marked),
        }
    }

    fn since(&self) -> i64 {
        let mark = self.mark.map(|m| m.at);
        let left = self.left.as_ref().map(|l| l.at);
        mark.into_iter().chain(left).min().unwrap_or(0)
    }

    /// With the times as the server's clock would have shown them, and none in its future.
    fn by_server_clock(&self, ahead: i64, now: i64) -> Self {
        let mut note = self.clone();
        let there = |at: i64| (at + ahead).min(now);
        if let Some(mark) = &mut note.mark {
            mark.at = there(mark.at);
        }
        if let Some(left) = &mut note.left {
            left.at = there(left.at);
        }
        note
    }
}

/// What is played, for [`Progress::play`].
#[derive(Debug, Clone, Default)]
pub struct PlayedTitle {
    /// The id the server is saved under.
    pub server_id: String,
    pub user_id: String,
    pub item_id: String,
    pub source_id: Option<String>,
    pub duration_secs: f64,
    /// Whether it counts as watched already.
    pub was_played: bool,
}

/// Whether the server hears of a playback while it lasts.
#[derive(Debug, Clone)]
pub enum Heard {
    /// It is told, under this play session.
    Live(String),
    /// It isn't. This is what it had when it was last seen, if that is known.
    Nothing(Option<ItemMarks>),
}

#[derive(Clone)]
pub struct Progress(Arc<Inner>);

struct Inner {
    cache: Arc<CacheManager>,
    notes: Mutex<Vec<Note>>,
    /// Held while a note is saved, so that an older one never overwrites a newer one.
    saving: Mutex<()>,
    runs: AtomicU64,
    gone: AtomicBool,
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Progress")
    }
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn now() -> i64 {
    Utc::now().timestamp()
}

impl Progress {
    /// Each app has one, for all its servers and users.
    pub fn open(cache: Arc<CacheManager>) -> Self {
        if let Err(err) = cache.adopt_old_progress() {
            log::warn!("Couldn't take over where titles were left: {err:#}");
        }
        let mut notes = cache.progress_notes().unwrap_or_else(|err| {
            log::warn!("Couldn't read what servers haven't heard yet: {err:#}");
            Vec::new()
        });
        let runs = AtomicU64::new(1);
        for note in &mut notes {
            note.run = runs.fetch_add(1, Ordering::Relaxed);
        }
        Self(Arc::new(Inner {
            cache,
            notes: Mutex::new(notes),
            saving: Mutex::default(),
            runs,
            gone: AtomicBool::new(false),
        }))
    }

    fn next_run(&self) -> u64 {
        self.0.runs.fetch_add(1, Ordering::Relaxed)
    }

    /// Follow a playback. Nothing is noted before its first [`Playing::at`].
    pub fn play(&self, title: PlayedTitle, heard: Heard) -> Playing {
        let (session, base) = match heard {
            Heard::Live(session) => (Some(session), None),
            Heard::Nothing(base) => (None, base),
        };
        Playing {
            progress: self.clone(),
            run: self.next_run(),
            now: Mutex::new(PlayingNow {
                session,
                begun: false,
                duration_secs: title.duration_secs,
                stopped: false,
            }),
            title,
            base,
        }
    }

    /// Someone marked a title while its server is out of reach. `base` is what the server had
    /// when it was last seen, if that is known.
    pub fn mark(
        &self,
        server_id: &str,
        user_id: &str,
        item_id: &str,
        watched: bool,
        base: Option<ItemMarks>,
    ) {
        let run = self.next_run();
        let key = {
            let mut notes = locked(&self.0.notes);
            let known = take(&mut notes, server_id, user_id, item_id);
            let mut note = known.unwrap_or_else(|| Note {
                base,
                ..Note::about(server_id, user_id, item_id)
            });
            note.left = None;
            note.mark = Some(Mark { watched, at: now() });
            (note.stage, note.run) = (Stage::Waiting, run);
            let key = note.key();
            notes.push(note);
            key
        };
        self.save(&key);
    }

    /// `download`'s title was marked, or watched to the end, without its server: the other copies
    /// are to be marked as well, where one of `accounts` is signed in. Another server's only with
    /// `cross_server`. Returns their servers and ids.
    pub fn mark_copies(
        &self,
        download: &Download,
        accounts: &[Account],
        watched: bool,
        cross_server: bool,
    ) -> Vec<(String, String)> {
        let own = &download.account;
        let mut marked = Vec::new();
        for copy in &download.title.copies {
            let same_server = copy.server_id == own.server_id;
            if copy.item_id == download.item_id && same_server || !(same_server || cross_server) {
                continue;
            }
            let is_theirs = |a: &&Account| {
                a.server_id == copy.server_id
                    && copy.user_id.as_ref().is_none_or(|id| *id == a.user_id)
            };
            if let Some(account) = accounts.iter().find(is_theirs) {
                let (server, item) = (&copy.server_id, &copy.item_id);
                self.mark(server, &account.user_id, item, watched, None);
                marked.push((server.clone(), item.clone()));
            }
        }
        marked
    }

    /// Whether something that was watched here couldn't be told since the last time this was
    /// asked, because its server doesn't have the title any more.
    pub fn take_gone(&self) -> bool {
        self.0.gone.swap(false, Ordering::Relaxed)
    }

    /// The server knows, or doesn't have to any more.
    pub fn forget(&self, server_id: &str, user_id: &str, item_id: &str) {
        self.forget_where(|n| n.is_about(server_id, user_id, item_id));
    }

    pub fn forget_user(&self, server_id: &str, user_id: &str) {
        self.forget_where(|n| n.is_of(server_id, user_id));
    }

    pub fn forget_server(&self, server_id: &str) {
        self.forget_where(|n| n.server_id == server_id);
    }

    /// How many titles this user watched that the server hasn't heard of.
    pub fn waiting(&self, server_id: &str, user_id: &str) -> usize {
        let notes = locked(&self.0.notes);
        notes.iter().filter(|n| n.is_of(server_id, user_id)).count()
    }

    /// The same, for everyone on that server.
    pub fn waiting_on(&self, server_id: &str) -> usize {
        let notes = locked(&self.0.notes);
        notes.iter().filter(|n| n.server_id == server_id).count()
    }

    /// Whether something happened to a title here that its server hasn't heard of.
    pub fn knows_more(&self, server_id: &str, user_id: &str, item_id: &str) -> bool {
        let notes = locked(&self.0.notes);
        notes
            .iter()
            .any(|n| n.is_about(server_id, user_id, item_id))
    }

    /// When that happened last, in Unix seconds.
    pub fn changed_at(&self, server_id: &str, user_id: &str, item_id: &str) -> Option<i64> {
        let notes = locked(&self.0.notes);
        let note = notes
            .iter()
            .find(|n| n.is_about(server_id, user_id, item_id))?;
        let (mark, left) = (note.mark.map(|m| m.at), note.left.as_ref().map(|l| l.at));
        mark.max(left)
    }

    fn forget_where(&self, which: impl Fn(&Note) -> bool) {
        let gone: Vec<Key> = {
            let mut notes = locked(&self.0.notes);
            notes
                .extract_if(.., |n| which(n))
                .map(|n| n.key())
                .collect()
        };
        for key in &gone {
            self.save(key);
        }
    }

    /// Bring the database up to date with one note.
    fn save(&self, key: &Key) {
        let _turn = locked(&self.0.saving);
        let note = {
            let notes = locked(&self.0.notes);
            notes
                .iter()
                .find(|n| n.is_about(&key.0, &key.1, &key.2))
                .cloned()
        };
        let saved = match note {
            Some(note) => self.0.cache.save_progress_note(&note),
            None => self.0.cache.delete_progress_note(key),
        };
        if let Err(err) = saved {
            log::warn!("Couldn't save where a title was left: {err:#}");
        }
    }

    /// Change the note of `run`, unless something happened to the title since.
    fn update(&self, key: &Key, run: u64, change: impl FnOnce(&mut Note)) -> bool {
        let mut notes = locked(&self.0.notes);
        let note = notes
            .iter_mut()
            .find(|n| n.run == run && n.is_about(&key.0, &key.1, &key.2));
        note.map(change).is_some()
    }

    fn drop_run(&self, run: u64) {
        self.forget_where(|n| n.run == run && n.stage != Stage::Playing);
    }

    /// Tell a server that was just reached what it hasn't heard of, the oldest first. Returns
    /// whether there was something.
    pub async fn catch_up(
        &self,
        jf: &JellyfinService,
        server_id: &str,
        session: &JellyfinSession,
    ) -> bool {
        let user_id = &session.user_id;
        let mut told = false;
        let mut tried = HashSet::new();
        loop {
            let note = {
                let mut notes = locked(&self.0.notes);
                let of_user = |n: &&mut Note| n.is_of(server_id, user_id);
                if notes
                    .iter_mut()
                    .filter(of_user)
                    .any(|n| n.stage != Stage::Waiting)
                {
                    // The server would take what is said about one title for the one that plays.
                    // Nor is it told twice at the same time.
                    return told;
                }
                let oldest = notes
                    .iter_mut()
                    .filter(of_user)
                    .filter(|n| !tried.contains(&n.run))
                    .min_by_key(|n| n.since());
                let Some(note) = oldest else {
                    return told;
                };
                note.note_end();
                note.stage = Stage::Telling;
                note.clone()
            };
            let (key, run) = (note.key(), note.run);
            tried.insert(run);
            // Also when this is given up halfway.
            let _waits = WaitsAgain(self, &key, run);
            match self.tell(jf, SignIn::of(session), note).await {
                Ok(Told::Later) => return told,
                Ok(Told::Now) => told = true,
                Ok(Told::Known) => {}
                Err(err) if is_unauthorized(&err) => return told,
                Err(err) if never_arrived(&err) => {
                    log::warn!("What was watched is sent later: {err:#}");
                    if err.downcast_ref::<HttpStatusError>().is_none() {
                        return told;
                    }
                    // The server is there, but has trouble with this title.
                    continue;
                }
                Err(err) => log::warn!("The server didn't take what was watched: {err:#}"),
            }
            self.drop_run(run);
            self.look(jf, SignIn::of(session), &key).await;
        }
    }

    /// Like [`Self::catch_up`], for someone who leaves and has to know what is still missing. When
    /// the server is being told already, it waits for that instead of returning at once.
    pub async fn catch_up_whole(
        &self,
        jf: &JellyfinService,
        server_id: &str,
        session: &JellyfinSession,
    ) {
        self.until_told(server_id, &session.user_id).await;
        self.catch_up(jf, server_id, session).await;
        // Someone else may have begun just before.
        self.until_told(server_id, &session.user_id).await;
    }

    async fn until_told(&self, server_id: &str, user_id: &str) {
        let is_telling = || {
            let notes = locked(&self.0.notes);
            notes
                .iter()
                .any(|n| n.is_of(server_id, user_id) && n.stage == Stage::Telling)
        };
        while is_telling() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn tell(
        &self,
        jf: &JellyfinService,
        session: SignIn<'_>,
        mut note: Note,
    ) -> anyhow::Result<Told> {
        let SignIn { url, user, token } = session;
        let key = note.key();
        let mut told = Told::Known;
        loop {
            let Some((there, way)) = read(jf, session, &note.item_id).await? else {
                log::info!("A title that was watched isn't on its server any more");
                self.0.gone.store(true, Ordering::Relaxed);
                return Ok(told);
            };
            let now = there.read_at.unwrap_or_else(now);
            let known = note.by_server_clock(now - self::now(), now);
            let verdict = judge(&known, &there);
            if matches!(verdict, Verdict::SendMark(_) | Verdict::SendLeft)
                && self.something_plays(&note)
            {
                return Ok(Told::Later);
            }
            match verdict {
                Verdict::Over => return Ok(told),
                Verdict::SendMark(mark) => {
                    if mark.watched {
                        let at = DateTime::from_timestamp(mark.at, 0);
                        jf.mark_played_at(url, user, &note.item_id, at, token)
                            .await?;
                    } else {
                        jf.mark_unplayed(url, user, &note.item_id, token).await?;
                    }
                    told = Told::Now;
                    if note.left.is_none() {
                        return Ok(told);
                    }
                    let Some((after, _)) = read(jf, session, &note.item_id).await? else {
                        return Ok(told);
                    };
                    (note.mark, note.base) = (None, Some(after));
                }
                Verdict::Marked { ours } => {
                    note.mark = None;
                    if ours {
                        note.base = Some(there);
                    }
                }
                Verdict::SendLeft => {
                    if let Some(left) = &known.left {
                        send_left(jf, session, &known, left, &there, way, now).await?;
                    }
                    return Ok(Told::Now);
                }
            }
            // The mark isn't sent a second time, whatever happens to the rest.
            let (mark, base) = (note.mark, note.base.clone());
            if !self.update(&key, note.run, |n| (n.mark, n.base) = (mark, base)) {
                return Ok(Told::Later);
            }
            self.save(&key);
        }
    }

    /// Keep how a downloaded title is on its server, now that the server has heard everything.
    async fn look(&self, jf: &JellyfinService, session: SignIn<'_>, (server, user, item): &Key) {
        if !self.0.cache.is_downloaded(server, user, item) {
            return;
        }
        match read(jf, session, item).await {
            Ok(Some((marks, _))) => {
                if let Err(err) = self.0.cache.note_marks((server, user, item), &marks) {
                    log::warn!("Couldn't note where a downloaded title is: {err:#}");
                }
            }
            Ok(None) => {}
            Err(err) => log::warn!("Couldn't ask where a downloaded title is: {err:#}"),
        }
    }

    fn something_plays(&self, but: &Note) -> bool {
        let notes = locked(&self.0.notes);
        notes.iter().any(|n| {
            n.is_of(&but.server_id, &but.user_id)
                && n.stage != Stage::Waiting
                && (n.run != but.run || n.stage == Stage::Playing)
        })
    }
}

fn take(notes: &mut Vec<Note>, server_id: &str, user_id: &str, item_id: &str) -> Option<Note> {
    let i = notes
        .iter()
        .position(|n| n.is_about(server_id, user_id, item_id))?;
    Some(notes.remove(i))
}

/// Lets a note wait for its server again, unless it is settled by then.
struct WaitsAgain<'a>(&'a Progress, &'a Key, u64);

impl Drop for WaitsAgain<'_> {
    fn drop(&mut self) {
        self.0.update(self.1, self.2, |n| {
            if n.stage == Stage::Telling {
                n.stage = Stage::Waiting;
            }
        });
    }
}

enum Told {
    Now,
    /// The server knows, or knows better.
    Known,
    /// Something began to play, or was done to the title.
    Later,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Way {
    Marks,
    /// Jellyfin before 10.9 can't be told a position, only that a playback stopped there.
    Stops,
}

fn has_status(err: &anyhow::Error, status: StatusCode) -> bool {
    err.downcast_ref::<HttpStatusError>()
        .is_some_and(|e| e.status == status)
}

/// What the server has about a title; `None` when it doesn't have the title.
async fn read(
    jf: &JellyfinService,
    session: SignIn<'_>,
    item_id: &str,
) -> anyhow::Result<Option<(ItemMarks, Way)>> {
    let SignIn { url, user, token } = session;
    match jf.item_marks(url, user, item_id, token).await {
        Ok(marks) => return Ok(Some((marks, Way::Marks))),
        Err(err)
            if has_status(&err, StatusCode::NOT_FOUND)
                || has_status(&err, StatusCode::FORBIDDEN) => {}
        Err(err) => return Err(err),
    }
    match jf.item_marks_of_item(url, user, item_id, token).await {
        Ok(marks) => Ok(Some((marks, Way::Stops))),
        Err(err) if has_status(&err, StatusCode::NOT_FOUND) => Ok(None),
        Err(err) => Err(err),
    }
}

async fn send_left(
    jf: &JellyfinService,
    session: SignIn<'_>,
    note: &Note,
    left: &Left,
    there: &ItemMarks,
    way: Way,
    now: i64,
) -> anyhow::Result<()> {
    let SignIn { url, user, token } = session;
    let stop = async || {
        let mut meta = PlaybackReportMeta::new(&note.item_id, left.source_id.clone());
        if let Some(session) = &left.play_session_id {
            meta.play_session_id = session.clone();
        }
        stopped_earlier(jf, url, token, &meta, left.position_secs).await
    };
    if left.was_reported() && now - left.at < SESSION_GONE_SECS {
        // Without this the server ends the playback itself a few minutes later, with the position
        // it heard last.
        stop().await?;
        return keep_point(jf, session, &note.item_id, left).await;
    }
    if way == Way::Marks {
        let date = DateTime::from_timestamp(left.at, 0)
            .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
        let mut marks = serde_json::json!({
            "PlaybackPositionTicks": left.resume_ticks(),
            "LastPlayedDate": date,
        });
        if left.seen_through() {
            marks["Played"] = true.into();
        }
        match jf
            .set_item_marks(url, user, &note.item_id, &marks, token)
            .await
        {
            Err(err) if has_status(&err, StatusCode::FORBIDDEN) => {}
            sent => return sent,
        }
    }
    // A stop is dated today, so it is only for a title nothing else happened to.
    let untouched = note.base.as_ref().is_none_or(|b| b.same_as(there));
    if untouched { stop().await } else { Ok(()) }
}

/// Set the point to go on from when the server dropped it for being so near the beginning.
async fn keep_point(
    jf: &JellyfinService,
    session: SignIn<'_>,
    item_id: &str,
    left: &Left,
) -> anyhow::Result<()> {
    if left.resume_ticks() == 0 {
        return Ok(());
    }
    let SignIn { url, user, token } = session;
    let Some((marks, Way::Marks)) = read(jf, session, item_id).await? else {
        return Ok(());
    };
    if marks.playback_position_ticks > 0 || (marks.played && !left.was_played) {
        // It has a place, or has just been seen to the end by the server's count.
        return Ok(());
    }
    jf.set_resume_position(url, user, item_id, left.resume_ticks(), token)
        .await
}

/// A playback, and where it is. When it is dropped without a stop, what was noted last counts.
pub struct Playing {
    progress: Progress,
    title: PlayedTitle,
    base: Option<ItemMarks>,
    run: u64,
    now: Mutex<PlayingNow>,
}

struct PlayingNow {
    session: Option<String>,
    begun: bool,
    duration_secs: f64,
    stopped: bool,
}

impl std::fmt::Debug for Playing {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Playing").field(&self.title.item_id).finish()
    }
}

impl Playing {
    fn key(&self) -> Key {
        let t = &self.title;
        (t.server_id.clone(), t.user_id.clone(), t.item_id.clone())
    }

    /// The player knows how long it is.
    pub fn set_duration(&self, secs: f64) {
        if secs.is_finite() && secs > 0.0 {
            locked(&self.now).duration_secs = secs;
        }
    }

    /// Playback goes on under another play session.
    pub(crate) fn rebind(&self, session: &str) {
        let mut now = locked(&self.now);
        if now.session.is_some() {
            now.session = Some(session.to_owned());
        }
    }

    /// The server knows that this began.
    pub(crate) fn begun(&self) {
        locked(&self.now).begun = true;
        let (progress, key) = (self.progress.clone(), self.key());
        let is_noted = progress.update(&key, self.run, |n| {
            if let Some(left) = &mut n.left {
                left.begun = true;
            }
        });
        if is_noted {
            crate::tokio_rt::runtime().spawn_blocking(move || progress.save(&key));
        }
    }

    /// Nobody is left to tell the server that this stopped.
    pub(crate) fn wait(&self) {
        drop(WaitsAgain(&self.progress, &self.key(), self.run));
    }

    /// It is at this position. Saved in the background, so a player can call it at any time.
    pub fn at(&self, position_secs: f64) {
        if !self.note(position_secs, Stage::Playing) {
            return;
        }
        let (progress, key) = (self.progress.clone(), self.key());
        crate::tokio_rt::runtime().spawn_blocking(move || progress.save(&key));
    }

    /// Like [`Self::at`], and saved when this returns: the app is about to end.
    pub fn at_last(&self, position_secs: f64) {
        if self.note(position_secs, Stage::Playing) {
            self.progress.save(&self.key());
        }
    }

    /// Playback is over. Saved when this returns.
    pub fn stop(&self, position_secs: f64) {
        let reported = locked(&self.now).session.is_some();
        // The reporter tells the server now, and says how it went.
        let stage = if reported {
            Stage::Telling
        } else {
            Stage::Waiting
        };
        if self.note(position_secs, stage) {
            self.progress.save(&self.key());
        }
    }

    fn note(&self, position_secs: f64, stage: Stage) -> bool {
        let mut mine = locked(&self.now);
        if mine.stopped {
            return false;
        }
        mine.stopped = stage != Stage::Playing;
        let left = Left {
            source_id: self.title.source_id.clone(),
            play_session_id: mine.session.clone(),
            begun: mine.begun,
            position_secs: position_secs.max(0.0),
            duration_secs: mine.duration_secs,
            was_played: self.title.was_played,
            at: now(),
        };
        let mut notes = locked(&self.progress.0.notes);
        let (server, user, item) = self.key();
        let known = take(&mut notes, &server, &user, &item);
        let mut note = known.unwrap_or_else(|| Note {
            base: self.base.clone(),
            ..Note::about(&server, &user, &item)
        });
        if note.run != self.run {
            note.note_end();
            if note.left.as_ref().is_some_and(Left::was_reported) && note.mark.is_none() {
                // What the server had then is partly from that playback.
                note.base = self.base.clone();
            }
        }
        note.left = Some(left);
        (note.stage, note.run) = (stage, self.run);
        notes.push(note);
        true
    }

    /// The server heard that this stopped, or it couldn't be told. Returns whether it is settled.
    pub(crate) async fn settle(
        &self,
        jf: &JellyfinService,
        server_url: &str,
        token: &str,
        heard: bool,
    ) -> bool {
        let key = self.key();
        let left = {
            let notes = locked(&self.progress.0.notes);
            let note = notes.iter().find(|n| n.run == self.run);
            note.and_then(|n| n.left.clone())
        };
        let Some(left) = left else {
            // Something else was done to the title since.
            return true;
        };
        let _waits = WaitsAgain(&self.progress, &key, self.run);
        let session = SignIn {
            url: server_url,
            user: &self.title.user_id,
            token,
        };
        let done = if heard {
            keep_point(jf, session, &self.title.item_id, &left).await
        } else {
            Err(anyhow::anyhow!("the stop didn't arrive"))
        };
        match done {
            Err(err) if !heard || never_arrived(&err) || is_unauthorized(&err) => {
                log::warn!("Where the title was left is sent later: {err:#}");
                // The server is looked at again soon, also after an error of its own.
                crate::http::note_network_trouble();
                false
            }
            done => {
                if let Err(err) = done {
                    log::warn!("The server didn't keep where the title was left: {err:#}");
                }
                self.progress.drop_run(self.run);
                self.progress.look(jf, session, &key).await;
                true
            }
        }
    }
}

impl Drop for Playing {
    fn drop(&mut self) {
        self.progress.update(&self.key(), self.run, |n| {
            if n.stage == Stage::Playing {
                n.stage = Stage::Waiting;
            }
        });
    }
}
