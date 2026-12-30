//! Downloads, as the Android app shows and steers them. Kotlin says when they may run: only it
//! knows about Wi-Fi, and whether the system lets the app work.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context as _;
use crustyfin_core::cache::CacheManager;
use crustyfin_core::downloads::{self, Account, Downloads, Gate, Reason, State};
use crustyfin_core::i18n::tr;
use crustyfin_core::store::{LibraryStore, PlayRequest};
use crustyfin_core::tokio_rt::runtime;
use tokio::sync::Notify;

use crate::{
    CoreEvent, CoreEvents, CrustyCore, ItemKey, Result, VersionKey, blocking, finish, records, run,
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
    pub state: DownloadState,
    pub problem: Option<DownloadProblem>,
    /// In bytes.
    pub received: u64,
    /// Once it is known.
    pub size: Option<u64>,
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

impl From<downloads::Download> for Download {
    fn from(d: downloads::Download) -> Self {
        Self {
            title: d.title.item.title.clone(),
            subtitle: records::subtitle(&d.title.item, false),
            state: d.state.into(),
            received: d.received(),
            size: d.size(),
            problem: d.reason.map(Into::into),
            id: d.id,
        }
    }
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

/// The signed-in profile, and those linked to it on other servers.
fn accounts(store: &LibraryStore) -> Vec<Account> {
    let members = store.members().into_iter();
    members
        .map(|m| Account {
            server_id: m.tag.server_id,
            user_id: m.session.user_id,
        })
        .collect()
}

/// Keep `downloads` to those who are signed in. `changed` says when to look again.
pub(crate) fn follow_accounts(downloads: Downloads, store: LibraryStore, changed: Arc<Notify>) {
    let mut known = None;
    let mut look = move || {
        let now = Some(accounts(&store));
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
            let all = accounts(&store).into_iter();
            Ok(all
                .flat_map(|account| downloads.list(&account))
                .map(Into::into)
                .collect())
        })
        .await
    }

    /// Put a title at the end of the queue; of a show, the episode to go on with. `page` is as
    /// for `play`. Returns whether it wasn't there yet.
    pub async fn download(
        &self,
        item: ItemKey,
        version: Option<VersionKey>,
        page: Option<u64>,
    ) -> Result<bool> {
        let (kept, store) = (self.kept()?, self.store.clone());
        run(async move {
            let wanted = store
                .wanted(&PlayRequest {
                    item: item.into(),
                    source: version.map(Into::into),
                    generation: page.unwrap_or_else(|| store.generation()),
                    from_start: false,
                })
                .await?;
            Ok(kept.add(vec![wanted])? > 0)
        })
        .await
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
            let all = accounts(&store).into_iter();
            let mut all: Vec<_> = all.flat_map(|account| kept.list(&account)).collect();
            // The running one last, or the next would begin in its place.
            all.sort_by_key(|d| d.state == State::Running);
            all.iter().for_each(|d| kept.pause(&d.id));
            Ok(())
        })
        .await
    }

    /// Take a download off the list and delete what there is of it.
    pub async fn remove_download(&self, id: String) -> Result<()> {
        let kept = self.kept()?;
        finish(async move { kept.remove(&id).await }).await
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
