//! Shows each video frame when mpv means it to be shown (#19). mpv hands a frame over up to
//! `video-timing-offset` (50 ms) early, so that there is time to draw it. Shown as soon as they are
//! drawn, frames come as unevenly as the GPU draws them, and the picture judders. The pacer keeps a
//! drawn frame until its time, on its own thread, so the next one can be drawn meanwhile.

// Only the OpenGL renderer on Linux paces its frames so far; elsewhere only the tests use this.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

/// The longest a frame is kept. mpv is never this early, so more means its clock was misread.
const MAX_HOLD: Duration = Duration::from_millis(100);

/// The most frames kept. Only a pacer whose thread died gets here: 50 ms is 6 frames at 120 fps.
const MAX_WAITING: usize = 16;

/// How much before its time a frame goes to the window, which takes a moment to wake and draw it.
/// Without this the picture would trail the sound by as much.
pub const SHOW_LEAD: Duration = Duration::from_millis(10);

/// How long until `target`, the `target_time` mpv gives for a frame, in microseconds; negative
/// once it has passed. `now_us` is `mpv_get_time_us()`. None when the frame has no time of its own
/// (0: a redraw), or one that makes no sense.
///
/// render.h promises microseconds, but every mpv from 0.37 on gives nanoseconds. The two are a
/// thousand times apart, and mpv's clock starts with the process, so only one of them can be near.
pub fn until_target_us(target: i64, now_us: i64) -> Option<i64> {
    const NEAR_US: i64 = 1_000_000;
    if target <= 0 {
        return None;
    }
    [target, target / 1000]
        .into_iter()
        .map(|t| t - now_us)
        .find(|d| d.abs() <= NEAR_US)
}

struct Queue<T> {
    /// In the order they were drawn, with times that never go back.
    frames: VecDeque<(Instant, T)>,
    closed: bool,
}

struct Shared<T> {
    queue: Mutex<Queue<T>>,
    changed: Condvar,
}

impl<T> Shared<T> {
    fn lock(&self) -> MutexGuard<'_, Queue<T>> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Dropping it drops the frames still waiting, and returns once `show` can't run any more.
pub struct FramePacer<T: Send + 'static> {
    shared: Arc<Shared<T>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl<T: Send + 'static> FramePacer<T> {
    pub fn new(mut show: impl FnMut(T) + Send + 'static) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            queue: Mutex::new(Queue { frames: VecDeque::new(), closed: false }),
            changed: Condvar::new(),
        });
        let shared_t = shared.clone();
        let thread = thread::Builder::new().name("cf-mpv-pace".into()).spawn(move || {
            while let Some(frame) = next_due(&shared_t) {
                show(frame);
            }
        })?;
        Ok(Self { shared, thread: Some(thread) })
    }

    /// Shows `frame` at `due`, after those already waiting. Without a time, it draws again what
    /// the last one holds: it goes right after that one, or at once.
    pub fn push(&self, frame: T, due: Option<Instant>) {
        let now = Instant::now();
        let mut queue = self.shared.lock();
        let due = due
            .or_else(|| queue.frames.back().map(|(due, _)| *due))
            .unwrap_or(now)
            .min(now + MAX_HOLD);
        // After a seek, a frame can be due before one from the old position.
        for (waiting, _) in &mut queue.frames {
            *waiting = (*waiting).min(due);
        }
        if queue.frames.len() == MAX_WAITING {
            queue.frames.pop_front();
        }
        queue.frames.push_back((due, frame));
        drop(queue);
        self.shared.changed.notify_one();
    }
}

impl<T: Send + 'static> Drop for FramePacer<T> {
    fn drop(&mut self) {
        let mut queue = self.shared.lock();
        queue.closed = true;
        queue.frames.clear();
        drop(queue);
        self.shared.changed.notify_one();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Waits for the next frame's time. None once the pacer is dropped.
fn next_due<T>(shared: &Shared<T>) -> Option<T> {
    let mut queue = shared.lock();
    loop {
        if queue.closed {
            return None;
        }
        let wait = queue
            .frames
            .front()
            .map(|(due, _)| due.saturating_duration_since(Instant::now()));
        queue = match wait {
            Some(Duration::ZERO) => return queue.frames.pop_front().map(|(_, frame)| frame),
            Some(wait) => {
                shared.changed.wait_timeout(queue, wait).unwrap_or_else(|e| e.into_inner()).0
            }
            None => shared.changed.wait(queue).unwrap_or_else(|e| e.into_inner()),
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn reads_the_target_time_in_either_unit() {
        // A minute after mpv's clock started.
        let now = 60_000_000;
        assert_eq!(until_target_us(60_030_000_000, now), Some(30_000), "nanoseconds, as mpv does");
        assert_eq!(until_target_us(60_030_000, now), Some(30_000), "microseconds, as documented");
        assert_eq!(until_target_us(59_990_000_000, now), Some(-10_000), "late");
        assert_eq!(until_target_us(0, now), None, "a redraw");
        assert_eq!(until_target_us(5_000, now), None, "neither unit is near");
        // Right after the start.
        assert_eq!(until_target_us(250_000_000, 200_000), Some(50_000));
    }

    fn pacer() -> (FramePacer<u32>, mpsc::Receiver<(u32, Instant)>) {
        let (tx, rx) = mpsc::channel();
        let pacer = FramePacer::new(move |n| {
            let _ = tx.send((n, Instant::now()));
        });
        (pacer.unwrap(), rx)
    }

    fn next(rx: &mpsc::Receiver<(u32, Instant)>) -> (u32, Instant) {
        rx.recv_timeout(Duration::from_secs(5)).unwrap()
    }

    #[test]
    fn frames_drawn_unevenly_are_never_shown_before_their_time() {
        let (pacer, rx) = pacer();
        let start = Instant::now() + Duration::from_millis(60);
        let due = |n: u32| start + Duration::from_millis(40) * n;
        // Drawn 35, 10 and 30 ms ahead.
        for (n, ahead) in [(0u32, 35u64), (1, 10), (2, 30)] {
            let at = due(n) - Duration::from_millis(ahead);
            thread::sleep(at.saturating_duration_since(Instant::now()));
            pacer.push(n, Some(due(n)));
        }
        for n in 0..3 {
            let (shown, at) = next(&rx);
            assert_eq!(shown, n);
            assert!(at >= due(n));
        }
    }

    #[test]
    fn late_frames_and_redraws_keep_their_order() {
        let (pacer, rx) = pacer();
        let due = Instant::now() + Duration::from_millis(50);
        pacer.push(1, Some(due));
        // Draws frame 1 again: not before it.
        pacer.push(2, None);
        assert_eq!(next(&rx).0, 1);
        let (n, at) = next(&rx);
        assert!(n == 2 && at >= due);
        // With nothing waiting, a redraw and a late frame show at once.
        pacer.push(3, None);
        pacer.push(4, Some(due));
        assert_eq!((next(&rx).0, next(&rx).0), (3, 4));
    }

    #[test]
    fn a_frame_due_sooner_or_far_off_does_not_hold_the_others_up() {
        let (pacer, rx) = pacer();
        let now = Instant::now();
        pacer.push(1, Some(now + Duration::from_secs(60)));
        assert_eq!(next(&rx).0, 1, "kept 100 ms at most");
        pacer.push(2, Some(now + Duration::from_secs(60)));
        pacer.push(3, Some(now));
        assert_eq!((next(&rx).0, next(&rx).0), (2, 3));
    }

    #[test]
    fn frames_do_not_pile_up_when_showing_one_fails() {
        let pacer = FramePacer::new(|_: u32| panic!("on purpose")).unwrap();
        for n in 0..100 {
            pacer.push(n, None);
            assert!(pacer.shared.lock().frames.len() <= MAX_WAITING);
        }
    }

    #[test]
    fn dropping_it_shows_nothing_more() {
        let (pacer, rx) = pacer();
        pacer.push(1, Some(Instant::now() + Duration::from_secs(60)));
        let dropped = Instant::now();
        drop(pacer);
        assert!(dropped.elapsed() < MAX_HOLD);
        assert!(rx.recv().is_err(), "nothing shown, and the thread is gone");
    }
}
