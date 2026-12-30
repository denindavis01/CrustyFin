//! Going on with another stream of the video that is playing: another quality, or a track the
//! server has to put into the stream. The old player plays on until the new stream is there, then
//! a new one takes its place, in the player or in picture-in-picture, within the same playback.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crustyfin_core::quality::KeepOriginal;
use crustyfin_core::reporter::{PlayMethod, Rebind, new_play_session_id};
use gpui::{App, Entity, WindowHandle};
use tokio::task::AbortHandle;

use super::app_state::CrustyFinState;
use super::components::inbuilt_player_view::{
    InbuiltPipView, InbuiltPlaybackSession, InbuiltPlayerView,
};
use crate::backend::inbuilt_player::InbuiltPlaybackRequest;
use crate::backend::lower_quality::{StreamInfo, answered};
use crate::backend::track_map::TrackMap;
use crate::i18n::{tr, trf};

/// What the viewer wants to see and hear, with tracks by the server's numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wanted {
    /// `None`: the file itself.
    pub limit: Option<u32>,
    pub audio: Option<i32>,
    pub subtitle: Option<i32>,
}

#[derive(Default)]
struct Ask {
    count: u64,
    wanted: Option<Wanted>,
    asking: Option<AbortHandle>,
    /// The quality picked in the player. It holds until the player is closed.
    picked: Option<Option<u32>>,
}

/// The stream being asked for, if any. Every copy of a playback's session shares it.
#[derive(Clone, Default)]
pub struct AskedStream(Arc<Mutex<Ask>>);

impl AskedStream {
    /// For the next episode: only the quality picked goes along.
    pub fn next_title(&self) -> Self {
        let picked = self.picked();
        Self(Arc::new(Mutex::new(Ask { picked, ..Ask::default() })))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Ask> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn picked(&self) -> Option<Option<u32>> {
        self.lock().picked
    }

    fn wanted(&self) -> Option<Wanted> {
        self.lock().wanted
    }

    /// Nothing asked for before counts any more.
    fn ask(&self, wanted: Option<Wanted>) -> u64 {
        let mut ask = self.lock();
        ask.count += 1;
        ask.wanted = wanted;
        if let Some(asking) = ask.asking.take() {
            asking.abort();
        }
        ask.count
    }

    /// The playback is over, and nothing is wanted for it any more.
    pub fn call_off(&self) {
        self.ask(None);
    }

    fn is_newest(&self, count: u64) -> bool {
        self.lock().count == count
    }

    fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// What is wanted by now: what was last asked for, else what plays.
pub fn wanted_now(sess: &InbuiltPlaybackSession) -> Wanted {
    if let Some(wanted) = sess.asked.wanted() {
        return wanted;
    }
    let (stream, snap) = (sess.player.stream(), sess.player.snapshot());
    let limit = stream.limit.or(stream.asking);
    if snap.tracks.is_empty() {
        let (audio, subtitle) = stream.starts_with;
        return Wanted { limit, audio, subtitle };
    }
    let (audio, shown) = stream.track_map.playing(&snap);
    let coming = snap.sub_wanted.and_then(|url| stream.track_map.file_index(&url));
    let subtitle = coming.or(shown.filter(|i| *i >= 0));
    Wanted { limit, audio, subtitle }
}

/// What it takes to show other subtitles on a converted stream.
#[derive(Debug, PartialEq, Eq)]
enum SubtitleStep {
    Nothing,
    Hide,
    /// The server sends them beside the stream.
    Load,
    /// They have to be drawn into the picture, or out of it.
    NewStream,
}

fn subtitle_step(map: &TrackMap, wanted: Option<i32>) -> SubtitleStep {
    match (map.drawn, wanted) {
        (None, None) => SubtitleStep::Hide,
        (None, Some(index)) if map.file(index).is_some() => SubtitleStep::Load,
        (drawn, wanted) if drawn == wanted => SubtitleStep::Nothing,
        _ => SubtitleStep::NewStream,
    }
}

/// Whether `stream` can show what is wanted, whatever quality that was to be in.
fn has_tracks(stream: &StreamInfo, wanted: &Wanted) -> bool {
    let has_sound = wanted.audio.is_none() || wanted.audio == stream.starts_with.0;
    has_sound && subtitle_step(&stream.track_map, wanted.subtitle) != SubtitleStep::NewStream
}

/// The viewer picked a quality in the player.
pub fn pick_quality(
    state: &Entity<CrustyFinState>,
    sess: &InbuiltPlaybackSession,
    limit: Option<u32>,
    cx: &mut App,
) {
    sess.asked.lock().picked = Some(limit);
    let wanted = wanted_now(sess);
    if wanted.limit != limit {
        change_stream(state, sess, Wanted { limit, ..wanted }, cx);
    }
}

pub fn choose_audio(
    state: &Entity<CrustyFinState>,
    sess: &InbuiltPlaybackSession,
    index: i32,
    cx: &mut App,
) {
    let wanted = Wanted { audio: Some(index), ..wanted_now(sess) };
    let stream = sess.player.stream();
    let mut has_it = true;
    if stream.limit.is_none() {
        let tracks = sess.player.snapshot().tracks;
        if let Some(id) = stream.track_map.mpv_id("audio", index, &tracks) {
            sess.player.set_audio_track(&id);
        }
    } else {
        has_it = has_tracks(&stream, &wanted);
    }
    // A stream being asked for is to have it too.
    if !has_it || sess.asked.wanted().is_some() {
        change_stream(state, sess, wanted, cx);
    }
}

pub fn choose_subtitle(
    state: &Entity<CrustyFinState>,
    sess: &InbuiltPlaybackSession,
    index: Option<i32>,
    cx: &mut App,
) {
    let wanted = Wanted { subtitle: index, ..wanted_now(sess) };
    let stream = sess.player.stream();
    let mut has_it = true;
    if stream.limit.is_some() {
        match subtitle_step(&stream.track_map, index) {
            SubtitleStep::Nothing => {}
            SubtitleStep::Hide => sess.player.set_subtitles_visible(false),
            SubtitleStep::Load => {
                if let Some(file) = index.and_then(|i| stream.subtitle_file(i)) {
                    sess.player.show_subtitle_file(file);
                }
            }
            SubtitleStep::NewStream => has_it = false,
        }
    } else if let Some(index) = index {
        let tracks = sess.player.snapshot().tracks;
        if let Some(id) = stream.track_map.mpv_id("sub", index, &tracks) {
            sess.player.set_subtitle_track(&id);
            sess.player.set_subtitles_visible(true);
        }
    } else {
        // Hidden rather than off: turning them on again is instant.
        sess.player.set_subtitles_visible(false);
    }
    if !has_it || sess.asked.wanted().is_some() {
        change_stream(state, sess, wanted, cx);
    }
}

/// The viewer picked another track of the file that plays, by mpv's id, or turned its subtitles
/// off. A stream on its way is to have that too.
pub fn file_track_picked(
    state: &Entity<CrustyFinState>,
    sess: &InbuiltPlaybackSession,
    kind: &str,
    id: Option<&str>,
    cx: &mut App,
) {
    let Some(wanted) = sess.asked.wanted() else {
        return;
    };
    let (map, tracks) = (&sess.player.stream().track_map, sess.player.snapshot().tracks);
    let mut picked = tracks.iter().filter(|t| t.track_type == kind);
    let picked = id.and_then(|id| picked.find(|t| t.id.to_string() == id));
    let index = picked.and_then(|t| map.server_index(t));
    if id.is_some() && index.is_none() {
        // The server doesn't have it.
        return;
    }
    let wanted = match kind {
        "sub" => Wanted { subtitle: index, ..wanted },
        _ => Wanted { audio: index, ..wanted },
    };
    change_stream(state, sess, wanted, cx);
}

/// The converted stream broke off: go on with the file, unless something is on its way already.
pub fn recover(state: &Entity<CrustyFinState>, sess: &InbuiltPlaybackSession, cx: &mut App) {
    if sess.asked.wanted().is_some() {
        return;
    }
    let wanted = Wanted { limit: None, ..wanted_now(sess) };
    if change_stream(state, sess, wanted, cx) {
        let text = tr("The server stopped converting this video, so the original plays");
        state.update(cx, |state, cx| state.show_toast(text, true, cx));
    }
}

/// Whether there is no need for another stream, or one is on its way.
fn change_stream(
    state: &Entity<CrustyFinState>,
    sess: &InbuiltPlaybackSession,
    wanted: Wanted,
    cx: &mut App,
) -> bool {
    let current = sess.player.stream();
    if current.asking.is_none()
        && wanted.limit == current.limit
        && (current.limit.is_none() || has_tracks(&current, &wanted))
    {
        // It plays already: only what was being asked for is off.
        sess.asked.ask(None);
        return true;
    }
    let ask = sess.asked.ask(Some(wanted));
    let Some(mut req) = request_for(state.read(cx), sess, wanted) else {
        sess.asked.ask(None);
        let text = tr("The server this title is on isn't connected");
        if sess.player.snapshot().broke_off {
            sess.player.give_up(text.to_owned());
        }
        state.update(cx, |state, cx| state.show_toast(text, true, cx));
        return false;
    };
    let (state, sess) = (state.clone(), sess.clone());
    cx.spawn(async move |cx| {
        if let Some(question) = req.limited.as_mut() {
            let refused = answered(Err(KeepOriginal::Refused));
            let asking = crate::tokio_rt::runtime()
                .spawn(std::mem::replace(&mut question.ask, refused));
            if !sess.asked.is_newest(ask) {
                asking.abort();
                return;
            }
            sess.asked.lock().asking = Some(asking.abort_handle());
            let answer = asking.await.unwrap_or(Err(KeepOriginal::Refused));
            if !sess.asked.is_newest(ask) || sess.reporter.is_stopped() {
                return;
            }
            match answer {
                Ok(stream) => question.ask = answered(Ok(stream)),
                Err(why) => {
                    let current = sess.player.stream();
                    let stays = stays_after(why, &current, &wanted);
                    let _ = cx.update(|cx| {
                        let text = if stays && current.limit.is_some() {
                            Some(tr("The server couldn't change the quality, so it stays as it is"))
                        } else {
                            why.message()
                        };
                        if let Some(text) = text {
                            state.update(cx, |state, cx| state.show_toast(text, true, cx));
                        }
                        cx.refresh_windows();
                    });
                    if stays {
                        sess.asked.ask(None);
                        return;
                    }
                    req.limited = None;
                }
            }
        }
        // Between the player and picture-in-picture, nobody has it for a moment.
        while sess.asked.is_newest(ask) && !sess.reporter.is_stopped() {
            let holder = cx.update(|cx| Holder::of(&state, &sess, cx));
            match holder {
                Ok(Some(holder)) => {
                    let _ = cx.update(|cx| take_over(&state, &sess, holder, req, wanted, cx));
                    return;
                }
                Ok(None) => cx.background_executor().timer(Duration::from_millis(50)).await,
                Err(_) => return,
            }
        }
    })
    .detach();
    true
}

/// Whether the stream that plays goes on when no other could be had. The file does when it is
/// within the limit after all, and when the stream can't show the track that was picked.
fn stays_after(why: KeepOriginal, current: &StreamInfo, wanted: &Wanted) -> bool {
    current.limit.is_none() || (why != KeepOriginal::WithinLimit && has_tracks(current, wanted))
}

/// `sess` as a request for what is wanted.
fn request_for(
    state: &CrustyFinState,
    sess: &InbuiltPlaybackSession,
    wanted: Wanted,
) -> Option<InbuiltPlaybackRequest> {
    let sources = sess.item.media_sources.as_deref().unwrap_or_default();
    let source = sources.iter().find(|s| Some(&s.id) == sess.source_id.as_ref());
    let source = source.map(|s| s.key());
    let subtitle = Some(wanted.subtitle);
    let (item, limit) = (&sess.item, wanted.limit);
    let built = state.build_inbuilt_playback_request(
        item, source.as_ref(), wanted.audio, subtitle, false, limit,
    );
    built.map(|(req, ..)| req)
}

/// Who shows a playback now.
enum Holder {
    Player(Entity<InbuiltPlayerView>),
    Pip(WindowHandle<InbuiltPipView>),
}

impl Holder {
    fn of(
        state: &Entity<CrustyFinState>,
        sess: &InbuiltPlaybackSession,
        cx: &App,
    ) -> Option<Self> {
        let state = state.read(cx);
        let is_it = |s: &InbuiltPlaybackSession| s.asked.is_same(&sess.asked);
        if let Some(view) = &state.active_inbuilt_player
            && view.read(cx).media_session().is_some_and(is_it)
        {
            return Some(Self::Player(view.clone()));
        }
        state.active_pip_session.as_ref().filter(|s| is_it(s))?;
        state.active_pip_window?.downcast().map(Self::Pip)
    }
}

fn take_over(
    state: &Entity<CrustyFinState>,
    old: &InbuiltPlaybackSession,
    holder: Holder,
    mut req: InbuiltPlaybackRequest,
    wanted: Wanted,
    cx: &mut App,
) {
    let snap = old.player.snapshot();
    req.start_seconds = Some(snap.position_secs as u64).filter(|&secs| secs > 0);
    req.initial_volume = Some(snap.volume);
    req.initial_muted = snap.muted;
    req.initial_paused = snap.paused;
    req.initial_speed = Some(snap.speed);
    req.initial_duration = snap.duration_secs;
    // They may have been changed while the server was asked.
    let now = state.read(cx);
    (req.subtitle_style, req.subtitle_font) = (now.subtitle_settings, now.subtitle_font.clone());
    let to_file = req.limited.is_none().then(|| Rebind {
        play_session_id: req.play_session_id.clone().unwrap_or_else(new_play_session_id),
        play_method: PlayMethod::DirectPlay,
        audio_stream_index: wanted.audio,
        subtitle_stream_index: Some(wanted.subtitle.unwrap_or(-1)),
        streams_sound: req.play_session_id.is_some(),
    });
    // First of all, or a last request of its would have the server begin the old conversion again.
    old.player.shutdown();
    let next = match old.with_stream(req) {
        Ok(next) => next,
        Err(err) => {
            old.asked.ask(None);
            let reason = crate::backend::jellyfin::user_facing_error(&err);
            let text = trf("Failed starting inbuilt player: {}", &[&reason]);
            old.player.give_up(text.clone());
            state.update(cx, |state, cx| state.show_toast(text, true, cx));
            return;
        }
    };
    if let Some(to_file) = to_file {
        old.reporter.rebind(to_file);
    }
    old.asked.ask(None);
    match holder {
        Holder::Player(view) => view.update(cx, |view, cx| view.go_on_with(next, cx)),
        Holder::Pip(window) => {
            // Together, or picture-in-picture takes the new player for another playback.
            state.update(cx, |state, _| state.active_pip_session = Some(next.clone()));
            let _ = window.update(cx, |view, _, cx| view.go_on_with(next, cx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(drawn: Option<i32>) -> StreamInfo {
        StreamInfo {
            limit: Some(5_000_000),
            starts_with: (Some(1), drawn),
            track_map: TrackMap {
                audio: vec![1],
                files: vec![("http://s/3.vtt".into(), 3)],
                drawn,
                ..TrackMap::default()
            },
            ..StreamInfo::default()
        }
    }

    #[test]
    fn a_new_stream_is_only_asked_for_when_this_one_cannot_show_the_track() {
        use SubtitleStep::*;
        let plain = stream(None).track_map;
        for (wanted, step) in [(None, Hide), (Some(3), Load), (Some(4), NewStream)] {
            assert_eq!(subtitle_step(&plain, wanted), step, "{wanted:?}");
        }
        // Number 4 is a picture: it can't be taken out of this stream.
        let drawn = stream(Some(4)).track_map;
        for (wanted, step) in [(None, NewStream), (Some(3), NewStream), (Some(4), Nothing)] {
            assert_eq!(subtitle_step(&drawn, wanted), step, "{wanted:?}");
        }
    }

    #[test]
    fn without_another_stream_the_one_that_plays_goes_on_if_it_can() {
        let wanted = |audio, subtitle| Wanted { limit: Some(3_000_000), audio: Some(audio), subtitle };
        let now = stream(None);
        assert!(stays_after(KeepOriginal::TooSlow, &now, &wanted(1, Some(3))));
        assert!(!stays_after(KeepOriginal::TooSlow, &now, &wanted(2, None)), "another sound track");
        assert!(!stays_after(KeepOriginal::Refused, &now, &wanted(1, Some(4))), "drawn subtitles");
        assert!(!stays_after(KeepOriginal::WithinLimit, &now, &wanted(1, None)), "the file is it");
        let file = StreamInfo::default();
        assert!(stays_after(KeepOriginal::NotAllowed, &file, &wanted(2, Some(4))));
    }
}
