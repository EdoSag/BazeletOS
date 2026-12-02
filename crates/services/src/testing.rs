//! A private message bus for tests, so they need nothing from the machine
//! they run on but the `dbus-daemon` program.

use std::{
    io::{BufRead, BufReader},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use zbus::Connection;

/// A message bus that lives as long as this value.
pub struct TestBus {
    daemon: Child,
    address: String,
}

impl TestBus {
    /// Starts a bus.
    ///
    /// # Panics
    ///
    /// If `dbus-daemon` is not installed or does not start.
    #[must_use]
    pub fn start() -> Self {
        let mut daemon = Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--print-address"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()
            .expect("dbus-daemon is installed");
        let stdout = daemon.stdout.take().expect("stdout is piped");
        let mut address = String::new();
        BufReader::new(stdout)
            .read_line(&mut address)
            .expect("dbus-daemon prints its address");
        let address = address.trim().to_owned();
        assert!(!address.is_empty(), "dbus-daemon printed no address");
        Self { daemon, address }
    }

    /// The bus's address, for [`connect`] on another thread.
    #[must_use]
    pub fn address(&self) -> String {
        self.address.clone()
    }

    /// A new connection to the bus.
    ///
    /// # Panics
    ///
    /// If the bus cannot be reached.
    pub async fn connect(&self) -> Connection {
        connect(&self.address).await
    }
}

/// A new connection to the bus at `address`.
///
/// # Panics
///
/// If the bus cannot be reached.
pub async fn connect(address: &str) -> Connection {
    zbus::connection::Builder::address(address)
        .build()
        .await
        .expect("the test bus takes connections")
}

impl Drop for TestBus {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

/// Ends the test process if the test is still running after `limit`, so a
/// test that waits for a signal that never comes fails instead of hanging.
pub struct Watchdog {
    done: Arc<AtomicBool>,
}

impl Watchdog {
    /// Starts the clock.
    #[must_use]
    pub fn start(limit: Duration) -> Self {
        let done = Arc::new(AtomicBool::new(false));
        let watched = Arc::clone(&done);
        std::thread::spawn(move || {
            std::thread::sleep(limit);
            if !watched.load(Ordering::SeqCst) {
                eprintln!("the test did not finish within {limit:?}");
                std::process::exit(1);
            }
        });
        Self { done }
    }
}

impl Drop for Watchdog {
    fn drop(&mut self) {
        self.done.store(true, Ordering::SeqCst);
    }
}
