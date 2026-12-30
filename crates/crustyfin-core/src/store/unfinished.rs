//! Where titles were left, kept on this device until their server has it. Android ends an app
//! without a word, a server can be out of reach, and Jellyfin forgets a title that was left in its
//! first 5 %, which is minutes of a film.

use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::LibraryStore;
use crate::cache::CacheManager;
use crate::jellyfin::{ItemMarks, JellyfinService, never_arrived};
use crate::library::TICKS_PER_SECOND;
use crate::models::JellyfinSession;
use crate::reporter::{PlaybackReportMeta, stopped_earlier};

const KEY: &str = "unfinished_playbacks";
const KEPT: usize = 20;
const KEPT_SECS: i64 = 30 * 24 * 3600;
/// Less than this isn't worth coming back to, and neither is a video shorter than that.
const WORTH_KEEPING_SECS: f64 = 60.0;
const SHORT_VIDEO_SECS: f64 = 300.0;
/// Home doesn't wait longer than this for what was left earlier. It arrives all the same.
pub(super) const CATCH_UP_WAIT: Duration = Duration::from_secs(3);
/// So far apart may the clocks of this device and a server be.
const CLOCKS_APART_SECS: i64 = 300;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Stage {
    Playing,
    /// Its server is being told.
    Stopping,
    /// Its server doesn't know yet. So it is with all that an earlier run of the app left here.
    #[default]
    Waiting,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(super) struct Left {
    pub server_id: String,
    pub user_id: String,
    pub item_id: String,
    pub source_id: String,
    pub play_session_id: String,
    pub position_secs: f64,
    pub duration_secs: f64,
    /// Whether it counted as watched when it was begun.
    #[serde(default)]
    pub was_played: bool,
    /// In Unix seconds.
    pub noted: i64,
    #[serde(skip)]
    pub stage: Stage,
}

impl Left {
    pub(super) fn is_about(&self, server_id: &str, user_id: &str, item_id: &str) -> bool {
        (&*self.server_id, &*self.user_id, &*self.item_id) == (server_id, user_id, item_id)
    }

    fn same_title(&self, other: &Self) -> bool {
        self.is_about(&other.server_id, &other.user_id, &other.item_id)
    }

    fn seen_through(&self) -> bool {
        self.duration_secs > SHORT_VIDEO_SECS && self.position_secs >= self.duration_secs * 0.90
    }

    /// Whether the server should still hear of this, going by what it has.
    fn is_news(&self, marks: &ItemMarks) -> bool {
        // Jellyfin 12 dates a title when it is begun and with each report after its first 5 %, older
        // versions only when it is begun. What was reported from here isn't later than the note.
        let played_since = marks
            .last_played()
            .is_some_and(|at| at > self.noted + CLOCKS_APART_SECS);
        // Marking a title as watched isn't dated.
        let marked_since = marks.played && !self.was_played;
        let there = marks.playback_position_ticks as f64 / TICKS_PER_SECOND as f64;
        let is_there = there >= self.position_secs - 15.0;
        let seen = marks.played && self.seen_through();
        !played_since && !marked_since && !is_there && !seen
    }
}

#[derive(Default)]
pub(super) struct Unfinished {
    list: Mutex<Vec<Left>>,
    /// Held while the list is saved, so that an older one never overwrites a newer one.
    saving: Mutex<()>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
impl Unfinished {
    pub(super) fn push_for_test(&self, server: &str, user: &str, item: &str) {
        locked(&self.list).push(Left {
            server_id: server.into(),
            user_id: user.into(),
            item_id: item.into(),
            source_id: String::new(),
            play_session_id: String::new(),
            position_secs: 900.0,
            duration_secs: 7200.0,
            was_played: false,
            noted: chrono::Utc::now().timestamp(),
            stage: Stage::Waiting,
        });
    }

    pub(super) fn count_for_test(&self) -> usize {
        locked(&self.list).len()
    }
}

impl Unfinished {
    pub(super) fn load(cache: &CacheManager) -> Self {
        let saved = cache.get_setting(KEY).ok().flatten();
        let mut list: Vec<Left> = saved
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        let oldest = chrono::Utc::now().timestamp() - KEPT_SECS;
        list.retain(|l| l.noted > oldest);
        Self {
            list: Mutex::new(list),
            saving: Mutex::default(),
        }
    }
}

impl LibraryStore {
    pub(super) fn note_left(&self, left: Left) {
        {
            let mut list = locked(&self.0.unfinished.list);
            if let Some(i) = list.iter().position(|l| l.same_title(&left)) {
                let known = &list[i];
                if known.stage != Stage::Playing && known.play_session_id == left.play_session_id {
                    // It has stopped.
                    return;
                }
                list.remove(i);
            }
            list.push(left);
            let extra = list.len().saturating_sub(KEPT);
            list.drain(..extra);
        }
        self.save_left();
    }

    /// The server knows, or doesn't have to.
    pub(super) fn drop_left(&self, which: impl Fn(&Left) -> bool) {
        let dropped = {
            let mut list = locked(&self.0.unfinished.list);
            let before = list.len();
            list.retain(|l| !which(l));
            list.len() < before
        };
        if dropped {
            self.save_left();
        }
    }

    fn save_left(&self) {
        let store = self.clone();
        crate::tokio_rt::runtime().spawn_blocking(move || {
            let Unfinished { list, saving } = &store.0.unfinished;
            let _turn = locked(saving);
            let list = serde_json::to_string(&*locked(list));
            let saved = list
                .map_err(anyhow::Error::from)
                .and_then(|list| store.0.cache.set_setting(KEY, &list));
            if let Err(err) = saved {
                log::warn!("Couldn't save where a title was left: {err:#}");
            }
        });
    }

    /// The server heard that `left` stopped, or it couldn't be told. Returns whether it is settled.
    pub(super) async fn finish_left(
        &self,
        left: Left,
        session: &JellyfinSession,
        heard: bool,
    ) -> bool {
        let done = if heard {
            keep_point(&self.0.jf, session, &left).await
        } else {
            Err(anyhow::anyhow!("the stop didn't arrive"))
        };
        match done {
            Err(err) if !heard || never_arrived(&err) => {
                log::warn!("Where the title was left is sent later: {err:#}");
                // The server is looked at again soon, also after an error of its own.
                crate::http::note_network_trouble();
                self.set_stage(&left, Stage::Waiting);
                false
            }
            done => {
                if let Err(err) = done {
                    log::warn!("The server didn't keep where the title was left: {err:#}");
                }
                self.drop_left(|l| is_over(l, &left));
                true
            }
        }
    }

    fn set_stage(&self, left: &Left, stage: Stage) {
        let mut list = locked(&self.0.unfinished.list);
        for l in list.iter_mut().filter(|l| is_over(l, left)) {
            l.stage = stage;
        }
    }

    /// Tell a server that was just reached what it hasn't heard of. Returns whether there was
    /// something.
    pub(super) async fn catch_up(&self, server_id: &str, session: &JellyfinSession) -> bool {
        let of_user = |l: &&Left| l.server_id == server_id && l.user_id == session.user_id;
        let mut told = false;
        loop {
            let left = {
                let mut list = locked(&self.0.unfinished.list);
                if list
                    .iter()
                    .filter(of_user)
                    .any(|l| l.stage != Stage::Waiting)
                {
                    // The server would take what is said about one title for the one that plays.
                    return told;
                }
                let Some(i) = list.iter().position(|l| of_user(&l)) else {
                    return told;
                };
                // Nor is it told twice at the same time.
                list[i].stage = Stage::Stopping;
                list[i].clone()
            };
            let plays = || {
                let list = locked(&self.0.unfinished.list);
                list.iter()
                    .filter(of_user)
                    .any(|l| l.stage != Stage::Waiting && !is_over(l, &left))
            };
            match tell(&self.0.jf, session, &left, plays).await {
                Ok(Told::Later) => {
                    self.set_stage(&left, Stage::Waiting);
                    return told;
                }
                Err(err) if never_arrived(&err) => {
                    self.set_stage(&left, Stage::Waiting);
                    return told;
                }
                Err(err) => log::warn!("The server didn't take where a title was left: {err:#}"),
                Ok(Told::Now) => told = true,
                Ok(Told::Known) => {}
            }
            self.drop_left(|l| is_over(l, &left));
        }
    }
}

/// `l` is the note of `left`, and the title hasn't been started again.
fn is_over(l: &Left, left: &Left) -> bool {
    l.stage != Stage::Playing && l.play_session_id == left.play_session_id && l.same_title(left)
}

enum Told {
    Now,
    /// The server knows better.
    Known,
    /// Something else began to play.
    Later,
}

async fn tell(
    jf: &JellyfinService,
    session: &JellyfinSession,
    left: &Left,
    plays: impl Fn() -> bool,
) -> anyhow::Result<Told> {
    let (url, user, token) = (&session.server_url, &session.user_id, &session.token);
    let marks = jf.item_marks(url, user, &left.item_id, token).await?;
    if !left.is_news(&marks) {
        return Ok(Told::Known);
    }
    if plays() {
        return Ok(Told::Later);
    }
    // Without this the server ends the playback itself a few minutes later, with the position it
    // heard last.
    let meta = PlaybackReportMeta {
        play_session_id: left.play_session_id.clone(),
        ..PlaybackReportMeta::new(&left.item_id, Some(left.source_id.clone()))
    };
    stopped_earlier(jf, url, token, &meta, left.position_secs).await?;
    keep_point(jf, session, left).await?;
    Ok(Told::Now)
}

/// Set the point to go on from when the server dropped it for being so near the beginning.
async fn keep_point(
    jf: &JellyfinService,
    session: &JellyfinSession,
    left: &Left,
) -> anyhow::Result<()> {
    if left.position_secs < WORTH_KEEPING_SECS
        || left.duration_secs <= SHORT_VIDEO_SECS
        || left.seen_through()
    {
        return Ok(());
    }
    let (url, user, token) = (&session.server_url, &session.user_id, &session.token);
    let marks = jf.item_marks(url, user, &left.item_id, token).await?;
    if marks.playback_position_ticks > 0 || (marks.played && !left.was_played) {
        // It has a place, or has just been seen to the end by the server's count.
        return Ok(());
    }
    let ticks = (left.position_secs * TICKS_PER_SECOND as f64) as i64;
    jf.set_resume_position(url, user, &left.item_id, ticks, token)
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_hears_only_what_it_doesnt_know_better() {
        const NOTED: i64 = 1_800_000_000;
        let news = |at: f64, was_played, played, there: i64, since: i64| {
            let left = Left {
                server_id: "s".into(),
                user_id: "u".into(),
                item_id: "i".into(),
                source_id: "i".into(),
                play_session_id: "p".into(),
                position_secs: at,
                duration_secs: 6000.0,
                was_played,
                noted: NOTED,
                stage: Stage::Waiting,
            };
            let date = chrono::DateTime::from_timestamp(NOTED + since, 0).unwrap();
            left.is_news(&ItemMarks {
                playback_position_ticks: there * TICKS_PER_SECOND,
                played,
                last_played_date: Some(date.to_rfc3339()),
            })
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
}
