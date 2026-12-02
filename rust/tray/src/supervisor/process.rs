//! Platform process handling: no console windows on Windows, and terminating the server.

use std::process::Command;

/// Windows: the server and taskkill are console programs; started from the tray (no console)
/// each would open an empty console window, and closing it would kill the server (WO-053).
pub(super) fn no_console_window(cmd: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(windows))]
    let _ = cmd;
}

/// SIGTERM (or SIGKILL with `force`); on Windows `taskkill /T /F`, as the launcher did.
pub(super) fn terminate(pid: u32, force: bool) {
    #[cfg(unix)]
    {
        let signal = if force { "-KILL" } else { "-TERM" };
        let _ = Command::new("kill")
            .args([signal, &pid.to_string()])
            .status();
    }
    #[cfg(windows)]
    {
        let _ = force;
        let mut cmd = Command::new("taskkill");
        cmd.args(["/pid", &pid.to_string(), "/T", "/F"]);
        no_console_window(&mut cmd);
        let _ = cmd.status();
    }
}
