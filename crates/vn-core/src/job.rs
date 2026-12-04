//! The identity of background work and how it ended.
//!
//! Four applications grew four vocabularies for the same three facts: which job this is,
//! what a progress line says, and whether the job finished, failed or was cancelled. The
//! distinction that matters most is the last one — a cancelled download is not a failure,
//! and showing it in red teaches people to ignore red.

/// The identifier of one background job.
///
/// Allocated by the job board, unique for the life of the process, and cheap to copy:
/// an action can carry it without borrowing anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JobId(pub u64);

impl std::fmt::Display for JobId {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "job-{}", self.0)
    }
}

/// How a job ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum JobOutcome {
    /// It did what it said it would.
    Ok,
    /// It stopped because something went wrong; the sentence is for the person.
    Failed(String),
    /// It stopped because it was asked to.
    Cancelled,
}

impl JobOutcome {
    /// Whether this outcome is a failure worth the alert colour.
    #[must_use]
    pub fn is_failure(&self) -> bool {
        matches!(self, Self::Failed(_))
    }

    /// A one-word label, for a row or a log line.
    #[must_use]
    pub fn label(&self) -> &'static str {
        match self {
            Self::Ok => "finished",
            Self::Failed(_) => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// One progress report from a running job.
///
/// A job reports a phase it is in, and a fraction only when it genuinely knows one:
/// "downloading, 42 %" is useful, "working, 50 %" invented halfway through is not.
#[derive(Debug, Clone, PartialEq)]
pub struct Progress {
    /// What the job is doing now, in the present tense.
    pub label: String,
    /// How far along it is, from 0 to 1, when that is known.
    pub fraction: Option<f32>,
}

impl Progress {
    /// A phase with no known fraction.
    #[must_use]
    pub fn phase(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            fraction: None,
        }
    }

    /// A phase and a fraction, clamped to 0..=1.
    #[must_use]
    pub fn at(label: impl Into<String>, fraction: f32) -> Self {
        Self {
            label: label.into(),
            fraction: Some(fraction.clamp(0.0, 1.0)),
        }
    }
}

/// A job the window can draw: one row, whether it is still running or already finished.
#[derive(Debug, Clone, PartialEq)]
pub struct JobRow {
    /// Which job this is.
    pub id: JobId,
    /// What it was asked to do.
    pub label: String,
    /// When it started, in Unix seconds.
    pub started_unix: i64,
    /// The current phase, when it is running.
    pub progress: Option<Progress>,
    /// How it ended, when it has.
    pub outcome: Option<JobOutcome>,
}

impl JobRow {
    /// Whether the job is still running.
    #[must_use]
    pub fn is_running(&self) -> bool {
        self.outcome.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cancelled_job_is_not_a_failure() {
        assert!(!JobOutcome::Cancelled.is_failure());
        assert_eq!(JobOutcome::Cancelled.label(), "cancelled");
        assert!(JobOutcome::Failed("no disk".to_owned()).is_failure());
    }

    #[test]
    fn a_fraction_is_clamped() {
        assert_eq!(Progress::at("downloading", 1.7).fraction, Some(1.0));
        assert_eq!(Progress::at("downloading", -1.0).fraction, Some(0.0));
        assert_eq!(Progress::phase("scanning").fraction, None);
    }

    #[test]
    fn a_row_is_running_until_it_has_an_outcome() {
        let mut row = JobRow {
            id: JobId(3),
            label: "check".to_owned(),
            started_unix: 0,
            progress: None,
            outcome: None,
        };
        assert!(row.is_running());
        row.outcome = Some(JobOutcome::Ok);
        assert!(!row.is_running());
    }
}
