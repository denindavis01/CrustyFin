//! Putting titles on the list of downloads, and what becomes of the list when someone leaves a
//! server.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context as _, bail, ensure};

use super::{Health, ItemRef, LibraryStore, PlayRequest};
use crate::downloads::{Account, Download, Downloads, Wanted, not_allowed};
use crate::federation;
use crate::i18n::tr;
use crate::library::{TrackOverrides, UserChange, playback_selection};
use crate::models::{JellyfinSession, SourceKey};
use crate::playback::{DeviceCaps, NotConverted, StreamRequest};
use crate::reporter::PlayMethod;

/// The app setting with the folder someone chose for downloads.
const FOLDER_KEY: &str = "downloads_folder";
/// So long the servers have to take what was watched, before someone leaves.
const LEAVE_WAIT: Duration = Duration::from_secs(12);

/// What came of asking for downloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Asked {
    Added {
        count: usize,
        /// The first one's name.
        title: String,
        /// Of all together in bytes, as far as it is known.
        size: u64,
        /// Why some of them weren't added.
        failed: Option<String>,
    },
    /// All of them were on the list.
    Known,
    /// Nothing was added: this many of them only play here with the server's help.
    CantPlay { count: usize },
}

/// Leaving a server, which can leave downloads and unsent progress behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Leaving {
    SignOut,
    ForgetProfile { server_id: String, user_id: String },
    RemoveServer { server_id: String },
}

/// What someone who leaves would lose.
#[derive(Debug, Clone, Default)]
pub struct LeftBehind {
    pub downloads: Vec<Download>,
    /// Titles watched here that the server hasn't heard of.
    pub unsent: usize,
}

impl LibraryStore {
    fn downloads(&self) -> anyhow::Result<&Downloads> {
        let downloads = self.0.downloads.get();
        downloads.context(tr("Downloads can't be kept on this device right now"))
    }

    /// Put titles at the end of the list, each in the version that would play; `source` names
    /// another one of a single title. With `caps` nothing is added when the device can't play one
    /// of them by itself.
    pub async fn download(
        &self,
        titles: &[ItemRef],
        source: Option<SourceKey>,
        generation: u64,
        caps: Option<&DeviceCaps>,
    ) -> anyhow::Result<Asked> {
        let downloads = self.downloads()?;
        let (mut wanted, mut failed, mut cant_play) = (Vec::new(), None, 0);
        for title in titles {
            if source.is_none() && self.is_listed(title) {
                continue;
            }
            let request = PlayRequest {
                item: title.clone(),
                source: source.clone().filter(|_| titles.len() == 1),
                generation,
                from_start: false,
            };
            match self.allowed(&request).await {
                Ok(one) => {
                    let is_new = !downloads
                        .list(&one.account)
                        .iter()
                        .any(|d| d.source_id == one.source.id);
                    if let Some(caps) = caps.filter(|_| is_new)
                        && !self.plays_alone(&one, generation, caps).await
                    {
                        cant_play += 1;
                    }
                    wanted.extend(is_new.then_some(one));
                }
                Err(err) => failed = Some(err),
            }
        }
        ensure!(generation == self.generation(), super::another_profile());
        if cant_play > 0 {
            return Ok(Asked::CantPlay { count: cant_play });
        }
        let title = wanted.first().map(|w| w.item.title.clone());
        let Some(title) = title else {
            return failed.map_or(Ok(Asked::Known), Err);
        };
        let sizes = wanted.iter().filter_map(|w| w.source.size);
        let size = sizes.filter_map(|n| u64::try_from(n).ok()).sum();
        let (store, downloads) = (self.clone(), downloads.clone());
        let added = tokio::task::spawn_blocking(move || {
            store.use_chosen_folder()?;
            let added = downloads.add(wanted);
            added.context(tr("The download couldn't be saved. Is the storage full?"))
        });
        Ok(match added.await?? {
            0 => Asked::Known,
            count => Asked::Added {
                count,
                title,
                size,
                failed: failed.map(|err| err.to_string()),
            },
        })
    }

    /// A copy of the title is on the list, in whichever version.
    fn is_listed(&self, title: &ItemRef) -> bool {
        let Some(downloads) = self.0.downloads.get() else {
            return false;
        };
        let accounts = self.download_accounts();
        let copies = federation::item_origins(&self.card_of(title));
        accounts.iter().any(|account| {
            downloads.list(account).iter().any(|d| {
                let is_it = |server: &str, id: &str| server == account.server_id && id == d.item_id;
                is_it(&title.server_id, &title.item_id)
                    || copies.iter().any(|c| is_it(&c.server_id, &c.item_id))
            })
        })
    }

    /// The file to download, unless its server doesn't let this account.
    async fn allowed(&self, request: &PlayRequest) -> anyhow::Result<Wanted> {
        let wanted = self.wanted(request).await?;
        let server = &wanted.account.server_id;
        let may = self.lock().member(server).and_then(|m| m.can_download);
        if may == Some(false) {
            let name = self.server_label(server);
            bail!(not_allowed(name.as_deref().unwrap_or(tr("The server"))));
        }
        Ok(wanted)
    }

    /// Whether the device plays a file without the server's help. The server decides, as when it
    /// is streamed. If it doesn't say, the download isn't held up.
    async fn plays_alone(&self, wanted: &Wanted, generation: u64, caps: &DeviceCaps) -> bool {
        let Some(session) = self.session_of(&wanted.account) else {
            return true;
        };
        let (item, source) = (&wanted.item, &wanted.source);
        let tracks = TrackOverrides {
            without_audio_files: true,
            ..TrackOverrides::default()
        };
        let prefs = self.media_prefs();
        let choice = playback_selection(item, &source.media_streams, &prefs, tracks);
        // Subtitles that only the server can draw are missed, but the film plays.
        let request = StreamRequest {
            media_source_id: source.id.clone(),
            audio: choice.audio,
            ..StreamRequest::default()
        };
        let server = &wanted.account.server_id;
        let asked = self.negotiate(generation, server, &session, &item.id, &request, caps);
        match asked.await {
            Ok(stream) => stream.method != PlayMethod::Transcode,
            Err(err) => !err.is::<NotConverted>(),
        }
    }

    /// The folder someone chose for new downloads, there or not.
    pub fn download_folder(&self) -> Option<PathBuf> {
        let folder = self.0.cache.get_setting(FOLDER_KEY).ok().flatten();
        folder.filter(|f| !f.is_empty()).map(PathBuf::from)
    }

    /// Never on another storage than the chosen one.
    fn use_chosen_folder(&self) -> anyhow::Result<()> {
        let Some(folder) = self.download_folder() else {
            return Ok(());
        };
        self.downloads()?.set_root(folder).context(tr(
            "The storage for downloads isn't there. Connect it, or choose another one on the Downloads page.",
        ))
    }

    /// Fetch the file its server has now. What is here plays until the new one is whole.
    pub fn update_download(&self, id: &str) -> anyhow::Result<()> {
        self.use_chosen_folder()?;
        let updated = self.downloads()?.update(id);
        updated.context(tr("The download couldn't be saved. Is the storage full?"))?;
        Ok(())
    }

    /// Keep new downloads in `folder`, which is the app's own. The others stay where they are.
    pub fn set_download_folder(&self, folder: &Path) -> anyhow::Result<()> {
        let failed = || tr("CrustyFin can't write there. Choose another storage.");
        self.downloads()?
            .keep_right_in(folder.to_owned())
            .context(failed())?;
        let text = folder.to_str().context(failed())?;
        self.0.cache.set_setting(FOLDER_KEY, text)
    }

    /// Titles watched here that the servers of those signed in haven't heard of.
    pub fn unsent_titles(&self) -> usize {
        let accounts = self.download_accounts();
        let progress = &self.0.progress;
        let unsent = accounts
            .iter()
            .map(|a| progress.waiting(&a.server_id, &a.user_id));
        unsent.sum()
    }

    /// Take a download off the list with its files, unless it plays.
    pub async fn remove_download(&self, id: &str) -> anyhow::Result<()> {
        ensure!(
            !self.downloads()?.is_held(id),
            tr("This title is playing. Close the player before you delete it.")
        );
        let removed = self.downloads()?.remove(id).await;
        removed.context(tr("Some files couldn't be deleted"))
    }

    /// Whom `leaving` is about: a server, and one user of it or everyone.
    fn leaves(&self, leaving: &Leaving) -> Option<Account> {
        let (server_id, user_id) = match leaving {
            Leaving::SignOut => {
                let st = self.lock();
                (st.primary_id.clone(), st.active.as_ref()?.user_id.clone())
            }
            Leaving::ForgetProfile { server_id, user_id } => (server_id.clone(), user_id.clone()),
            Leaving::RemoveServer { server_id } => (server_id.clone(), String::new()),
        };
        Some(Account { server_id, user_id })
    }

    pub fn left_behind(&self, leaving: &Leaving) -> LeftBehind {
        let Some(Account { server_id, user_id }) = self.leaves(leaving) else {
            return LeftBehind::default();
        };
        let downloads = self.0.downloads.get();
        let mut downloads = downloads
            .map(|d| d.of_server(&server_id))
            .unwrap_or_default();
        let progress = &self.0.progress;
        if matches!(leaving, Leaving::RemoveServer { .. }) {
            let unsent = progress.waiting_on(&server_id);
            return LeftBehind { downloads, unsent };
        }
        downloads.retain(|d| d.account.user_id == user_id);
        let unsent = progress.waiting(&server_id, &user_id);
        LeftBehind { downloads, unsent }
    }

    /// Tell the servers what they haven't heard of, as far as that works within a short time.
    pub async fn catch_up_before(&self, leaving: &Leaving) {
        let Some(Account { server_id, user_id }) = self.leaves(leaving) else {
            return;
        };
        let everyone = matches!(leaving, Leaving::RemoveServer { .. });
        let tell = async {
            let server = self.server(&server_id).ok()?;
            let profiles = self.profiles().into_iter().filter(|p| {
                server.matches_url(&p.server_url)
                    && !p.token.is_empty()
                    && (everyone || p.user_id == user_id)
            });
            let known = {
                let st = self.lock();
                let member = st.member(&server_id);
                member
                    .filter(|m| m.health == Health::Online)
                    .map(|m| m.session.server_url.clone())
            };
            // Sign-ins only go where the server was found to be itself.
            let url = match known {
                Some(url) => url,
                None => super::verified_address(&self.0.cache, &self.0.jf, &server).await?,
            };
            for profile in profiles {
                let session = JellyfinSession {
                    server_url: url.clone(),
                    ..profile
                };
                let progress = &self.0.progress;
                progress
                    .catch_up_whole(&self.0.jf, &server_id, &session)
                    .await;
                self.tell_of_gone();
            }
            Some(())
        };
        if tokio::time::timeout(LEAVE_WAIT, tell).await.is_err() {
            log::warn!("The server took too long to hear what was watched");
        }
    }

    /// Sign out, forget a profile or remove a server. With `keep` downloads and unsent progress
    /// wait, unseen, until the same user signs in again. Without it they are deleted, and nobody
    /// leaves when that fails.
    pub async fn leave(&self, leaving: &Leaving, keep: bool) -> anyhow::Result<()> {
        let keep = keep && !matches!(leaving, Leaving::RemoveServer { .. });
        let left = self.left_behind(leaving).downloads;
        if !keep && !left.is_empty() {
            let downloads = self.downloads()?;
            ensure!(
                !left.iter().any(|d| downloads.is_held(&d.id)),
                tr("A downloaded title is playing. Close the player first.")
            );
            let ids = left.into_iter().map(|d| d.id).collect();
            let deleted = self.downloads()?.remove_all(ids).await;
            deleted.context(tr("Some files couldn't be deleted"))?;
        }
        let (store, leaving) = (self.clone(), leaving.clone());
        let left = tokio::task::spawn_blocking(move || match leaving {
            Leaving::SignOut => store.sign_out(keep),
            Leaving::ForgetProfile { server_id, user_id } => {
                store.forget_profile(&server_id, &user_id, keep)
            }
            Leaving::RemoveServer { server_id } => store.remove_server(&server_id),
        });
        left.await?
    }

    /// What people call a saved server.
    pub fn server_label(&self, server_id: &str) -> Option<String> {
        let st = self.lock();
        let server = st.servers.iter().find(|s| s.id == server_id)?;
        Some(crate::library::server_display_label(&st.servers, server))
    }

    /// `download`'s title was marked while its server was out of reach. Its other
    /// copies hear of it when their servers answer, as the profile's settings say.
    pub(super) fn mark_copies_later(&self, download: &Download, watched: bool) {
        let cross_server = self.lock().links.sync_watched;
        let accounts = self.download_accounts();
        let progress = &self.0.progress;
        let marked = progress.mark_copies(download, &accounts, watched, cross_server);
        for (server, item) in &marked {
            let change = UserChange::Watched(watched);
            self.update(|st, events| st.apply(server, item, change, events));
        }
        for account in accounts {
            let is_other = account != download.account;
            let has_news = marked
                .iter()
                .any(|(server, _)| *server == account.server_id);
            if let Some(session) = self.session_of(&account).filter(|_| is_other && has_news) {
                let store = self.clone();
                crate::tokio_rt::runtime()
                    .spawn(async move { store.catch_up(&account.server_id, &session).await });
            }
        }
    }
}
