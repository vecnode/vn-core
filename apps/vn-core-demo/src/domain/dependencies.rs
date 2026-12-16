//! What the window needs on the machine, and what for.
//!
//! The list is data: a program, the sentence saying what breaks without it, and whether
//! the window can live without it. The host crate probes each one; nothing here reads a
//! PATH or starts a process.

/// A program the window runs or reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Requirement {
    /// The executable name.
    pub program: &'static str,
    /// What the window uses it for.
    pub purpose: &'static str,
    /// Whether the window is worse without it.
    pub required: bool,
    /// Whether it only exists on Windows.
    pub windows_only: bool,
}

/// Every program the window can use.
pub const REQUIREMENTS: &[Requirement] = &[
    Requirement {
        program: "git",
        purpose: "clone and update the repositories",
        required: true,
        windows_only: false,
    },
    Requirement {
        program: "ollama",
        purpose: "the local conversation",
        required: false,
        windows_only: false,
    },
    Requirement {
        program: "winget",
        purpose: "install what is missing",
        required: false,
        windows_only: true,
    },
];

/// What the check found for one program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    /// The executable name.
    pub program: &'static str,
    /// What the window uses it for.
    pub purpose: &'static str,
    /// Whether the window is worse without it.
    pub required: bool,
    /// Whether it answered.
    pub present: bool,
    /// The version it reported, when it says one.
    pub version: String,
    /// A sentence the version alone does not carry — a daemon that is down, say.
    pub note: Option<String>,
}

impl Dependency {
    /// The line the activity log shows.
    #[must_use]
    pub fn line(&self) -> String {
        if !self.present {
            return format!("[DEP] {} · missing · {}", self.program, self.purpose);
        }
        let mut text = if self.version.is_empty() || self.version == "—" {
            format!("[DEP] {} · installed", self.program)
        } else {
            format!("[DEP] {} · {}", self.program, self.version)
        };
        if let Some(note) = &self.note {
            text.push_str(" · ");
            text.push_str(note);
        }
        text
    }

    /// Whether this one is missing and the window needs it.
    #[must_use]
    pub fn is_problem(&self) -> bool {
        self.required && !self.present
    }
}

/// The programs that apply to a host.
#[must_use]
pub fn requirements(windows: bool) -> Vec<&'static Requirement> {
    REQUIREMENTS
        .iter()
        .filter(|requirement| windows || !requirement.windows_only)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_windows_host_is_asked_for_winget_and_a_unix_one_is_not() {
        let windows = requirements(true);
        let unix = requirements(false);
        assert!(windows.iter().any(|requirement| requirement.program == "winget"));
        assert!(!unix.iter().any(|requirement| requirement.program == "winget"));
        assert_eq!(unix.len(), windows.len() - 1);
    }

    #[test]
    fn a_missing_required_program_reads_as_a_problem_and_a_missing_optional_one_does_not() {
        let missing = Dependency {
            program: "git",
            purpose: "clone",
            required: true,
            present: false,
            version: "—".to_owned(),
            note: None,
        };
        assert!(missing.is_problem());
        assert!(missing.line().contains("missing"));

        let optional = Dependency {
            present: false,
            required: false,
            ..missing.clone()
        };
        assert!(!optional.is_problem());
    }

    #[test]
    fn a_version_and_a_note_share_one_line() {
        let found = Dependency {
            program: "git",
            purpose: "clone",
            required: true,
            present: true,
            version: "git version 2.50.0".to_owned(),
            note: Some("responding".to_owned()),
        };
        let line = found.line();
        assert!(line.contains("git version 2.50.0"));
        assert!(line.contains("responding"));
    }
}
