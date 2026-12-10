//! Where a link clicked in a page opens (browser.md §2).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkOpening {
    Here,
    /// `shown`: the new tab comes to the front.
    NewTab {
        shown: bool,
    },
}

/// `Cmd` opens a web link in a background tab, `Cmd+Shift` in a shown one.
pub fn link_opening(scheme: &str, cmd: bool, shift: bool) -> LinkOpening {
    let web = ["http", "https"]
        .iter()
        .any(|web| scheme.eq_ignore_ascii_case(web));
    if !(cmd && web) {
        return LinkOpening::Here;
    }
    LinkOpening::NewTab { shown: shift }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmd_opens_a_background_tab_and_shift_shows_it() {
        assert_eq!(
            link_opening("https", true, false),
            LinkOpening::NewTab { shown: false }
        );
        assert_eq!(
            link_opening("http", true, true),
            LinkOpening::NewTab { shown: true }
        );
        assert_eq!(link_opening("https", false, true), LinkOpening::Here);
    }

    #[test]
    fn a_script_link_runs_in_its_page() {
        assert_eq!(link_opening("javascript", true, false), LinkOpening::Here);
    }
}
