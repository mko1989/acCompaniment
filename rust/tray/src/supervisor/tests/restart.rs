//! Restart Server (WO-082) and servers slower than the start window (WO-083).

use super::*;

/// Short waits, so the tests don't sit through the crash backoff or Restart Server's pause. The
/// start window stays a minute: a loaded machine can take longer than a short one to start even
/// a script.
fn fast() -> Timing {
    Timing {
        ready_poll: Duration::from_millis(50),
        crash_backoff: Duration::from_millis(50),
        restart_pause: Duration::from_millis(50),
        ..Timing::default()
    }
}

// --- WO-082: Restart Server always (re)starts the server ---

#[cfg(unix)]
#[test]
fn restart_server_starts_the_server_again_after_the_supervisor_gave_up() {
    let env = Env::new("restart-gave-up");
    let bin = env.script("crashing-server", "exit 1");
    let sup = env.supervisor_with(bin, fast());
    sup.start();
    wait_for("giving up", Duration::from_secs(60), || {
        env.notices().contains(&Notice::GaveUp { crashes: 3 })
    });
    assert_eq!(env.notices(), vec![Notice::GaveUp { crashes: 3 }]);
    let status = sup.status();
    assert!(!status.running && !status.own_child, "{status:?}");

    // The user fixes whatever crashed it, then picks Restart Server.
    env.script("crashing-server", "exec \"$SERVER\"");
    sup.restart(env.port);
    wait_for("running", Duration::from_secs(45), || sup.status().running);
    assert!(sup.status().own_child, "{:?}", sup.status());
    sup.shutdown();
    assert_eq!(probe_health(env.port), Health::Refused);
}

#[test]
fn restart_server_starts_the_server_after_it_failed_to_spawn() {
    let env = Env::new("restart-no-bin");
    let bin = env
        .data_dir
        .join(format!("server-copy{}", std::env::consts::EXE_SUFFIX));
    let sup = env.supervisor_with(bin.clone(), fast());
    sup.start();
    wait_for("the failed spawn", Duration::from_secs(10), || {
        env.log().contains("Failed to start the server")
    });
    assert!(!sup.status().running && !sup.status().starting);

    std::fs::copy(server_bin(), &bin).unwrap();
    sup.restart(env.port);
    wait_for("running", Duration::from_secs(45), || sup.status().running);
    assert!(sup.status().own_child, "{:?}", sup.status());
    sup.shutdown();
    assert_eq!(probe_health(env.port), Health::Refused);
}

#[test]
fn restart_server_restarts_a_running_server_on_the_port_in_the_config() {
    let env = Env::new("restart-running");
    let sup = env.supervisor_with(server_bin(), fast());
    sup.start();
    wait_for("running", Duration::from_secs(45), || sup.status().running);
    let pid = sup.inner.lock().pid;

    // The browser UI saves a new port; then Restart Server.
    let port = free_port();
    let changes = serde_json::json!({ "httpRemotePort": port });
    config::merge_write(&env.data_dir, changes.as_object().unwrap().clone()).unwrap();
    sup.restart(port);
    wait_for("running on the new port", Duration::from_secs(45), || {
        let st = sup.inner.lock();
        st.running && st.port == port && st.pid.is_some() && st.pid != pid
    });
    assert_eq!(probe_health(port), Health::Healthy);
    assert_eq!(probe_health(env.port), Health::Refused);
    sup.shutdown();
    assert_eq!(probe_health(port), Health::Refused);
    assert!(env.notices().is_empty(), "{:?}", env.notices());
}

// --- WO-083: a server slower than the start window still ends up "running" ---

#[cfg(unix)]
#[test]
fn a_server_that_answers_after_the_start_window_is_shown_running() {
    let env = Env::new("slow-start");
    // It answers a second or more after it is spawned: after the start window.
    let bin = env.script("slow-server", "sleep 1\nexec \"$SERVER\"");
    let timing = Timing {
        ready_timeout: Duration::from_millis(300),
        ..fast()
    };
    let sup = env.supervisor_with(bin, timing);
    sup.start();
    wait_for(
        "the taking-too-long notice",
        Duration::from_secs(10),
        || !env.notices().is_empty(),
    );
    assert_eq!(env.notices(), vec![Notice::TakingTooLong]);
    assert!(!sup.status().running, "{:?}", sup.status());

    wait_for("running", Duration::from_secs(45), || sup.status().running);
    let status = sup.status();
    assert!(status.own_child && !status.starting, "{status:?}");
    assert_eq!(env.notices(), vec![Notice::TakingTooLong]);
    sup.shutdown();
    assert_eq!(probe_health(env.port), Health::Refused);
}

/// Every thread of the supervisor holds a reference to its state: when only the supervisor's own
/// is left, no thread is.
fn wait_for_threads_to_end(sup: &Supervisor) {
    wait_for(
        "the supervisor's threads to end",
        Duration::from_secs(5),
        || Arc::strong_count(&sup.inner) == 1,
    );
}

/// The slow poll is a minute here: the poller has to end because it is woken, not because its
/// sleep ran out.
#[cfg(unix)]
#[test]
fn the_health_poller_ends_when_a_slow_server_is_restarted_or_stopped() {
    let env = Env::new("slow-poller");
    // Never answers: nothing ever listens on the port.
    let bin = env.script("silent-server", "exec sleep 300");
    let timing = Timing {
        ready_timeout: Duration::from_millis(300),
        slow_poll: Duration::from_secs(60),
        ..fast()
    };
    let sup = env.supervisor_with(bin, timing);
    sup.start();
    wait_for(
        "the taking-too-long notice",
        Duration::from_secs(10),
        || !env.notices().is_empty(),
    );
    let pid = sup.inner.lock().pid;
    assert!(pid.is_some() && !sup.status().running);

    sup.restart(env.port);
    wait_for(
        "the second taking-too-long notice",
        Duration::from_secs(10),
        || env.notices().len() == 2,
    );
    let st = sup.inner.lock();
    assert!(st.pid.is_some() && st.pid != pid && !st.running);
    drop(st);

    sup.shutdown();
    wait_for_threads_to_end(&sup);
    assert_eq!(env.notices(), vec![Notice::TakingTooLong; 2]);
}
