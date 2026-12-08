//! Files handed to a terminal as text (specs/terminal.md §7): a Finder drop on the
//! Mac, a file the phone sent (specs/remote.md §7.5). Pasted, so a TUI like Claude
//! Code sees a drop and attaches an image path.

use std::path::Path;

/// Each path shell-escaped then followed by a space, ready to insert into a
/// command line.
pub fn drop_text<'a>(paths: impl IntoIterator<Item = &'a Path>) -> String {
    paths
        .into_iter()
        .map(|path| escaped_path(path) + " ")
        .collect()
}

/// Backslash escaping (Terminal.app convention): special ASCII chars escaped one
/// by one, non-ASCII (accents…) passes through. `~` and `=` are escaped too:
/// at word start zsh expands them (`~x`, `=cmd`).
pub fn escaped_path(path: &Path) -> String {
    let path = path.to_string_lossy();
    let mut out = String::with_capacity(path.len());
    for c in path.chars() {
        let safe = !c.is_ascii()
            || c.is_ascii_alphanumeric()
            || matches!(c, '/' | '.' | '-' | '_' | '+' | ',' | ':' | '@' | '%');
        if !safe {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dropped(path: &str) -> String {
        drop_text([Path::new(path)])
    }

    #[test]
    fn plain_paths_and_unicode_pass_through() {
        assert_eq!(dropped("/tmp/img.png"), "/tmp/img.png ");
        assert_eq!(
            dropped("/tmp/Capture d'écran 2026-06-04 à 10.23.45.png"),
            "/tmp/Capture\\ d\\'écran\\ 2026-06-04\\ à\\ 10.23.45.png "
        );
    }

    #[test]
    fn shell_specials_are_neutralized() {
        assert_eq!(
            dropped("/tmp/a (1) & $x.png"),
            "/tmp/a\\ \\(1\\)\\ \\&\\ \\$x.png "
        );
        assert_eq!(dropped("/tmp/~tilde=eq.png"), "/tmp/\\~tilde\\=eq.png ");
    }
}
