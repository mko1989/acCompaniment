//! Runs the server binary as a child process and keeps it running, as the Electron launcher did
//! (ADR-022; its spec: rust/MAP.md "Wave C"): adopt a healthy server already on the port, spawn
//! one otherwise, wait for it to answer, restart it after a crash (3 tries, 2/4/6 s apart), and on
//! a port conflict kill a hung server of our own holding the port. The server's output goes to
//! `<dataDir>/logs/accompaniment-server.log`, rotated at 5 MB. Health is probed only while a
//! server we spawned is starting: every 500 ms for a minute, then every 5 s until it answers or
//! exits. A crash is noticed when the process exits.

mod exit;
mod health;
mod process;
mod server_log;
mod spawn;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread;
use std::time::Duration;

use crate::config;

pub use health::{Health, probe_health};
pub use server_log::{append_log, iso_now, log_path};

pub const DEFAULT_PORT: u16 = 3333;
const MAX_RESTART_ATTEMPTS: u32 = 3;
const LOG_ROTATE_BYTES: u64 = 5 * 1024 * 1024;
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);

/// What the supervisor needs to know.
#[derive(Clone, Debug)]
pub struct Options {
    pub data_dir: PathBuf,
    /// The server binary. A process whose command line contains this path is ours.
    pub server_bin: PathBuf,
    /// More environment for the server (the bundled UI and ffmpeg).
    pub extra_env: Vec<(String, String)>,
}

/// Something the user should be told about (the launcher's two notifications).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    TakingTooLong,
    GaveUp { crashes: u32 },
}

impl Notice {
    pub fn title(&self) -> &'static str {
        match self {
            Notice::TakingTooLong => "acCompaniment server is taking too long to start",
            Notice::GaveUp { .. } => "acCompaniment server stopped unexpectedly",
        }
    }
    pub fn body(&self) -> String {
        match self {
            Notice::TakingTooLong => "The audio server hasn't responded after a minute. Check the logs (tray menu -> Show Logs) - it may still finish starting, or it may need a manual restart.".into(),
            Notice::GaveUp { crashes } => format!("The audio server crashed {crashes} times and could not be restarted automatically. Check the logs (tray menu -> Show Logs) and restart the app."),
        }
    }
}

/// How long the supervisor waits between steps. Tests shorten these.
#[derive(Clone, Copy, Debug)]
struct Timing {
    /// How long a starting server has to answer before the user is told it is taking too long.
    ready_timeout: Duration,
    /// How often its health is probed in that time.
    ready_poll: Duration,
    /// How often it is probed after that, until it answers or exits (WO-083).
    slow_poll: Duration,
    /// The pause before restarting after a crash, times the attempt number.
    crash_backoff: Duration,
    /// Restart Server: the pause between stopping the server and starting it again.
    restart_pause: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Timing {
            ready_timeout: Duration::from_secs(60),
            ready_poll: Duration::from_millis(500),
            slow_poll: Duration::from_secs(5),
            crash_backoff: Duration::from_secs(2),
            restart_pause: Duration::from_secs(3),
        }
    }
}

/// What the tray shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Status {
    pub running: bool,
    pub starting: bool,
    pub port: u16,
    /// We spawned the server (false: none, or one we adopted).
    pub own_child: bool,
}

type Callback<T> = Box<dyn Fn(T) + Send + Sync>;

pub struct Supervisor {
    inner: Arc<Inner>,
}

struct Inner {
    opts: Options,
    timing: Timing,
    state: Mutex<State>,
    changed: Condvar,
    on_change: Callback<Status>,
    on_notice: Callback<Notice>,
}

#[derive(Default)]
struct State {
    port: u16,
    running: bool,
    starting: bool,
    child: Option<Child>,
    pid: Option<u32>,
    /// Bumped per spawn, so threads of an old child leave the state alone.
    generation: u64,
    deliberate_stop: bool,
    port_conflict: bool,
    restart_attempts: u32,
    started_logged: bool,
    shut_down: bool,
}

impl State {
    /// The child spawned as `generation` is still ours to watch: not exited, stopped or
    /// replaced, and the supervisor isn't shutting down.
    fn watching(&self, generation: u64) -> bool {
        self.generation == generation && self.child.is_some() && !self.shut_down
    }
}

fn say(message: &str) {
    eprintln!("acCompaniment tray: {message}");
}

impl Supervisor {
    pub fn new(
        opts: Options,
        on_change: impl Fn(Status) + Send + Sync + 'static,
        on_notice: impl Fn(Notice) + Send + Sync + 'static,
    ) -> Self {
        Self::with_timing(opts, Timing::default(), on_change, on_notice)
    }

    fn with_timing(
        opts: Options,
        timing: Timing,
        on_change: impl Fn(Status) + Send + Sync + 'static,
        on_notice: impl Fn(Notice) + Send + Sync + 'static,
    ) -> Self {
        let port = config::configured_port(&opts.data_dir).unwrap_or(DEFAULT_PORT);
        Supervisor {
            inner: Arc::new(Inner {
                opts,
                timing,
                state: Mutex::new(State {
                    port,
                    ..State::default()
                }),
                changed: Condvar::new(),
                on_change: Box::new(on_change),
                on_notice: Box::new(on_notice),
            }),
        }
    }

    pub fn status(&self) -> Status {
        self.inner.status()
    }

    pub fn data_dir(&self) -> &Path {
        &self.inner.opts.data_dir
    }

    /// Starts the server (or adopts one already answering on the port). Returns at once; the
    /// work happens on a thread.
    pub fn start(&self) {
        let inner = self.inner.clone();
        thread::spawn(move || inner.start());
    }

    /// Restart Server: starts the server on `port` (saved in the config by the caller), first
    /// stopping ours if one is running or starting. Starts it whatever state the supervisor is
    /// in - also after it gave up restarting a crashing server, or failed to spawn the binary
    /// (WO-082) - with a fresh set of crash restarts. Returns at once; the work happens on a
    /// thread.
    pub fn restart(&self, port: u16) {
        let had_server = {
            let mut st = self.inner.lock();
            if st.shut_down {
                return;
            }
            st.port = port;
            st.running || st.child.is_some()
        };
        self.inner.notify();
        let inner = self.inner.clone();
        thread::spawn(move || {
            if had_server {
                inner.stop();
                thread::sleep(inner.timing.restart_pause);
            }
            inner.lock().restart_attempts = 0;
            inner.start();
        });
    }

    /// Stops our server and keeps it stopped (quitting): SIGTERM, then SIGKILL after 5 s; gives
    /// up waiting after 10 s. An adopted server is left running, as the launcher left it.
    pub fn shutdown(&self) {
        self.inner.lock().shut_down = true;
        self.inner.stop();
    }
}

impl Drop for Supervisor {
    /// The last resort: never leave our server behind.
    fn drop(&mut self) {
        let mut st = self.inner.lock();
        st.shut_down = true;
        if let Some(child) = st.child.as_mut() {
            let _ = child.kill();
        }
        // Wakes the health poller, which ends on `shut_down`.
        self.inner.changed.notify_all();
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn status(&self) -> Status {
        let st = self.lock();
        Status {
            running: st.running,
            starting: st.starting,
            port: st.port,
            own_child: st.child.is_some(),
        }
    }

    fn notify(&self) {
        self.changed.notify_all();
        (self.on_change)(self.status());
    }
}
