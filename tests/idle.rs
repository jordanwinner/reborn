use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use reborn::debounce::{self, Debounce};

fn cpu_ticks() -> u64 {
    let stat = std::fs::read_to_string("/proc/self/stat").expect("/proc/self/stat");
    let fields: Vec<&str> = stat
        .rsplit_once(") ")
        .expect("comm field")
        .1
        .split(' ')
        .collect();
    fields[11].parse::<u64>().expect("utime") + fields[12].parse::<u64>().expect("stime")
}

#[test]
fn waiting_for_changes_uses_no_cpu() {
    let (tx, rx) = mpsc::channel::<()>();
    let worker = thread::spawn(move || {
        debounce::run(
            &rx,
            Debounce::new(Duration::from_secs(2), Duration::from_secs(10)),
            || {},
        );
    });
    thread::sleep(Duration::from_millis(100));
    let before = cpu_ticks();
    thread::sleep(Duration::from_secs(2));
    let used = cpu_ticks() - before;
    drop(tx);
    worker.join().expect("worker");
    assert!(
        used <= 1,
        "idle waiting must not spin, used {used} clock ticks in 2 s"
    );
}
