//! The job board: background work with an identity, a progress line and an outcome.
//!
//! Every application in the suite has some version of this, and each one gets a different
//! detail right: one forgets to remove the cancelled job's row, one reports a cancelled
//! job as a failure, one leaks a thread because a panic skipped the channel's close. The
//! board fixes the invariants in one place:
//!
//! - a job that panics becomes `Failed`, never a silent thread;
//! - a job whose cancel flag was read as set becomes `Cancelled`, which is not a failure;
//! - a finished job leaves the cancel registry, so cancelling it twice is a no-op rather
//!   than a leak;
//! - the worker asks the context to repaint, because a channel receive cannot wake egui.

use std::collections::HashMap;
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};

use vn_core::job::{JobId, JobOutcome, JobRow, Progress};

/// Something that happened to a job.
#[derive(Debug, Clone, PartialEq)]
pub enum JobEvent {
    /// The job was accepted and started.
    Started(JobRow),
    /// The job reported a phase.
    Progress(JobId, Progress),
    /// The job ended.
    Finished(JobId, JobOutcome),
}

/// The board itself: the threads, their cancel flags and their rows.
#[derive(Debug)]
pub struct Jobs {
    context: egui::Context,
    sender: mpsc::Sender<JobEvent>,
    receiver: mpsc::Receiver<JobEvent>,
    next: u64,
    cancels: HashMap<JobId, Arc<AtomicBool>>,
    rows: Vec<JobRow>,
}

impl Jobs {
    /// A board that repaints `context` when a job reports.
    #[must_use]
    pub fn new(context: egui::Context) -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            context,
            sender,
            receiver,
            next: 1,
            cancels: HashMap::new(),
            rows: Vec::new(),
        }
    }

    /// Start a job and return its id.
    ///
    /// The closure receives its cancel flag and a reporter. It runs on its own thread;
    /// nothing it does blocks the window.
    pub fn spawn<F>(&mut self, label: impl Into<String>, started_unix: i64, work: F) -> JobId
    where
        F: FnOnce(&AtomicBool, &mut dyn FnMut(Progress)) -> Result<(), String> + Send + 'static,
    {
        let id = JobId(self.next);
        self.next += 1;
        let label = label.into();
        let cancel = Arc::new(AtomicBool::new(false));
        self.cancels.insert(id, Arc::clone(&cancel));

        let row = JobRow {
            id,
            label: label.clone(),
            started_unix,
            progress: None,
            outcome: None,
        };
        self.rows.push(row.clone());
        let _ = self.sender.send(JobEvent::Started(row));

        let sender = self.sender.clone();
        let context = self.context.clone();
        let worker_cancel = Arc::clone(&cancel);
        let worker_label = label.clone();
        let spawned = std::thread::Builder::new()
            .name(format!("vn-job-{}", id.0))
            .spawn(move || {
                let mut report = |progress: Progress| {
                    let _ = sender.send(JobEvent::Progress(id, progress));
                    context.request_repaint();
                };
                let outcome =
                    match std::panic::catch_unwind(AssertUnwindSafe(|| work(&worker_cancel, &mut report))) {
                        Ok(Ok(())) => {
                            if worker_cancel.load(Ordering::Relaxed) {
                                JobOutcome::Cancelled
                            } else {
                                JobOutcome::Ok
                            }
                        }
                        Ok(Err(message)) => JobOutcome::Failed(message),
                        Err(_) => JobOutcome::Failed(format!("{worker_label} stopped unexpectedly")),
                    };
                let _ = sender.send(JobEvent::Finished(id, outcome));
                context.request_repaint();
            });

        if spawned.is_err() {
            // The thread could not be created; the job ends here rather than hanging the
            // row for ever.
            let outcome = JobOutcome::Failed(format!("{label} could not start"));
            let _ = self.sender.send(JobEvent::Finished(id, outcome));
        }
        id
    }

    /// Collect everything the jobs reported since the last call.
    pub fn pump(&mut self) -> Vec<JobEvent> {
        let mut events = Vec::new();
        while let Ok(event) = self.receiver.try_recv() {
            match &event {
                // The row was pushed by `spawn`, before the thread started, so that the
                // window sees it on the very next frame; the event is for consumers that
                // did not ask for the board's rows.
                JobEvent::Started(_) => {}
                JobEvent::Progress(id, progress) => {
                    if let Some(row) = self.rows.iter_mut().find(|row| row.id == *id) {
                        row.progress = Some(progress.clone());
                    }
                }
                JobEvent::Finished(id, outcome) => {
                    if let Some(row) = self.rows.iter_mut().find(|row| row.id == *id) {
                        row.outcome = Some(outcome.clone());
                        row.progress = None;
                    }
                    self.cancels.remove(id);
                }
            }
            events.push(event);
        }
        events
    }

    /// Ask a running job to stop. Cancelling a finished job does nothing.
    pub fn cancel(&mut self, id: JobId) {
        if let Some(flag) = self.cancels.get(&id) {
            flag.store(true, Ordering::Relaxed);
        }
    }

    /// Ask every running job to stop.
    pub fn cancel_all(&mut self) {
        for flag in self.cancels.values() {
            flag.store(true, Ordering::Relaxed);
        }
    }

    /// The rows, running and finished, in the order they were started.
    #[must_use]
    pub fn rows(&self) -> &[JobRow] {
        &self.rows
    }

    /// How many jobs are still running.
    #[must_use]
    pub fn running(&self) -> usize {
        self.rows.iter().filter(|row| row.is_running()).count()
    }

    /// Forget the finished rows, keeping the running ones.
    pub fn clear_finished(&mut self) {
        self.rows.retain(JobRow::is_running);
    }
}

impl Drop for Jobs {
    /// Ask every running job to stop when the board is dropped.
    ///
    /// This does not join the threads — a process that is closing does not wait for a
    /// download — but a cooperative job sees the flag and can finish its own clean-up
    /// before the process exits, which is the difference between a temp file removed and
    /// one left behind.
    fn drop(&mut self) {
        for flag in self.cancels.values() {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn board() -> Jobs {
        Jobs::new(egui::Context::default())
    }

    #[test]
    fn a_job_reports_and_finishes() {
        let mut jobs = board();
        let id = jobs.spawn("test", 0, |_cancel, report| {
            report(Progress::at("working", 0.5));
            Ok(())
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        let mut seen_progress = false;
        while Instant::now() < deadline {
            for event in jobs.pump() {
                if matches!(event, JobEvent::Progress(..)) {
                    seen_progress = true;
                }
            }
            if jobs
                .rows()
                .iter()
                .any(|row| row.id == id && row.outcome.is_some())
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let row = jobs.rows().iter().find(|row| row.id == id).expect("row");
        assert_eq!(row.outcome, Some(JobOutcome::Ok));
        assert!(seen_progress, "the progress event was delivered");
        assert_eq!(jobs.running(), 0);
    }

    #[test]
    fn a_cancelled_job_is_cancelled_not_failed() {
        let mut jobs = board();
        let id = jobs.spawn("slow", 0, |cancel, _report| {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Ok(())
        });
        jobs.cancel(id);
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let _ = jobs.pump();
            if jobs
                .rows()
                .iter()
                .any(|row| row.id == id && row.outcome.is_some())
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let row = jobs.rows().iter().find(|row| row.id == id).expect("row");
        assert_eq!(row.outcome, Some(JobOutcome::Cancelled));
    }

    #[test]
    fn a_job_that_returns_an_error_is_a_failure() {
        let mut jobs = board();
        let id = jobs.spawn(
            "refused",
            0,
            |_cancel, _report| Err("the disk is full".to_owned()),
        );
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let _ = jobs.pump();
            if jobs
                .rows()
                .iter()
                .any(|row| row.id == id && row.outcome.is_some())
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let row = jobs.rows().iter().find(|row| row.id == id).expect("row");
        assert_eq!(
            row.outcome,
            Some(JobOutcome::Failed("the disk is full".to_owned()))
        );
    }

    #[test]
    fn a_panicking_job_becomes_a_failure() {
        let mut jobs = board();
        let id = jobs.spawn("boom", 0, |_cancel, _report| {
            panic!("the job failed on purpose");
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let _ = jobs.pump();
            if jobs
                .rows()
                .iter()
                .any(|row| row.id == id && row.outcome.is_some())
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let row = jobs.rows().iter().find(|row| row.id == id).expect("row");
        assert!(matches!(row.outcome, Some(JobOutcome::Failed(_))));
    }
}
