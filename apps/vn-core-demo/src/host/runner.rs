//! One way to start a process: `vn_platform::runner`, in this application's error shape.
//!
//! Every child owns its own process group (a job object on Windows), so cancelling a job
//! or closing the window kills everything it spawned — a conversion, a download, a script —
//! rather than leaving it orphaned. That policy belongs to the suite; the entry points this
//! application calls are re-exported here, and [`capture`] is the one wrapper: the platform
//! returns `std::io::Error` (a program could not start) or its own run error (a program ran
//! and failed), and the call sites here are written against `anyhow`, with a
//! `.with_context(...)` on the interesting one. Mapping in one place keeps the platform crate
//! free of `anyhow` and keeps the call sites unchanged.

pub use vn_platform::runner::{available, hide_console};

/// Run a program and return its standard output.
///
/// # Errors
///
/// The program cannot be started, or it exits unsuccessfully; the message carries its
/// standard error.
pub fn capture(program: &str, args: &[String]) -> anyhow::Result<String> {
    vn_platform::runner::capture(program, args).map_err(anyhow::Error::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vn_platform::runner::run_streaming;

    #[test]
    fn a_short_command_streams_and_succeeds() {
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut lines = Vec::new();
        let outcome = if cfg!(windows) {
            run_streaming(
                "cmd",
                &["/C".to_owned(), "echo hello".to_owned()],
                None,
                &[],
                &cancel,
                &mut |entry| lines.push(entry),
            )
        } else {
            run_streaming(
                "printf",
                &["hello\\n".to_owned()],
                None,
                &[],
                &cancel,
                &mut |entry| lines.push(entry),
            )
        };
        assert_eq!(outcome, crate::domain::state::JobOutcome::Ok);
        assert!(lines.iter().any(|entry| entry.text().contains("hello")));
    }

    #[test]
    fn a_failed_capture_is_an_anyhow_error_with_the_program_and_its_stderr() {
        // The adapter's whole job: the platform's typed error arrives as the `anyhow`
        // error the call sites already handle, with the sentence a person can read.
        let error = capture("vn-personal-definitely-not-a-program", &[]).expect_err("a missing program");
        assert!(error.to_string().contains("vn-personal-definitely-not-a-program"));
    }
}
