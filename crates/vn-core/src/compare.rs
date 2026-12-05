//! One comparison vocabulary, so that a rule means the same thing in every product.
//!
//! Two applications in the suite let a person write rules in a file: vn-finance evaluates a tax
//! pack's conditions over a profile, and ranger evaluates a security pack's predicates over a
//! machine. Both are *untrusted data evaluated without building a property path* — the same
//! discipline, written twice — and they disagree about the most basic word in the language:
//!
//! | | vn-finance | vn-ranger |
//! | --- | --- | --- |
//! | `eq` on text | exact | `eq_ignore_ascii_case` |
//! | `ne` against a field that is absent | **true**, deliberately | plain negation |
//!
//! Neither is wrong; they are different rules. But a pack written for one and pasted into the
//! other silently changes meaning, and there is no error to warn anyone. This module makes the
//! differences *parameters* instead of accidents:
//!
//! - [`Case`] says how text is compared. `eq` case-insensitive is not a different operator, it
//!   is `eq` with [`Case::Folded`], and a pack that means it says it.
//! - [`Missing`] says what an absent field does. vn-finance's `ne`-is-true is a filing rule, not
//!   a language rule, and it belongs in the data.
//! - [`Kind`] says which operators a field can even be asked about, so `gt` on a path and
//!   `prefix` on a port are refused when the pack is loaded rather than never firing.
//!
//! The vocabulary is closed on purpose: no regular expression, no property path, no code. `glob`
//! is the [`crate::glob::glob`] matcher and `under` is the directory check beside it, because
//! both were already written once and were already trusted.

use crate::glob::glob;

/// A value a rule compares.
///
/// Borrowed, so evaluating a rule over a row of text allocates nothing. A list is a slice of
/// values, which is what `in` expects.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Value<'a> {
    /// Text.
    Text(&'a str),
    /// A number.
    Number(f64),
    /// A yes or a no.
    Bool(bool),
    /// A list, for `in`.
    List(&'a [Value<'a>]),
}

/// The kind of a field, for refusing an operator the field cannot answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Text: `eq`, `ne`, `in`, `prefix`, `suffix`, `contains`, `glob`, `under`, `exists`.
    Text,
    /// A number: `eq`, `ne`, `in`, `gt`, `gte`, `lt`, `lte`, `exists`.
    Number,
    /// A yes or a no: `eq`, `ne`, `in`, `exists` — nothing else means anything.
    Bool,
}

impl Kind {
    /// Every kind, for a test that walks the table.
    pub const ALL: [Kind; 3] = [Kind::Text, Kind::Number, Kind::Bool];
}

/// The comparison itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    /// Equal, under the rule's [`Case`].
    Eq,
    /// Not equal, under the rule's [`Case`].
    Ne,
    /// One of a list, under the rule's [`Case`].
    In,
    /// Numerically greater.
    Gt,
    /// Numerically greater or equal.
    Gte,
    /// Numerically less.
    Lt,
    /// Numerically less or equal.
    Lte,
    /// Starts with, under the rule's [`Case`].
    Prefix,
    /// Ends with, under the rule's [`Case`].
    Suffix,
    /// Contains, under the rule's [`Case`].
    Contains,
    /// A shell-style pattern: `*` and `?` only, always ASCII case-folded.
    Glob,
    /// A path inside a directory, after both are normalised.
    Under,
    /// The field is present at all.
    Exists,
}

impl Op {
    /// Every operator, in the order the documentation lists them.
    pub const ALL: [Op; 13] = [
        Op::Eq,
        Op::Ne,
        Op::In,
        Op::Gt,
        Op::Gte,
        Op::Lt,
        Op::Lte,
        Op::Prefix,
        Op::Suffix,
        Op::Contains,
        Op::Glob,
        Op::Under,
        Op::Exists,
    ];
}

/// How text is compared.
///
/// ASCII only, stated: `A` matches `a`, and `É` matches only `É`. A product that wants accented
/// text to compare equal folds it first with [`crate::search::fold`], which is the same rule the
/// search module already states — folding is for comparing, never for storing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Case {
    /// Exact.
    Sensitive,
    /// ASCII case-insensitive.
    Folded,
}

/// What a rule says about a field that is not there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Missing {
    /// The rule does not match. The safe default.
    False,
    /// The rule matches. vn-finance needs this for `ne`, where an unanswered optional question
    /// must fall through to the base rule.
    True,
}

/// One comparison, with the two policies that the products disagree about.
///
/// ```
/// use vn_core::compare::{Case, Op, Rule, Value};
/// let rule = Rule::new(Op::Eq).folded();
/// assert!(rule.test(Some(&Value::Text("SYSTEM32")), Some(&Value::Text("system32"))));
/// assert!(!Rule::new(Op::Eq).test(Some(&Value::Text("SYSTEM32")), Some(&Value::Text("system32"))));
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rule {
    op: Op,
    case: Case,
    missing: Missing,
}

impl Rule {
    /// A rule with the safe defaults: exact text, an absent field does not match.
    #[must_use]
    pub fn new(op: Op) -> Self {
        Self {
            op,
            case: Case::Sensitive,
            missing: Missing::False,
        }
    }

    /// Compare text case-insensitively.
    #[must_use]
    pub fn folded(self) -> Self {
        Self {
            case: Case::Folded,
            ..self
        }
    }

    /// Match when the field is absent.
    #[must_use]
    pub fn absent_is_true(self) -> Self {
        Self {
            missing: Missing::True,
            ..self
        }
    }

    /// The operator.
    #[must_use]
    pub fn op(self) -> Op {
        self.op
    }

    /// How text is compared.
    #[must_use]
    pub fn case(self) -> Case {
        self.case
    }

    /// What an absent field does.
    #[must_use]
    pub fn missing(self) -> Missing {
        self.missing
    }

    /// Whether a field of this kind can answer this operator.
    #[must_use]
    pub fn accepts(self, kind: Kind) -> bool {
        accepts(kind, self.op)
    }

    /// Evaluate the rule.
    ///
    /// A field that is absent takes the [`Missing`] policy. A rule with no expected value
    /// matches nothing: a comparison with nothing is not a rule, and returning `true` for it
    /// would make a malformed pack pass silently. (A pack loader should refuse such a rule
    /// before it reaches here.)
    #[must_use]
    pub fn test(&self, observed: Option<&Value<'_>>, expected: Option<&Value<'_>>) -> bool {
        if self.op == Op::Exists {
            return observed.is_some();
        }
        let Some(observed) = observed else {
            return self.missing == Missing::True;
        };
        let Some(expected) = expected else {
            return false;
        };
        match self.op {
            Op::Eq => equal(observed, expected, self.case),
            Op::Ne => !equal(observed, expected, self.case),
            Op::In => match expected {
                Value::List(items) => items.iter().any(|item| equal(observed, item, self.case)),
                _ => false,
            },
            Op::Gt | Op::Gte | Op::Lt | Op::Lte => match (observed, expected) {
                (Value::Number(left), Value::Number(right)) => match self.op {
                    Op::Gt => left > right,
                    Op::Gte => left >= right,
                    Op::Lt => left < right,
                    _ => left <= right,
                },
                _ => false,
            },
            Op::Prefix | Op::Suffix | Op::Contains => match (observed, expected) {
                (Value::Text(text), Value::Text(needle)) => match self.op {
                    Op::Prefix => starts_with(text, needle, self.case),
                    Op::Suffix => ends_with(text, needle, self.case),
                    _ => contains(text, needle, self.case),
                },
                _ => false,
            },
            Op::Glob => match (observed, expected) {
                (Value::Text(text), Value::Text(pattern)) => glob(pattern, text),
                _ => false,
            },
            Op::Under => match (observed, expected) {
                (Value::Text(path), Value::Text(directory)) => under(path, directory),
                _ => false,
            },
            Op::Exists => true,
        }
    }
}

/// Whether a field of this kind can answer this operator.
///
/// The table is the validator: a pack that asks `gt` of a path, or `prefix` of a port, is
/// refused when it is loaded rather than never firing and looking like coverage.
#[must_use]
pub fn accepts(kind: Kind, op: Op) -> bool {
    match kind {
        Kind::Text => matches!(
            op,
            Op::Eq
                | Op::Ne
                | Op::In
                | Op::Prefix
                | Op::Suffix
                | Op::Contains
                | Op::Glob
                | Op::Under
                | Op::Exists
        ),
        Kind::Number => matches!(
            op,
            Op::Eq | Op::Ne | Op::In | Op::Gt | Op::Gte | Op::Lt | Op::Lte | Op::Exists
        ),
        Kind::Bool => matches!(op, Op::Eq | Op::Ne | Op::In | Op::Exists),
    }
}

/// Whether a path names something inside a directory.
///
/// The relationship, not a string prefix: the separators are unified, the case is folded, a
/// trailing separator is not a difference, and the boundary is required — `/tmpfoo/x` is not
/// under `/tmp`. This is the check that a path is inside a root, which is the one an attacker
/// probes, and it is worth having exactly once.
///
/// An empty directory is `false` rather than "everything": a rule with no root is not a rule.
#[must_use]
pub fn under(path: &str, directory: &str) -> bool {
    let path = normalise(path);
    let directory = normalise(directory);
    if directory.is_empty() {
        return false;
    }
    path == directory
        || path
            .strip_prefix(directory.as_str())
            .is_some_and(|rest| rest.starts_with('/'))
}

/// The form both sides are compared in.
fn normalise(path: &str) -> String {
    let mut out = path.trim().replace('\\', "/").to_ascii_lowercase();
    while out.len() > 1 && out.ends_with('/') {
        out.pop();
    }
    out
}

/// Equality, under a case policy.
fn equal(observed: &Value<'_>, expected: &Value<'_>, case: Case) -> bool {
    match (observed, expected) {
        (Value::Text(left), Value::Text(right)) => text_equal(left, right, case),
        (Value::Number(left), Value::Number(right)) => left == right,
        (Value::Bool(left), Value::Bool(right)) => left == right,
        (Value::List(left), Value::List(right)) => {
            left.len() == right.len() && left.iter().zip(right.iter()).all(|(a, b)| equal(a, b, case))
        }
        _ => false,
    }
}

/// Text equality under a case policy.
fn text_equal(left: &str, right: &str, case: Case) -> bool {
    match case {
        Case::Sensitive => left == right,
        Case::Folded => left.eq_ignore_ascii_case(right),
    }
}

/// Whether `text` begins with `prefix`, without allocating.
fn starts_with(text: &str, prefix: &str, case: Case) -> bool {
    match case {
        Case::Sensitive => text.starts_with(prefix),
        Case::Folded => {
            text.len() >= prefix.len()
                && text.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix.as_bytes())
        }
    }
}

/// Whether `text` ends with `suffix`, without allocating.
fn ends_with(text: &str, suffix: &str, case: Case) -> bool {
    match case {
        Case::Sensitive => text.ends_with(suffix),
        Case::Folded => {
            text.len() >= suffix.len()
                && text.as_bytes()[text.len() - suffix.len()..].eq_ignore_ascii_case(suffix.as_bytes())
        }
    }
}

/// Whether `text` holds `needle`, without allocating.
fn contains(text: &str, needle: &str, case: Case) -> bool {
    match case {
        Case::Sensitive => text.contains(needle),
        Case::Folded => {
            needle.is_empty()
                || (needle.len() <= text.len()
                    && text
                        .as_bytes()
                        .windows(needle.len())
                        .any(|window| window.eq_ignore_ascii_case(needle.as_bytes())))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(value: &str) -> Value<'_> {
        Value::Text(value)
    }

    #[test]
    fn eq_is_exact_by_default_and_folded_on_request() {
        let observed = Some(text("SYSTEM32"));
        let expected = Some(text("system32"));
        assert!(!Rule::new(Op::Eq).test(observed.as_ref(), expected.as_ref()));
        assert!(
            Rule::new(Op::Eq)
                .folded()
                .test(observed.as_ref(), expected.as_ref())
        );

        let same = Some(text("SYSTEM32"));
        assert!(Rule::new(Op::Eq).test(observed.as_ref(), same.as_ref()));
    }

    #[test]
    fn ne_is_the_negation_under_the_same_case_policy() {
        let observed = Some(text("A"));
        let expected = Some(text("a"));
        assert!(Rule::new(Op::Ne).test(observed.as_ref(), expected.as_ref()));
        assert!(
            !Rule::new(Op::Ne)
                .folded()
                .test(observed.as_ref(), expected.as_ref())
        );
    }

    #[test]
    fn an_absent_field_takes_the_policy() {
        let expected = Some(text("x"));
        assert!(!Rule::new(Op::Eq).test(None, expected.as_ref()));
        assert!(Rule::new(Op::Ne).absent_is_true().test(None, expected.as_ref()));
        assert!(!Rule::new(Op::Ne).test(None, expected.as_ref()));
        assert!(!Rule::new(Op::Exists).test(None, None));
    }

    #[test]
    fn exists_asks_only_whether_the_field_is_there() {
        let present = Some(text(""));
        assert!(Rule::new(Op::Exists).test(present.as_ref(), None));
        assert!(!Rule::new(Op::Exists).test(None, None));
    }

    #[test]
    fn a_rule_without_a_value_matches_nothing() {
        // A malformed rule must not pass: a comparison with nothing is not a comparison.
        for op in Op::ALL {
            if op == Op::Exists {
                continue;
            }
            assert!(
                !Rule::new(op).test(Some(&text("x")), None),
                "{op:?} matched without a value"
            );
        }
    }

    #[test]
    fn in_is_membership_under_the_case_policy() {
        let items = [text("alpha"), text("beta")];
        let list = Value::List(&items);
        assert!(Rule::new(Op::In).test(Some(&text("beta")), Some(&list)));
        assert!(!Rule::new(Op::In).test(Some(&text("BETA")), Some(&list)));
        assert!(Rule::new(Op::In).folded().test(Some(&text("BETA")), Some(&list)));
        assert!(!Rule::new(Op::In).test(Some(&text("gamma")), Some(&list)));
        assert!(!Rule::new(Op::In).test(Some(&text("alpha")), Some(&text("alpha"))));
    }

    #[test]
    fn the_numeric_operators_compare_numbers_only() {
        let five = Value::Number(5.0);
        let ten = Value::Number(10.0);
        assert!(Rule::new(Op::Lt).test(Some(&five), Some(&ten)));
        assert!(Rule::new(Op::Lte).test(Some(&ten), Some(&ten)));
        assert!(Rule::new(Op::Gt).test(Some(&ten), Some(&five)));
        assert!(Rule::new(Op::Gte).test(Some(&ten), Some(&ten)));
        assert!(!Rule::new(Op::Gt).test(Some(&five), Some(&ten)));
        // A number against text is not a comparison the language allows.
        assert!(!Rule::new(Op::Gt).test(Some(&five), Some(&text("3"))));
    }

    #[test]
    fn prefix_suffix_and_contains_fold_on_request() {
        let haystack = Some(text("C:\\Windows\\System32\\cmd.exe"));
        for (op, needle) in [
            (Op::Prefix, "c:\\windows"),
            (Op::Suffix, "CMD.EXE"),
            (Op::Contains, "system32"),
        ] {
            assert!(
                !Rule::new(op).test(haystack.as_ref(), Some(&text(needle))),
                "{op:?} should be exact by default"
            );
            assert!(
                Rule::new(op)
                    .folded()
                    .test(haystack.as_ref(), Some(&text(needle))),
                "{op:?} should fold"
            );
        }
    }

    #[test]
    fn an_empty_needle_is_contained_by_everything() {
        assert!(
            Rule::new(Op::Contains)
                .folded()
                .test(Some(&text("anything")), Some(&text("")))
        );
    }

    #[test]
    fn glob_delegates_to_the_matcher_the_core_already_has() {
        assert!(Rule::new(Op::Glob).test(Some(&text("kernel32.dll")), Some(&text("*.DLL"))));
        assert!(!Rule::new(Op::Glob).test(Some(&text("kernel32.dll")), Some(&text("*.exe"))));
    }

    #[test]
    fn under_is_a_directory_relationship() {
        assert!(under("C:\\Temp\\x.exe", "c:\\temp"));
        assert!(under("C:\\Temp\\x.exe", "C:\\Temp\\"));
        assert!(under("/tmp/x.sh", "/tmp"));
        assert!(under("/tmp", "/tmp"));
        assert!(!under("/tmpfoo/x.sh", "/tmp"), "a prefix is not a directory");
        assert!(!under("", "/tmp"));
        assert!(!under("/tmp", ""), "an empty root is not everything");
        assert!(under("C:/Users/x", "c:\\users"), "the separator is not the fact");
    }

    #[test]
    fn under_is_the_operator_a_pack_asks_for() {
        assert!(Rule::new(Op::Under).test(
            Some(&text("C:\\Windows\\System32\\cmd.exe")),
            Some(&text("C:\\Windows"))
        ));
        assert!(!Rule::new(Op::Under).test(Some(&text("C:\\Windows2\\cmd.exe")), Some(&text("C:\\Windows"))));
    }

    #[test]
    fn the_kind_table_refuses_what_a_field_cannot_answer() {
        assert!(accepts(Kind::Text, Op::Prefix));
        assert!(!accepts(Kind::Text, Op::Gt));
        assert!(accepts(Kind::Number, Op::Gte));
        assert!(!accepts(Kind::Number, Op::Glob));
        assert!(accepts(Kind::Bool, Op::Eq));
        assert!(!accepts(Kind::Bool, Op::Gt));
        // `exists` is the one operator every kind can answer.
        for kind in Kind::ALL {
            assert!(accepts(kind, Op::Exists), "{kind:?}");
        }
    }

    #[test]
    fn the_builder_starts_from_the_safe_defaults() {
        let rule = Rule::new(Op::Eq);
        assert_eq!(rule.op(), Op::Eq);
        assert_eq!(rule.case(), Case::Sensitive);
        assert_eq!(rule.missing(), Missing::False);
        let folded = rule.folded().absent_is_true();
        assert_eq!(folded.case(), Case::Folded);
        assert_eq!(folded.missing(), Missing::True);
        assert!(folded.accepts(Kind::Text));
    }

    #[test]
    fn booleans_compare_as_booleans() {
        assert!(Rule::new(Op::Eq).test(Some(&Value::Bool(true)), Some(&Value::Bool(true))));
        assert!(!Rule::new(Op::Eq).test(Some(&Value::Bool(true)), Some(&Value::Bool(false))));
        assert!(!Rule::new(Op::Eq).test(Some(&Value::Bool(true)), Some(&text("true"))));
    }

    #[test]
    fn a_list_compares_element_by_element() {
        let left = [text("a"), text("b")];
        let right = [text("a"), text("c")];
        assert!(Rule::new(Op::Eq).test(Some(&Value::List(&left)), Some(&Value::List(&left))));
        assert!(!Rule::new(Op::Eq).test(Some(&Value::List(&left)), Some(&Value::List(&right))));
    }
}
