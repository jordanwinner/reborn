use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use reborn::dbus::{Bus, Value};

/// A private session bus, run by the real dbus-daemon.
struct Daemon {
    dir: PathBuf,
    process: Child,
}

impl Daemon {
    fn start(address_kind: &str) -> Self {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "reborn-dbus-{}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).expect("bus directory");
        let listen = match address_kind {
            "path" => format!("unix:path={}", dir.join("bus").display()),
            _ => format!("unix:abstract={}", dir.join("bus").display()),
        };
        let process = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--nopidfile", "--address", &listen])
            .stdout(Stdio::null())
            .spawn()
            .expect("dbus-daemon starts");
        let daemon = Self { dir, process };
        let deadline = Instant::now() + Duration::from_secs(5);
        while Bus::connect(&daemon.address(address_kind)).is_err() {
            assert!(Instant::now() < deadline, "dbus-daemon is listening");
            thread::sleep(Duration::from_millis(20));
        }
        daemon
    }

    fn address(&self, kind: &str) -> String {
        format!(
            "unix:{kind}={},guid=0123456789abcdef0123456789abcdef",
            self.dir.join("bus").display()
        )
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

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
