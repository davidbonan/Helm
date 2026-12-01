//! How much of the chat a pane offers (specs/conversation.md §5.1): lowered as
//! reading fails, never raised within a session.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    NotClaude,
    NoSession,
    NoTranscript,
    /// A non-empty transcript yields no entry: Claude Code changed its format.
    UnknownFormat,
}

impl Unavailable {
    /// Shown under the disabled Chat toggle: *Conversation unavailable — <reason>*.
    pub fn reason(self) -> &'static str {
        match self {
            Unavailable::NotClaude => "not Claude Code",
            Unavailable::NoSession => "no session file",
            Unavailable::NoTranscript => "no transcript",
            Unavailable::UnknownFormat => "transcript format not recognized",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Chat,
    /// A menu answer failed in this session: every wait is answered in the terminal.
    MenusInTerminal,
    TerminalOnly(Unavailable),
}

impl Tier {
    fn rank(self) -> u8 {
        match self {
            Tier::Chat => 2,
            Tier::MenusInTerminal => 1,
            Tier::TerminalOnly(_) => 0,
        }
    }
}

/// The tier of one pane, kept for its current session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionTier {
    session: Option<String>,
    tier: Tier,
}

impl SessionTier {
    /// `session` is the pane's session id, or why it has none.
    pub fn new(session: Result<&str, Unavailable>) -> Self {
        match session {
            Ok(id) => Self {
                session: Some(id.to_owned()),
                tier: Tier::Chat,
            },
            Err(reason) => Self {
                session: None,
                tier: Tier::TerminalOnly(reason),
            },
        }
    }

    pub fn tier(&self) -> Tier {
        self.tier
    }

    /// The pane's session as resolved now: a new one starts at Chat again.
    pub fn follow(&mut self, session: Result<&str, Unavailable>) {
        match session {
            Ok(id) if self.session.as_deref() == Some(id) => {}
            _ => *self = Self::new(session),
        }
    }

    /// Lowers the tier for the rest of the session; a higher one changes nothing.
    pub fn lower(&mut self, tier: Tier) {
        if tier.rank() < self.tier.rank() {
            self.tier = tier;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_starts_in_chat() {
        assert_eq!(SessionTier::new(Ok("a")).tier(), Tier::Chat);
    }

    #[test]
    fn a_pane_without_session_is_terminal_only_with_its_reason() {
        assert_eq!(
            SessionTier::new(Err(Unavailable::NotClaude)).tier(),
            Tier::TerminalOnly(Unavailable::NotClaude)
        );
    }

    #[test]
    fn a_lowered_tier_is_not_raised_within_the_session() {
        let mut tier = SessionTier::new(Ok("a"));
        tier.lower(Tier::TerminalOnly(Unavailable::UnknownFormat));

        tier.lower(Tier::MenusInTerminal);
        tier.follow(Ok("a"));

        assert_eq!(tier.tier(), Tier::TerminalOnly(Unavailable::UnknownFormat));
    }

    #[test]
    fn a_new_session_starts_in_chat_again() {
        let mut tier = SessionTier::new(Ok("a"));
        tier.lower(Tier::MenusInTerminal);

        tier.follow(Ok("b"));

        assert_eq!(tier.tier(), Tier::Chat);
    }

    #[test]
    fn losing_the_session_is_terminal_only() {
        let mut tier = SessionTier::new(Ok("a"));

        tier.follow(Err(Unavailable::NoSession));

        assert_eq!(tier.tier(), Tier::TerminalOnly(Unavailable::NoSession));
    }
}
