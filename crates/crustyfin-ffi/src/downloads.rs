//! Downloads, as the Android app shows and steers them. Kotlin says when they may run: only it
//! knows about Wi-Fi, and whether the system lets the app work.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use crustyfin_core::cache::CacheManager;
use crustyfin_core::downloads::{self, Change, Downloads, Gate, Reason, State};
use crustyfin_core::i18n::tr;
use crustyfin_core::store::{self, Asked, ItemRef, LibraryStore};
use crustyfin_core::tokio_rt::runtime;
use tokio::sync::Notify;

use crate::{
    CardCopy, CoreEvent, CoreEvents, CrustyCore, DeviceCaps, ItemKey, Result, VersionKey, blocking,
    finish, records, run,
};

/// Whether downloads may use a network that costs by the byte.
const SETTING: &str = "downloads_metered";

#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum DownloadState {
    Queued,
    Running,
    /// Someone paused it.
    Paused,
    /// It goes on by itself once its problem is gone.
    Waiting,
    /// It doesn't go on unless someone asks for it.
    Failed,
    Done,
}

/// Why a download waits or failed.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Enum)]
pub enum DownloadProblem {
    /// The server can't be reached, or is in trouble.
    Network,
    /// The server wants a new sign-in.
    SignIn,
    /// The storage it is on isn't there.
    StorageMissing,
    Space {
        needed: u64,
        free: u64,
    },
    /// The storage has room, but not for a file this large.
    FileTooLarge,
    /// The storage can't be written to.
    Storage,
    /// The server doesn't let this account download.
    NotAllowed,
    /// The server has it in a form that can't be downloaded.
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

#[derive(Debug, Clone, uniffi::Record)]
pub struct Download {
    pub id: String,
    pub title: String,
    /// The line below the title: the show and episode, or the year.
    pub subtitle: String,
    pub key: ItemKey,
    pub version: VersionKey,
    /// The title on every server that had it when it was asked for.
    pub copies: Vec<CardCopy>,
    /// Of an episode, for the order of the list.
    pub show: Option<String>,
    pub season: Option<i32>,
    pub episode: Option<i32>,
    pub poster: Option<String>,
    pub watched: bool,
    /// What people call its server.
    pub server: String,
    pub state: DownloadState,
    pub problem: Option<DownloadProblem>,
    /// In bytes.
    pub received: u64,
    /// Once it is known.
    pub size: Option<u64>,
    /// It takes the place of an older file once it is whole.
    pub is_update: bool,
    /// Its server has another file for this one now.
    pub has_newer: bool,
    /// Its server doesn't have it any more.
    pub gone: bool,
}

impl From<State> for DownloadState {
    fn from(state: State) -> Self {
        match state {
            State::Queued => Self::Queued,
            State::Running => Self::Running,
            State::Paused => Self::Paused,
            State::Waiting => Self::Waiting,
            State::Failed => Self::Failed,
            State::Done => Self::Done,
        }
    }
}

impl From<Reason> for DownloadProblem {
    fn from(reason: Reason) -> Self {
        match reason {
            Reason::Network => Self::Network,
            Reason::SignIn => Self::SignIn,
            Reason::DriveMissing => Self::StorageMissing,
            Reason::Space { needed, free } => Self::Space { needed, free },
            Reason::FileTooLarge => Self::FileTooLarge,
            Reason::Drive => Self::Storage,
            Reason::NotAllowed => Self::NotAllowed,
            Reason::NotAFile => Self::NotAFile,
            Reason::Gone => Self::Gone,
            Reason::Damaged => Self::Damaged,
            Reason::Server { status } => Self::Server { status },
        }
    }
}

fn shown(store: &LibraryStore, d: downloads::Download) -> Download {
    let item = store.downloaded_item(&d, None);
    let mut version: VersionKey = d.source().key().into();
    version.server_id = Some(d.account.server_id.clone());
    Download {
        title: item.title.clone(),
        subtitle: records::subtitle(&item, false),
        key: ItemRef::of(&item).into(),
        version,
        copies: d
            .title
            .copies
            .iter()
            .map(|c| CardCopy {
                server_id: c.server_id.clone(),
                item_id: c.item_id.clone(),
            })
            .collect(),
        show: item
            .series_title
            .clone()
            .filter(|_| item.series_id.is_some()),
        season: item.season_number,
        episode: item.episode_number,
        poster: Some(item.poster_url.clone()).filter(|url| !url.is_empty()),
        watched: item.is_played == Some(true),
        server: item.origin_server_name.clone().unwrap_or_default(),
        state: d.state.into(),
        received: d.received(),
        size: d.size(),
        problem: d.reason.map(Into::into),
        is_update: d.is_update,
        has_newer: d.changed == Some(Change::Newer),
        gone: d.changed == Some(Change::Gone),
        id: d.id,
    }
}

/// What came of asking for downloads.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum DownloadAnswer {
    Added {
        count: u32,
        /// The first one's name.
        title: String,
        /// Of all together in bytes; 0 when it isn't known.
        size: u64,
        /// Why some of them weren't added.
        failed: Option<String>,
    },
    /// All of them were on the list.
    Known,
    /// Nothing was added: this many of them only play here with the server's help.
    CantPlay { count: u32 },
}

impl From<Asked> for DownloadAnswer {
    fn from(asked: Asked) -> Self {
        match asked {
            Asked::Added {
                count,
                title,
                size,
                failed,
            } => Self::Added {
                count: count as u32,
                title,
                size,
                failed,
            },
            Asked::Known => Self::Known,
            Asked::CantPlay { count } => Self::CantPlay {
                count: count as u32,
            },
        }
    }
}

/// Leaving a server, which can leave downloads and unsent progress behind.
#[derive(Debug, Clone, uniffi::Enum)]
pub enum Leaving {
    SignOut,
    ForgetProfile { server_id: String, user_id: String },
    RemoveServer { server_id: String },
}

impl From<Leaving> for store::Leaving {
    fn from(leaving: Leaving) -> Self {
        match leaving {
            Leaving::SignOut => Self::SignOut,
            Leaving::ForgetProfile { server_id, user_id } => {
                Self::ForgetProfile { server_id, user_id }
            }
            Leaving::RemoveServer { server_id } => Self::RemoveServer { server_id },
        }
    }
}

/// What someone who leaves would lose.
#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct LeftBehind {
    pub downloads: u32,
    /// What there is of them, in bytes.
    pub size: u64,
    /// Titles watched here that the server hasn't heard of.
    pub unsent: u32,
    /// Some of it is on a storage that isn't connected, and would stay there.
    pub some_away: bool,
}

/// The bytes the app can write at `path`.
fn free_space(path: &Path) -> Option<u64> {
    #[cfg(unix)]
    {
        let found = rustix::fs::statvfs(path).ok()?;
        found.f_bavail.checked_mul(found.f_frsize)
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        None
    }
}

/// The downloads in `root`. They stand still until Kotlin lets them run.
pub(crate) fn open(
    cache: Arc<CacheManager>,
    root: PathBuf,
    events: &Arc<dyn CoreEvents>,
) -> Option<Downloads> {
    let opened = Downloads::open(cache, root, Arc::new(free_space));
    let downloads = opened
        .inspect_err(|err| log::error!("There are no downloads this time: {err:#}"))
        .ok()?;
    downloads.set_gate(Gate::Closed);
    let mut changes = downloads.changes();
    let events = events.clone();
    runtime().spawn(async move {
        while changes.changed().await.is_ok() {
            events.on_event(CoreEvent::DownloadsChanged);
        }
    });
    Some(downloads)
}

/// Keep `downloads` to those who are signed in. `changed` says when to look again.
pub(crate) fn follow_accounts(downloads: Downloads, store: LibraryStore, changed: Arc<Notify>) {
    let mut known = None;
    let mut look = move || {
        let now = Some(store.download_accounts());
        // Each time the ones that wait are tried at once, so not without a reason.
        if now != known {
            downloads.set_accounts(now.clone().unwrap_or_default());
            known = now;
        }
    };
    look();
    runtime().spawn(async move {
        loop {
            changed.notified().await;
            look();
        }
    });
}

impl CrustyCore {
    fn kept(&self) -> anyhow::Result<Downloads> {
        let kept = self.downloads.clone();
        kept.context(tr("Downloads can't be kept on this device right now"))
    }
}

#[uniffi::export]
impl CrustyCore {
    /// The downloads of those who are signed in, in the order they are fetched.
    pub async fn downloads(&self) -> Result<Vec<Download>> {
        let Some(downloads) = self.downloads.clone() else {
            return Ok(Vec::new());
        };
        let store = self.store.clone();
        blocking(move || {
            let all = store.download_accounts().into_iter();
            Ok(all
                .flat_map(|account| downloads.list(&account))
                .map(|download| shown(&store, download))
                .collect())
        })
        .await
    }

    /// Put titles at the end of the queue; of a show, the episode to go on with. `version` names
    /// the file of a single title, and `page` is as for `play`. With `device` nothing is added
    /// when that can't play one of them without the server.
    pub async fn download(
        &self,
        items: Vec<ItemKey>,
        version: Option<VersionKey>,
        page: Option<u64>,
        device: Option<DeviceCaps>,
    ) -> Result<DownloadAnswer> {
        let store = self.store.clone();
        finish(async move {
            let items: Vec<ItemRef> = items.into_iter().map(Into::into).collect();
            let generation = page.unwrap_or_else(|| store.generation());
            let caps = device.map(Into::into);
            let asked = store.download(&items, version.map(Into::into), generation, caps.as_ref());
            Ok(asked.await?.into())
        })
        .await
    }

    /// The folder someone chose for new downloads. `None`: the usual one.
    pub async fn download_folder(&self) -> Result<Option<String>> {
        let store = self.store.clone();
        let folder = move || Ok(store.download_folder());
        let folder = blocking(folder).await?;
        Ok(folder.map(|f| f.to_string_lossy().into_owned()))
    }

    /// Keep new downloads in `folder`, one of the app's own on some storage.
    pub async fn set_download_folder(&self, folder: String) -> Result<()> {
        let store = self.store.clone();
        blocking(move || store.set_download_folder(Path::new(&folder))).await
    }

    /// Titles watched here that the servers haven't heard of.
    pub async fn unsent_titles(&self) -> Result<u32> {
        let store = self.store.clone();
        blocking(move || Ok(store.unsent_titles() as u32)).await
    }

    /// What `leave` would leave behind.
    pub async fn left_behind(&self, leaving: Leaving) -> Result<LeftBehind> {
        let store = self.store.clone();
        blocking(move || {
            let left = store.left_behind(&leaving.into());
            Ok(LeftBehind {
                downloads: left.downloads.len() as u32,
                size: left.downloads.iter().map(|d| d.received()).sum(),
                unsent: left.unsent as u32,
                some_away: left.downloads.iter().any(|d| d.is_away()),
            })
        })
        .await
    }

    /// Tell the servers what was watched before someone leaves. Takes some seconds at most.
    pub async fn catch_up_before(&self, leaving: Leaving) -> Result<()> {
        let store = self.store.clone();
        run(async move {
            store.catch_up_before(&leaving.into()).await;
            Ok(())
        })
        .await
    }

    /// Sign out, forget a profile or remove a server. With `keep` downloads and what the server
    /// hasn't heard of wait, unseen, until the same user signs in again; else they are deleted.
    pub async fn leave(&self, leaving: Leaving, keep: bool) -> Result<()> {
        let store = self.store.clone();
        finish(async move { store.leave(&leaving.into(), keep).await }).await
    }

    /// Go on with a paused download, or try a failed one again.
    pub async fn resume_download(&self, id: String) -> Result<()> {
        let kept = self.kept()?;
        blocking(move || {
            kept.resume(&id);
            Ok(())
        })
        .await
    }

    pub async fn pause_download(&self, id: String) -> Result<()> {
        let kept = self.kept()?;
        blocking(move || {
            kept.pause(&id);
            Ok(())
        })
        .await
    }

    /// Pause whatever would run, now or later.
    pub async fn pause_downloads(&self) -> Result<()> {
        let (kept, store) = (self.kept()?, self.store.clone());
        blocking(move || {
            let all = store.download_accounts().into_iter();
            let mut all: Vec<_> = all.flat_map(|account| kept.list(&account)).collect();
            // The running one last, or the next would begin in its place.
            all.sort_by_key(|d| d.state == State::Running);
            all.iter().for_each(|d| kept.pause(&d.id));
            Ok(())
        })
        .await
    }

    /// Fetch the file its server has now. What is here plays until the new one is whole.
    pub async fn update_download(&self, id: String) -> Result<()> {
        let store = self.store.clone();
        blocking(move || store.update_download(&id)).await
    }

    /// Take a download off the list and delete what there is of it.
    pub async fn remove_download(&self, id: String) -> Result<()> {
        let store = self.store.clone();
        finish(async move { store.remove_download(&id).await }).await
    }

    /// Whether downloads may run now. They begin when this says so, and stop when it doesn't.
    pub async fn let_downloads_run(&self, run: bool) -> Result<()> {
        let Some(downloads) = self.downloads.clone() else {
            return Ok(());
        };
        let gate = if run { Gate::Open } else { Gate::Closed };
        blocking(move || {
            if downloads.gate() != gate {
                downloads.set_gate(gate);
            }
            Ok(())
        })
        .await
    }

    /// Whether downloads may use mobile data and the like.
    pub async fn downloads_on_metered(&self) -> Result<bool> {
        let cache = self.store.cache().clone();
        blocking(move || Ok(cache.get_setting(SETTING)?.as_deref() == Some("on"))).await
    }

    pub async fn set_downloads_on_metered(&self, on: bool) -> Result<()> {
        let cache = self.store.cache().clone();
        blocking(move || cache.set_setting(SETTING, if on { "on" } else { "off" })).await
    }
}
