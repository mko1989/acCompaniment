use super::*;
#[cfg(unix)]
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::time::Instant;

use super::process::terminate;

// Restart Server and slow starts (WO-082, WO-083); the log under concurrent writers (WO-085).
mod log_rotation;
mod restart;

#[test]
fn iso_now_looks_like_js_to_iso_string() {
    let s = iso_now();
    assert_eq!(s.len(), 24, "{s}");
    assert!(s.ends_with('Z') && s.as_bytes()[10] == b'T', "{s}");
}

// --- Against the real server (ported from the Electron launcher's spec) ---

/// The server under test: `ACCOMPANIMENT_SERVER_BIN`, or the repo's release build.
fn server_bin() -> PathBuf {
    std::env::var_os("ACCOMPANIMENT_SERVER_BIN")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            // WO-035: with the platform's suffix (`.exe` on Windows).
            Path::new(env!("CARGO_MANIFEST_DIR")).join(format!(
                "../app/target/release/accompaniment{}",
                std::env::consts::EXE_SUFFIX
            ))
        })
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .unwrap()
}

struct Env {
    data_dir: PathBuf,
    port: u16,
    notices: Arc<Mutex<Vec<Notice>>>,
}

impl Env {
    /// A fresh data dir whose config says `port`.
    fn new(name: &str) -> Env {
        let bin = server_bin();
        assert!(
            bin.is_file(),
            "{} is missing: npm run build first",
            bin.display()
        );
        let data_dir =
            std::env::temp_dir().join(format!("accompaniment-tray-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&data_dir);
        let port = free_port();
        let changes = serde_json::json!({ "httpRemotePort": port });
        config::merge_write(&data_dir, changes.as_object().unwrap().clone()).unwrap();
        Env {
            data_dir,
            port,
            notices: Arc::default(),
        }
    }

    fn supervisor(&self) -> Supervisor {
        self.supervisor_with(server_bin(), Timing::default())
    }

    /// A supervisor running `server_bin`, waiting `timing`.
    fn supervisor_with(&self, server_bin: PathBuf, timing: Timing) -> Supervisor {
        let notices = self.notices.clone();
        Supervisor::with_timing(
            Options {
                data_dir: self.data_dir.clone(),
                server_bin,
                extra_env: vec![],
            },
            timing,
            |_| {},
            move |n| notices.lock().unwrap().push(n),
        )
    }

    fn notices(&self) -> Vec<Notice> {
        self.notices.lock().unwrap().clone()
    }

    /// A shell script standing in for the server binary: `body` runs with the server's
    /// environment, and `exec "$SERVER"` turns it into the real server.
    #[cfg(unix)]
    fn script(&self, name: &str, body: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let path = self.data_dir.join(name);
        let text = format!("#!/bin/sh\nSERVER='{}'\n{body}\n", server_bin().display());
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    fn log(&self) -> String {
        std::fs::read_to_string(log_path(&self.data_dir)).unwrap_or_default()
    }

    /// Starts a server of our own on the port, outside any supervisor.
    fn spawn_server(&self) -> Child {
        Command::new(server_bin())
            .env("PORT", self.port.to_string())
            .env("ACCOMPANIMENT_DATA_DIR", &self.data_dir)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap()
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.data_dir);
    }
}

fn wait_for(what: &str, timeout: Duration, mut ok: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ok() {
        assert!(start.elapsed() < timeout, "timed out waiting: {what}");
        thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn starts_its_server_on_the_configured_port_from_the_data_dir_and_stops_it_on_quit() {
    let env = Env::new("start");
    let sup = env.supervisor();
    assert_eq!(sup.status().port, env.port);
    sup.start();
    wait_for("running", Duration::from_secs(45), || sup.status().running);
    let status = sup.status();
    assert!(status.own_child && !status.starting, "{status:?}");
    assert_eq!(probe_health(env.port), Health::Healthy);
    // It uses the data dir it was given: the server keeps its config and log there.
    assert!(env.data_dir.join("config").is_dir());
    let log = env.log();
    assert!(
        log.contains("--- acCompaniment server starting ")
            && log.contains(&format!("(port {}) ---", env.port)),
        "{log}"
    );
    wait_for(
        "the server's own output in the log",
        Duration::from_secs(5),
        || {
            env.log()
                .contains(&format!("Browser UI: http://localhost:{}", env.port))
        },
    );

    // No periodic health check, and its own probes are never logged.
    thread::sleep(Duration::from_secs(2));
    let log = env.log();
    assert!(!log.to_lowercase().contains("health"), "{log}");

    sup.shutdown();
    assert!(!sup.status().running);
    assert_eq!(probe_health(env.port), Health::Refused);
    assert!(
        env.log().contains("--- acCompaniment server exited (code"),
        "{}",
        env.log()
    );
    assert!(env.notices.lock().unwrap().is_empty());
}

#[test]
fn restarts_a_crashed_server() {
    let env = Env::new("crash");
    let sup = env.supervisor();
    sup.start();
    wait_for("running", Duration::from_secs(45), || sup.status().running);
    let pid = sup.inner.lock().pid.unwrap();
    terminate(pid, true);
    wait_for("a new server", Duration::from_secs(45), || {
        let st = sup.inner.lock();
        st.running && st.pid.is_some_and(|p| p != pid)
    });
    // Killed: no exit code on Unix (a signal); on Windows `taskkill /F` exits it with 1.
    let killed = if cfg!(windows) {
        "exited (code 1)"
    } else {
        "exited (code null)"
    };
    assert!(env.log().contains(killed), "{}", env.log());
    sup.shutdown();
    assert_eq!(probe_health(env.port), Health::Refused);
}

#[test]
fn adopts_a_server_already_running_on_its_port_and_leaves_it_running() {
    let env = Env::new("adopt");
    let mut existing = env.spawn_server();
    wait_for("the existing server", Duration::from_secs(30), || {
        probe_health(env.port) == Health::Healthy
    });
    let sup = env.supervisor();
    sup.start();
    wait_for("running", Duration::from_secs(10), || sup.status().running);
    assert!(!sup.status().own_child, "{:?}", sup.status());
    sup.shutdown();
    assert_eq!(probe_health(env.port), Health::Healthy);
    let _ = existing.kill();
    let _ = existing.wait();
}

/// A stand-in for a server of ours hung on its way out: it holds the port and never answers.
/// Our binary's path on its command line is how the supervisor recognises it.
#[cfg(unix)]
#[test]
fn kills_its_own_hung_orphan_holding_the_port_then_starts_a_fresh_server() {
    let env = Env::new("orphan");
    let script = format!(
        "import socket,time\ns=socket.socket()\ns.bind(('0.0.0.0',{}))\ns.listen(5)\ntime.sleep(300)",
        env.port
    );
    let mut hung = Command::new("python3")
        .args(["-c", &script])
        .arg(server_bin())
        .spawn()
        .unwrap();
    wait_for("the hung listener", Duration::from_secs(10), || {
        TcpStream::connect(("127.0.0.1", env.port)).is_ok()
    });
    let sup = env.supervisor();
    sup.start();
    let killed = {
        let start = Instant::now();
        loop {
            if let Some(status) = hung.try_wait().unwrap() {
                break Some(status);
            }
            if start.elapsed() > Duration::from_secs(90) {
                break None;
            }
            thread::sleep(Duration::from_millis(100));
        }
    };
    let _ = hung.kill();
    let status = killed.expect("the hung server was not killed");
    use std::os::unix::process::ExitStatusExt;
    assert_eq!(status.signal(), Some(9), "{status:?}");
    assert!(
        env.log()
            .contains("--- killed unresponsive orphaned server pid"),
        "{}",
        env.log()
    );
    wait_for("a fresh server", Duration::from_secs(60), || {
        sup.status().running
    });
    assert!(sup.status().own_child);
    sup.shutdown();
}

/// Something else on the port is left alone: after 3 tries the user is told.
#[cfg(unix)]
#[test]
fn leaves_a_stranger_holding_the_port_alone() {
    let env = Env::new("stranger");
    let holder = std::net::TcpListener::bind(("0.0.0.0", env.port)).unwrap();
    let sup = env.supervisor();
    sup.start();
    wait_for("giving up", Duration::from_secs(120), || {
        !env.notices.lock().unwrap().is_empty()
    });
    assert_eq!(
        *env.notices.lock().unwrap(),
        vec![Notice::GaveUp { crashes: 3 }]
    );
    assert!(!env.log().contains("killed"), "{}", env.log());
    drop(holder);
    sup.shutdown();
}

#[test]
fn notices_carry_the_launchers_wording() {
    assert_eq!(
        Notice::GaveUp { crashes: 3 }.body(),
        "The audio server crashed 3 times and could not be restarted automatically. Check the logs (tray menu -> Show Logs) and restart the app."
    );
}
