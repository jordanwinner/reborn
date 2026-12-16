use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use reborn::debounce::{self, Debounce};

const QUIET: Duration = Duration::from_millis(100);
const MAX_WAIT: Duration = Duration::from_millis(400);

fn ms(n: u64) -> Duration {
    Duration::from_millis(n)
}

#[test]
fn nothing_happened_nothing_to_wait_for() {
    assert_eq!(
        Debounce::new(QUIET, MAX_WAIT).deadline(),
        None,
        "idle means no deadline"
    );
}

#[test]
fn a_single_event_settles_after_the_quiet_time() {
    let t = Instant::now();
    let mut d = Debounce::new(QUIET, MAX_WAIT);
    d.event(t);
    assert_eq!(d.deadline(), Some(t + QUIET), "one event, one quiet period");
}

#[test]
fn each_new_event_pushes_the_deadline() {
    let t = Instant::now();
    let mut d = Debounce::new(QUIET, MAX_WAIT);
    for n in [0, 10, 20] {
        d.event(t + ms(n));
    }
    assert_eq!(
        d.deadline(),
        Some(t + ms(20) + QUIET),
        "a burst settles after its last event"
    );
}

#[test]
fn a_never_ending_stream_still_settles_after_the_maximum_wait() {
    let t = Instant::now();
    let mut d = Debounce::new(QUIET, MAX_WAIT);
    for n in (0..=1000).step_by(50) {
        d.event(t + ms(n));
    }
    assert_eq!(
        d.deadline(),
        Some(t + MAX_WAIT),
        "the delay is bounded from the first event"
    );
}

#[test]
fn settling_happens_only_at_the_deadline_and_starts_over() {
    let t = Instant::now();
    let mut d = Debounce::new(QUIET, MAX_WAIT);
    d.event(t);
    assert!(!d.take(t + ms(99)), "too early");
    assert!(d.take(t + QUIET), "at the deadline");
    assert_eq!(d.deadline(), None, "nothing pending after settling");
    d.event(t + ms(500));
    assert_eq!(
        d.deadline(),
        Some(t + ms(500) + QUIET),
        "a new burst starts a fresh window"
    );
}

#[test]
fn run_settles_once_per_burst() {
    let (tx, rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        let mut settled = Vec::new();
        let start = Instant::now();
        debounce::run(&rx, Debounce::new(QUIET, MAX_WAIT), || {
            settled.push(start.elapsed());
        });
        settled
    });
    for _ in 0..20 {
        tx.send(()).expect("send");
    }
    thread::sleep(ms(400));
    for _ in 0..20 {
        tx.send(()).expect("send");
    }
    thread::sleep(ms(400));
    drop(tx);
    let settled = worker.join().expect("worker");
    assert_eq!(settled.len(), 2, "two bursts, two settles: {settled:?}");
}

#[test]
fn run_settles_during_a_steady_stream() {
    let (tx, rx) = mpsc::channel();
    let worker = thread::spawn(move || {
        let mut count = 0;
        debounce::run(&rx, Debounce::new(QUIET, MAX_WAIT), || count += 1);
        count
    });
    let end = Instant::now() + ms(1000);
    while Instant::now() < end {
        tx.send(()).expect("send");
        thread::sleep(ms(10));
    }
    drop(tx);
    let count = worker.join().expect("worker");
    assert!(
        count >= 2,
        "continuous activity is still saved regularly, got {count}"
    );
}

#[test]
fn pending_changes_are_settled_when_the_source_closes() {
    let (tx, rx) = mpsc::channel();
    tx.send(()).expect("send");
    drop(tx);
    let mut count = 0;
    debounce::run(
        &rx,
        Debounce::new(Duration::from_secs(60), Duration::from_secs(60)),
        || count += 1,
    );
    assert_eq!(count, 1, "a shutdown never loses the last change");
}

#[test]
fn closing_while_idle_settles_nothing() {
    let (tx, rx) = mpsc::channel::<()>();
    drop(tx);
    let mut count = 0;
    debounce::run(&rx, Debounce::new(QUIET, MAX_WAIT), || count += 1);
    assert_eq!(count, 0, "no change, no save");
}
