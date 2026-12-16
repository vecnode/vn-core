//! What fits in a model's context.
//!
//! Ollama does not refuse a prompt that is longer than the model's window: it truncates it,
//! from the front, without saying so. A long conversation therefore loses its oldest turns
//! at some point, and the person sees an answer that has forgotten the beginning with no
//! explanation. This module makes that decision here: it estimates the prompt, keeps the
//! newest turns that fit, and tells the caller how many it had to drop.
//!
//! The estimate is four characters per token, which is the rule of thumb for Portuguese and
//! English prose. It is deliberately pessimistic (it counts the whole message, including the
//! system prompt) because the cost of being 10% high is one turn fewer, and the cost of being
//! low is the silent truncation this exists to prevent. Once the server answers, its own
//! `prompt_eval_count` replaces the estimate in the page's meter.

/// The budget assumed when the model does not declare its context window.
pub const DEFAULT_CONTEXT: u64 = 8_192;

/// The smallest room kept for the answer, whatever the window.
const RESERVE_MIN: u64 = 1_024;

/// The largest window this window asks a model for.
///
/// A model may declare a quarter of a million tokens; asking the server to allocate that
/// much KV cache for a chat is how a desktop app runs out of memory. Thirty-two thousand is
/// the working window, and the panel says when it is below what the model advertises.
pub const MAX_CONTEXT: u64 = 32_768;

/// The window to actually use for a model that declares `declared`.
#[must_use]
pub fn budget(declared: Option<u64>) -> u64 {
    declared.unwrap_or(DEFAULT_CONTEXT).clamp(512, MAX_CONTEXT)
}

/// A conversation window with a place for the answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fitted {
    /// The newest turns that fit, oldest first.
    pub history: Vec<(String, String)>,
    /// How many of the oldest turns were left out.
    pub dropped: usize,
    /// The estimated prompt tokens the kept turns and the question make.
    pub estimated: u64,
    /// The token budget the estimate was fitted into.
    pub budget: u64,
    /// Whether the window was declared by the model, or assumed.
    pub assumed: bool,
}

/// The tokens a string is likely to take.
///
/// Four characters per token is the usual English/Portuguese ratio; one token is the floor,
/// so an empty turn is not free and one word is not zero.
#[must_use]
pub fn estimate(text: &str) -> u64 {
    let characters = text.chars().count() as u64;
    (characters / 4).max(1)
}

/// Keep the newest turns that fit in `context`, with room for the answer.
///
/// The question and the system prompt are never cut: the question is what the person just
/// asked, and the system prompt is the model's instructions. When those two alone exceed the
/// window, the history is empty and the server sees the question on its own.
#[must_use]
pub fn fit(history: &[(String, String)], message: &str, system: &str, context: Option<u64>) -> Fitted {
    let assumed = context.is_none();
    let context = budget(context);
    let reserve = (context / 4).max(RESERVE_MIN).min(context / 2);
    let budget = context.saturating_sub(reserve);
    let mut total = estimate(system)
        .saturating_add(estimate(message))
        .saturating_add(16);
    let mut start = history.len();
    while start > 0 {
        let cost = estimate(&history[start - 1].1).saturating_add(8);
        if total.saturating_add(cost) > budget {
            break;
        }
        total = total.saturating_add(cost);
        start -= 1;
    }
    Fitted {
        history: history[start..].to_vec(),
        dropped: start,
        estimated: total,
        budget,
        assumed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(count: usize, length: usize) -> Vec<(String, String)> {
        (0..count)
            .map(|index| {
                (
                    if index.is_multiple_of(2) {
                        "user"
                    } else {
                        "assistant"
                    }
                    .to_owned(),
                    "x".repeat(length),
                )
            })
            .collect()
    }

    #[test]
    fn a_short_conversation_is_left_alone() {
        let history = rows(4, 200);
        let fitted = fit(&history, "Hello", "system", Some(32_768));
        assert_eq!(fitted.dropped, 0);
        assert_eq!(fitted.history.len(), 4);
        assert!(!fitted.assumed);
        assert!(fitted.estimated < fitted.budget);
    }

    #[test]
    fn a_long_conversation_keeps_its_newest_turns() {
        let history = rows(100, 400);
        let fitted = fit(&history, "And now?", "system", Some(8_192));
        assert!(fitted.dropped > 0, "{fitted:?}");
        assert!(fitted.history.len() < history.len());
        assert_eq!(fitted.history.last(), history.last());
        assert!(fitted.estimated <= fitted.budget, "{fitted:?}");
    }

    #[test]
    fn a_model_without_a_declared_window_is_assumed_not_unbounded() {
        let fitted = fit(&rows(100, 400), "Hello", "", None);
        assert!(fitted.assumed);
        assert_eq!(fitted.budget, DEFAULT_CONTEXT - DEFAULT_CONTEXT / 4);
        assert!(fitted.dropped > 0);
    }

    #[test]
    fn a_question_larger_than_the_window_keeps_no_history() {
        let big = "x".repeat(100_000);
        let fitted = fit(&rows(10, 100), &big, "", Some(2_048));
        assert_eq!(fitted.history.len(), 0);
        assert_eq!(fitted.dropped, 10);
        assert!(fitted.estimated > fitted.budget);
    }

    #[test]
    fn a_huge_declared_window_is_capped_for_the_working_set() {
        let fitted = fit(&rows(10, 200), "Hello", "", Some(202_752));
        assert_eq!(fitted.budget, MAX_CONTEXT - MAX_CONTEXT / 4);
        assert!(!fitted.assumed);
        assert_eq!(budget(Some(202_752)), MAX_CONTEXT);
        assert_eq!(budget(Some(4_096)), 4_096);
        assert_eq!(budget(None), DEFAULT_CONTEXT);
    }

    #[test]
    fn the_estimate_is_never_zero() {
        assert_eq!(estimate(""), 1);
        assert_eq!(estimate("abc"), 1);
        assert_eq!(estimate(&"a".repeat(400)), 100);
    }
}
