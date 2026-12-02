//! Warming the PCM cache in the background (`_warm` of `audioFileManager.js`), one file at a
//! time (WO-088): a single worker thread takes the files from a bounded queue, so a bulk upload
//! never decodes many files at once and starves the audio thread (cf. WO-009). A file that is
//! already waiting is not queued again; one that finds the queue full is left to decode when it
//! is first played, as any file not in the cache does.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::{self, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

/// How many files can wait to be warmed.
pub const QUEUE_CAPACITY: usize = 256;

/// One file to decode into the cache.
#[derive(Clone, Debug)]
pub struct WarmJob {
    pub path: String,
    pub cache_dir: String,
    pub sample_rate: u32,
    /// For the log.
    pub name: String,
}

/// What makes two jobs the same: the file, the cache and the rate.
type JobKey = (String, String, u32);

impl WarmJob {
    fn key(&self) -> JobKey {
        (self.path.clone(), self.cache_dir.clone(), self.sample_rate)
    }
}

/// What `PcmWarmer::enqueue` did with a job.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Enqueued {
    Queued,
    /// The same file is already waiting.
    Duplicate,
    /// The queue is full: the file decodes when it is first played.
    Full,
    /// The worker could not be started.
    Stopped,
}

type Work = dyn Fn(&WarmJob) + Send + Sync;

/// The queue and its worker. The worker thread starts with the first job and ends once the
/// warmer is dropped and the queue is empty.
pub struct PcmWarmer {
    capacity: usize,
    work: Arc<Work>,
    /// Jobs queued and not yet started.
    waiting: Arc<Mutex<HashSet<JobKey>>>,
    queue: OnceLock<SyncSender<WarmJob>>,
}

impl Default for PcmWarmer {
    fn default() -> Self {
        Self::with_worker(QUEUE_CAPACITY, |job| {
            if let Err(e) = super::pcm_cache::warm(&job.path, &job.cache_dir, job.sample_rate) {
                eprintln!(
                    "AudioFileManager: PCM cache warm failed for {}: {e}",
                    job.name
                );
            }
        })
    }
}

fn lock(waiting: &Mutex<HashSet<JobKey>>) -> MutexGuard<'_, HashSet<JobKey>> {
    waiting.lock().unwrap_or_else(|p| p.into_inner())
}

impl PcmWarmer {
    /// A warmer that runs `work` for each job, with room for `capacity` waiting jobs.
    pub fn with_worker(capacity: usize, work: impl Fn(&WarmJob) + Send + Sync + 'static) -> Self {
        PcmWarmer {
            capacity,
            work: Arc::new(work),
            waiting: Arc::default(),
            queue: OnceLock::new(),
        }
    }

    /// Queues a file to be warmed, unless it is already waiting or the queue is full.
    pub fn enqueue(&self, job: WarmJob) -> Enqueued {
        let key = job.key();
        if !lock(&self.waiting).insert(key.clone()) {
            return Enqueued::Duplicate;
        }
        let outcome = match self.queue().try_send(job) {
            Ok(()) => return Enqueued::Queued,
            Err(TrySendError::Full(job)) => {
                eprintln!(
                    "AudioFileManager: PCM cache warm queue is full; {} decodes when played",
                    job.name
                );
                Enqueued::Full
            }
            Err(TrySendError::Disconnected(_)) => Enqueued::Stopped,
        };
        lock(&self.waiting).remove(&key);
        outcome
    }

    fn queue(&self) -> &SyncSender<WarmJob> {
        self.queue.get_or_init(|| {
            let (tx, rx) = mpsc::sync_channel::<WarmJob>(self.capacity);
            let waiting = self.waiting.clone();
            let work = self.work.clone();
            let spawned = std::thread::Builder::new()
                .name("pcm-warm".into())
                .spawn(move || {
                    for job in rx {
                        // Taken off the waiting list first: a file replaced while it decodes
                        // is queued again.
                        lock(&waiting).remove(&job.key());
                        if catch_unwind(AssertUnwindSafe(|| work(&job))).is_err() {
                            eprintln!("AudioFileManager: PCM cache warm panicked for {}", job.name);
                        }
                    }
                });
            // Without a worker the receiver is gone, and every job reports `Stopped`.
            if let Err(e) = spawned {
                eprintln!("AudioFileManager: could not start the PCM cache warm thread: {e}");
            }
            tx
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::mpsc::{Receiver, Sender};
    use std::time::Duration;

    fn job(path: &str) -> WarmJob {
        WarmJob {
            path: path.into(),
            cache_dir: "/cache".into(),
            sample_rate: 48_000,
            name: path.into(),
        }
    }

    /// A warmer whose worker reports each job it starts and then waits for a go-ahead.
    fn gated(capacity: usize) -> (PcmWarmer, Receiver<String>, Sender<()>, Arc<AtomicUsize>) {
        let (started_tx, started_rx) = mpsc::channel::<String>();
        let (go_tx, go_rx) = mpsc::channel::<()>();
        let (started_tx, go_rx) = (Mutex::new(started_tx), Mutex::new(go_rx));
        let running = Arc::new(AtomicUsize::new(0));
        let max_running = Arc::new(AtomicUsize::new(0));
        let (r, m) = (running.clone(), max_running.clone());
        let warmer = PcmWarmer::with_worker(capacity, move |j| {
            let now = r.fetch_add(1, Ordering::SeqCst) + 1;
            m.fetch_max(now, Ordering::SeqCst);
            let _ = started_tx.lock().unwrap().send(j.path.clone());
            let _ = go_rx.lock().unwrap().recv_timeout(Duration::from_secs(30));
            r.fetch_sub(1, Ordering::SeqCst);
        });
        (warmer, started_rx, go_tx, max_running)
    }

    fn next(started: &Receiver<String>) -> String {
        started.recv_timeout(Duration::from_secs(30)).unwrap()
    }

    #[test]
    fn one_job_at_a_time_and_no_duplicates() {
        let (warmer, started, go, max_running) = gated(8);
        assert_eq!(warmer.enqueue(job("a")), Enqueued::Queued);
        assert_eq!(next(&started), "a");
        // `a` is decoding: it is no longer waiting, so a replaced `a` queues again.
        assert_eq!(warmer.enqueue(job("b")), Enqueued::Queued);
        assert_eq!(warmer.enqueue(job("b")), Enqueued::Duplicate);
        assert_eq!(warmer.enqueue(job("a")), Enqueued::Queued);
        assert_eq!(warmer.enqueue(job("a")), Enqueued::Duplicate);
        let mut a_at_another_rate = job("a");
        a_at_another_rate.sample_rate = 44_100;
        assert_eq!(warmer.enqueue(a_at_another_rate), Enqueued::Queued);
        for expected in ["b", "a", "a"] {
            go.send(()).unwrap();
            assert_eq!(next(&started), expected);
        }
        go.send(()).unwrap();
        assert_eq!(max_running.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_full_queue_drops_the_job() {
        let (warmer, started, go, _) = gated(2);
        warmer.enqueue(job("busy"));
        assert_eq!(next(&started), "busy");
        assert_eq!(warmer.enqueue(job("1")), Enqueued::Queued);
        assert_eq!(warmer.enqueue(job("2")), Enqueued::Queued);
        assert_eq!(warmer.enqueue(job("3")), Enqueued::Full);
        go.send(()).unwrap();
        assert_eq!(next(&started), "1");
        // A dropped job is not left marked as waiting: it can be queued later.
        assert_eq!(warmer.enqueue(job("3")), Enqueued::Queued);
        for expected in ["2", "3"] {
            go.send(()).unwrap();
            assert_eq!(next(&started), expected);
        }
        go.send(()).unwrap();
    }

    #[test]
    fn a_panicking_job_does_not_stop_the_worker() {
        let (done_tx, done_rx) = mpsc::channel::<String>();
        let done_tx = Mutex::new(done_tx);
        let warmer = PcmWarmer::with_worker(4, move |j| {
            assert_ne!(j.path, "bad", "a decoder panic");
            let _ = done_tx.lock().unwrap().send(j.path.clone());
        });
        warmer.enqueue(job("bad"));
        warmer.enqueue(job("good"));
        assert_eq!(
            done_rx.recv_timeout(Duration::from_secs(30)).unwrap(),
            "good"
        );
    }
}
