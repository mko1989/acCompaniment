//! When the server exits: restarting it after a crash, clearing a port conflict, and stopping
//! it on purpose.

use std::process::Child;
#[cfg(unix)]
use std::process::Command;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use super::process::terminate;
use super::{Health, Inner, MAX_RESTART_ATTEMPTS, Notice, append_log, iso_now, probe_health, say};

impl Inner {
    /// Waits for the child to exit, then for its output to be read to the end (a port conflict
    /// is known from its last lines), then decides: done, adopt, or restart.
    pub(super) fn wait_exit(
        self: &Arc<Self>,
        generation: u64,
        readers: Vec<thread::JoinHandle<()>>,
    ) {
        // Poll try_wait, so the child stays in the state (stop() needs it to signal).
        let code = loop {
            {
                let mut st = self.lock();
                if st.generation != generation {
                    return;
                }
                match st.child.as_mut().map(Child::try_wait) {
                    Some(Ok(Some(status))) => break status.code(),
                    Some(Ok(None)) => {}
                    Some(Err(_)) | None => break None,
                }
            }
            thread::sleep(Duration::from_millis(50));
        };
        for reader in readers {
            let _ = reader.join();
        }
        append_log(
            &self.opts.data_dir,
            &format!(
                "--- acCompaniment server exited (code {}) {} ---\n",
                code.map_or_else(|| "null".to_string(), |c| c.to_string()),
                iso_now()
            ),
        );
        let (deliberate, conflict, shut_down) = {
            let mut st = self.lock();
            st.child = None;
            st.pid = None;
            st.running = false;
            st.starting = false;
            (st.deliberate_stop, st.port_conflict, st.shut_down)
        };
        self.notify();
        if deliberate || shut_down {
            return;
        }
        if conflict {
            self.handle_port_conflict();
        } else {
            self.restart_after_crash();
        }
    }

    fn handle_port_conflict(self: &Arc<Self>) {
        let port = self.lock().port;
        if probe_health(port) == Health::Healthy {
            say(&format!(
                "adopting the server already running on port {port}"
            ));
            {
                let mut st = self.lock();
                st.running = true;
                st.restart_attempts = 0;
            }
            self.notify();
            return;
        }
        let may_retry = self.lock().restart_attempts < MAX_RESTART_ATTEMPTS;
        if may_retry && self.kill_own_orphans(port) {
            self.lock().restart_attempts += 1;
            self.start();
            return;
        }
        self.restart_after_crash();
    }

    fn restart_after_crash(self: &Arc<Self>) {
        let attempt = {
            let mut st = self.lock();
            if st.restart_attempts >= MAX_RESTART_ATTEMPTS {
                None
            } else {
                st.restart_attempts += 1;
                Some(st.restart_attempts)
            }
        };
        match attempt {
            Some(n) => {
                say(&format!(
                    "server exited unexpectedly; restarting (attempt {n}/{MAX_RESTART_ATTEMPTS})"
                ));
                thread::sleep(self.timing.crash_backoff * n);
                if !self.lock().shut_down {
                    self.start();
                }
            }
            None => (self.on_notice)(Notice::GaveUp {
                crashes: MAX_RESTART_ATTEMPTS,
            }),
        }
    }

    /// Kills processes listening on the port whose command line contains our server binary's
    /// path (a hung server of ours). Others are left alone. Not on Windows.
    #[cfg(unix)]
    fn kill_own_orphans(&self, port: u16) -> bool {
        let me = std::process::id().to_string();
        let Ok(out) = Command::new("lsof")
            .args(["-nP", &format!("-iTCP:{port}"), "-sTCP:LISTEN", "-t"])
            .output()
        else {
            return false;
        };
        let ours = self.opts.server_bin.to_string_lossy().to_string();
        let mut killed = false;
        for pid in String::from_utf8_lossy(&out.stdout)
            .split_whitespace()
            .filter(|p| *p != me)
        {
            let command = Command::new("ps")
                .args(["-o", "command=", "-p", pid])
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                .unwrap_or_default();
            if !command.contains(&ours) {
                continue;
            }
            if Command::new("kill")
                .args(["-KILL", pid])
                .status()
                .is_ok_and(|s| s.success())
            {
                append_log(
                    &self.opts.data_dir,
                    &format!(
                        "--- killed unresponsive orphaned server pid {pid} holding port {port} ---\n"
                    ),
                );
                killed = true;
            }
        }
        if killed {
            thread::sleep(Duration::from_millis(500));
        }
        killed
    }

    #[cfg(not(unix))]
    fn kill_own_orphans(&self, _port: u16) -> bool {
        false
    }

    pub(super) fn stop(&self) {
        let pid = {
            let mut st = self.lock();
            st.starting = false;
            match st.pid {
                Some(pid) => {
                    st.deliberate_stop = true;
                    pid
                }
                None => {
                    // Nothing of ours; an adopted server keeps running.
                    if !st.shut_down {
                        st.running = false;
                    }
                    return;
                }
            }
        };
        self.notify();
        let mut st = self.lock();
        // Windows has no SIGTERM, and `taskkill /F` loses the server's pending save: close its
        // stdin instead, which it takes as a request to stop (WO-049). Elsewhere, SIGTERM.
        if cfg!(windows) {
            if let Some(child) = st.child.as_mut() {
                drop(child.stdin.take());
            }
        } else {
            drop(st);
            terminate(pid, false);
            st = self.lock();
        }
        let start = Instant::now();
        let mut killed = false;
        while st.pid == Some(pid) && start.elapsed() < Duration::from_secs(10) {
            if !killed && start.elapsed() >= Duration::from_secs(5) {
                if let Some(child) = st.child.as_mut() {
                    let _ = child.kill();
                }
                killed = true;
            }
            st = self
                .changed
                .wait_timeout(st, Duration::from_millis(100))
                .map(|(g, _)| g)
                .unwrap_or_else(|e| e.into_inner().0);
        }
    }
}
