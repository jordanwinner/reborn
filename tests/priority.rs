#[test]
fn restoring_runs_at_low_priority() {
    reborn::restore::lower_priority().expect("lowering one's own priority is always allowed");
    let nice: i32 = std::fs::read_to_string("/proc/thread-self/stat")
        .expect("stat")
        .rsplit_once(") ")
        .expect("comm")
        .1
        .split(' ')
        .nth(16)
        .expect("nice field")
        .parse()
        .expect("number");
    assert!(
        nice >= 10,
        "applications started by reborn inherit a nice value of at least 10, got {nice}"
    );
}
