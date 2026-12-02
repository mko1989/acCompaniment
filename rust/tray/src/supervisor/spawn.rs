//! Starting: adopting a healthy server already on the port, or spawning one and waiting for
//! it to answer.

use std::io::{BufRead, BufReader, Read};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use super::process::no_console_window;
use super::{Health, Inner, Notice, append_log, iso_now, probe_health, say};
use crate::config;

impl Inner {
    pub(super) fn start(self: &Arc<Self>) {
        let port = {
            let mut st = self.lock();
            // `starting`: a start already under way (Restart Server while a crash restart
            // waits, say) spawns the one server.
            if st.running || st.child.is_some() || st.starting || st.shut_down {
                return;
            }
            st.starting = true;
            if let Some(p) = config::configured_port(&self.opts.data_dir) {
                st.port = p;
            }
            st.port
        };
        if self.adopt_if_healthy(port) {
            return;
        }
        self.spawn(port);
    }

    /// Probes up to 3 times, 750 ms apart; "connection refused" ends it at once.
    fn adopt_if_healthy(&self, port: u16) -> bool {
        for attempt in 0..3 {
            match probe_health(port) {
                Health::Healthy => {
                    say(&format!(
                        "adopting the server already running on port {port}"
                    ));
                    {
                        let mut st = self.lock();
                        st.running = true;
                        st.starting = false;
                        st.restart_attempts = 0;
                    }
                    self.notify();
                    return true;
                }
                Health::Refused => return false,
                Health::Unhealthy if attempt < 2 => thread::sleep(Duration::from_millis(750)),
                Health::Unhealthy => {}
            }
        }
        false
    }

    fn spawn(self: &Arc<Self>, port: u16) {
        let data = &self.opts.data_dir;
        append_log(
            data,
            &format!(
                "\n--- acCompaniment server starting {} (port {port}) ---\n",
                iso_now()
            ),
        );
        let mut cmd = Command::new(&self.opts.server_bin);
        cmd.env("PORT", port.to_string())
            .env("ACCOMPANIMENT_DATA_DIR", data)
            // Closing this pipe asks the server to stop gracefully (WO-049, `stop`).
            .env("ACCOMPANIMENT_STOP_ON_STDIN_EOF", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        // HOST is left unset: the server listens on every interface, for the LAN and Companion.
        for (k, v) in &self.opts.extra_env {
            cmd.env(k, v);
        }
        no_console_window(&mut cmd);
        let mut child = match cmd.spawn() {
            Ok(c) => c,
            Err(e) => {
                let message = format!(
                    "Failed to start the server ({}): {e}",
                    self.opts.server_bin.display()
                );
                say(&message);
                append_log(data, &format!("{message}\n"));
                self.lock().starting = false;
                self.notify();
                return;
            }
        };
        let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
        let generation = {
            let mut st = self.lock();
            st.generation += 1;
            st.pid = Some(child.id());
            st.child = Some(child);
            st.starting = true;
            st.running = false;
            st.deliberate_stop = false;
            st.port_conflict = false;
            st.generation
        };
        self.notify();
        let mut readers = Vec::new();
        if let Some(out) = stdout {
            let me = self.clone();
            readers.push(thread::spawn(move || {
                me.read_output(out, false, generation)
            }));
        }
        if let Some(err) = stderr {
            let me = self.clone();
            readers.push(thread::spawn(move || me.read_output(err, true, generation)));
        }
        let me = self.clone();
        thread::spawn(move || me.wait_ready(port, generation));
        let me = self.clone();
        thread::spawn(move || me.wait_exit(generation, readers));
    }

    fn read_output(self: &Arc<Self>, pipe: impl Read, stderr: bool, generation: u64) {
        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
            let prefix = if stderr { "[stderr] " } else { "" };
            append_log(&self.opts.data_dir, &format!("{prefix}{line}\n"));
            let mut st = self.lock();
            if st.generation != generation {
                continue;
            }
            if line.contains("EADDRINUSE") || line.contains("is already in use") {
                st.port_conflict = true;
            }
            let failed = line.contains("Server stopped")
                || line.contains("Failed to start")
                || line.contains("Server startup failed");
            if failed && st.running {
                st.running = false;
                drop(st);
                self.notify();
            }
        }
    }

    /// Probes health until our child answers: every `ready_poll` for `ready_timeout`, then -
    /// having told the user it is taking too long - every `slow_poll`, as it may still finish
    /// starting (WO-083). Ends as soon as the child exits, is stopped or replaced, or the
    /// supervisor shuts down.
    fn wait_ready(self: &Arc<Self>, port: u16, generation: u64) {
        let deadline = Instant::now() + self.timing.ready_timeout;
        let mut told = false;
        loop {
            if !self.lock().watching(generation) {
                return;
            }
            if probe_health(port) == Health::Healthy {
                let first = {
                    let mut st = self.lock();
                    if !st.watching(generation) {
                        return;
                    }
                    st.running = true;
                    st.starting = false;
                    st.restart_attempts = 0;
                    !std::mem::replace(&mut st.started_logged, true)
                };
                if first {
                    say("Server started successfully");
                }
                self.notify();
                return;
            }
            if !told && Instant::now() >= deadline {
                told = true;
                {
                    let mut st = self.lock();
                    if !st.watching(generation) || st.running {
                        return;
                    }
                    st.starting = false;
                }
                self.notify();
                (self.on_notice)(Notice::TakingTooLong);
            }
            let poll = if told {
                self.timing.slow_poll
            } else {
                self.timing.ready_poll
            };
            self.wait_watching(generation, poll);
        }
    }

    /// Sleeps for `timeout`, waking early when the child of `generation` stops being ours to
    /// watch: every change to the state comes with a `notify` on `changed`.
    fn wait_watching(&self, generation: u64, timeout: Duration) {
        let st = self.lock();
        drop(
            self.changed
                .wait_timeout_while(st, timeout, |st| st.watching(generation))
                .unwrap_or_else(|e| e.into_inner()),
        );
    }
}
