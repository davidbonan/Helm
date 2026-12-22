//! How many lines an edit changes (specs/conversation.md §14), from the texts its
//! call swaps.

use serde_json::Value;

use crate::conversation::entry::LineCount;

/// `None` for a call that edits nothing, or at places its input does not count.
pub fn changed_lines(tool: &str, input: Option<&Value>) -> Option<LineCount> {
    let input = input?;
    let swaps: &[Value] = match tool {
        "Edit" => std::slice::from_ref(input),
        "MultiEdit" => input.get("edits")?.as_array()?,
        _ => return None,
    };
    swaps
        .iter()
        .try_fold((0, 0), |(added, removed), swap| {
            let count = swapped_lines(swap)?;
            Some((added + count.added, removed + count.removed))
        })
        .map(|(added, removed)| LineCount { added, removed })
}

/// The lines a unified diff's hunks add and remove.
pub fn diff_lines(diff: &str) -> LineCount {
    let changed = |sign: char, header: &str| {
        diff.lines()
            .filter(|line| line.starts_with(sign) && !line.starts_with(header))
            .count()
    };
    LineCount {
        added: changed('+', "+++"),
        removed: changed('-', "---"),
    }
}

fn swapped_lines(swap: &Value) -> Option<LineCount> {
    if swap.get("replace_all").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let text = |key: &str| Some(whole_lines(swap.get(key)?.as_str()?));
    let (old, new) = (text("old_string")?, text("new_string")?);
    let patch = git2::Patch::from_buffers(old.as_bytes(), None, new.as_bytes(), None, None).ok()?;
    let (_, added, removed) = patch.line_stats().ok()?;
    Some(LineCount { added, removed })
}

/// Without its last line break, an unchanged last line counts as changed.
fn whole_lines(text: &str) -> String {
    if text.is_empty() || text.ends_with('\n') {
        return text.to_owned();
    }
    format!("{text}\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_edit_counts_the_lines_it_changes_not_the_ones_it_quotes() {
        let edit = json!({"old_string": "a\nb\nc", "new_string": "a\nB\nc\nd"});
        assert_eq!(
            changed_lines("Edit", Some(&edit)),
            Some(LineCount {
                added: 2,
                removed: 1
            })
        );
    }

    #[test]
    fn an_edit_at_every_match_has_no_count() {
        let edit = json!({"old_string": "a", "new_string": "b", "replace_all": true});
        assert_eq!(changed_lines("Edit", Some(&edit)), None);
    }
}
