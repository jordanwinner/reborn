//! A private session bus for the tests, run by the real dbus-daemon.

use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use reborn::dbus::Bus;

/// A private session bus, run by the real dbus-daemon.
pub struct Daemon {
    pub dir: PathBuf,
    process: Child,
}

impl Daemon {
    pub fn start(address_kind: &str) -> Self {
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

    pub fn address(&self, kind: &str) -> String {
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
