//! Who is right about a title: this device or its server. When it can't be told, the server is,
//! so that old progress never overwrites newer progress made elsewhere.

use super::{Left, Mark, Note};
use crate::jellyfin::ItemMarks;
use crate::library::TICKS_PER_SECOND;

/// So far apart may two times be and still not say which came first.
const CLOCKS_APART_SECS: i64 = 300;
/// Nobody misses less than this.
const NEARBY_SECS: f64 = 15.0;
/// So far apart may the time sent and the time the server gives back for it be.
const SAME_WATCH_SECS: i64 = 60;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Verdict {
    /// The server has all of it, or knows better.
    Over,
    /// The server has the mark already. What is left is judged again. `ours`: by what this
    /// device told it.
    Marked {
        ours: bool,
    },
    SendMark(Mark),
    SendLeft,
}

/// `server` is what the server has now. The times in `note` are by the server's clock.
pub(super) fn judge(note: &Note, server: &ItemMarks) -> Verdict {
    if let Some(mark) = note.mark {
        if note.left.as_ref().is_some_and(Left::was_reported) {
            // The server heard of a later playback. The mark would undo what it has of that.
            return Verdict::Marked { ours: false };
        }
        if let Some(ours) = is_marked(mark, note.base.as_ref(), server) {
            return Verdict::Marked { ours };
        }
        let at = note.left.as_ref().map_or(mark.at, |l| l.at.max(mark.at));
        return if server_wins(note.base.as_ref(), server, at) {
            Verdict::Over
        } else {
            Verdict::SendMark(mark)
        };
    }
    let Some(left) = &note.left else {
        return Verdict::Over;
    };
    let over = if left.was_reported() {
        !is_news(left, server)
    } else {
        let there = secs(server);
        (there - left.resume_secs()).abs() < NEARBY_SECS
            || server_wins(note.base.as_ref(), server, left.at)
    };
    if over {
        Verdict::Over
    } else {
        Verdict::SendLeft
    }
}

fn secs(server: &ItemMarks) -> f64 {
    server.playback_position_ticks as f64 / TICKS_PER_SECOND as f64
}

/// Whether the server has `mark`, and then whether it has it from here.
fn is_marked(mark: Mark, base: Option<&ItemMarks>, server: &ItemMarks) -> Option<bool> {
    if server.played != mark.watched {
        return None;
    }
    if !mark.watched {
        // The mark takes the place away too, so with one there it hasn't arrived.
        let has_no_place = server.playback_position_ticks == 0;
        return has_no_place.then(|| server.last_played().is_none());
    }
    let ours = server
        .last_played()
        .is_some_and(|at| (at - mark.at).abs() <= SAME_WATCH_SECS);
    // It was watched before, so that it is watched says nothing about this time.
    let again = base.is_some_and(|b| b.played);
    (ours || !again).then_some(ours)
}

/// Whether the title changed on the server since `base`, and not clearly before `at`.
fn server_wins(base: Option<&ItemMarks>, server: &ItemMarks, at: i64) -> bool {
    match base {
        Some(base) if base.same_as(server) => false,
        // Marking a title by hand isn't dated.
        Some(base) if base.last_played() == server.last_played() => true,
        None if server.same_as(&ItemMarks::default()) => false,
        _ => server
            .last_played()
            .is_none_or(|there| there > at - CLOCKS_APART_SECS),
    }
}

/// For a playback the server heard of while it lasted, so that its state is partly from here.
fn is_news(left: &Left, server: &ItemMarks) -> bool {
    // Jellyfin 12 dates a title when it is begun and with each report after its first 5 %, older
    // versions only when it is begun. What was reported from here isn't later than the note.
    let played_since = server
        .last_played()
        .is_some_and(|at| at > left.at + CLOCKS_APART_SECS);
    let marked_since = server.played && !left.was_played;
    // It dated the title when this began, and only marking it as unwatched takes the date away.
    // A place dropped in the first 5 % leaves it.
    let unmarked_since = left.begun && !server.played && server.last_played().is_none();
    let is_there = secs(server) >= left.position_secs - NEARBY_SECS;
    let seen = server.played && left.seen_through();
    !played_since && !marked_since && !unmarked_since && !is_there && !seen
}
