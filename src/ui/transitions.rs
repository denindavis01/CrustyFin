use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use gpui::{App, Window};

#[derive(Debug, Clone)]
struct TransitionEntry {
    current: f32,
    start: f32,
    target: f32,
    started_at: Instant,
    duration_ms: u64,
}

#[derive(Default)]
struct TransitionStore {
    entries: HashMap<String, TransitionEntry>,
    ticker_active: bool,
}

static STORE: LazyLock<Mutex<TransitionStore>> = LazyLock::new(|| Mutex::new(TransitionStore::default()));

fn ease_out_quint(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u * u * u
}

pub fn get_or_init(key: &str, default_value: f32) -> f32 {
    let mut store = STORE.lock().unwrap();
    if let Some(entry) = store.entries.get_mut(key) {
        if (entry.current - entry.target).abs() > 0.001 {
            let elapsed = entry.started_at.elapsed().as_secs_f32() * 1000.0;
            let raw_t = if entry.duration_ms == 0 {
                1.0
            } else {
                (elapsed / entry.duration_ms as f32).clamp(0.0, 1.0)
            };
            let eased = ease_out_quint(raw_t);
            entry.current = entry.start + (entry.target - entry.start) * eased;
            if raw_t >= 1.0 {
                entry.current = entry.target;
            }
        }
        entry.current
    } else {
        store.entries.insert(
            key.to_string(),
            TransitionEntry {
                current: default_value,
                start: default_value,
                target: default_value,
                started_at: Instant::now(),
                duration_ms: 0,
            },
        );
        default_value
    }
}

pub fn set_target(key: &str, target: f32, duration_ms: u64, window: &mut Window, cx: &App) {
    let mut need_spawn = false;
    {
        let mut store = STORE.lock().unwrap();
        let now = Instant::now();
        let cur = if let Some(entry) = store.entries.get_mut(key) {
            if (entry.target - target).abs() < 0.001 {
                return;
            }
            let elapsed = entry.started_at.elapsed().as_secs_f32() * 1000.0;
            let raw_t = if entry.duration_ms == 0 {
                1.0
            } else {
                (elapsed / entry.duration_ms as f32).clamp(0.0, 1.0)
            };
            entry.current = entry.start + (entry.target - entry.start) * ease_out_quint(raw_t);
            entry.start = entry.current;
            entry.target = target;
            entry.started_at = now;
            entry.duration_ms = duration_ms;
            entry.current
        } else {
            let start = target;
            store.entries.insert(
                key.to_string(),
                TransitionEntry {
                    current: start,
                    start,
                    target,
                    started_at: now,
                    duration_ms,
                },
            );
            start
        };

        if (cur - target).abs() > 0.001 && !store.ticker_active {
            store.ticker_active = true;
            need_spawn = true;
        }
    }

    if need_spawn {
        window
            .spawn(cx, async move |cx| {
                loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(8))
                        .await;

                    let any_active = {
                        let mut store = STORE.lock().unwrap();
                        let mut moving = false;
                        for entry in store.entries.values_mut() {
                            if (entry.current - entry.target).abs() > 0.001 {
                                let elapsed = entry.started_at.elapsed().as_secs_f32() * 1000.0;
                                let raw_t = if entry.duration_ms == 0 {
                                    1.0
                                } else {
                                    (elapsed / entry.duration_ms as f32).clamp(0.0, 1.0)
                                };
                                entry.current =
                                    entry.start + (entry.target - entry.start) * ease_out_quint(raw_t);
                                if raw_t >= 1.0 {
                                    entry.current = entry.target;
                                } else {
                                    moving = true;
                                }
                            }
                        }
                        if !moving {
                            store.ticker_active = false;
                        }
                        moving
                    };

                    let updated = cx.update(|window, _| {
                        window.refresh();
                    });
                    if updated.is_err() || !any_active {
                        if !any_active {
                            STORE.lock().unwrap().ticker_active = false;
                        }
                        break;
                    }
                }
            })
            .detach();
    }
}

pub fn is_hover_animated(key: &str) -> f32 {
    get_or_init(key, 0.0)
}

#[cfg(test)]
mod tests {
    use super::ease_out_quint;

    #[test]
    fn ease_out_quint_is_monotonic_and_clamped() {
        assert_eq!(ease_out_quint(-0.5), 0.0);
        assert_eq!(ease_out_quint(0.0), 0.0);
        assert!(ease_out_quint(0.25) > 0.7);
        assert!(ease_out_quint(0.5) > ease_out_quint(0.25));
        assert_eq!(ease_out_quint(1.0), 1.0);
        assert_eq!(ease_out_quint(2.0), 1.0);
    }
}
