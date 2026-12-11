//! [`ReplayPlayer`]: plays a [`Recording`] on the GLib main context with its recorded timing.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use gtk::glib;

use super::{Recording, StreamEvent};

/// Where a player is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PlayerState {
    /// Created, not started.
    Idle,
    Playing,
    Paused,
    /// Every chunk and the final [`StreamEvent::Done`] were delivered.
    Finished,
    /// [`ReplayPlayer::cancel`] was called; nothing more is delivered.
    Cancelled,
}

type Sink = Box<dyn FnMut(StreamEvent)>;
type Listener = Rc<dyn Fn(PlayerState, usize)>;

struct Inner {
    recording: Recording,
    sink: RefCell<Option<Sink>>,
    next: Cell<usize>,
    state: Cell<PlayerState>,
    speed: Cell<f64>,
    source: RefCell<Option<glib::Source>>,
    /// When the pending timer fires (to resume a pause with the remaining delay).
    due: Cell<Option<Instant>>,
    remaining: Cell<Option<Duration>>,
    listeners: RefCell<Vec<Listener>>,
}

/// Plays a recording into a sink: each chunk as a [`StreamEvent::Chunk`] at its recorded
/// offset (divided by the speed), then [`StreamEvent::Done`] (or an error event for a
/// recording that ended in error or was cancelled). Runs on the thread-default GLib main
/// context; all methods must be called on that thread. Cloning gives another handle.
#[derive(Clone)]
pub struct ReplayPlayer {
    inner: Rc<Inner>,
}

impl std::fmt::Debug for ReplayPlayer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ReplayPlayer")
            .field("id", &self.inner.recording.id)
            .field("state", &self.state())
            .field("position", &self.position())
            .finish()
    }
}

impl ReplayPlayer {
    pub fn new(recording: Recording, sink: impl FnMut(StreamEvent) + 'static) -> Self {
        Self {
            inner: Rc::new(Inner {
                recording,
                sink: RefCell::new(Some(Box::new(sink))),
                next: Cell::new(0),
                state: Cell::new(PlayerState::Idle),
                speed: Cell::new(1.0),
                source: RefCell::new(None),
                due: Cell::new(None),
                remaining: Cell::new(None),
                listeners: RefCell::new(Vec::new()),
            }),
        }
    }

    pub fn recording(&self) -> &Recording {
        &self.inner.recording
    }

    pub fn state(&self) -> PlayerState {
        self.inner.state.get()
    }

    /// Chunks delivered so far.
    pub fn position(&self) -> usize {
        self.inner.next.get()
    }

    pub fn speed(&self) -> f64 {
        self.inner.speed.get()
    }

    /// Calls `f(state, position)` after every chunk and state change.
    pub fn connect_changed(&self, f: impl Fn(PlayerState, usize) + 'static) {
        self.inner.listeners.borrow_mut().push(Rc::new(f));
    }

    /// Playback speed: 1.0 is the recorded timing, 2.0 twice as fast; 0 (or less) delivers
    /// every remaining chunk at once on the next main-loop iteration. Applies to the pending
    /// delay too.
    pub fn set_speed(&self, speed: f64) {
        self.inner.speed.set(if speed.is_finite() { speed } else { 0.0 });
        if self.state() == PlayerState::Playing {
            self.clear_timer();
            self.schedule();
        }
    }

    /// Starts (from `Idle`) or resumes (from `Paused`). No effect otherwise.
    pub fn play(&self) {
        match self.state() {
            PlayerState::Idle | PlayerState::Paused => {
                self.set_state(PlayerState::Playing);
                self.schedule();
            }
            _ => {}
        }
    }

    /// Pauses; [`ReplayPlayer::play`] continues with the rest of the pending delay.
    pub fn pause(&self) {
        if self.state() != PlayerState::Playing {
            return;
        }
        let left = self.inner.due.get().map(|d| d.saturating_duration_since(Instant::now()));
        self.clear_timer();
        self.inner.remaining.set(left);
        self.set_state(PlayerState::Paused);
    }

    /// Stops for good: no more events, the sink is dropped.
    pub fn cancel(&self) {
        if matches!(self.state(), PlayerState::Finished | PlayerState::Cancelled) {
            return;
        }
        self.clear_timer();
        self.inner.sink.borrow_mut().take();
        self.set_state(PlayerState::Cancelled);
    }

    fn set_state(&self, s: PlayerState) {
        self.inner.state.set(s);
        self.notify();
    }

    fn notify(&self) {
        let ls: Vec<_> = self.inner.listeners.borrow().clone();
        for l in ls {
            l(self.state(), self.position());
        }
    }

    fn clear_timer(&self) {
        if let Some(src) = self.inner.source.borrow_mut().take() {
            src.destroy();
        }
        self.inner.due.set(None);
    }

    /// The delay before the next chunk at the current speed.
    fn delay(&self) -> Duration {
        if let Some(left) = self.inner.remaining.take() {
            return left;
        }
        let speed = self.inner.speed.get();
        if speed <= 0.0 {
            return Duration::ZERO;
        }
        let chunks = &self.inner.recording.chunks;
        let i = self.inner.next.get();
        let prev = if i == 0 { 0 } else { chunks.get(i - 1).map_or(0, |c| c.t_ms) };
        let at = chunks.get(i).map_or(prev, |c| c.t_ms);
        Duration::from_secs_f64(at.saturating_sub(prev) as f64 / 1000.0 / speed)
    }

    fn schedule(&self) {
        let delay = self.delay();
        let weak = Rc::downgrade(&self.inner);
        self.inner.due.set(Some(Instant::now() + delay));
        // Attached to the thread-default context (the GTK main context in an app), so a
        // player also works inside `MainContext::with_thread_default`.
        let weak = glib::thread_guard::ThreadGuard::new(weak);
        let src = glib::timeout_source_new(delay, None, glib::Priority::DEFAULT, move || {
            if let Some(inner) = weak.get_ref().upgrade() {
                let p = ReplayPlayer { inner };
                p.inner.source.borrow_mut().take();
                p.inner.due.set(None);
                p.step();
            }
            glib::ControlFlow::Break
        });
        src.attach(Some(&glib::MainContext::ref_thread_default()));
        *self.inner.source.borrow_mut() = Some(src);
    }

    /// Delivers the next chunk (or the end), then schedules the one after.
    fn step(&self) {
        if self.state() != PlayerState::Playing {
            return;
        }
        let instant = self.inner.speed.get() <= 0.0;
        loop {
            let i = self.inner.next.get();
            let chunk = self.inner.recording.chunks.get(i).map(|c| c.text.clone());
            match chunk {
                Some(text) => {
                    self.inner.next.set(i + 1);
                    self.deliver(StreamEvent::Chunk(text));
                }
                None => {
                    let end = match self.inner.recording.end {
                        super::StreamEnd::Done => StreamEvent::Done,
                        super::StreamEnd::Cancelled => StreamEvent::Error(super::TransportError::new(
                            super::TransportErrorKind::Cancelled,
                            "the recorded stream was cancelled here",
                        )),
                        super::StreamEnd::Error => StreamEvent::Error(super::TransportError::new(
                            super::TransportErrorKind::Disconnected,
                            "the recorded stream ended with an error here",
                        )),
                    };
                    self.deliver(end);
                    self.inner.sink.borrow_mut().take();
                    self.set_state(PlayerState::Finished);
                    return;
                }
            }
            // The sink may have paused or cancelled the player.
            if self.state() != PlayerState::Playing {
                self.notify();
                return;
            }
            if !instant {
                break;
            }
        }
        self.notify();
        self.schedule();
    }

    fn deliver(&self, event: StreamEvent) {
        // Take the sink out while it runs so it may call back into the player.
        let sink = self.inner.sink.borrow_mut().take();
        if let Some(mut sink) = sink {
            sink(event);
            let mut slot = self.inner.sink.borrow_mut();
            if slot.is_none() && self.state() != PlayerState::Cancelled {
                *slot = Some(sink);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::author_fixture;

    fn run_until(ctx: &glib::MainContext, timeout: Duration, mut done: impl FnMut() -> bool) {
        let start = Instant::now();
        while start.elapsed() < timeout && !done() {
            ctx.iteration(false);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn plays_in_order_with_pause_speed_and_cancel() {
        let ctx = glib::MainContext::new();
        ctx.with_thread_default(|| {
            let src = "root = Card([Title(\"Replay\"), t])\nt = Text(\"timing is recorded\")\n";
            let rec = author_fixture("player-test", "t", "p", src, vec![]);
            let total = rec.chunks.len();
            let got = Rc::new(RefCell::new(Vec::new()));
            let g = got.clone();
            let player = ReplayPlayer::new(rec.clone(), move |e| g.borrow_mut().push(e));
            player.set_speed(4.0);
            player.play();
            run_until(&ctx, Duration::from_secs(2), || got.borrow().len() >= 2);
            player.pause();
            let n = got.borrow().len();
            run_until(&ctx, Duration::from_millis(150), || false);
            assert_eq!(got.borrow().len(), n, "paused: nothing delivered");
            assert_eq!(player.state(), PlayerState::Paused);
            player.set_speed(0.0);
            player.play();
            run_until(&ctx, Duration::from_secs(2), || player.state() == PlayerState::Finished);
            let events = got.borrow();
            assert_eq!(events.len(), total + 1);
            assert_eq!(events.last(), Some(&StreamEvent::Done));
            let text: String = events
                .iter()
                .filter_map(|e| if let StreamEvent::Chunk(t) = e { Some(t.as_str()) } else { None })
                .collect();
            assert_eq!(text, src);

            let got2 = Rc::new(RefCell::new(0));
            let g2 = got2.clone();
            let p2 = ReplayPlayer::new(rec, move |_| *g2.borrow_mut() += 1);
            p2.play();
            run_until(&ctx, Duration::from_secs(2), || *got2.borrow() >= 1);
            p2.cancel();
            let n2 = *got2.borrow();
            run_until(&ctx, Duration::from_millis(200), || false);
            assert_eq!(*got2.borrow(), n2, "cancelled: nothing more");
            assert_eq!(p2.state(), PlayerState::Cancelled);
        })
        .unwrap();
    }

    #[test]
    fn recorded_timing_is_respected() {
        let ctx = glib::MainContext::new();
        ctx.with_thread_default(|| {
            let rec = author_fixture("timing", "t", "p", "root = Text(\"abcdefghijklmnopqrstuvwxyz\")\n", vec![]);
            let expected = rec.duration_ms();
            let done = Rc::new(Cell::new(false));
            let d = done.clone();
            let player = ReplayPlayer::new(rec, move |e| {
                if e == StreamEvent::Done {
                    d.set(true)
                }
            });
            let t0 = Instant::now();
            player.play();
            run_until(&ctx, Duration::from_secs(5), || done.get());
            let took = t0.elapsed().as_millis() as u64;
            assert!(done.get());
            assert!(took + 5 >= expected, "took {took} ms, recorded {expected} ms");
            assert!(took < expected + 1500, "took {took} ms, recorded {expected} ms");
        })
        .unwrap();
    }
}
