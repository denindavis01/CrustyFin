//! The list of downloads as the app shows it, what can be done with it, and what becomes of it
//! when someone leaves a server.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crustyfin_core::downloads::{Account, Download, Downloads, Reason, State, Wanted, not_allowed};
use crustyfin_core::store::verified_address;
use gpui::{Context, PathPromptOptions, WeakEntity};

use super::downloads::{default_root, picture};
use super::{ActiveModal, CrustyFinState};
use crate::backend::federation;
use crate::backend::jellyfin::user_facing_error;
use crate::backend::models::{FederatedItemRef, JellyfinSession, MediaItem, SourceKey};
use crate::i18n::{tr, trf};
use crate::ui::theme::format_bytes;

/// The Downloads page among the tabs.
pub const DOWNLOADS_VIEW: &str = "downloads";
/// The app setting with the folder someone chose. Empty: the app's own.
const FOLDER_KEY: &str = "downloads_folder";
/// The list is read again at most this often while something changes.
const LOOK_EVERY: Duration = Duration::from_millis(400);
/// A player that just closed can hold its file a little longer.
const DELETE_TRIES: usize = 6;

/// A download, and what the page needs to draw it.
#[derive(Debug, Clone)]
pub struct DownloadRow {
    pub download: Download,
    pub poster: String,
}

#[derive(Debug, Default)]
pub struct DownloadList {
    /// The signed-in profiles' downloads, in the order they are fetched.
    pub rows: Vec<DownloadRow>,
    /// Where in `rows` a title is, by its id on each server that has a copy.
    by_item: HashMap<String, Vec<usize>>,
    /// What can still be written where new ones go.
    pub free: Option<u64>,
    /// The folder someone chose.
    pub folder: Option<PathBuf>,
    /// The same, for work in the background: it can change before that needs it.
    folder_now: Arc<Mutex<Option<PathBuf>>>,
    /// That folder isn't there, so nothing new can be downloaded.
    pub folder_missing: bool,
    /// The one whose delete button was clicked once.
    pub confirming: Option<String>,
}

impl DownloadList {
    fn set_folder(&mut self, folder: Option<PathBuf>) {
        *self.folder_now.lock().unwrap_or_else(|e| e.into_inner()) = folder.clone();
        self.folder = folder;
    }

    fn set_rows(&mut self, rows: Vec<DownloadRow>) {
        self.by_item.clear();
        for (at, row) in rows.iter().enumerate() {
            let download = &row.download;
            let copies = download.title.copies.iter().map(|c| &c.item_id);
            for id in copies.chain([&download.item_id]) {
                self.by_item.entry(id.clone()).or_default().push(at);
            }
        }
        self.rows = rows;
    }

    /// The first download of `item`. Asked for every row of a page each time it is drawn.
    fn copy_of(&self, item: &MediaItem) -> Option<&Download> {
        if self.rows.is_empty() {
            return None;
        }
        let origins = federation::item_origins(item);
        let found = origins.iter().filter_map(|o| self.by_item.get(&o.item_id));
        let found = found.flatten().map(|at| (at, &self.rows[*at].download));
        let copies = found.filter(|(_, d)| d.is_copy_of(item));
        copies.min_by_key(|(at, _)| **at).map(|(_, d)| d)
    }
}

/// How a title's download button looks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DownloadLook {
    /// It can be downloaded. The button says why if the server doesn't allow it.
    Get,
    Running {
        percent: u8,
    },
    /// Its turn comes later, or it was paused.
    Later,
    /// It needs a look at the Downloads page.
    Trouble,
    Here,
}

/// Leaving a server, which can leave downloads and unsent progress behind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Leaving {
    SignOut,
    ForgetProfile { server_url: String, user_id: String },
    RemoveServer { id: String },
}

/// What someone who leaves would lose.
#[derive(Debug, Clone, Default)]
pub struct LeftBehind {
    pub downloads: Vec<Download>,
    /// Titles watched here that the server hasn't heard of.
    pub unsent: usize,
}

impl LeftBehind {
    pub fn is_empty(&self) -> bool {
        self.downloads.is_empty() && self.unsent == 0
    }
}

pub fn percent(download: &Download) -> u8 {
    let size = download.size().filter(|n| *n > 0);
    // Whole only once the file was checked and named.
    size.map_or(0, |size| (download.received().saturating_mul(100) / size).min(99) as u8)
}

fn bytes(n: u64) -> String {
    format_bytes(Some(i64::try_from(n).unwrap_or(i64::MAX)))
}

/// Why a download waits or failed, and what helps.
pub fn explain(reason: &Reason, server: &str) -> String {
    match reason {
        Reason::Network => trf("Waiting for {} to answer", &[&server]),
        Reason::SignIn => trf("Waiting until you sign in to {} again", &[&server]),
        Reason::DriveMissing => tr("The drive it is on isn't connected").into(),
        Reason::Space { needed, free } => trf(
            "Not enough space: {} needed, {} free (1 GB always stays free)",
            &[&bytes(*needed), &bytes(*free)],
        ),
        Reason::FileTooLarge => {
            tr("This drive can't hold files over 4 GB. Choose a folder on another drive.").into()
        }
        Reason::Drive => tr("The drive can't be written to").into(),
        Reason::NotAllowed => not_allowed(server),
        Reason::NotAFile => tr("The server can't send this title as one file").into(),
        Reason::Gone => trf("{} doesn't have this file any more", &[&server]),
        Reason::Damaged => tr("The file was changed or deleted. Try again to download it anew.").into(),
        Reason::Server { status: Some(status) } => {
            trf("{} answered with error {}", &[&server, status])
        }
        Reason::Server { status: None } => trf("{} sent something unexpected", &[&server]),
    }
}

/// Whether there is a file behind a title of this kind that the app downloads.
fn can_be_downloaded(item: &MediaItem) -> bool {
    let kinds = ["Movie", "Episode", "Video", "MusicVideo"];
    let kind = item.media_type.as_deref().unwrap_or_default();
    kinds.iter().any(|k| kind.eq_ignore_ascii_case(k))
}

/// Something asked for, with the sign-in to ask its server.
struct Asked {
    account: Account,
    item: MediaItem,
    source: Option<SourceKey>,
    session: JellyfinSession,
    copies: Vec<FederatedItemRef>,
}

impl CrustyFinState {
    /// Keep the shown list up to date for as long as the app runs.
    pub(super) fn follow_downloads(&mut self, cx: &mut Context<Self>) {
        let Some(downloads) = self.downloads.clone() else {
            return;
        };
        let folder = self.cache.get_setting(FOLDER_KEY).ok().flatten();
        self.download_list.set_folder(folder.filter(|f| !f.is_empty()).map(PathBuf::from));
        let mut changes = downloads.changes();
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            loop {
                changes.borrow_and_update();
                let known = this.update(cx, |state, _| {
                    (state.download_accounts(), state.download_list.folder.clone())
                });
                let Ok((accounts, chosen)) = known else {
                    return;
                };
                let look = {
                    let (downloads, accounts) = (downloads.clone(), accounts.clone());
                    let chosen = chosen.clone();
                    cx.background_executor().spawn(async move {
                        let rows = accounts.iter().flat_map(|a| downloads.list(a));
                        let rows = rows.map(|download| DownloadRow {
                            poster: download.item("", picture).poster_url,
                            download,
                        });
                        let rows: Vec<_> = rows.collect();
                        let root = chosen.unwrap_or_else(default_root);
                        (rows, crate::platform::free_space(&root), !root.is_dir())
                    })
                };
                let (rows, free, missing) = look.await;
                let shown = this.update(cx, |state, cx| {
                    let is_current = state.download_accounts() == accounts
                        && state.download_list.folder == chosen;
                    if is_current {
                        let list = &mut state.download_list;
                        list.set_rows(rows);
                        list.free = free;
                        list.folder_missing = missing && list.folder.is_some();
                        // The player covers everything that shows downloads.
                        if state.active_inbuilt_player.is_none() {
                            cx.notify();
                        }
                    }
                    is_current
                });
                match shown {
                    Err(_) => return,
                    Ok(false) => continue,
                    Ok(true) => {}
                }
                if changes.changed().await.is_err() {
                    return;
                }
                cx.background_executor().timer(LOOK_EVERY).await;
            }
        })
        .detach();
    }

    /// Other profiles' downloads must not show for a moment after a switch.
    pub(super) fn drop_foreign_rows(&mut self) {
        let accounts = self.download_accounts();
        let mut rows = std::mem::take(&mut self.download_list.rows);
        rows.retain(|r| accounts.contains(&r.download.account));
        self.download_list.set_rows(rows);
    }

    /// The account downloads from `server` belong to; `None` is the signed-in one.
    pub(super) fn download_account(&self, server: Option<&str>) -> Option<Account> {
        let mut accounts = self.download_accounts().into_iter();
        match server.filter(|s| !s.is_empty()) {
            Some(id) => accounts.find(|a| a.server_id == id),
            None => accounts.next(),
        }
    }

    /// What people call the server of `account`.
    pub fn download_server_name(&self, account: &Account) -> String {
        let server = self.saved_servers.iter().find(|s| s.id == account.server_id);
        let name = server.map(|s| self.server_display_label(s));
        name.unwrap_or_else(|| tr("The server").into())
    }

    /// `item` on the list: the version `source` names, or any when none is named.
    pub fn download_of(&self, item: &MediaItem, source: Option<&SourceKey>) -> Option<&Download> {
        if let Some(key) = source {
            let mut rows = self.download_list.rows.iter().map(|r| &r.download);
            let server = key.server_id.as_deref().or(item.origin_server_id.as_deref());
            let account = self.download_account(server)?;
            return rows.find(|d| d.account == account && d.source_id == key.source_id);
        }
        self.download_list.copy_of(item)
    }

    /// How the download button of `item` looks. `None`: it has none.
    pub fn download_look(
        &self,
        item: &MediaItem,
        source: Option<&SourceKey>,
    ) -> Option<DownloadLook> {
        if self.downloads.is_none() || !can_be_downloaded(item) {
            return None;
        }
        let Some(download) = self.download_of(item, source) else {
            return Some(DownloadLook::Get);
        };
        Some(match download.state {
            State::Running => DownloadLook::Running {
                percent: percent(download),
            },
            State::Queued | State::Paused => DownloadLook::Later,
            State::Waiting | State::Failed => DownloadLook::Trouble,
            State::Done => DownloadLook::Here,
        })
    }

    fn may_download(&self, server_id: &str) -> bool {
        let mut members = self.federated_sessions.iter();
        let member = members.find(|m| m.tag.server_id == server_id);
        member.and_then(|m| m.can_download) != Some(false)
    }

    /// What a click on a download button does: ask for the title, or show where it is.
    pub fn press_download(
        &mut self,
        item: MediaItem,
        source: Option<SourceKey>,
        cx: &mut Context<Self>,
    ) {
        if self.download_of(&item, source.as_ref()).is_some() {
            self.select_nav_view(DOWNLOADS_VIEW, cx);
        } else {
            self.download(vec![(item, source)], cx);
        }
    }

    /// Put titles on the list, each in the version named or else the one that would play.
    pub fn download(
        &mut self,
        titles: Vec<(MediaItem, Option<SourceKey>)>,
        cx: &mut Context<Self>,
    ) {
        let Some(downloads) = self.downloads.clone() else {
            return;
        };
        let (mut asked, mut refused_by, mut unreachable) = (Vec::new(), None, false);
        for (item, source) in titles {
            if self.download_of(&item, source.as_ref()).is_some() {
                continue;
            }
            let Some((target, session)) = self.playback_target(&item, source.as_ref()) else {
                unreachable = true;
                continue;
            };
            let Some(account) = self.download_account(target.origin_server_id.as_deref()) else {
                unreachable = true;
                continue;
            };
            if self.may_download(&account.server_id) {
                let copies = federation::item_origins(self.full_card(&item).unwrap_or(&item));
                asked.push(Asked { account, item: target, source, session, copies });
            } else {
                refused_by = Some(self.download_server_name(&account));
            }
        }
        if asked.is_empty() {
            let (text, is_error) = match refused_by {
                Some(server) => (not_allowed(&server), true),
                None if unreachable => {
                    (tr("The server can't be reached, so nothing can be downloaded now").into(), true)
                }
                None => (tr("Everything here is on your Downloads page already").into(), false),
            };
            self.show_toast(text, is_error, cx);
            return;
        }
        let (jf, folder) = (self.jellyfin.clone(), self.download_list.folder_now.clone());
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let done = crate::tokio_rt::run_tokio(async move {
                let (mut wanted, mut failed) = (Vec::new(), None);
                for one in asked {
                    match with_source(&jf, one).await {
                        Ok(one) => wanted.push(one),
                        Err(err) => failed = Some(user_facing_error(&err)),
                    }
                }
                let name = wanted.first().map(|w| w.item.title.clone()).unwrap_or_default();
                let sizes = wanted.iter().filter_map(|w| w.source.size);
                let size: i64 = sizes.filter(|n| *n > 0).sum();
                let added = tokio::task::spawn_blocking(move || {
                    use_chosen_folder(&downloads, &folder)?;
                    downloads.add(wanted).map_err(|err| {
                        log::warn!("Titles can't be put on the list: {err:#}");
                        tr("The download couldn't be saved. Is this drive full?").to_owned()
                    })
                });
                let added = added.await.unwrap_or_else(|err| Err(err.to_string()));
                (added, failed, name, size)
            });
            let (added, failed, name, size) = done.await;
            let _ = this.update(cx, |state, cx| {
                let size = if size > 0 { format!(" · {}", format_bytes(Some(size))) } else { String::new() };
                match (added, failed) {
                    (Err(text), _) => state.show_toast(text, true, cx),
                    (Ok(0), Some(err)) => {
                        state.show_toast(trf("Couldn't start the download: {}", &[&err]), true, cx);
                    }
                    (Ok(n), Some(err)) => {
                        let text = trf("{} titles added to your downloads, but not all: {}", &[&n, &err]);
                        state.show_toast(text, true, cx);
                    }
                    (Ok(0), None) => {
                        state.show_toast(tr("Everything here is on your Downloads page already"), false, cx);
                    }
                    (Ok(1), None) => {
                        state.show_toast(trf("Downloading {}{}", &[&name, &size]), false, cx);
                    }
                    (Ok(n), None) => {
                        state.show_toast(trf("Downloading {} titles{}", &[&n, &size]), false, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// The download that plays now, here or in the small window.
    fn playing_download(&self, cx: &gpui::App) -> Option<String> {
        let player = self.active_inbuilt_player.as_ref();
        let here = player.and_then(|p| p.read(cx).local_files());
        let small = self.active_pip_session.as_ref().and_then(|s| s.local.clone());
        here.or(small).map(|local| local.download_id.clone())
    }

    /// Delete a download with its files, on the second click.
    pub fn press_delete_download(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.download_list.confirming.as_deref() != Some(id) {
            self.download_list.confirming = Some(id.to_owned());
            cx.notify();
            let id = id.to_owned();
            cx.spawn(async move |this: WeakEntity<Self>, cx| {
                cx.background_executor().timer(Duration::from_secs(4)).await;
                let _ = this.update(cx, |state, cx| {
                    if state.download_list.confirming.as_ref() == Some(&id) {
                        state.download_list.confirming = None;
                        cx.notify();
                    }
                });
            })
            .detach();
            return;
        }
        self.download_list.confirming = None;
        cx.notify();
        if self.playing_download(cx).as_deref() == Some(id) {
            self.show_toast(tr("This title is playing. Close the player before you delete it."), true, cx);
            return;
        }
        let Some(downloads) = self.downloads.clone() else {
            return;
        };
        let ids = vec![id.to_owned()];
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let done = crate::tokio_rt::run_tokio(delete(downloads, ids)).await;
            if let Err(text) = done {
                let _ = this.update(cx, |state, cx| state.show_toast(text, true, cx));
            }
        })
        .detach();
    }

    pub fn pause_download(&mut self, id: &str) {
        if let Some(downloads) = &self.downloads {
            downloads.pause(id);
        }
    }

    /// Go on with one that is paused, or try a failed one again.
    pub fn resume_download(&mut self, id: &str) {
        if let Some(downloads) = &self.downloads {
            downloads.resume(id);
        }
    }

    /// Fetch the file the server has now. What is here plays until that one is whole.
    pub fn update_download(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(downloads) = self.downloads.clone() else {
            return;
        };
        let (id, folder) = (id.to_owned(), self.download_list.folder_now.clone());
        let updated = cx.background_executor().spawn(async move {
            use_chosen_folder(&downloads, &folder)?;
            downloads.update(&id).map_err(|err| {
                log::warn!("The newer file can't be put on the list: {err:#}");
                tr("The download couldn't be saved. Is this drive full?").to_owned()
            })
        });
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            if let Err(text) = updated.await {
                let _ = this.update(cx, |state, cx| state.show_toast(text, true, cx));
            }
        })
        .detach();
    }

    pub fn pause_or_resume_all(&mut self, pause: bool) {
        let Some(downloads) = &self.downloads else {
            return;
        };
        for row in &self.download_list.rows {
            let download = &row.download;
            match download.state {
                State::Done | State::Failed => {}
                _ if pause => downloads.pause(&download.id),
                State::Paused => downloads.resume(&download.id),
                _ => {}
            }
        }
    }

    /// The page of a title on the list.
    pub fn open_download(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(download) = self.downloads.as_ref().and_then(|d| d.get(id)) else {
            return;
        };
        let item = self.downloaded_item(&download, None);
        self.open_details(item, cx);
    }

    pub fn play_download(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(download) = self.downloads.as_ref().and_then(|d| d.get(id)) else {
            return;
        };
        let item = self.downloaded_item(&download, None);
        let source = item.media_sources.iter().flatten().next().map(|s| s.key());
        self.play_item(item, source, None, None, true, cx);
    }

    /// Ask where new downloads should go.
    pub fn choose_download_folder(&mut self, cx: &mut Context<Self>) {
        let Some(downloads) = self.downloads.clone() else {
            return;
        };
        let asked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(tr("Choose").into()),
        });
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let chosen = match asked.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Err(err)) => {
                    log::warn!("The folder dialog didn't open: {err:#}");
                    None
                }
                _ => None,
            };
            let Some(chosen) = chosen else {
                return;
            };
            let kept = cx.background_executor().spawn(async move { downloads.keep_in(&chosen) });
            let kept = kept.await;
            let _ = this.update(cx, |state, cx| match kept {
                Ok(root) => state.use_download_folder(Some(root), cx),
                Err(err) => {
                    log::warn!("The chosen folder can't be used: {err:#}");
                    state.show_toast(tr("CrustyFin can't write in that folder. Choose another one."), true, cx);
                }
            });
        })
        .detach();
    }

    /// New downloads go to the app's own folder again.
    pub fn reset_download_folder(&mut self, cx: &mut Context<Self>) {
        let root = default_root();
        let made = std::fs::create_dir_all(&root).is_ok();
        let set = self.downloads.as_ref().is_some_and(|d| d.set_root(root).is_ok());
        if made && set {
            self.use_download_folder(None, cx);
        } else {
            self.show_toast(tr("CrustyFin can't write in that folder. Choose another one."), true, cx);
        }
    }

    fn use_download_folder(&mut self, folder: Option<PathBuf>, cx: &mut Context<Self>) {
        let text = folder.as_ref().map(|f| f.to_string_lossy().into_owned());
        if self.cache.set_setting(FOLDER_KEY, text.as_deref().unwrap_or_default()).is_err() {
            self.show_toast(tr("The folder counts until you close CrustyFin, but couldn't be saved"), true, cx);
        }
        self.download_list.set_folder(folder);
        self.download_list.folder_missing = false;
        cx.notify();
    }

    /// Where new downloads go.
    pub fn download_folder(&self) -> PathBuf {
        self.download_list.folder.clone().unwrap_or_else(default_root)
    }

    /// Titles watched here that the signed-in profiles' servers haven't heard of. The one that
    /// plays now doesn't count: it is sent when it ends.
    pub fn unsent_titles(&self, cx: &gpui::App) -> usize {
        let accounts = self.download_accounts();
        let all: usize = accounts.iter().map(|a| self.progress.waiting(&a.server_id, &a.user_id)).sum();
        let playing = self.playing_download(cx).and_then(|id| self.downloads.as_ref()?.get(&id));
        let counted = playing.is_some_and(|d| {
            let account = &d.account;
            accounts.contains(account) && self.progress.knows_more(&account.server_id, &account.user_id, &d.item_id)
        });
        all.saturating_sub(usize::from(counted))
    }

    /// Whom `leaving` is about: a saved server, and one user of it or everyone.
    pub(super) fn leaves(&self, leaving: &Leaving) -> Option<(String, Option<String>)> {
        let of_url = |url: &str| self.saved_servers.iter().find(|s| s.matches_url(url));
        match leaving {
            Leaving::SignOut => {
                let session = self.active_session.as_ref()?;
                let server = of_url(&session.server_url)?;
                Some((server.id.clone(), Some(session.user_id.clone())))
            }
            Leaving::ForgetProfile { server_url, user_id } => {
                Some((of_url(server_url)?.id.clone(), Some(user_id.clone())))
            }
            Leaving::RemoveServer { id } => Some((id.clone(), None)),
        }
    }

    pub fn left_behind(&self, leaving: &Leaving) -> LeftBehind {
        let Some((server, user)) = self.leaves(leaving) else {
            return LeftBehind::default();
        };
        let mut all = self.downloads.as_ref().map(|d| d.of_server(&server)).unwrap_or_default();
        let Some(user) = user else {
            return LeftBehind { downloads: all, unsent: self.progress.waiting_on(&server) };
        };
        all.retain(|d| d.account.user_id == user);
        LeftBehind { downloads: all, unsent: self.progress.waiting(&server, &user) }
    }

    /// Tells the server what was watched before `leaving`, for each sign-in that still can.
    pub fn catch_up_before(&self, leaving: &Leaving) -> Option<impl Future<Output = ()> + Send + 'static> {
        let (id, user) = self.leaves(leaving)?;
        let server = self.saved_servers.iter().find(|s| s.id == id)?.clone();
        let profiles = self.saved_profiles.iter().filter(|p| {
            server.matches_url(&p.server_url)
                && !p.token.is_empty()
                && user.as_ref().is_none_or(|u| *u == p.user_id)
        });
        let profiles: Vec<JellyfinSession> = profiles.cloned().collect();
        if profiles.is_empty() {
            return None;
        }
        // One in use knows which address answers.
        let in_use = self.session_for_origin(Some(&id)).filter(|s| {
            self.is_reachable(&Account { server_id: id.clone(), user_id: s.user_id.clone() })
        });
        let (progress, jf, cache) = (self.progress.clone(), self.jellyfin.clone(), self.cache.clone());
        Some(async move {
            // Sign-ins only go where the server was found to be itself.
            let url = match in_use {
                Some(session) => session.server_url,
                None => match verified_address(&cache, &jf, &server).await {
                    Some(url) => url,
                    None => return,
                },
            };
            for profile in profiles {
                let session = JellyfinSession { server_url: url.clone(), ..profile };
                progress.catch_up_whole(&jf, &id, &session).await;
            }
        })
    }

    /// Sign out, forget a profile or remove a server. Asks first when that leaves something.
    pub fn leave(&mut self, leaving: Leaving, cx: &mut Context<Self>) {
        if self.left_behind(&leaving).is_empty() {
            self.leave_now(&leaving, false, cx);
        } else {
            self.active_modal = Some(ActiveModal::Leave(leaving));
            cx.notify();
        }
    }

    /// `keep`: downloads and unsent progress wait, unseen, until the same user signs in again.
    /// Without it the downloads were deleted before.
    pub fn leave_now(&mut self, leaving: &Leaving, keep: bool, cx: &mut Context<Self>) {
        match leaving {
            Leaving::SignOut => self.sign_out(keep, cx),
            Leaving::ForgetProfile { server_url, user_id } => {
                self.forget_profile(server_url, user_id, keep, cx);
            }
            Leaving::RemoveServer { id } => self.remove_server(id, cx),
        }
        self.sync_downloads();
        self.drop_foreign_rows();
    }

    fn forget_profile(
        &mut self,
        server_url: &str,
        user_id: &str,
        keep: bool,
        cx: &mut Context<Self>,
    ) {
        if self.cache.delete_profile(Some(server_url), user_id).is_err() {
            self.show_toast(tr("Could not remove this profile"), true, cx);
            return;
        }
        let server = self.saved_servers.iter().find(|s| s.matches_url(server_url));
        if let Some(server) = server.filter(|_| !keep) {
            self.progress.forget_user(&server.id, user_id);
        }
        self.saved_accounts_changed(false, cx);
    }

    fn remove_server(&mut self, id: &str, cx: &mut Context<Self>) {
        let Some(server) = self.saved_servers.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        if self.cache.remove_server(id).is_err() {
            self.show_toast(tr("Could not remove server"), true, cx);
            return;
        }
        self.progress.forget_server(id);
        let active = self.active_session.as_ref();
        let removed_active = active.is_some_and(|a| server.matches_url(&a.server_url));
        self.persist_from_cache();
        if removed_active {
            let _ = self.cache.set_active_session(None);
            self.active_session = None;
            self.federation_settings = Default::default();
            self.apply_copy_choice();
            self.session_auth_failed = false;
            self.server_ping_ms = None;
            self.server_version = None;
            self.is_loading_content = false;
            self.clear_server_session_content(cx);
            self.content_generation = self.content_generation.wrapping_add(1);
            if self.saved_servers.is_empty() {
                self.active_modal = Some(ActiveModal::StartupWizard);
            }
        } else {
            self.saved_accounts_changed(false, cx);
        }
        cx.notify();
    }
}

/// Never on another drive than the one that was chosen.
fn use_chosen_folder(
    downloads: &Downloads,
    chosen: &Mutex<Option<PathBuf>>,
) -> Result<(), String> {
    let chosen = chosen.lock().unwrap_or_else(|e| e.into_inner()).clone();
    let folder = chosen.unwrap_or_else(|| {
        let own = default_root();
        let _ = std::fs::create_dir_all(&own);
        own
    });
    downloads.set_root(folder.clone()).map_err(|_| missing_folder(&folder))
}

fn missing_folder(folder: &Path) -> String {
    const SHOWN: usize = 48;
    // The message is one line, and a long path would push its beginning out of the window.
    let mut path = folder.display().to_string();
    let more = path.chars().count().saturating_sub(SHOWN);
    if more > 0 {
        path = format!("…{}", path.chars().skip(more).collect::<String>());
    }
    trf(
        "The folder for downloads isn't there: {}. Connect its drive, or choose another folder on the Downloads page.",
        &[&path],
    )
}

/// Find the version to download, asking the server when `one` came without its versions.
async fn with_source(
    jf: &crate::backend::jellyfin::JellyfinService,
    one: Asked,
) -> anyhow::Result<Wanted> {
    let Asked { account, item, source, session, copies } = one;
    let find = |item: &MediaItem| {
        let mut sources = item.media_sources.iter().flatten().filter(|s| {
            s.origin_server_id.as_ref().is_none_or(|id| *id == account.server_id)
        });
        match &source {
            Some(key) => sources.find(|s| s.id == key.source_id),
            None => sources.next(),
        }
        .cloned()
    };
    if let Some(source) = find(&item) {
        return Ok(Wanted { account, item, source, copies });
    }
    let (url, user, token) = (&session.server_url, &session.user_id, &session.token);
    let item = jf.fetch_typed_item_details(url, user, &item.id, token).await?;
    let found = find(&item);
    let source = found.ok_or_else(|| anyhow::anyhow!(tr("The server has no file for this title")))?;
    Ok(Wanted { account, item, source, copies })
}

/// Delete downloads with their files, or say what is in the way.
pub async fn delete(
    downloads: crustyfin_core::downloads::Downloads,
    ids: Vec<String>,
) -> Result<(), String> {
    let mut tries = 0;
    loop {
        let Err(err) = downloads.remove_all(ids.clone()).await else {
            return Ok(());
        };
        tries += 1;
        if tries == DELETE_TRIES {
            log::warn!("Downloads can't be deleted: {err:#}");
            let text = tr("Some files couldn't be deleted. Another program may be using them.");
            return Err(text.into());
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}
