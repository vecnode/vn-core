//! The checks and launches the Tarefas page offers, as data.
//!
//! Every one is a Rust module in `vnp-host`; there is no script, no shell and no path a
//! page assembled. The page prints what the last run found, not a filename.

/// Which hosts a check exists on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hosts {
    /// Both Windows and Unix.
    Any,
    /// Windows only.
    Windows,
    /// Linux and macOS only.
    Unix,
}

/// A task that lives in the process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeTask {
    /// Probe every program the window still uses.
    Dependencies,
    /// List the connected peripherals.
    Peripherals,
    /// Ask the local Ollama whether it is answering.
    OllamaCheck,
}

impl NativeTask {
    /// The line the page prints under the task.
    #[must_use]
    pub fn description(self) -> &'static str {
        match self {
            Self::Dependencies => "Na janela, sem script: consulta os programas que a aplicação usa.",
            Self::Peripherals => "Na janela, sem script: lê os dispositivos ligados.",
            Self::OllamaCheck => "Na janela, sem script: pergunta ao Ollama local se está a responder.",
        }
    }
}

/// One task the Tarefas page lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Task {
    /// The label the page shows.
    pub label: &'static str,
    /// The group heading.
    pub group: &'static str,
    /// Which hosts it runs on.
    pub hosts: Hosts,
    /// The native work.
    pub native: NativeTask,
}

const fn native_task(label: &'static str, group: &'static str, hosts: Hosts, native: NativeTask) -> Task {
    Task {
        label,
        group,
        hosts,
        native,
    }
}

/// The Tarefas page's catalogue, in drawing order.
pub const TASKS: &[Task] = &[
    native_task(
        "Verificar as dependências",
        "Dependências",
        Hosts::Any,
        NativeTask::Dependencies,
    ),
    native_task(
        "Verificar os periféricos",
        "Rede",
        Hosts::Any,
        NativeTask::Peripherals,
    ),
    native_task(
        "Verificar o Ollama",
        "Ollama",
        Hosts::Any,
        NativeTask::OllamaCheck,
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_task_is_native() {
        assert!(!TASKS.is_empty());
        for task in TASKS {
            assert!(!task.native.description().is_empty());
        }
    }

    #[test]
    fn there_is_one_row_per_native_task() {
        let mut seen = std::collections::BTreeSet::new();
        for task in TASKS {
            assert!(seen.insert(format!("{:?}", task.native)));
        }
    }
}
