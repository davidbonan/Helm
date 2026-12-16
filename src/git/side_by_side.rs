//! Side-by-side rows of a hunk (git.md §4): which line faces which once the old
//! side and the new side sit in two columns. Pure — the diff view lays the rows out.

use crate::git::diff::{Hunk, LineOrigin};

/// One row of a side-by-side hunk, as indices into `Hunk::lines`: `old` on the
/// left, `new` on the right. A context line is both; a blank side is `None`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SideBySideRow {
    pub old: Option<usize>,
    pub new: Option<usize>,
}

/// Rows of `hunk` top to bottom. Rewritten lines keep their order on both sides,
/// so the n-th deletion of a block faces its n-th addition; a block with more of
/// one than the other leaves its extra lines facing a blank.
pub fn side_by_side_rows(hunk: &Hunk) -> Vec<SideBySideRow> {
    let lines = &hunk.lines;
    let mut rows = Vec::with_capacity(lines.len());
    let mut idx = 0;
    while idx < lines.len() {
        if lines[idx].origin == LineOrigin::Context {
            rows.push(SideBySideRow {
                old: Some(idx),
                new: Some(idx),
            });
            idx += 1;
            continue;
        }
        let deletions = idx;
        while lines
            .get(idx)
            .is_some_and(|l| l.origin == LineOrigin::Deletion)
        {
            idx += 1;
        }
        let additions = idx;
        while lines
            .get(idx)
            .is_some_and(|l| l.origin == LineOrigin::Addition)
        {
            idx += 1;
        }
        let (old_count, new_count) = (additions - deletions, idx - additions);
        for offset in 0..old_count.max(new_count) {
            rows.push(SideBySideRow {
                old: (offset < old_count).then_some(deletions + offset),
                new: (offset < new_count).then_some(additions + offset),
            });
        }
    }
    rows
}

/// Lines of `hunk` that answer each other, as `(deletion, addition)` indices: the
/// rows where a removed line faces the line it became.
pub fn rewritten_pairs(hunk: &Hunk) -> Vec<(usize, usize)> {
    side_by_side_rows(hunk)
        .into_iter()
        .filter_map(|row| match (row.old, row.new) {
            (Some(old), Some(new)) if old != new => Some((old, new)),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::diff::DiffLine;
    use LineOrigin::{Addition as A, Context as C, Deletion as D};

    fn hunk(origins: &[LineOrigin]) -> Hunk {
        Hunk {
            header: String::new(),
            old_start: 1,
            old_lines: 0,
            new_start: 1,
            new_lines: 0,
            lines: origins
                .iter()
                .map(|&origin| DiffLine {
                    origin,
                    content: String::new(),
                    old_lineno: None,
                    new_lineno: None,
                })
                .collect(),
        }
    }

    fn row(old: Option<usize>, new: Option<usize>) -> SideBySideRow {
        SideBySideRow { old, new }
    }

    #[test]
    fn a_context_line_sits_on_both_sides() {
        assert_eq!(side_by_side_rows(&hunk(&[C])), vec![row(Some(0), Some(0))]);
    }

    #[test]
    fn a_longer_removal_block_leaves_its_extra_lines_facing_a_blank() {
        assert_eq!(
            side_by_side_rows(&hunk(&[C, D, D, A, C])),
            vec![
                row(Some(0), Some(0)),
                row(Some(1), Some(3)),
                row(Some(2), None),
                row(Some(4), Some(4)),
            ]
        );
    }

    #[test]
    fn a_pure_insertion_faces_a_blank_on_the_old_side() {
        assert_eq!(
            side_by_side_rows(&hunk(&[A, A])),
            vec![row(None, Some(0)), row(None, Some(1))]
        );
    }

    #[test]
    fn rewritten_pairs_skip_context_and_unpaired_lines() {
        assert_eq!(rewritten_pairs(&hunk(&[C, D, D, A, C, A])), vec![(1, 3)]);
    }
}
