//! Probing the programs the window runs.
//!
//! Every one is asked for `--version` and read through the same runner as the rest of the
//! machine, so a missing program is a sentence rather than a failed task.

use crate::domain::dependencies::{Dependency, requirements};

use crate::host::runner;

/// Ask the machine for every program the window can use.
#[must_use]
pub fn check() -> Vec<Dependency> {
    requirements(cfg!(windows))
        .into_iter()
        .map(|requirement| {
            let version = runner::capture(requirement.program, &["--version".to_owned()])
                .ok()
                .map(|text| first_line(&text))
                .filter(|line| !line.is_empty());
            let present = version.is_some() || runner::available(requirement.program);
            Dependency {
                program: requirement.program,
                purpose: requirement.purpose,
                required: requirement.required,
                present,
                version: version.unwrap_or_else(|| "—".to_owned()),
                note: None,
            }
        })
        .collect()
}

/// The first line a program answers, cut to something a log line can hold.
fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_default()
        .chars()
        .take(120)
        .collect()
}
