//! Where titles were left, kept on this device until their server has it. Android ends an app
//! without a word, a server can be out of reach, and Jellyfin forgets a title that was left in its
//! first 5 %, which is minutes of a film.

use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::LibraryStore;
use crate::cache::CacheManager;
use crate::jellyfin::{ItemMarks, JellyfinService, never_arrived};
use crate::library::{TICKS_PER_SECOND, ValidatedMember};
use crate::models::JellyfinSession;
use crate::reporter::{PlaybackReportMeta, stopped_earlier};

const KEY: &str = "unfinished_playbacks";
const KEPT: usize = 20;
const KEPT_SECS: i64 = 30 * 24 * 3600;
/// Less than this isn't worth coming back to, and neither is a video shorter than that.
const WORTH_KEEPING_SECS: f64 = 60.0;
const SHORT_VIDEO_SECS: f64 = 300.0;
/// Home doesn't wait longer than this for what was left earlier.
const CATCH_UP_LIMIT: Duration = Duration::from_secs(6);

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
    /// When playing it began, and when this was noted, in Unix seconds.
    pub began: i64,
    pub noted: i64,
    #[serde(skip)]
    pub stage: Stage,
}

impl Left {
    fn same_title(&self, other: &Self) -> bool {
        (&self.server_id, &self.user_id, &self.item_id)
            == (&other.server_id, &other.user_id, &other.item_id)
    }

    fn seen_through(&self) -> bool {
        self.duration_secs > SHORT_VIDEO_SECS && self.position_secs >= self.duration_secs * 0.90
    }

    /// Whether the server should still hear of this, going by what it has.
    fn is_news(&self, marks: &ItemMarks) -> bool {
        // Jellyfin notes when a title is begun. Some time after this one was, it was begun
        // elsewhere. The clocks can be a little apart.
        let leeway = ((self.noted - self.began) / 2).min(120);
        let begun_again = marks.last_begun().is_some_and(|at| at > self.began + leeway);
        let there = marks.playback_position_ticks as f64 / TICKS_PER_SECOND as f64;
        let known = (there - self.position_secs).abs() <= 15.0;
        !begun_again && !known && !(marks.played && self.seen_through())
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

    /// Whether `server_id` still has to hear of something.
    pub(super) fn waits_for(&self, server_id: &str) -> bool {
        let list = locked(&self.list);
        list.iter()
            .any(|l| l.stage == Stage::Waiting && l.server_id == server_id)
    }
}

impl LibraryStore {
    pub(super) fn note_left(&self, mut left: Left) {
        {
            let mut list = locked(&self.0.unfinished.list);
            if let Some(i) = list.iter().position(|l| l.same_title(&left)) {
                let known = &list[i];
                if known.stage == Stage::Playing {
                    left.began = known.began;
                } else if known.play_session_id == left.play_session_id {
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

    /// The server heard that `left` stopped, or it couldn't be told.
    pub(super) async fn finish_left(&self, left: Left, session: &JellyfinSession, heard: bool) {
        let done = if heard {
            keep_point(&self.0.jf, session, &left).await
        } else {
            Err(anyhow::anyhow!("the stop didn't arrive"))
        };
        match done {
            Err(err) if !heard || never_arrived(&err) => {
                log::warn!("Where the title was left is sent later: {err:#}");
                let mut list = locked(&self.0.unfinished.list);
                for l in list.iter_mut().filter(|l| is_over(l, &left)) {
                    l.stage = Stage::Waiting;
                }
            }
            done => {
                if let Err(err) = done {
                    log::warn!("The server didn't keep where the title was left: {err:#}");
                }
                self.drop_left(|l| is_over(l, &left));
            }
        }
    }

    /// Tell a server that was just reached what it hasn't heard of.
    pub(super) async fn catch_up(&self, member: &ValidatedMember) {
        let waiting: Vec<Left> = {
            let list = locked(&self.0.unfinished.list);
            let (server, user) = (&member.tag.server_id, &member.session.user_id);
            let mine = list
                .iter()
                .filter(|l| &l.server_id == server && &l.user_id == user);
            if mine.clone().any(|l| l.stage != Stage::Waiting) {
                // The server would take what is said about one title for the one that plays.
                return;
            }
            mine.cloned().collect()
        };
        if waiting.is_empty() {
            return;
        }
        let send = async {
            for left in waiting {
                match tell(&self.0.jf, &member.session, &left).await {
                    Err(err) if never_arrived(&err) => return,
                    Err(err) => log::warn!("The server didn't take where a title was left: {err:#}"),
                    Ok(()) => {}
                }
                self.drop_left(|l| is_over(l, &left));
            }
        };
        let _ = tokio::time::timeout(CATCH_UP_LIMIT, send).await;
    }
}

/// `l` is the note of `left`, and the title hasn't been started again.
fn is_over(l: &Left, left: &Left) -> bool {
    l.stage != Stage::Playing && l.same_title(left)
}

async fn tell(jf: &JellyfinService, session: &JellyfinSession, left: &Left) -> anyhow::Result<()> {
    let (url, user, token) = (&session.server_url, &session.user_id, &session.token);
    let marks = jf.item_marks(url, user, &left.item_id, token).await?;
    if !left.is_news(&marks) {
        return Ok(());
    }
    // Without this the server ends the playback itself a few minutes later, with the position it
    // heard last.
    let meta = PlaybackReportMeta {
        play_session_id: left.play_session_id.clone(),
        ..PlaybackReportMeta::new(&left.item_id, Some(left.source_id.clone()))
    };
    stopped_earlier(jf, url, token, &meta, left.position_secs).await?;
    keep_point(jf, session, left).await
}

/// Set the point to go on from when the server dropped it for being so near the beginning.
async fn keep_point(
    jf: &JellyfinService,
    session: &JellyfinSession,
    left: &Left,
) -> anyhow::Result<()> {
    if left.position_secs < WORTH_KEEPING_SECS
        || left.duration_secs < SHORT_VIDEO_SECS
        || left.seen_through()
    {
        return Ok(());
    }
    let (url, user, token) = (&session.server_url, &session.user_id, &session.token);
    let marks = jf.item_marks(url, user, &left.item_id, token).await?;
    if marks.playback_position_ticks > 0 {
        return Ok(());
    }
    let ticks = (left.position_secs * TICKS_PER_SECOND as f64) as i64;
    jf.set_resume_position(url, user, &left.item_id, ticks, token)
        .await
}
