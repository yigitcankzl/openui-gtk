//! Instance counters for leak checks, tests and inspectors.
//!
//! GTK runs on one thread, so these are thread-local counters of the GTK thread. They count
//! live objects the SDK owns (views, scheduled renders, timers, query wake-ups) and a few
//! cumulative operations (child moves). RSS alone does not show a leak; these do.

use std::cell::Cell;

thread_local! {
    static LIVE_SESSIONS: Cell<usize> = const { Cell::new(0) };
    static SCHEDULED_RENDERS: Cell<usize> = const { Cell::new(0) };
    static WAKE_TIMERS: Cell<usize> = const { Cell::new(0) };
    static TIMER_SOURCES: Cell<usize> = const { Cell::new(0) };
    static CHILD_MOVES: Cell<u64> = const { Cell::new(0) };
    static ANIMATIONS: Cell<usize> = const { Cell::new(0) };
    static ANIMATIONS_STARTED: Cell<u64> = const { Cell::new(0) };
}

/// A snapshot of the SDK's live objects on this thread.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct Counters {
    /// Views whose internal session is still alive (dropped views must reach 0).
    pub live_sessions: usize,
    /// Render passes scheduled on the main context and not run or cancelled yet.
    pub scheduled_renders: usize,
    /// GLib timeouts waiting to wake a query refresh (`Query` with a refresh interval).
    pub wake_timers: usize,
    /// Ticking sources of running `Timer` widgets.
    pub timer_sources: usize,
    /// Child widgets moved inside their container since the thread started (cumulative).
    pub child_moves: u64,
    /// Motion: animations running or waiting for their stagger delay (enter, count-up, slide).
    /// Every one ends by itself; a dropped view ends its own at once.
    pub animations: usize,
    /// Motion: animations started since the thread started (cumulative).
    pub animations_started: u64,
}

/// The counters of the calling (GTK) thread.
pub fn counters() -> Counters {
    Counters {
        live_sessions: LIVE_SESSIONS.get(),
        scheduled_renders: SCHEDULED_RENDERS.get(),
        wake_timers: WAKE_TIMERS.get(),
        timer_sources: TIMER_SOURCES.get(),
        child_moves: CHILD_MOVES.get(),
        animations: ANIMATIONS.get(),
        animations_started: ANIMATIONS_STARTED.get(),
    }
}

fn add(c: &'static std::thread::LocalKey<Cell<usize>>, delta: isize) {
    c.with(|v| v.set(v.get().saturating_add_signed(delta)));
}

pub(crate) fn session(delta: isize) {
    add(&LIVE_SESSIONS, delta);
}

pub(crate) fn scheduled_render(delta: isize) {
    add(&SCHEDULED_RENDERS, delta);
}

pub(crate) fn wake_timer(delta: isize) {
    add(&WAKE_TIMERS, delta);
}

pub(crate) fn timer_source(delta: isize) {
    add(&TIMER_SOURCES, delta);
}

pub(crate) fn child_moves(n: u64) {
    CHILD_MOVES.with(|v| v.set(v.get() + n));
}

pub(crate) fn animation(delta: isize) {
    add(&ANIMATIONS, delta);
}

pub(crate) fn animation_started() {
    ANIMATIONS_STARTED.with(|v| v.set(v.get() + 1));
}
