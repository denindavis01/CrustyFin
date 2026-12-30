//! Films and episodes kept on this device, so that they play without their server.
//!
//! [`Downloads`] has the list and fetches one file at a time, as the server has it. It outlives
//! breaks of every kind: what was fetched stays, and it goes on by itself when it can. The apps
//! tell it who is signed in and whether the network may be used, and show what it says.
//!
//! Only `/Items/{id}/Download` is asked for the file. The server's owner decides there who may
//! download, and streaming the file instead would get around that.

mod files;
mod offline;
mod places;
mod records;
mod title;
mod transfer;

#[cfg(test)]
pub(crate) mod tests;

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, watch};

use crate::cache::CacheManager;
use crate::i18n::trf;
use crate::jellyfin::{HttpStatusError, JellyfinService, is_unauthorized, never_arrived};
use crate::library::linked_profile;
use crate::models::{FederatedItemRef, JellyfinSession, MediaItem, MediaSourceItem};
use files::Manifest;
use transfer::{End, Mark, Pace, Trouble};

pub use offline::{EpisodeAfter, LocalFiles, Next, missing_episode, season_of, seasons_of};
pub use title::{Extras, SavedSubtitle, SavedTitle};

pub(crate) const TABLES: [&str; 2] = [records::TABLES, places::TABLES];

/// Someone's profile on a server, by the ids this installation uses.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Account {
    /// The saved server's id, not the one Jellyfin has.
    pub server_id: String,
    pub user_id: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Movie,
    Episode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Queued,
    Running,
    /// Someone paused it.
    Paused,
    /// It goes on by itself once its [`Reason`] is gone.
    Waiting,
    /// It doesn't go on unless someone asks for it.
    Failed,
    Done,
}

/// Why a download waits or failed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// The server can't be reached, or is in trouble.
    Network,
    /// The server wants a new sign-in.
    SignIn,
    /// The drive it is on isn't there.
    DriveMissing,
    Space {
        needed: u64,
        free: u64,
    },
    /// The drive has room, but not for a file this large.
    FileTooLarge,
    /// The drive can't be written to.
    Drive,
    /// The server doesn't let this account download.
    NotAllowed,
    /// The server has it in a form that can't be downloaded, such as a Blu-ray folder.
    NotAFile,
    /// The server doesn't have it any more.
    Gone,
    /// The finished file is missing or isn't whole any more.
    Damaged,
    /// The server said something unexpected, with this HTTP status if any.
    Server {
        status: Option<u16>,
    },
}

/// One title on the list.
#[derive(Debug, Clone)]
pub struct Download {
    pub id: String,
    pub account: Account,
    pub item_id: String,
    pub source_id: String,
    pub kind: Kind,
    pub state: State,
    pub reason: Option<Reason>,
    pub title: SavedTitle,
    /// In Unix seconds.
    pub finished: Option<i64>,
    root: PathBuf,
    folder: String,
    file: String,
    mark: Mark,
    /// Changes when the file on the server does.
    source_tag: Option<String>,
    /// It takes another one's place once it is whole.
    pub is_update: bool,
    /// What its server has now, if not this file any more.
    pub changed: Option<Change>,
}

/// How a file on a server differs from the one that was downloaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    /// There is another file in its place.
    Newer,
    /// The server doesn't have it any more.
    Gone,
}

impl Download {
    /// The file's length, once it is known.
    pub fn size(&self) -> Option<u64> {
        let said = self.title.source.size.and_then(|n| u64::try_from(n).ok());
        self.mark.total.or(said)
    }

    /// How much of it is here.
    pub fn received(&self) -> u64 {
        self.mark.committed
    }

    pub fn folder(&self) -> PathBuf {
        self.root.join(&self.folder)
    }

    /// The video. It is there only when the download is [`State::Done`].
    pub fn media_file(&self) -> PathBuf {
        self.folder().join(&self.file)
    }

    /// One of the files [`SavedTitle`] names.
    pub fn file(&self, name: &str) -> PathBuf {
        self.folder().join(name)
    }

    /// The drive it is on isn't connected.
    pub fn is_away(&self) -> bool {
        !self.root.is_dir()
    }

    /// Whether the finished file is as it was left.
    fn check(&self) -> std::result::Result<(), Reason> {
        match std::fs::metadata(self.media_file()) {
            Ok(meta) if meta.is_file() && Some(meta.len()) == self.mark.total => Ok(()),
            _ if !self.root.is_dir() => Err(Reason::DriveMissing),
            _ => Err(Reason::Damaged),
        }
    }
}

/// Why a server refuses downloads, and who can change that.
pub fn not_allowed(server: &str) -> String {
    trf(
        "{} doesn't let your account download. Its administrator can allow it in the user's settings, with \"Allow media downloads\".",
        &[&server],
    )
}

/// What to download: `item` as shown, and the version of it.
#[derive(Debug, Clone)]
pub struct Wanted {
    pub account: Account,
    pub item: MediaItem,
    pub source: MediaSourceItem,
    /// Every copy of the title, this one too.
    pub copies: Vec<FederatedItemRef>,
}

/// Whether the network may be used now, which only the app can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Open,
    /// Downloads wait, for Wi-Fi for instance, or because the system stopped them.
    Closed,
}

/// Bytes that can be written at a path. `None` when the system doesn't say.
pub type FreeSpace = Arc<dyn Fn(&Path) -> Option<u64> + Send + Sync>;

/// So much stays free on the drive.
pub const RESERVE: u64 = 1024 * 1024 * 1024;
/// What the app calls its folder in one that someone chose.
const FOLDER: &str = "CrustyFin downloads";
/// No file on a FAT32 drive is longer.
const FAT32_LIMIT: u64 = u32::MAX as u64;

#[derive(Clone, Copy)]
struct Timing {
    pace: Pace,
    /// How long to wait after the first break, the second, and so on.
    retries: &'static [Duration],
    /// What doesn't end by itself is looked at this often.
    recheck: Duration,
    /// Whether the servers still have the same files is asked this often.
    look_every: Duration,
    /// The app hears of progress this often.
    tell_every: Duration,
}

impl Timing {
    const USUAL: Self = Self {
        pace: Pace {
            commit_every: 64 * 1024 * 1024,
            patience: Duration::from_secs(30),
        },
        retries: &[
            Duration::from_secs(5),
            Duration::from_secs(15),
            Duration::from_secs(60),
            Duration::from_secs(300),
        ],
        recheck: Duration::from_secs(60),
        look_every: Duration::from_secs(6 * 3600),
        tell_every: Duration::from_millis(500),
    };
}

/// The list of downloads, and what works through it.
#[derive(Clone)]
pub struct Downloads(Arc<Inner>);

struct Inner {
    cache: Arc<CacheManager>,
    jf: Arc<JellyfinService>,
    client: reqwest::Client,
    free: FreeSpace,
    timing: Timing,
    live: Mutex<Live>,
    /// There may be something to do.
    wake: Notify,
    /// The running download came to rest.
    rested: Notify,
    /// Counts changes to the list.
    changed: watch::Sender<u64>,
}

struct Live {
    /// Where new downloads go.
    root: PathBuf,
    /// Only their downloads run.
    accounts: Vec<Account>,
    gate: Gate,
    running: Option<Running>,
    /// Those that wait, and until when.
    waits: HashMap<String, Wait>,
    /// Those someone wants tried again, so that their server is asked whatever is known of them.
    insisted: HashSet<String>,
    /// When to ask each server next whether it still has the same files.
    looks: HashMap<Account, Instant>,
    /// Those that play, once for each player.
    playing: Vec<String>,
}

struct Running {
    id: String,
    received: u64,
    told: Instant,
    halt: watch::Sender<bool>,
}

struct Wait {
    /// Breaks in a row without anything received.
    breaks: usize,
    until: Instant,
}

/// Why a run ended before the file was whole.
enum Stop {
    Halted,
    Wait(Reason),
    /// The connection broke, after something had arrived or not.
    Broke {
        got_some: bool,
    },
    Fail(Reason),
}

impl Downloads {
    /// Downloads kept in `root`, a folder of the app's own that is made if need be. Nothing is
    /// fetched until [`Self::set_accounts`] says for whom.
    pub fn open(cache: Arc<CacheManager>, root: PathBuf, free: FreeSpace) -> Result<Self> {
        Self::open_with(cache, root, free, Timing::USUAL)
    }

    fn open_with(
        cache: Arc<CacheManager>,
        root: PathBuf,
        free: FreeSpace,
        timing: Timing,
    ) -> Result<Self> {
        // Files whose records are gone at the next launch would only fill the drive.
        anyhow::ensure!(
            cache.is_persistent(),
            "the database is a temporary one, so nothing can be downloaded"
        );
        files::make_private(&root).context("Couldn't make the folder for downloads")?;
        cache.requeue_running_downloads()?;
        if !cache.has_downloads()? {
            adopt(&cache, &root);
        }
        let downloads = Self(Arc::new(Inner {
            cache,
            jf: Arc::new(JellyfinService::new()),
            client: crate::http::build_api_client(None),
            free,
            timing,
            live: Mutex::new(Live {
                root,
                accounts: Vec::new(),
                gate: Gate::Open,
                running: None,
                waits: HashMap::new(),
                insisted: HashSet::new(),
                looks: HashMap::new(),
                playing: Vec::new(),
            }),
            wake: Notify::new(),
            rested: Notify::new(),
            changed: watch::Sender::new(0),
        }));
        let worker = Arc::downgrade(&downloads.0);
        crate::tokio_rt::runtime().spawn(async move {
            // The list can go away while there is nothing to do.
            while let Some(inner) = worker.upgrade() {
                Self(inner).work_once().await;
            }
        });
        Ok(downloads)
    }

    /// Counts up whenever the list or a download's progress changed.
    pub fn changes(&self) -> watch::Receiver<u64> {
        self.0.changed.subscribe()
    }

    /// `account`'s downloads, in the order they are fetched.
    pub fn list(&self, account: &Account) -> Vec<Download> {
        let mut all = self.all();
        all.retain(|d| d.account == *account);
        all
    }

    /// Everyone's downloads from a saved server.
    pub fn of_server(&self, server_id: &str) -> Vec<Download> {
        let mut all = self.all();
        all.retain(|d| d.account.server_id == server_id);
        all
    }

    pub fn get(&self, id: &str) -> Option<Download> {
        let found = self.0.cache.download(id);
        let mut found = found
            .inspect_err(|err| log::warn!("A download can't be read: {err:#}"))
            .ok()??;
        self.live().show_progress(&mut found);
        Some(found)
    }

    /// The finished download of a version of a title, when its file is really there.
    pub fn playable(&self, account: &Account, source_id: &str) -> Option<Download> {
        let found = self
            .list(account)
            .into_iter()
            .find(|d| d.source_id == source_id && d.state == State::Done)?;
        self.is_there(&found).then_some(found)
    }

    /// Whether a finished download can be played. One whose file was changed or deleted is
    /// marked so.
    fn is_there(&self, download: &Download) -> bool {
        let checked = download.check();
        if checked == Err(Reason::Damaged) {
            let damaged = Some(Reason::Damaged);
            self.change(&download.id, &[State::Done], State::Failed, damaged);
        }
        checked.is_ok()
    }

    /// Only these profiles' downloads run from now on. Call it again after a new sign-in.
    pub fn set_accounts(&self, accounts: Vec<Account>) {
        {
            let mut live = self.live();
            live.accounts = accounts;
            live.waits.clear();
            let running = live.running.as_ref().map(|r| r.id.clone());
            if let Some(id) = running
                && let Ok(Some(d)) = self.0.cache.download(&id)
                && !live.accounts.contains(&d.account)
            {
                live.halt();
            }
        }
        self.0.wake.notify_one();
        self.tell();
    }

    pub fn set_gate(&self, gate: Gate) {
        {
            let mut live = self.live();
            live.gate = gate;
            match gate {
                Gate::Open => live.waits.clear(),
                Gate::Closed => live.halt(),
            }
        }
        self.0.wake.notify_one();
        self.tell();
    }

    pub fn gate(&self) -> Gate {
        self.live().gate
    }

    /// Try again now what waits, for instance because the network is back.
    pub fn try_again_now(&self) {
        self.live().waits.clear();
        self.0.wake.notify_one();
    }

    /// Where new downloads go from now on. The folder has to exist: a drive that isn't there must
    /// not turn into a folder on another one.
    pub fn set_root(&self, root: PathBuf) -> Result<()> {
        anyhow::ensure!(root.is_dir(), "the folder for downloads doesn't exist");
        self.live().root = root;
        self.tell();
        Ok(())
    }

    /// Keep new downloads in a folder of their own inside `chosen`. The others stay where they
    /// are. Returns that folder, for [`Self::set_root`] at the next start.
    pub fn keep_in(&self, chosen: &Path) -> Result<PathBuf> {
        anyhow::ensure!(chosen.is_dir(), "the folder doesn't exist");
        let is_own = chosen.file_name().is_some_and(|name| name == FOLDER);
        let root = if is_own {
            chosen.to_owned()
        } else {
            chosen.join(FOLDER)
        };
        files::make_private(&root)?;
        self.keep_right_in(root.clone())?;
        Ok(root)
    }

    /// Keep new downloads in `root` itself, if it can be written to. Better said now than at the
    /// first download.
    pub fn keep_right_in(&self, root: PathBuf) -> Result<()> {
        files::try_writing(&root)?;
        self.set_root(root)
    }

    /// Put titles at the end of the queue. Those that are on the list already stay as they are.
    /// Returns how many were added.
    pub fn add(&self, wanted: Vec<Wanted>) -> Result<usize> {
        let root = self.live().root.clone();
        let mut added = 0;
        for wanted in wanted {
            let kind = if wanted.item.series_id.is_some() {
                Kind::Episode
            } else {
                Kind::Movie
            };
            let id = new_id();
            let download = Download {
                folder: files::folder_name(&wanted.item, &id),
                file: files::media_name(&wanted.item, &wanted.source),
                id,
                account: wanted.account,
                item_id: wanted.item.id.clone(),
                source_id: wanted.source.id.clone(),
                kind,
                state: State::Queued,
                reason: None,
                title: SavedTitle {
                    copies: wanted.copies,
                    ..SavedTitle::of(wanted.item, wanted.source)
                },
                finished: None,
                root: root.clone(),
                mark: Mark::default(),
                source_tag: None,
                is_update: false,
                changed: None,
            };
            added += usize::from(self.0.cache.add_download(&download)?);
        }
        self.0.wake.notify_one();
        self.tell();
        Ok(added)
    }

    /// Fetch the file that its server has now instead of a finished download. What is here plays
    /// until the new one is whole.
    pub fn update(&self, id: &str) -> Result<bool> {
        let Some(mut old) = self.0.cache.download(id)? else {
            return Ok(false);
        };
        // The new file has another one.
        old.title.source.size = None;
        let new = new_id();
        let root = self.live().root.clone();
        let added = self.0.cache.add_download(&Download {
            folder: files::folder_name(&old.title.item, &new),
            id: new,
            state: State::Queued,
            reason: None,
            title: SavedTitle {
                extras: None,
                ..old.title
            },
            finished: None,
            mark: Mark::default(),
            source_tag: None,
            is_update: true,
            changed: None,
            // Where the old one is may be full by now, or gone.
            root,
            ..old
        })?;
        self.0.wake.notify_one();
        self.tell();
        Ok(added)
    }

    /// Keep a download's files, also when a newer one comes, for as long as the answer lives.
    pub fn hold(&self, id: &str) -> Held {
        self.live().playing.push(id.to_owned());
        Held(self.clone(), id.to_owned())
    }

    pub fn is_held(&self, id: &str) -> bool {
        self.live().playing.iter().any(|p| p == id)
    }

    pub fn pause(&self, id: &str) {
        self.change(
            id,
            &[State::Running, State::Queued, State::Waiting],
            State::Paused,
            None,
        );
        self.live().halt_if(id);
    }

    /// Go on with a paused download, or try a failed one again.
    pub fn resume(&self, id: &str) {
        {
            let mut live = self.live();
            live.waits.remove(id);
            live.insisted.insert(id.to_owned());
        }
        let from = [State::Paused, State::Failed, State::Waiting];
        self.change(id, &from, State::Queued, None);
        self.0.wake.notify_one();
    }

    /// Take a download off the list, with all its files.
    pub async fn remove(&self, id: &str) -> Result<()> {
        // It isn't picked again meanwhile.
        self.pause(id);
        self.at_rest(id).await;
        let Some(download) = self.0.cache.download(id)? else {
            return Ok(());
        };
        let deleted = tokio::task::spawn_blocking(move || delete_files(&download)).await?;
        deleted.context("Couldn't delete the files")?;
        self.0.cache.delete_download(id)?;
        self.0.cache.drop_old_places()?;
        {
            let mut live = self.live();
            live.waits.remove(id);
            live.insisted.remove(id);
        }
        self.tell();
        Ok(())
    }

    /// Take several off the list, for someone who signs out and keeps nothing. What can't be
    /// deleted stays on the list, and the first failure is returned.
    pub async fn remove_all(&self, ids: Vec<String>) -> Result<()> {
        // None of them starts while the ones before it are deleted.
        ids.iter().for_each(|id| self.pause(id));
        let mut result = Ok(());
        for id in ids {
            let removed = self.remove(&id).await;
            result = result.and(removed);
        }
        result
    }

    /// Stop, keeping what was fetched, before the app ends.
    pub async fn close(&self) {
        self.set_gate(Gate::Closed);
        let running = self.live().running.as_ref().map(|r| r.id.clone());
        if let Some(id) = running {
            self.at_rest(&id).await;
        }
    }

    fn all(&self) -> Vec<Download> {
        let all = self.0.cache.all_downloads();
        let mut all = all
            .inspect_err(|err| log::warn!("The downloads can't be read: {err:#}"))
            .unwrap_or_default();
        let updates = all.iter().filter(|d| d.is_update);
        let updates: Vec<_> = updates
            .map(|d| (d.account.clone(), d.source_id.clone()))
            .collect();
        let live = self.live();
        for d in &mut all {
            live.show_progress(d);
            // It is on its way.
            if updates
                .iter()
                .any(|(a, s)| *a == d.account && *s == d.source_id)
            {
                d.changed = None;
            }
        }
        all
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.0.live.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn tell(&self) {
        self.0.changed.send_modify(|n| *n = n.wrapping_add(1));
    }

    fn change(&self, id: &str, from: &[State], to: State, reason: Option<Reason>) -> bool {
        let changed = self.0.cache.set_download_state(id, from, to, reason);
        let changed = changed
            .inspect_err(|err| log::warn!("A download's state isn't saved: {err:#}"))
            .unwrap_or(false);
        if changed {
            self.tell();
        }
        changed
    }

    /// Wait until `id` doesn't run any more.
    async fn at_rest(&self, id: &str) {
        loop {
            let rested = self.0.rested.notified();
            if self.live().running.as_ref().is_none_or(|r| r.id != id) {
                return;
            }
            rested.await;
        }
    }

    /// Delete what newer files took the place of, unless it plays or its drive is away.
    async fn clear_replaced(&self) {
        let replaced = self.0.cache.replaced_downloads().unwrap_or_default();
        for old in replaced {
            if old.is_away() || self.is_held(&old.id) {
                continue;
            }
            let id = old.id.clone();
            let deleted = tokio::task::spawn_blocking(move || delete_files(&old)).await;
            match deleted.map_err(io::Error::other).and_then(|d| d) {
                Ok(()) => {
                    let forgotten = self.0.cache.delete_download(&id);
                    let _ = forgotten.inspect_err(|err| log::warn!("It is still noted: {err:#}"));
                }
                Err(err) => log::info!("A replaced download is deleted later: {err}"),
            }
        }
    }

    /// Whose finished downloads are to be compared with their server now.
    fn next_look(&self) -> Option<Account> {
        let now = Instant::now();
        let due = {
            let live = self.live();
            if live.gate == Gate::Closed {
                return None;
            }
            let due = |a: &&Account| live.looks.get(a).is_none_or(|at| *at <= now);
            live.accounts
                .iter()
                .filter(due)
                .cloned()
                .collect::<Vec<_>>()
        };
        due.into_iter()
            .find(|a| self.list(a).iter().any(|d| d.state == State::Done))
    }

    /// See whether `account`'s server still has the files that were downloaded.
    async fn look(&self, account: &Account) {
        let news = match self.compare(account).await {
            Ok(news) => news,
            Err(()) => {
                let again = Instant::now() + self.0.timing.look_every / 24;
                self.live().looks.insert(account.clone(), again);
                return;
            }
        };
        let again = Instant::now() + self.0.timing.look_every;
        self.live().looks.insert(account.clone(), again);
        if news {
            self.tell();
        }
    }

    async fn compare(&self, account: &Account) -> std::result::Result<bool, ()> {
        let (session, _) = self.connect(account).await.map_err(|_| ())?;
        let done = self.list(account).into_iter();
        let done: Vec<_> = done.filter(|d| d.state == State::Done).collect();
        let mut news = false;
        for some in done.chunks(50) {
            let mut ids: Vec<_> = some.iter().map(|d| d.item_id.clone()).collect();
            ids.sort_unstable();
            ids.dedup();
            let (url, token) = (&session.server_url, &session.token);
            let found = self.0.jf.items_by_id(url, &session.user_id, &ids, token);
            let found = found
                .await
                .map_err(|err| log::info!("The downloads aren't compared now: {err:#}"))?;
            for d in some {
                // One that was found again after the database was lost has nothing to compare.
                let Some(tag) = &d.source_tag else {
                    continue;
                };
                let item = found.iter().find(|i| i["Id"].as_str() == Some(&d.item_id));
                let there = item.map(|i| title::tag_of(i, &d.source_id));
                let changed = match there.flatten() {
                    None => Some(Change::Gone),
                    Some(there) => (there != *tag).then_some(Change::Newer),
                };
                let noted = self.0.cache.note_change(&d.id, changed);
                news |= noted.map_err(|err| log::warn!("A change isn't noted: {err:#}"))?;
            }
        }
        Ok(news)
    }

    /// Run the next download, or wait until there may be one.
    async fn work_once(self) {
        let Some((download, mut halt)) = self.take_next() else {
            self.clear_replaced().await;
            if let Some(account) = self.next_look() {
                // A download that is asked for meanwhile doesn't wait for this.
                tokio::select! {
                    biased;
                    _ = self.0.wake.notified() => {}
                    _ = self.look(&account) => {}
                }
                return;
            }
            let next = self.live().waits.values().map(|w| w.until).min();
            let pause = next.map_or(self.0.timing.recheck, |at| {
                at.saturating_duration_since(Instant::now())
            });
            // Never a busy loop, whatever the clock says.
            let pause = pause.clamp(Duration::from_millis(5), self.0.timing.recheck);
            let _ = tokio::time::timeout(pause, self.0.wake.notified()).await;
            return;
        };
        let id = download.id.clone();
        // A panic costs this download, not all of them.
        let run = {
            let this = self.clone();
            tokio::spawn(async move { this.run(download, &mut halt).await })
        };
        let end = run.await.unwrap_or_else(|err| {
            log::error!("A download broke down: {err}");
            Err(Stop::Fail(Reason::Server { status: None }))
        });
        self.settle(&id, end);
    }

    /// The first download that can run, marked as running.
    fn take_next(&self) -> Option<(Download, watch::Receiver<bool>)> {
        let all = self.0.cache.all_downloads();
        let all = all
            .inspect_err(|err| log::warn!("The downloads can't be read: {err:#}"))
            .ok()?;
        let mut live = self.live();
        if live.gate == Gate::Closed {
            return None;
        }
        let now = Instant::now();
        let next = all.into_iter().find(|d| {
            live.accounts.contains(&d.account)
                && match d.state {
                    State::Queued => true,
                    State::Waiting => live.waits.get(&d.id).is_none_or(|w| w.until <= now),
                    _ => false,
                }
        })?;
        // It may have been paused since the list was read.
        if !self.change(
            &next.id,
            &[State::Queued, State::Waiting],
            State::Running,
            None,
        ) {
            // Look again: another one may be able to run.
            self.0.wake.notify_one();
            return None;
        }
        let (halt, halted) = watch::channel(false);
        live.running = Some(Running {
            id: next.id.clone(),
            received: next.mark.committed,
            told: now,
            halt,
        });
        Some((next, halted))
    }

    fn settle(&self, id: &str, end: std::result::Result<(), Stop>) {
        let running = [State::Running];
        let mut wait = None;
        match end {
            Ok(()) => log::info!("Download {id} is complete"),
            // Whoever stopped it may have said what comes next. Otherwise it goes on later.
            Err(Stop::Halted) => {
                self.change(id, &running, State::Queued, None);
            }
            Err(Stop::Broke { got_some }) => {
                let known = self.live().waits.get(id).map_or(0, |w| w.breaks);
                let breaks = if got_some { 0 } else { known };
                let retries = self.0.timing.retries;
                let pause = retries[breaks.min(retries.len() - 1)];
                wait = Some((breaks + 1, pause));
                self.change(id, &running, State::Waiting, Some(Reason::Network));
            }
            Err(Stop::Wait(reason)) => {
                log::warn!("Download {id} waits: {reason:?}");
                wait = Some((0, self.0.timing.recheck));
                self.change(id, &running, State::Waiting, Some(reason));
            }
            Err(Stop::Fail(reason)) => {
                log::warn!("Download {id} failed: {reason:?}");
                self.change(id, &running, State::Failed, Some(reason));
            }
        }
        {
            let mut live = self.live();
            live.running = None;
            match wait {
                Some((breaks, pause)) => {
                    let until = Instant::now() + pause;
                    live.waits.insert(id.to_owned(), Wait { breaks, until });
                }
                None => {
                    live.waits.remove(id);
                }
            }
        }
        self.0.rested.notify_waiters();
        self.tell();
    }

    async fn run(
        &self,
        mut download: Download,
        halt: &mut watch::Receiver<bool>,
    ) -> std::result::Result<(), Stop> {
        let mut stop = halt.clone();
        let (session, jellyfin_id) = tokio::select! {
            _ = transfer::halted(&mut stop) => return Err(Stop::Halted),
            ready = self.prepare(&mut download) => ready?,
        };
        let media = download.media_file();
        let part = files::part_of(&media);
        let is_whole = download.mark.total == Some(download.mark.committed);
        if is_whole && !part.exists() && download.check().is_ok() {
            // The app was ended between naming the file and noting that it is finished.
            std::fs::rename(&media, &part).map_err(|err| disk_trouble(&err, &download.root))?;
        }
        let url = media_url(&session.server_url, &download.source_id);
        let (root, free) = (download.root.clone(), self.0.free.clone());
        let id = download.id.clone();
        let request = transfer::Request {
            client: &self.0.client,
            url: &url,
            headers: JellyfinService::auth_headers(&session.server_url, Some(&session.token)),
            part: &part,
            pace: self.0.timing.pace,
            free: &move || free(&root).map(|n| n.saturating_sub(RESERVE)),
            expected: download
                .title
                .source
                .size
                .and_then(|n| u64::try_from(n).ok()),
            note: &|mark| self.0.cache.note_download(&id, mark),
            progress: &|received| self.progress(received),
        };
        let start = download.mark.clone();
        let mark = match transfer::fetch(request, start, halt).await {
            Ok(End::Done(mark)) => mark,
            Ok(End::Halted) => return Err(Stop::Halted),
            Err(trouble) => return Err(self.explain(trouble, &download)),
        };
        if mark.committed == 0 {
            return Err(Stop::Fail(Reason::Server { status: None }));
        }
        download.mark = mark;
        self.complete(download, &part, jellyfin_id).await
    }

    /// Give the whole file its name and note that it is finished.
    async fn complete(
        &self,
        download: Download,
        part: &Path,
        jellyfin_id: String,
    ) -> std::result::Result<(), Stop> {
        let finished = chrono::Utc::now().timestamp();
        let manifest = Manifest {
            version: 1,
            id: download.id.clone(),
            jellyfin_id,
            user_id: download.account.user_id.clone(),
            item_id: download.item_id.clone(),
            source_id: download.source_id.clone(),
            kind: download.kind,
            file: download.file.clone(),
            size: download.mark.committed,
            finished,
            title: download.title.clone(),
        };
        let (folder, media, from) = (download.folder(), download.media_file(), part.to_owned());
        let named = tokio::task::spawn_blocking(move || {
            files::write_manifest(&folder, &manifest)?;
            std::fs::rename(from, media)
        });
        let named = named.await.map_err(io::Error::other).and_then(|done| done);
        named.map_err(|err| disk_trouble(&err, &download.root))?;
        // A pause that came this late changes nothing: the file is here.
        let noted = self.0.cache.finish_download(&download.id, finished);
        noted.map_err(|err| {
            log::warn!("A finished download isn't noted: {err:#}");
            Stop::Wait(Reason::Drive)
        })?;
        Ok(())
    }

    fn explain(&self, trouble: Trouble, download: &Download) -> Stop {
        match trouble {
            Trouble::Network(what, got_some) => {
                log::warn!("Download {} broke off: {what}", download.id);
                crate::http::note_network_trouble();
                Stop::Broke { got_some }
            }
            Trouble::Status(status) => refused(status.as_u16()),
            Trouble::Space { needed, free } => Stop::Wait(Reason::Space { needed, free }),
            Trouble::Nonsense(what) => {
                log::warn!("Download {} can't go on: {what}", download.id);
                Stop::Fail(Reason::Server { status: None })
            }
            Trouble::Disk(err) => {
                let free = (self.0.free)(&download.root).map(|n| n.saturating_sub(RESERVE));
                let size = download.size().unwrap_or(0);
                // Windows calls a FAT32 drive full when a file gets too long for it.
                let full = err.kind() == io::ErrorKind::StorageFull;
                if full && size > FAT32_LIMIT && free.is_some_and(|free| free >= size) {
                    return Stop::Fail(Reason::FileTooLarge);
                }
                if full {
                    let received = std::fs::metadata(files::part_of(&download.media_file()));
                    let received = received.map_or(0, |meta| meta.len());
                    return Stop::Wait(Reason::Space {
                        needed: size.saturating_sub(received),
                        free: free.unwrap_or(0),
                    });
                }
                disk_trouble(&err, &download.root)
            }
        }
    }

    fn progress(&self, received: u64) {
        let mut live = self.live();
        let Some(running) = live.running.as_mut() else {
            return;
        };
        running.received = received;
        if running.told.elapsed() >= self.0.timing.tell_every {
            running.told = Instant::now();
            drop(live);
            self.tell();
        }
    }

    /// Reach the server, bring what is saved about the title up to date and fetch what goes with
    /// the video. Returns the session to use and the server's own id.
    async fn prepare(
        &self,
        download: &mut Download,
    ) -> std::result::Result<(JellyfinSession, String), Stop> {
        if !download.root.is_dir() {
            return Err(Stop::Wait(Reason::DriveMissing));
        }
        // Before the server is asked for something that can't be kept.
        files::try_writing(&download.root).map_err(|err| disk_trouble(&err, &download.root))?;
        // Nor again and again for something that doesn't fit: it notes each time that someone
        // downloads. What is known of the size can be old, so whoever insists gets it asked.
        let insists = self.live().insisted.remove(&download.id);
        let free = (self.0.free)(&download.root).map(|n| n.saturating_sub(RESERVE));
        if let (false, Some(size), Some(free)) = (insists, download.size(), free) {
            let needed = size.saturating_sub(download.received());
            if free < needed {
                return Err(Stop::Wait(Reason::Space { needed, free }));
            }
        }
        let (session, jellyfin_id) = self.connect(&download.account).await?;
        self.describe(download, &session).await?;
        Ok((session, jellyfin_id))
    }

    /// Find the address where the server answers as itself, and check the sign-in. The token
    /// goes nowhere else.
    async fn connect(
        &self,
        account: &Account,
    ) -> std::result::Result<(JellyfinSession, String), Stop> {
        let cache = &self.0.cache;
        let saved = || -> Result<_> {
            let servers = cache.get_saved_servers()?;
            let chosen = crate::store::accounts::chosen_addresses(cache, &servers);
            let server = servers.into_iter().find(|s| s.id == account.server_id);
            let Some(server) = server else {
                return Ok(None);
            };
            let profiles = cache.get_saved_profiles()?;
            let profile = linked_profile(&profiles, &server, &account.user_id).cloned();
            let id = cache.jellyfin_id(&server)?;
            let (local, remote) = server.normalized_endpoints();
            let chosen = chosen.get(&server.id).filter(|chosen| {
                let mut both = [&local, &remote].into_iter().flatten();
                both.any(|a| crate::normalizer::server_urls_equal(a, chosen))
            });
            let addresses = match chosen {
                Some(chosen) => (None, Some(chosen.clone())),
                None => (local, remote),
            };
            Ok(profile.zip(id).map(|(p, id)| (p, id, addresses)))
        };
        let found = saved().map_err(|err| {
            log::warn!("The sign-in for a download can't be read: {err:#}");
            Stop::Wait(Reason::SignIn)
        })?;
        let Some((mut session, id, (local, remote))) = found else {
            return Err(Stop::Wait(Reason::SignIn));
        };
        let jf = &self.0.jf;
        let endpoint = jf
            .resolve_verified_endpoint(local.as_deref(), remote.as_deref(), Some(&id))
            .await
            .map_err(|_| Stop::Broke { got_some: false })?;
        session.server_url = endpoint.url;
        let user = jf
            .validate_session(&session.server_url, &session.token)
            .await
            .map_err(|_| Stop::Broke { got_some: false })?;
        match user {
            None => Err(Stop::Wait(Reason::SignIn)),
            Some(user) if user.can_download() == Some(false) => Err(Stop::Fail(Reason::NotAllowed)),
            Some(_) => Ok((session, id)),
        }
    }

    /// Ask what the server has now. When that isn't the file that was begun, begin again.
    async fn describe(
        &self,
        download: &mut Download,
        session: &JellyfinSession,
    ) -> std::result::Result<(), Stop> {
        let (url, token) = (&session.server_url, &session.token);
        let raw = self
            .0
            .jf
            .get_item_details(url, &session.user_id, &download.item_id, token)
            .await
            .map_err(|err| server_trouble(&err))?;
        let found = title::found(&raw, url, &download.source_id).map_err(Stop::Fail)?;
        let same = download.source_tag.as_ref() == Some(&found.tag);
        if same && download.title.extras.is_some() {
            return Ok(());
        }
        let keeps = download.mark.committed == 0 || same;
        if !keeps {
            log::info!("Download {} begins again: its file changed", download.id);
            download.mark = Mark::default();
            let noted = self.0.cache.note_download(&download.id, &download.mark);
            noted.map_err(database_trouble)?;
            self.progress(0);
        }
        let folder = download.folder();
        let made = files::make_private(&folder);
        made.map_err(|err| disk_trouble(&err, &download.root))?;
        // Its name has the old file's ending. The part has nothing in it that counts.
        let old = files::part_of(&download.media_file());
        download.file = files::media_name(&found.item, &found.source);
        if download.mark.committed == 0 {
            let _ = std::fs::remove_file(old);
        }
        let root = download.root.clone();
        let saved = title::fetch(&self.0.jf, session, found, &folder).await;
        let (title, tag, marks) = saved.map_err(|err| match err {
            title::Trouble::Server(err) => server_trouble(&err),
            title::Trouble::Disk(err) => disk_trouble(&err, &root),
        })?;
        let copies = std::mem::take(&mut download.title.copies);
        download.title = SavedTitle { copies, ..title };
        download.source_tag = Some(tag);
        let noted = self.0.cache.describe_download(download);
        noted.map_err(database_trouble)?;
        let account = &download.account;
        let title = (&*account.server_id, &*account.user_id, &*download.item_id);
        let noted = self.0.cache.note_marks(title, &marks);
        noted.map(|_| ()).map_err(database_trouble)
    }
}

/// A download that plays.
pub struct Held(Downloads, String);

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.1)
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut live = self.0.live();
        if let Some(at) = live.playing.iter().position(|p| *p == self.1) {
            live.playing.swap_remove(at);
        }
    }
}

impl Live {
    fn halt(&self) {
        if let Some(running) = &self.running {
            running.halt.send_replace(true);
        }
    }

    fn halt_if(&self, id: &str) {
        if self.running.as_ref().is_some_and(|r| r.id == id) {
            self.halt();
        }
    }

    fn show_progress(&self, download: &mut Download) {
        if let Some(running) = self.running.as_ref().filter(|r| r.id == download.id)
            && download.state == State::Running
        {
            download.mark.committed = running.received;
        }
    }
}

/// Unique on this device, also across launches.
fn new_id() -> String {
    let id = crate::reporter::new_play_session_id();
    id.strip_prefix("cf-").unwrap_or(&id).to_owned()
}

fn media_url(server_url: &str, source_id: &str) -> String {
    // Each version of a title is an item of its own to the server, with the version's id.
    format!(
        "{}/Items/{}/Download",
        crate::normalizer::normalize_server_url(server_url),
        crate::normalizer::encode_path_segment(source_id)
    )
}

/// What an HTTP status means for a download.
fn refused(status: u16) -> Stop {
    match status {
        401 => Stop::Wait(Reason::SignIn),
        403 => Stop::Fail(Reason::NotAllowed),
        404 | 410 => Stop::Fail(Reason::Gone),
        // What Jellyfin says of a title that isn't one file.
        400 => Stop::Fail(Reason::NotAFile),
        status if crate::http::is_transient_status(status) => Stop::Broke { got_some: false },
        status => Stop::Fail(Reason::Server {
            status: Some(status),
        }),
    }
}

fn server_trouble(err: &anyhow::Error) -> Stop {
    if is_unauthorized(err) {
        return Stop::Wait(Reason::SignIn);
    }
    if never_arrived(err) {
        return Stop::Broke { got_some: false };
    }
    match err.downcast_ref::<HttpStatusError>() {
        Some(err) => refused(err.status.as_u16()),
        None => Stop::Fail(Reason::Server { status: None }),
    }
}

fn disk_trouble(err: &io::Error, root: &Path) -> Stop {
    log::warn!("The drive of a download is in trouble: {err}");
    match err.kind() {
        _ if !root.is_dir() => Stop::Wait(Reason::DriveMissing),
        io::ErrorKind::StorageFull => Stop::Wait(Reason::Space { needed: 0, free: 0 }),
        io::ErrorKind::FileTooLarge => Stop::Fail(Reason::FileTooLarge),
        // It is locked, or being pulled out. It goes on by itself when that has changed.
        _ if files::try_writing(root).is_err() => Stop::Wait(Reason::Drive),
        _ => Stop::Fail(Reason::Drive),
    }
}

fn database_trouble(err: anyhow::Error) -> Stop {
    log::warn!("A download isn't noted: {err:#}");
    Stop::Wait(Reason::Drive)
}

/// Delete a download's folder. A drive that isn't there keeps what it has.
fn delete_files(download: &Download) -> io::Result<()> {
    if !files::is_folder_of(&download.folder, &download.id) {
        return Err(io::Error::other("the folder isn't one of a download"));
    }
    let unless_gone = |done: io::Result<()>| match done {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    };
    // The video first. If a player has it open and Windows keeps it, nothing else is lost.
    unless_gone(std::fs::remove_file(download.media_file()))?;
    unless_gone(std::fs::remove_dir_all(download.folder()))
}

/// Put finished downloads back on an empty list, after the database was lost. Whatever doesn't
/// belong to a saved server and profile is left where it is. Only the folder that is used at the
/// start is searched: files in one chosen before, or once there is a new list, aren't found.
fn adopt(cache: &CacheManager, root: &Path) {
    let servers = cache.get_saved_servers().unwrap_or_default();
    let profiles = cache.get_saved_profiles().unwrap_or_default();
    for (folder, found) in files::manifests(root) {
        let server = servers.iter().find(|s| {
            let id = cache.jellyfin_id(s).ok().flatten();
            id.is_some_and(|id| id.eq_ignore_ascii_case(&found.jellyfin_id))
        });
        let Some(server) = server.filter(|_| files::is_folder_of(&folder, &found.id)) else {
            continue;
        };
        if linked_profile(&profiles, server, &found.user_id).is_none() {
            continue;
        }
        let download = Download {
            id: found.id,
            account: Account {
                server_id: server.id.clone(),
                user_id: found.user_id,
            },
            item_id: found.item_id,
            source_id: found.source_id,
            kind: found.kind,
            state: State::Done,
            reason: None,
            title: found.title,
            finished: Some(found.finished),
            root: root.to_owned(),
            folder,
            file: found.file,
            mark: Mark {
                committed: found.size,
                total: Some(found.size),
                last_modified: None,
            },
            source_tag: None,
            is_update: false,
            changed: None,
        };
        if download.check().is_ok()
            && let Err(err) = cache.add_download(&download)
        {
            log::warn!("A download that was found isn't noted: {err:#}");
        }
    }
}
