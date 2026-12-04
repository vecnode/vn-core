//! Positioned runs into rows.
//!
//! A content stream says where each run of text begins, not where a line ends. Two runs
//! belong to the same line when their baselines are within a fraction of the type size —
//! which keeps a label and the value beside it together while leaving the next table row,
//! a few points lower, on its own. That fraction is a layout decision, and it is the only
//! one this reader makes.

use crate::TextItem;
use crate::encoding::collapse_spaces;

/// Group runs that share a baseline into rows, each read left to right.
///
/// Rows are ordered top to bottom (the page's y axis points up). A row whose runs are
/// empty, or that collapses to nothing, is dropped.
#[must_use]
pub fn rows(items: &[TextItem]) -> Vec<String> {
    let mut sorted: Vec<&TextItem> = items.iter().collect();
    sorted.sort_by(|left, right| right.y.total_cmp(&left.y).then(left.x.total_cmp(&right.x)));

    let mut grouped: Vec<(f32, f32, Vec<&TextItem>)> = Vec::new();
    for item in sorted {
        if let Some(current) = grouped.last_mut()
            && (current.0 - item.y).abs() <= tolerance(current.1)
        {
            current.2.push(item);
            current.1 = current.1.max(item.size);
            continue;
        }
        grouped.push((item.y, item.size, vec![item]));
    }

    grouped
        .into_iter()
        .map(|(_, _, mut members)| {
            members.sort_by(|left, right| left.x.total_cmp(&right.x));
            let joined = members
                .iter()
                .map(|item| item.text.as_str())
                .collect::<Vec<&str>>()
                .join(" ");
            collapse_spaces(&joined)
        })
        .filter(|row| !row.is_empty())
        .collect()
}

/// How far apart two baselines can be and still be the same line.
fn tolerance(size: f32) -> f32 {
    (size * 0.45).clamp(2.0, 3.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(x: f32, y: f32, size: f32, text: &str) -> TextItem {
        TextItem {
            x,
            y,
            size,
            font: "F1".to_owned(),
            text: text.to_owned(),
        }
    }

    #[test]
    fn items_on_one_baseline_become_one_row_read_left_to_right() {
        let rows = rows(&[
            item(120.0, 700.0, 10.0, "100,00"),
            item(30.0, 700.0, 10.0, "Base:"),
            item(30.0, 685.0, 10.0, "IVA:"),
            item(120.0, 685.0, 10.0, "23,00"),
        ]);
        assert_eq!(rows, vec!["Base: 100,00", "IVA: 23,00"]);
    }

    #[test]
    fn a_row_never_keeps_a_stray_space_or_a_narrow_no_break() {
        let rows = rows(&[
            item(10.0, 100.0, 10.0, "a\u{202f}b"),
            item(60.0, 100.0, 10.0, "c"),
        ]);
        assert_eq!(rows, vec!["a b c"]);
    }

    #[test]
    fn a_baseline_gap_wider_than_the_tolerance_starts_a_new_row() {
        let rows = rows(&[item(10.0, 100.0, 10.0, "um"), item(10.0, 96.0, 10.0, "dois")]);
        assert_eq!(rows.len(), 2, "four points apart is a different row: {rows:?}");
    }

    #[test]
    fn an_empty_row_is_dropped() {
        let rows = rows(&[item(10.0, 100.0, 10.0, "   "), item(10.0, 50.0, 10.0, "x")]);
        assert_eq!(rows, vec!["x"]);
    }
}
