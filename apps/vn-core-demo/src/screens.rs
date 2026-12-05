//! The demo's six screens, as data.

use vn_shell::screen::Screen;
use vn_ui::icons::Icon;

/// The screens the reference application shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Demo {
    /// What this application is.
    Overview,
    /// The node graph worksheet: add, wire, evaluate.
    Graph,
    /// The canvas: the same graph, drawn and edited with the pointer.
    Canvas,
    /// The job board: start work, watch it, cancel it.
    Tasks,
    /// Everything that happened, as one list.
    Log,
    /// Where the files are, and what the shell did with them.
    Settings,
}

impl Screen for Demo {
    const ALL: &'static [Self] = &[
        Self::Overview,
        Self::Graph,
        Self::Canvas,
        Self::Tasks,
        Self::Log,
        Self::Settings,
    ];

    fn slug(self) -> &'static str {
        match self {
            Self::Overview => "overview",
            Self::Graph => "graph",
            Self::Canvas => "canvas",
            Self::Tasks => "tasks",
            Self::Log => "log",
            Self::Settings => "settings",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Graph => "Graph",
            Self::Canvas => "Canvas",
            Self::Tasks => "Tasks",
            Self::Log => "Log",
            Self::Settings => "Settings",
        }
    }

    fn subtitle(self) -> &'static str {
        match self {
            Self::Overview => "What the shared core gives an application.",
            Self::Graph => "A real-time dataflow graph: typed wires, a plan, an evaluation.",
            Self::Canvas => "The same graph, drawn: pan, zoom, wire, undo, evaluate.",
            Self::Tasks => "Background work with an identity, a progress line and an outcome.",
            Self::Log => "The modules, live, filtered by level, module and search.",
            Self::Settings => "The folders, the preferences and the palette in force.",
        }
    }

    fn group(self) -> &'static str {
        match self {
            Self::Overview => "Application",
            Self::Graph | Self::Canvas | Self::Tasks | Self::Log => "Runtime",
            Self::Settings => "Configuration",
        }
    }

    fn icon(self) -> Icon {
        match self {
            Self::Overview => Icon::Dashboard,
            Self::Graph => Icon::Grid,
            Self::Canvas => Icon::Network,
            Self::Tasks => Icon::Checklist,
            Self::Log => Icon::Activity,
            Self::Settings => Icon::Sliders,
        }
    }
}

impl Demo {
    /// The screen a badge count belongs to, if any.
    #[must_use]
    pub fn badge(self, running: usize, log_lines: usize) -> Option<usize> {
        match self {
            Self::Tasks => Some(running),
            Self::Log => Some(log_lines),
            Self::Overview | Self::Graph | Self::Canvas | Self::Settings => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_screen_has_a_unique_slug() {
        for (index, screen) in Demo::ALL.iter().enumerate() {
            assert!(
                !Demo::ALL[..index]
                    .iter()
                    .any(|other| other.slug() == screen.slug()),
                "duplicate slug {}",
                screen.slug()
            );
        }
    }

    #[test]
    fn a_slug_round_trips() {
        for screen in Demo::ALL {
            assert_eq!(Demo::from_slug(screen.slug()), Some(*screen));
        }
    }
}
