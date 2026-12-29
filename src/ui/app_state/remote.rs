//! Being controlled by a phone, or any other Jellyfin app, through the servers this computer is
//! signed in to. The core keeps the links; this feeds them and carries out what comes in.

use std::sync::atomic::{AtomicUsize, Ordering};

use gpui::App;
use tokio::sync::mpsc;

use super::*;
use crate::ui::components::inbuilt_player_view::Sign;
use crate::ui::media_controls::{self, MediaCommand};
use crustyfin_core::remote::{
    self, LinkAddress, RemoteAction, RemoteCapabilities, RemoteCommand, RemoteEvent, RemoteTarget,
    TitleAt,
};

/// How many commands may wait to be carried out. Nobody means more than that.
const MAX_WAITING: usize = 64;
/// How far a skip goes, like the player's own buttons.
const SKIP_SECS: f64 = 10.0;

pub struct RemoteControl {
    /// The saved setting.
    on: bool,
    target: Option<RemoteTarget>,
    /// Counts the titles started or asked for, so that only the last one starts.
    order: u64,
    /// The server a title that a remote sent is being looked up on.
    looking_up: Option<String>,
    external_players: Arc<AtomicUsize>,
    /// Nobody has closed the message yet that a phone can control this computer.
    news: bool,
}

/// An external player that is being started or is open. Counted for the whole computer, so
/// switching profiles doesn't forget it.
pub struct ExternalPlayer(Arc<AtomicUsize>);

impl Drop for ExternalPlayer {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl RemoteControl {
    pub fn new(cache: &CacheManager) -> Self {
        Self {
            on: remote::enabled(cache),
            target: None,
            order: 0,
            looking_up: None,
            external_players: Arc::default(),
            news: false,
        }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    /// A title that is still being looked up doesn't start any more. Returns the number of the
    /// one that starts instead, for [`Self::is_newest`].
    pub fn call_off(&mut self) -> u64 {
        self.order += 1;
        self.looking_up = None;
        self.order
    }

    /// Whether no other title was started or asked for since [`Self::call_off`] gave `order`.
    pub fn is_newest(&self, order: u64) -> bool {
        self.order == order
    }

    pub fn external_player(&self) -> ExternalPlayer {
        self.external_players.fetch_add(1, Ordering::AcqRel);
        ExternalPlayer(self.external_players.clone())
    }
}

/// Take commands from now on, and carry them out one after the other.
pub fn attach(state: &Entity<CrustyFinState>, cx: &mut App) {
    let (commands_tx, mut commands) = mpsc::channel(MAX_WAITING);
    let (events_tx, mut events) = mpsc::unbounded_channel();
    let on_event = move |event| match event {
        RemoteEvent::Command(command) => {
            if commands_tx.try_send(command).is_err() {
                log::warn!("Too many remote commands at once; one was dropped");
            }
        }
        event => {
            let _ = events_tx.send(event);
        }
    };
    state.update(cx, |state, _| {
        let target = RemoteTarget::new(state.jellyfin.clone(), state.remote_abilities(), on_event);
        state.remote.target = Some(target);
        state.sync_remote();
    });
    let weak = state.downgrade();
    cx.spawn(async move |cx| {
        while let Some(command) = commands.recv().await {
            let done = cx.update(|cx| {
                let state = weak.upgrade()?;
                carry_out(&state, command, cx);
                Some(())
            });
            if !matches!(done, Ok(Some(()))) {
                break;
            }
        }
    })
    .detach();
    let weak = state.downgrade();
    cx.spawn(async move |cx| {
        while let Some(event) = events.recv().await {
            if weak.update(cx, |state, cx| state.note_remote_event(event, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
}

fn carry_out(state: &Entity<CrustyFinState>, command: RemoteCommand, cx: &mut App) {
    if !command.is_current() {
        return;
    }
    if let Some(title) = command.title() {
        state.update(cx, |state, cx| state.play_remote(command, title, cx));
        return;
    }
    let server = &command.server_id;
    if command.action == RemoteAction::Stop {
        state.update(cx, |state, _| {
            if state.remote.looking_up.as_ref() == Some(server) {
                state.remote.call_off();
            }
        });
    }
    let read = state.read(cx);
    // It only works a video from its own server: never music, nor another server's film.
    let video = media_controls::video_session(read, cx).filter(|s| read.is_on(&s.item, server));
    let Some(session) = video.cloned() else {
        return;
    };
    let position = session.player.snapshot().position_secs;
    let changes = Sign::change(&session.player);
    let (command, sign) = match command.action {
        RemoteAction::Play { .. } => return,
        RemoteAction::Stop => (MediaCommand::Stop, None),
        RemoteAction::Resume => (MediaCommand::Play, Some(changes)),
        RemoteAction::Pause => (MediaCommand::Pause, Some(changes)),
        RemoteAction::PlayPause => (MediaCommand::PlayPause, Some(changes)),
        RemoteAction::Next => (MediaCommand::Next, Some(changes)),
        RemoteAction::Previous => (MediaCommand::Previous, Some(Sign::At(0.0))),
        RemoteAction::SeekTo(secs) => (MediaCommand::SeekTo(secs), Some(Sign::At(secs))),
        RemoteAction::SkipBack => {
            let to = Sign::At((position - SKIP_SECS).max(0.0));
            (MediaCommand::Skip(-SKIP_SECS), Some(to))
        }
        RemoteAction::SkipForward => {
            let to = Sign::At(position + SKIP_SECS);
            (MediaCommand::Skip(SKIP_SECS), Some(to))
        }
        RemoteAction::Volume(percent) => (MediaCommand::SetVolume(percent), Some(changes)),
        RemoteAction::VolumeBy(by) => (MediaCommand::VolumeBy(by), Some(changes)),
        RemoteAction::Mute(muted) => (MediaCommand::Mute(muted), Some(changes)),
        RemoteAction::Audio(index) => (MediaCommand::Audio(index), Some(changes)),
        RemoteAction::Subtitle(index) => (MediaCommand::Subtitle(index), Some(changes)),
        RemoteAction::ToggleFullscreen => (MediaCommand::ToggleFullscreen, Some(changes)),
    };
    media_controls::run_command(state, command, cx);
    // The remote takes the next report as the answer, also when nothing changed.
    if let Some(sign) = sign {
        session.awaited.ask(sign);
    }
}

impl CrustyFinState {
    /// Whether `item` comes from the server saved as `server`.
    fn is_on(&self, item: &MediaItem, server: &str) -> bool {
        match item.origin_server_id.as_deref().filter(|id| !id.is_empty()) {
            Some(id) => id == server,
            None => self
                .federated_sessions
                .iter()
                .any(|m| m.is_primary && m.tag.server_id == server),
        }
    }

    fn remote_abilities(&self) -> RemoteCapabilities {
        RemoteCapabilities {
            plays_video: self.why_not_play_remote().is_none(),
            volume: true,
            fullscreen: true,
        }
    }

    /// Why this computer can't play what a remote sends, if it can't.
    fn why_not_play_remote(&self) -> Option<&'static str> {
        if self.remote.external_players.load(Ordering::Acquire) > 0 {
            Some("another player is open")
        } else if mpv_runner::find_libmpv_library().is_none() {
            Some("the built-in player isn't installed")
        } else {
            None
        }
    }

    /// Keep the links in line with the servers in use, and remotes with what this computer can
    /// do. Changes nothing when both are the same, so call it freely.
    pub(super) fn sync_remote(&self) {
        let Some(target) = self.remote.target.as_ref().filter(|_| self.remote.on) else {
            return;
        };
        target.set_capabilities(self.remote_abilities());
        let pool = self.pool_view();
        let servers = pool.members().iter().map(|(tag, session)| LinkAddress {
            server_id: tag.server_id.clone(),
            url: session.server_url.clone(),
            user_id: session.user_id.clone(),
            token: session.token.clone(),
        });
        target.set_servers(servers.collect());
    }

    /// Whether it could be saved.
    pub fn set_remote_control(&mut self, on: bool, cx: &mut Context<Self>) -> bool {
        if remote::set_enabled(&self.cache, on).is_err() {
            self.show_toast(tr("Could not save this setting"), true, cx);
            return false;
        }
        self.remote.on = on;
        crustyfin_core::use_computer_name(on);
        if on {
            self.sync_remote();
        } else {
            self.remote.call_off();
            if let Some(target) = &self.remote.target {
                target.turn_off();
            }
            self.close_remote_news(cx);
        }
        cx.notify();
        true
    }

    /// The message that a phone can control this computer. It stays until someone closes it, also
    /// over a restart. Other messages only cover it for as long as they last.
    pub fn remote_news(&self) -> Option<ToastMessage> {
        (self.remote.news && self.active_session.is_some()).then(|| ToastMessage {
            id: 0,
            message: tr("Your phone can now control CrustyFin here. You can turn this off in Settings.").into(),
            is_error: false,
            action: Some(ToastAction::CloseRemoteNews),
        })
    }

    pub fn close_remote_news(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.remote.news) {
            if let Err(err) = remote::set_introduced(&self.cache) {
                log::warn!("The message about remote control will come back: {err:#}");
            }
            cx.notify();
        }
    }

    /// The names of the servers remote control doesn't get through to.
    pub fn remote_blocked(&self) -> Vec<String> {
        let blocked = self.remote.target.as_ref().map(RemoteTarget::blocked);
        let name = |id: String| {
            let mut members = self.federated_sessions.iter();
            let member = members.find(|m| m.tag.server_id == id)?;
            Some(member.tag.server_name.clone())
        };
        blocked.into_iter().flatten().filter_map(name).collect()
    }

    fn note_remote_event(&mut self, event: RemoteEvent, cx: &mut Context<Self>) {
        match event {
            RemoteEvent::Command(_) => {}
            RemoteEvent::Ready { server_id } => {
                // The server forgot what plays here while the link was down.
                let session = media_controls::video_session(self, cx);
                if let Some(session) = session.filter(|s| self.is_on(&s.item, &server_id)) {
                    session.awaited.ask(Sign::None);
                }
                if self.why_not_play_remote().is_none() && !remote::introduced(&self.cache) {
                    self.remote.news = true;
                    cx.notify();
                }
            }
            RemoteEvent::StatusChanged => cx.notify(),
            RemoteEvent::SignInRefused { server_id, token } => {
                self.recheck_member(&server_id, &token, cx);
            }
        }
    }

    /// Play a title a remote sent, in the built-in player.
    fn play_remote(&mut self, command: RemoteCommand, title: TitleAt, cx: &mut Context<Self>) {
        if self.refuses_remote_title() {
            return;
        }
        let Some((tag, session)) = self.pool_view().get(Some(&title.server_id)).cloned() else {
            return;
        };
        let order = self.remote.call_off();
        self.remote.looking_up = Some(title.server_id.clone());
        let jf = self.jellyfin.clone();
        cx.spawn(async move |this: WeakEntity<Self>, cx| {
            let start_secs = title.start_secs;
            let found = crate::tokio_rt::run_tokio(async move {
                title.fetch(&jf, &tag, &session).await
            })
            .await;
            let _ = this.update(cx, |state, cx| {
                if !state.remote.is_newest(order) {
                    return;
                }
                state.remote.looking_up = None;
                if !command.is_current() || state.refuses_remote_title() {
                    return;
                }
                let mut found = match found {
                    Ok(found) => found,
                    Err(err) => {
                        // Whoever sent it is told there that it didn't start.
                        let reason = crate::backend::jellyfin::user_facing_error(&err);
                        log::warn!("Couldn't look up what a remote sent: {reason}");
                        return;
                    }
                };
                // Its copies on other servers are marked too once it has been watched.
                if let Some(known) = state.known_card(&found.item) {
                    found.item.merged_origins = known.merged_origins.clone();
                }
                // A dialog would cover the video.
                state.active_modal = None;
                let engine = MpvEngineSettings {
                    playback_mode: PlaybackEngineMode::Inbuilt,
                    ..state.mpv_settings.clone()
                };
                state.spawn_mpv_for_item(
                    found.item,
                    Some(found.source),
                    found.tracks.audio,
                    found.tracks.subtitle,
                    false,
                    state.media_prefs.clone(),
                    engine,
                    PlayedAs::Remote { start_secs },
                    cx,
                );
            });
        })
        .detach();
    }

    fn refuses_remote_title(&self) -> bool {
        let editing = matches!(
            self.active_modal,
            Some(ActiveModal::EditMetadata { .. } | ActiveModal::EditImages { .. })
        );
        let why = editing.then_some("a title is being edited");
        let why = why.or_else(|| self.why_not_play_remote());
        if let Some(why) = why {
            log::info!("Not playing what a remote sent: {why}");
        }
        why.is_some()
    }

    /// A list's entry for `item` that knows its copies on other servers.
    fn known_card(&self, item: &MediaItem) -> Option<&MediaItem> {
        let here = |m: &&MediaItem| {
            !m.merged_origins.is_empty() && m.has_origin(item.origin_server_id.as_deref(), &item.id)
        };
        let lists = [
            &self.movies_catalog,
            &self.details_episodes,
            &self.continue_watching,
            &self.next_up_shows,
            &self.recently_added,
            &self.recently_added_movies,
            &self.recently_added_shows,
        ];
        let tabs = self.library_items.values();
        let libraries = self.recent_libraries.iter().map(|row| &row.items);
        lists.into_iter().chain(libraries).chain(tabs).flatten().find(here)
    }
}
