//! The server log when several threads write it at once (WO-085).

use super::*;

// --- WO-085: the rotated log survives two threads rotating at once ---

#[test]
fn rotating_the_log_from_several_threads_at_once_keeps_the_rotated_log() {
    const LIMIT: u64 = 64;
    const THREADS: usize = 8;
    let dir =
        std::env::temp_dir().join(format!("accompaniment-tray-rotate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = log_path(&dir);
    let old = path.with_extension("log.old");
    let history = "history\n".repeat(10);
    for round in 0..300 {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &history).unwrap();
        let _ = std::fs::remove_file(&old);
        let barrier = Arc::new(std::sync::Barrier::new(THREADS));
        let writers: Vec<_> = (0..THREADS)
            .map(|i| {
                let (barrier, path) = (barrier.clone(), path.clone());
                thread::spawn(move || {
                    barrier.wait();
                    server_log::append_rotating(&path, &format!("line {i}\n"), LIMIT);
                })
            })
            .collect();
        for w in writers {
            w.join().unwrap();
        }
        let rotated = std::fs::read_to_string(&old).unwrap_or_default();
        let current = std::fs::read_to_string(&path).unwrap_or_default();
        assert_eq!(rotated, history, "round {round}: the rotated log was lost");
        assert_eq!(
            current.lines().count(),
            THREADS,
            "round {round}: {current:?}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}
