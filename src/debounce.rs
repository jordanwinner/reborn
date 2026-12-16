use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Turns bursts of change notifications into single "settled" moments.
///
/// A burst settles once nothing new has happened for `quiet`, and never later than
/// `max_wait` after its first change, so endless activity is still saved regularly.
#[derive(Debug, Clone, Copy)]
pub struct Debounce {
    quiet: Duration,
    max_wait: Duration,
    burst: Option<(Instant, Instant)>,
}

impl Debounce {
    #[must_use]
    pub fn new(quiet: Duration, max_wait: Duration) -> Self {
        Self {
            quiet,
            max_wait,
            burst: None,
        }
    }

    /// Records a change that happened at `now`.
    pub fn event(&mut self, now: Instant) {
        let first = self.burst.map_or(now, |(first, _)| first);
        self.burst = Some((first, now));
    }

    /// When the current burst settles, or `None` when nothing is pending.
    #[must_use]
    pub fn deadline(&self) -> Option<Instant> {
        self.burst
            .map(|(first, last)| (last + self.quiet).min(first + self.max_wait))
    }

    /// Ends the burst and returns `true` if it has settled by `now`.
    pub fn take(&mut self, now: Instant) -> bool {
        let settled = self.deadline().is_some_and(|deadline| deadline <= now);
        if settled {
            self.burst = None;
        }
        settled
    }
}

/// Calls `settle` once per settled burst of messages from `events`, sleeping in between.
///
/// Returns when every sender is gone, settling a pending burst first so the last change
/// is never lost.
pub fn run<T>(events: &Receiver<T>, mut debounce: Debounce, mut settle: impl FnMut()) {
    loop {
        let received = match debounce.deadline() {
            None => events.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(deadline) => {
                events.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            }
        };
        match received {
            Ok(_) => debounce.event(Instant::now()),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => {
                if debounce.deadline().is_some() {
                    settle();
                }
                return;
            }
        }
        if debounce.take(Instant::now()) {
            settle();
        }
    }
}
