use std::thread;
use std::time::{Duration, Instant};

use reborn::dbus::{Bus, Value};

mod common;
use common::Daemon;

const DBUS: (&str, &str, &str) = (
    "org.freedesktop.DBus",
    "/org/freedesktop/DBus",
    "org.freedesktop.DBus",
);

#[test]
fn says_hello_and_calls_the_bus_itself() {
    let daemon = Daemon::start("path");
    let bus = Bus::connect(&daemon.address("path")).expect("connected");
    assert!(bus.name().starts_with(':'), "a unique name: {}", bus.name());
    let (service, path, interface) = DBUS;
    assert_eq!(
        bus.call(
            service,
            path,
            interface,
            "NameHasOwner",
            &[Value::Str(bus.name().into())]
        )
        .expect("answered"),
        [Value::Bool(true)],
        "the bus knows us"
    );
    assert_eq!(
        bus.call(
            service,
            path,
            interface,
            "NameHasOwner",
            &[Value::Str("org.kde.KWin".into())]
        )
        .expect("answered"),
        [Value::Bool(false)]
    );
}

#[test]
fn reaches_an_abstract_address_after_a_dead_one() {
    let daemon = Daemon::start("abstract");
    let addresses = format!(
        "unix:path={};{}",
        daemon.dir.join("nothing").display(),
        daemon.address("abstract")
    );
    let bus = Bus::connect(&addresses).expect("the second address answers");
    assert!(bus.name().starts_with(':'));
    assert!(
        Bus::connect("tcp:host=localhost,port=1").is_err(),
        "only Unix sockets"
    );
}

#[test]
fn two_clients_call_each_other_and_reply() {
    let daemon = Daemon::start("path");
    let server = Bus::connect(&daemon.address("path")).expect("server connected");
    let client = Bus::connect(&daemon.address("path")).expect("client connected");
    let server_name = server.name().to_owned();
    let serving = thread::spawn(move || {
        let call = server.next_call(None).expect("a call arrives");
        server
            .reply(
                &call,
                &[
                    Value::Int32(-7),
                    Value::Bool(true),
                    Value::Str("é ✓".into()),
                ],
            )
            .expect("replied");
        call
    });
    let long = "x".repeat(70_000);
    let reply = client
        .call(
            &server_name,
            "/reborn",
            "org.reborn.Test",
            "Ping",
            &[Value::Str("é ✓".into()), Value::Str(long.clone())],
        )
        .expect("answered");
    assert_eq!(
        reply,
        [
            Value::Int32(-7),
            Value::Bool(true),
            Value::Str("é ✓".into())
        ],
        "integers, booleans and UTF-8 strings travel both ways"
    );
    let call = serving.join().expect("server done");
    assert_eq!(
        (call.path(), call.interface(), call.member()),
        ("/reborn", "org.reborn.Test", "Ping")
    );
    assert_eq!(call.args(), [Value::Str("é ✓".into()), Value::Str(long)]);
    assert!(call.sender().starts_with(':'), "the bus names the caller");
}

#[test]
fn an_error_reply_is_an_error() {
    let daemon = Daemon::start("path");
    let bus = Bus::connect(&daemon.address("path")).expect("connected");
    let error = bus
        .call(
            "org.example.Nobody",
            "/",
            "org.example.Nobody",
            "Hello",
            &[],
        )
        .expect_err("nobody owns that name");
    assert!(
        error
            .to_string()
            .contains("org.freedesktop.DBus.Error.ServiceUnknown"),
        "{error}"
    );
}

#[test]
fn waiting_for_a_call_can_time_out() {
    let daemon = Daemon::start("path");
    let bus = Bus::connect(&daemon.address("path")).expect("connected");
    let started = Instant::now();
    assert!(
        bus.next_call(Some(Duration::from_millis(200))).is_err(),
        "nobody calls"
    );
    assert!(
        started.elapsed() < Duration::from_secs(2),
        "it did not wait forever"
    );
}

#[test]
fn owns_a_well_known_name_with_unsigned_integers() {
    let daemon = Daemon::start("path");
    let bus = Bus::connect(&daemon.address("path")).expect("connected");
    let (service, path, interface) = DBUS;
    let owned = bus
        .call(
            service,
            path,
            interface,
            "RequestName",
            &[Value::Str("org.reborn.Test".into()), Value::UInt32(4)],
        )
        .expect("answered");
    assert_eq!(owned, [Value::UInt32(1)], "primary owner");
    assert_eq!(
        bus.call(
            service,
            path,
            interface,
            "NameHasOwner",
            &[Value::Str("org.reborn.Test".into())]
        )
        .expect("answered"),
        [Value::Bool(true)]
    );
}

/// Calls `member` on `target` from a client of its own, in the background: the call is never
/// answered, so the thread ends only when the bus goes away.
fn call_in_background(daemon: &Daemon, target: &str, member: &'static str, text: String) {
    let caller = Bus::connect(&daemon.address("path")).expect("caller connected");
    let target = target.to_owned();
    thread::spawn(move || {
        let _ = caller.call(
            &target,
            "/",
            "org.example.Spam",
            member,
            &[Value::Str(text)],
        );
    });
}

#[test]
fn calls_received_while_we_wait_are_kept_up_to_a_bound() {
    let daemon = Daemon::start("path");
    let bus = Bus::connect(&daemon.address("path")).expect("connected");
    for _ in 0..40 {
        call_in_background(&daemon, bus.name(), "Spam", "x".repeat(1000));
    }
    thread::sleep(Duration::from_millis(500));
    let (service, path, interface) = DBUS;
    bus.call(service, path, interface, "GetId", &[])
        .expect("our own call is answered");
    let mut kept = 0;
    while bus.next_call(Some(Duration::from_millis(200))).is_ok() {
        kept += 1;
    }
    assert!(
        (1..=16).contains(&kept),
        "others cannot make us hold their calls without bound: {kept} kept"
    );
}

#[test]
fn a_message_too_long_is_dropped_and_the_connection_lives_on() {
    let daemon = Daemon::start("path");
    let bus = Bus::connect(&daemon.address("path")).expect("connected");
    call_in_background(&daemon, bus.name(), "Huge", "x".repeat(2 << 20));
    thread::sleep(Duration::from_millis(500));
    let (service, path, interface) = DBUS;
    assert!(
        bus.call(service, path, interface, "GetId", &[]).is_ok(),
        "a message over the limit does not break the connection"
    );
    assert!(
        bus.next_call(Some(Duration::from_millis(200))).is_err(),
        "nor is it kept"
    );
}
