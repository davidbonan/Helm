//! Fuzzy matching of a typed query against short texts: the command palette's rows
//! (keybindings.md §1), the files sidebar's paths (files.md §3.2).

/// One row's fuzzy match: matched char positions per searched field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FuzzyMatch {
    pub score: i32,
    pub positions: Vec<Vec<usize>>,
}

const MATCH_SCORE: i32 = 1;
const CONSECUTIVE_BONUS: i32 = 5;
const WORD_START_BONUS: i32 = 8;
const GAP_PENALTY: i32 = 1;

/// Case-insensitive subsequence match of `query` (whitespace ignored) across
/// `fields` read as one text. Picks the best-scoring start: consecutive runs and
/// word starts rank up, gaps rank down. An empty query matches with no position.
pub fn fuzzy_match(query: &str, fields: &[&str]) -> Option<FuzzyMatch> {
    let needle: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .map(fold_case)
        .collect();
    if !is_subsequence(&needle, fields) {
        return None;
    }
    let mut hay: Vec<(usize, usize, char)> = Vec::new();
    for (field, text) in fields.iter().enumerate() {
        if field > 0 {
            hay.push((usize::MAX, 0, ' '));
        }
        hay.extend(text.chars().enumerate().map(|(i, c)| (field, i, c)));
    }
    let Some(&first) = needle.first() else {
        return Some(FuzzyMatch {
            score: 0,
            positions: vec![Vec::new(); fields.len()],
        });
    };
    let best = (0..hay.len())
        .filter(|&start| fold_case(hay[start].2) == first)
        .filter_map(|start| match_from(&needle, &hay, start))
        .max_by_key(|(score, _)| *score)?;
    let mut positions = vec![Vec::new(); fields.len()];
    for index in best.1 {
        let (field, char_index, _) = hay[index];
        positions[field].push(char_index);
    }
    Some(FuzzyMatch {
        score: best.0,
        positions,
    })
}

/// The cheap reject before scoring every start: a path list runs thousands of misses.
fn is_subsequence(needle: &[char], fields: &[&str]) -> bool {
    let mut wanted = needle.iter().peekable();
    for c in fields.iter().flat_map(|field| field.chars()) {
        if wanted.peek() == Some(&&fold_case(c)) {
            wanted.next();
        }
    }
    wanted.peek().is_none()
}

fn match_from(
    needle: &[char],
    hay: &[(usize, usize, char)],
    start: usize,
) -> Option<(i32, Vec<usize>)> {
    let mut matched = Vec::with_capacity(needle.len());
    let mut cursor = start;
    for &wanted in needle {
        let found = (cursor..hay.len()).find(|&i| fold_case(hay[i].2) == wanted)?;
        matched.push(found);
        cursor = found + 1;
    }
    let score = matched
        .iter()
        .enumerate()
        .map(|(n, &index)| {
            let mut score = MATCH_SCORE;
            if is_word_start(hay, index) {
                score += WORD_START_BONUS;
            }
            if n > 0 {
                let gap = index - matched[n - 1] - 1;
                score += if gap == 0 {
                    CONSECUTIVE_BONUS
                } else {
                    -(gap as i32) * GAP_PENALTY
                };
            }
            score
        })
        .sum();
    Some((score, matched))
}

fn is_word_start(hay: &[(usize, usize, char)], index: usize) -> bool {
    let current = hay[index].2;
    let Some(previous) = index.checked_sub(1).map(|i| hay[i].2) else {
        return true;
    };
    !previous.is_alphanumeric() || (previous.is_lowercase() && current.is_uppercase())
}

fn fold_case(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

/// Rows of `candidates` (each a list of searched fields) matching `query`, best
/// first, the shorter text breaking a tie. A blank query keeps the given order.
pub fn rank(query: &str, candidates: &[Vec<&str>]) -> Vec<(usize, FuzzyMatch)> {
    let mut hits: Vec<(usize, FuzzyMatch)> = candidates
        .iter()
        .enumerate()
        .filter_map(|(index, fields)| fuzzy_match(query, fields).map(|hit| (index, hit)))
        .collect();
    if !query.trim().is_empty() {
        let length =
            |index: usize| -> usize { candidates[index].iter().map(|f| f.chars().count()).sum() };
        hits.sort_by_key(|(index, hit)| (std::cmp::Reverse(hit.score), length(*index)));
    }
    hits
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scattered_subsequence_matches_across_case_and_spaces() {
        let hit = fuzzy_match("rSer", &["Running servers"]).unwrap();
        assert_eq!(hit.positions, vec![vec![0, 8, 9, 10]]);
    }

    #[test]
    fn a_query_out_of_order_does_not_match() {
        assert_eq!(fuzzy_match("sr", &["rs"]), None);
    }

    #[test]
    fn positions_are_reported_per_field() {
        let hit = fuzzy_match("api 3001", &["api", "main", ":3001"]).unwrap();
        assert_eq!(hit.positions, vec![vec![0, 1, 2], vec![], vec![1, 2, 3, 4]]);
    }

    #[test]
    fn the_best_start_wins_over_the_leftmost_one() {
        let hit = fuzzy_match("serv", &["some servers"]).unwrap();
        assert_eq!(
            hit.positions,
            vec![vec![5, 6, 7, 8]],
            "the consecutive word-start run beats the `s` of `some`"
        );
    }

    #[test]
    fn ranking_puts_the_tighter_match_first_and_drops_misses() {
        let candidates = vec![vec!["web · feature-runner"], vec!["api"], vec!["run"]];
        let ranked: Vec<usize> = rank("run", &candidates)
            .into_iter()
            .map(|(i, _)| i)
            .collect();
        assert_eq!(ranked, vec![2, 0]);
    }

    #[test]
    fn an_empty_query_keeps_every_row_in_order() {
        let candidates = vec![vec!["b"], vec!["a"]];
        let ranked: Vec<usize> = rank("  ", &candidates)
            .into_iter()
            .map(|(i, _)| i)
            .collect();
        assert_eq!(ranked, vec![0, 1]);
    }
}
