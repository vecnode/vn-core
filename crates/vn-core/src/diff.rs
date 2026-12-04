//! What changed between two observations of the same thing.
//!
//! A scanner polls a machine and compares the answer with the last one; a launcher compares
//! what is installed with what the catalogue offers; a finance store compares last month's
//! rules with this month's. In each case the question is the same — what appeared, what went
//! away, what stayed and changed — and so is the hard part: **identity**.
//!
//! Identity belongs to the caller, because only the caller knows it. A process is identified by
//! its pid *and* the time it started: the operating system reuses a pid, so a reused pid with a
//! different start time is a new process, not a changed one. A file is identified by its path; a
//! rule by its name. This module takes that decision as a function and does the rest.
//!
//! The other two decisions are made here, deliberately:
//!
//! - **the inputs are sorted by that key**, so the diff is a merge: one pass over each side, no
//!   hash map, and the same answer on every run. Input that is not sorted is a typed error
//!   rather than a quietly wrong list — a diff that silently reports nothing is worse than one
//!   that refuses, because it looks like nothing changed.
//! - **the output is capped**, because a machine that starts ten thousand processes between two
//!   polls must not build ten thousand rows for a panel that shows twelve. A capped result says
//!   so ([`DiffReport::truncated`]) instead of pretending it is complete.

use std::fmt;

/// A set of changes, expressed as what each side holds at an index.
///
/// The indices are the point: the key alone does not let a caller read the process, the file or
/// the rule that changed, and cloning every changed item to carry it would allocate for each
/// one. With an index the caller reads `&before[change.before()]` and gets the item it owns.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change<K> {
    /// The key is in `after` and not in `before`.
    Added {
        /// The key that appeared.
        key: K,
        /// Its index in `after`.
        after: usize,
    },
    /// The key is in `before` and not in `after`.
    Removed {
        /// The key that went away.
        key: K,
        /// Its index in `before`.
        before: usize,
    },
    /// The key is in both and the two items are not the same.
    Changed {
        /// The key that stayed.
        key: K,
        /// Its index in `before`.
        before: usize,
        /// Its index in `after`.
        after: usize,
    },
}

impl<K> Change<K> {
    /// The key this change is about.
    #[must_use]
    pub fn key(&self) -> &K {
        match self {
            Self::Added { key, .. } | Self::Removed { key, .. } | Self::Changed { key, .. } => key,
        }
    }

    /// The index into `before`, for the two changes that have one.
    #[must_use]
    pub fn before(&self) -> Option<usize> {
        match self {
            Self::Removed { before, .. } | Self::Changed { before, .. } => Some(*before),
            Self::Added { .. } => None,
        }
    }

    /// The index into `after`, for the two changes that have one.
    #[must_use]
    pub fn after(&self) -> Option<usize> {
        match self {
            Self::Added { after, .. } | Self::Changed { after, .. } => Some(*after),
            Self::Removed { .. } => None,
        }
    }
}

/// What a completed diff has to say about itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct DiffReport {
    /// Whether the cap stopped the walk before every difference was reported.
    ///
    /// A caller that draws a count from the result must say "and more" when this is `true`;
    /// a count that silently stops at the cap is a lie the panel tells every time a machine is
    /// busy.
    pub truncated: bool,
}

/// Which of the two lists an error is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// The "before" list.
    Before,
    /// The "after" list.
    After,
}

impl fmt::Display for Side {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Before => "before",
            Self::After => "after",
        })
    }
}

/// Why a diff refused to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffError {
    /// A list is not sorted by the key, so a merge would report the wrong changes.
    Unsorted {
        /// Which list.
        side: Side,
    },
    /// A key appears twice in one list, so the two items cannot be told apart.
    Duplicate {
        /// Which list.
        side: Side,
    },
}

impl fmt::Display for DiffError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unsorted { side } => write!(f, "the {side} list is not sorted by its key"),
            Self::Duplicate { side } => write!(f, "the {side} list has a repeated key"),
        }
    }
}

impl std::error::Error for DiffError {}

/// Compare two lists keyed by the same function, in one pass, into the caller's buffer.
///
/// Both lists must be **sorted by `key`** and must not repeat a key; [`DiffError`] says which
/// side broke which rule, and it is returned before anything is written, so a refused diff
/// leaves the caller's `Vec` untouched. Sorting is the caller's, because the caller is the one
/// that knows the identity — and because sorting inside would allocate a scratch list per poll.
///
/// `key` is called a few times per item (an order check, then the merge), so it should return
/// something cheap: an integer, a tuple of integers, or a reference to a string the item already
/// holds. `same` decides whether a key present on both sides is *changed*; the default a caller
/// wants is almost always "the fields I care about are equal".
///
/// The walk stops after `cap` changes and reports [`DiffReport::truncated`]. The cap counts the
/// changes this call adds, so a caller that reuses its buffer between polls is not punished for
/// the history it already holds.
pub fn diff_by<T, K: Ord>(
    before: &[T],
    after: &[T],
    key: impl Fn(&T) -> K,
    same: impl Fn(&T, &T) -> bool,
    cap: usize,
    out: &mut Vec<Change<K>>,
) -> Result<DiffReport, DiffError> {
    ordered(before, &key, Side::Before)?;
    ordered(after, &key, Side::After)?;

    let start = out.len();
    let mut report = DiffReport::default();
    let mut before_index = 0;
    let mut after_index = 0;

    while before_index < before.len() || after_index < after.len() {
        let change = match (before.get(before_index), after.get(after_index)) {
            (Some(previous), Some(next)) => {
                let (previous_key, next_key) = (key(previous), key(next));
                if previous_key < next_key {
                    before_index += 1;
                    Some(Change::Removed {
                        key: previous_key,
                        before: before_index - 1,
                    })
                } else if next_key < previous_key {
                    after_index += 1;
                    Some(Change::Added {
                        key: next_key,
                        after: after_index - 1,
                    })
                } else {
                    let changed = !same(previous, next);
                    before_index += 1;
                    after_index += 1;
                    if changed {
                        Some(Change::Changed {
                            key: previous_key,
                            before: before_index - 1,
                            after: after_index - 1,
                        })
                    } else {
                        None
                    }
                }
            }
            (Some(previous), None) => {
                let previous_key = key(previous);
                before_index += 1;
                Some(Change::Removed {
                    key: previous_key,
                    before: before_index - 1,
                })
            }
            (None, Some(next)) => {
                let next_key = key(next);
                after_index += 1;
                Some(Change::Added {
                    key: next_key,
                    after: after_index - 1,
                })
            }
            (None, None) => break,
        };

        if let Some(change) = change {
            if out.len() - start >= cap {
                report.truncated = true;
                break;
            }
            out.push(change);
        }
    }

    Ok(report)
}

/// Refuse a list whose keys are not strictly increasing.
fn ordered<T, K: Ord>(items: &[T], key: &impl Fn(&T) -> K, side: Side) -> Result<(), DiffError> {
    for pair in items.windows(2) {
        let (first, second) = (&pair[0], &pair[1]);
        if key(second) < key(first) {
            return Err(DiffError::Unsorted { side });
        }
        if key(second) == key(first) {
            return Err(DiffError::Duplicate { side });
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A small record with an identity and a value that can change.
    #[derive(Debug, Clone, PartialEq, Eq)]
    struct Item {
        id: u32,
        value: &'static str,
    }

    fn item(id: u32, value: &'static str) -> Item {
        Item { id, value }
    }

    fn key(item: &Item) -> u32 {
        item.id
    }

    fn same(left: &Item, right: &Item) -> bool {
        left.value == right.value
    }

    #[test]
    fn an_empty_pair_has_nothing_to_report() {
        let mut out = Vec::new();
        let report = diff_by::<Item, u32>(&[], &[], key, same, 10, &mut out).expect("a diff");
        assert!(out.is_empty());
        assert!(!report.truncated);
    }

    #[test]
    fn everything_added_and_everything_removed() {
        let before = [item(1, "a"), item(2, "b")];
        let after = [item(3, "c")];

        let mut out = Vec::new();
        diff_by(&before, &after, key, same, 10, &mut out).expect("a diff");
        assert_eq!(
            out,
            [
                Change::Removed { key: 1, before: 0 },
                Change::Removed { key: 2, before: 1 },
                Change::Added { key: 3, after: 0 },
            ]
        );

        let mut out = Vec::new();
        diff_by(&after, &before, key, same, 10, &mut out).expect("a diff");
        assert_eq!(
            out,
            [
                Change::Added { key: 1, after: 0 },
                Change::Added { key: 2, after: 1 },
                Change::Removed { key: 3, before: 0 },
            ]
        );
    }

    #[test]
    fn a_key_on_both_sides_is_changed_only_when_the_item_differs() {
        let before = [item(1, "same"), item(2, "old")];
        let after = [item(1, "same"), item(2, "new")];

        let mut out = Vec::new();
        diff_by(&before, &after, key, same, 10, &mut out).expect("a diff");
        assert_eq!(
            out,
            [Change::Changed {
                key: 2,
                before: 1,
                after: 1
            }]
        );
    }

    #[test]
    fn the_indices_point_at_the_items_the_caller_owns() {
        let before = [item(1, "a"), item(2, "b")];
        let after = [item(2, "b"), item(3, "c")];

        let mut out = Vec::new();
        diff_by(&before, &after, key, same, 10, &mut out).expect("a diff");
        assert_eq!(
            out,
            [
                Change::Removed { key: 1, before: 0 },
                Change::Added { key: 3, after: 1 },
            ]
        );
        let removed = &before[out[0].before().expect("a removed index")];
        assert_eq!(removed.id, 1);
        let added = &after[out[1].after().expect("an added index")];
        assert_eq!(added.id, 3);
    }

    #[test]
    fn a_reused_identifier_is_a_new_item_rather_than_a_changed_one() {
        // The insight from the process scanner: a pid is reused, so the key is the pid *and*
        // the start time. Two items with the same pid and different start times are one
        // removed and one added, never one changed.
        #[derive(Debug)]
        struct Process {
            pid: u32,
            started: u64,
        }
        let before = [Process {
            pid: 400,
            started: 10,
        }];
        let after = [Process {
            pid: 400,
            started: 99,
        }];
        let mut out = Vec::new();
        diff_by(
            &before,
            &after,
            |process| (process.pid, process.started),
            |left, right| left.pid == right.pid && left.started == right.started,
            10,
            &mut out,
        )
        .expect("a diff");
        assert_eq!(
            out,
            [
                Change::Removed {
                    key: (400, 10),
                    before: 0
                },
                Change::Added {
                    key: (400, 99),
                    after: 0
                },
            ]
        );
    }

    #[test]
    fn the_result_is_ordered_by_key_not_by_position() {
        let before = [item(10, "a"), item(30, "c")];
        let after = [item(20, "b"), item(30, "c")];
        let mut out = Vec::new();
        diff_by(&before, &after, key, same, 10, &mut out).expect("a diff");
        let keys: Vec<u32> = out.iter().map(|change| *change.key()).collect();
        assert_eq!(keys, [10, 20]);
    }

    #[test]
    fn an_unsorted_list_is_refused_and_the_buffer_is_untouched() {
        let before = [item(2, "b"), item(1, "a")];
        let after = [item(1, "a")];
        let mut out = vec![Change::Added { key: 99, after: 9 }];
        let error = diff_by(&before, &after, key, same, 10, &mut out).expect_err("a refusal");
        assert_eq!(error, DiffError::Unsorted { side: Side::Before });
        assert_eq!(out.len(), 1, "the caller's buffer is untouched");
    }

    #[test]
    fn a_repeated_key_is_refused() {
        let before = [item(1, "a"), item(1, "b")];
        let mut out = Vec::new();
        let error = diff_by(&before, &[], key, same, 10, &mut out).expect_err("a refusal");
        assert_eq!(error, DiffError::Duplicate { side: Side::Before });
    }

    #[test]
    fn the_cap_stops_the_walk_and_says_so() {
        let before: Vec<Item> = (0..100).map(|id| item(id, "gone")).collect();
        let mut out = Vec::new();
        let report = diff_by(&before, &[], key, same, 5, &mut out).expect("a diff");
        assert_eq!(out.len(), 5);
        assert!(report.truncated);
    }

    #[test]
    fn a_cap_that_is_not_reached_is_not_a_truncation() {
        let before = [item(1, "a"), item(2, "b")];
        let mut out = Vec::new();
        let report = diff_by(&before, &[], key, same, 5, &mut out).expect("a diff");
        assert_eq!(out.len(), 2);
        assert!(!report.truncated);
    }

    #[test]
    fn a_zero_cap_reports_the_truncation_without_writing() {
        let before = [item(1, "a")];
        let mut out = Vec::new();
        let report = diff_by(&before, &[], key, same, 0, &mut out).expect("a diff");
        assert!(out.is_empty());
        assert!(report.truncated);
    }

    #[test]
    fn a_cap_of_zero_on_identical_lists_is_not_a_truncation() {
        // Nothing changed, so nothing was dropped: the report must not claim otherwise.
        let before = [item(1, "a")];
        let mut out = Vec::new();
        let report = diff_by(&before, &before, key, same, 0, &mut out).expect("a diff");
        assert!(out.is_empty());
        assert!(!report.truncated);
    }

    #[test]
    fn a_reused_buffer_is_counted_from_its_end() {
        let before = [item(1, "a")];
        let mut out = vec![Change::Added { key: 7, after: 0 }];
        let report = diff_by(&before, &[], key, same, 1, &mut out).expect("a diff");
        assert_eq!(out.len(), 2, "the old change is kept and one is added");
        assert!(!report.truncated);
    }

    #[test]
    fn changes_answer_their_own_key_and_indices() {
        let added = Change::Added { key: 3, after: 1 };
        assert_eq!(*added.key(), 3);
        assert_eq!(added.before(), None);
        assert_eq!(added.after(), Some(1));

        let removed = Change::Removed { key: 1, before: 0 };
        assert_eq!(removed.before(), Some(0));
        assert_eq!(removed.after(), None);

        let changed = Change::Changed {
            key: 2,
            before: 1,
            after: 1,
        };
        assert_eq!(changed.before(), Some(1));
        assert_eq!(changed.after(), Some(1));
    }

    #[test]
    fn an_error_explains_which_side_is_wrong() {
        assert_eq!(
            DiffError::Unsorted { side: Side::After }.to_string(),
            "the after list is not sorted by its key"
        );
        assert_eq!(
            DiffError::Duplicate { side: Side::Before }.to_string(),
            "the before list has a repeated key"
        );
    }
}
