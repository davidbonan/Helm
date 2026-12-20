//! What Claude waits on and how the phone answers it (specs/conversation.md §5):
//! a `PermissionRequest` hook's input, its buttons, and the decision each button
//! prints back to Claude Code.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaitKind {
    Permission,
    Questions,
    Plan,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Wait {
    /// helm's own id: what the phone's answer names.
    pub request: u64,
    pub tool_name: String,
    pub tool_input: Value,
    pub suggestions: Vec<Value>,
    /// The call it is about, when its `PreToolUse` came first.
    pub tool_use_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Button {
    Allow,
    AlwaysAllow,
    Deny,
    /// Deny, with the user's note to Claude.
    DenyWithNote,
    /// Approve a plan, edits then accepted without asking.
    Approve,
    /// Approve a plan, each edit then asking.
    ApproveReviewEdits,
    /// Reject a plan with the user's feedback.
    Change,
    Submit,
    Skip,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonStyle {
    Primary,
    Broader,
    Danger,
    Minor,
}

/// A button as the sheet shows it; `note` asks for the user's text first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    pub button: Button,
    pub label: String,
    pub style: ButtonStyle,
    pub note: bool,
}

/// A question of an `AskUserQuestion`, as Claude asks it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub header: String,
    pub text: String,
    pub multi_select: bool,
    pub options: Vec<Choice>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    pub description: String,
}

/// What the user gave one question: the labels picked, and a free answer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reply {
    pub picked: Vec<String>,
    pub free: String,
}

impl Reply {
    pub fn is_blank(&self) -> bool {
        self.picked.is_empty() && self.free.trim().is_empty()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    NotOffered,
    /// A question without an answer, or a note left blank.
    Incomplete,
}

impl Wait {
    pub fn kind(&self) -> WaitKind {
        match self.tool_name.as_str() {
            "AskUserQuestion" => WaitKind::Questions,
            "ExitPlanMode" => WaitKind::Plan,
            _ => WaitKind::Permission,
        }
    }

    pub fn plan(&self) -> Option<&str> {
        self.tool_input.get("plan").and_then(Value::as_str)
    }

    pub fn questions(&self) -> Vec<Asked> {
        asked_questions(&self.tool_input)
    }

    pub fn buttons(&self) -> Vec<Offered> {
        let offer = |button, label: &str, style, note| Offered {
            button,
            label: label.to_owned(),
            style,
            note,
        };
        match self.kind() {
            WaitKind::Questions => vec![
                offer(Button::Submit, "Submit", ButtonStyle::Primary, false),
                offer(Button::Skip, "Skip", ButtonStyle::Minor, false),
            ],
            WaitKind::Plan => vec![
                offer(Button::Approve, "Approve", ButtonStyle::Broader, false),
                offer(
                    Button::ApproveReviewEdits,
                    "Approve, review edits",
                    ButtonStyle::Primary,
                    false,
                ),
                offer(Button::Change, "Change…", ButtonStyle::Minor, true),
            ],
            WaitKind::Permission => {
                let mut buttons = vec![offer(Button::Allow, "Allow", ButtonStyle::Primary, false)];
                if let Some(label) = always_allow_label(&self.suggestions) {
                    buttons.push(offer(
                        Button::AlwaysAllow,
                        &label,
                        ButtonStyle::Broader,
                        false,
                    ));
                }
                buttons.push(offer(Button::Deny, "Deny", ButtonStyle::Danger, false));
                buttons.push(offer(
                    Button::DenyWithNote,
                    "Deny with a note…",
                    ButtonStyle::Minor,
                    true,
                ));
                buttons
            }
        }
    }

    /// The hook's output for `button`: Claude Code's documented `PermissionRequest`
    /// decision. `answers` by question text — a label, labels, or a free answer.
    pub fn decision(
        &self,
        button: Button,
        answers: Option<&Map<String, Value>>,
        message: Option<&str>,
    ) -> Result<Value, Refused> {
        if !self
            .buttons()
            .iter()
            .any(|offered| offered.button == button)
        {
            return Err(Refused::NotOffered);
        }
        let note = message.map(str::trim).filter(|note| !note.is_empty());
        let decision = match button {
            Button::Allow => json!({ "behavior": "allow" }),
            Button::AlwaysAllow => json!({
                "behavior": "allow",
                "updatedPermissions": self.suggestions,
            }),
            Button::Deny | Button::Skip => json!({ "behavior": "deny" }),
            Button::DenyWithNote | Button::Change => json!({
                "behavior": "deny",
                "message": note.ok_or(Refused::Incomplete)?,
            }),
            Button::Approve => self.approval("acceptEdits"),
            Button::ApproveReviewEdits => self.approval("default"),
            Button::Submit => json!({
                "behavior": "allow",
                "updatedInput": self.answered(answers.ok_or(Refused::Incomplete)?)?,
            }),
        };
        Ok(json!({
            "hookSpecificOutput": {
                "hookEventName": "PermissionRequest",
                "decision": decision,
            }
        }))
    }

    fn approval(&self, mode: &str) -> Value {
        json!({
            "behavior": "allow",
            "updatedInput": self.tool_input,
            "updatedPermissions": [{ "type": "setMode", "mode": mode, "destination": "session" }],
        })
    }

    /// The questions with an answer to each: labels of a multiSelect joined by `", "`.
    fn answered(&self, answers: &Map<String, Value>) -> Result<Value, Refused> {
        let questions = self
            .tool_input
            .get("questions")
            .and_then(Value::as_array)
            .ok_or(Refused::NotOffered)?;
        let mut joined = Map::new();
        for question in questions {
            let text = question
                .get("question")
                .and_then(Value::as_str)
                .ok_or(Refused::NotOffered)?;
            let answer = answers
                .get(text)
                .and_then(answer_text)
                .ok_or(Refused::Incomplete)?;
            joined.insert(text.to_owned(), Value::String(answer));
        }
        let mut input = self.tool_input.clone();
        if let Some(fields) = input.as_object_mut() {
            fields.insert("answers".to_owned(), Value::Object(joined));
        }
        Ok(input)
    }
}

/// The questions of an `AskUserQuestion`'s `tool_input`.
pub fn asked_questions(input: &Value) -> Vec<Asked> {
    let text = |value: &Value, key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    let items = input.get("questions").and_then(Value::as_array);
    items
        .into_iter()
        .flatten()
        .map(|item| Asked {
            header: text(item, "header"),
            text: text(item, "question"),
            multi_select: item
                .get("multiSelect")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            options: item
                .get("options")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|option| Choice {
                    label: text(option, "label"),
                    description: text(option, "description"),
                })
                .collect(),
        })
        .collect()
}

/// The `answers` of a *Submit*, by question text: the label picked or the answer
/// typed, a multiSelect's labels ticked plus a free one. A question left blank is
/// left out.
pub fn collected_answers(questions: &[Asked], replies: &[Reply]) -> Map<String, Value> {
    let mut answers = Map::new();
    for (question, reply) in questions.iter().zip(replies) {
        let free = reply.free.trim();
        let answer = if question.multi_select {
            let mut labels = reply.picked.clone();
            if !free.is_empty() {
                labels.push(free.to_owned());
            }
            (!labels.is_empty()).then(|| json!(labels))
        } else if !free.is_empty() {
            Some(json!(free))
        } else {
            reply.picked.first().map(|label| json!(label))
        };
        if let Some(answer) = answer {
            answers.insert(question.text.clone(), answer);
        }
    }
    answers
}

fn answer_text(answer: &Value) -> Option<String> {
    let text = match answer {
        Value::String(text) => text.trim().to_owned(),
        Value::Array(labels) => labels
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", "),
        _ => return None,
    };
    (!text.is_empty()).then_some(text)
}

/// *Always allow …* named after what Claude Code suggests remembering; `None` when
/// it suggests nothing.
fn always_allow_label(suggestions: &[Value]) -> Option<String> {
    let first = suggestions.first()?;
    let text = |key: &str| first.get(key).and_then(Value::as_str);
    let label = match text("type") {
        Some("addDirectories") => {
            let dirs: Vec<&str> = first
                .get("directories")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            format!("Always allow access to {}", dirs.join(", "))
        }
        Some("addRules") => {
            let rules: Vec<String> = first
                .get("rules")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(rule_text)
                .collect();
            format!("Always allow {}", rules.join(", "))
        }
        Some("setMode") => format!("Switch to {} mode", text("mode")?),
        _ => "Always allow".to_owned(),
    };
    Some(label)
}

fn rule_text(rule: &Value) -> Option<String> {
    let tool = rule.get("toolName").and_then(Value::as_str)?;
    Some(match rule.get("ruleContent").and_then(Value::as_str) {
        Some(content) => format!("{tool}({content})"),
        None => tool.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(tool_name: &str, tool_input: Value, suggestions: Vec<Value>) -> Wait {
        Wait {
            request: 1,
            tool_name: tool_name.to_owned(),
            tool_input,
            suggestions,
            tool_use_id: None,
        }
    }

    fn decision_of(output: Value) -> Value {
        output["hookSpecificOutput"]["decision"].clone()
    }

    fn questions() -> Wait {
        wait(
            "AskUserQuestion",
            json!({"questions": [
                {"question": "Which color?", "header": "Color", "multiSelect": false,
                 "options": [{"label": "Red"}, {"label": "Blue"}]},
                {"question": "Which pets?", "header": "Pets", "multiSelect": true,
                 "options": [{"label": "Cat"}, {"label": "Dog"}]}
            ]}),
            Vec::new(),
        )
    }

    #[test]
    fn collected_answers_take_a_free_answer_over_a_pick_and_beside_ticked_labels() {
        let wait = questions();
        let replies = [
            Reply {
                picked: vec!["Red".to_owned()],
                free: " teal ".to_owned(),
            },
            Reply {
                picked: vec!["Cat".to_owned()],
                free: "Fish".to_owned(),
            },
        ];
        let answers = collected_answers(&wait.questions(), &replies);
        assert_eq!(
            Value::Object(answers),
            json!({"Which color?": "teal", "Which pets?": ["Cat", "Fish"]})
        );
    }

    #[test]
    fn collected_answers_leave_a_blank_question_out() {
        let wait = questions();
        let replies = [
            Reply {
                picked: vec!["Blue".to_owned()],
                free: String::new(),
            },
            Reply::default(),
        ];
        let answers = collected_answers(&wait.questions(), &replies);
        assert_eq!(Value::Object(answers), json!({"Which color?": "Blue"}));
    }

    #[test]
    fn questions_are_answered_with_the_input_and_its_answers() {
        let answers = json!({"Which color?": "teal, really", "Which pets?": ["Cat", "Dog"]});
        let output = questions()
            .decision(Button::Submit, answers.as_object(), None)
            .unwrap();
        assert_eq!(
            output["hookSpecificOutput"]["hookEventName"],
            "PermissionRequest"
        );
        let decision = decision_of(output);
        assert_eq!(decision["behavior"], "allow");
        assert_eq!(
            decision["updatedInput"]["answers"],
            json!({"Which color?": "teal, really", "Which pets?": "Cat, Dog"})
        );
        assert_eq!(decision["updatedInput"]["questions"][1]["header"], "Pets");
    }

    #[test]
    fn a_question_left_blank_is_refused() {
        let answers = json!({"Which color?": "Red", "Which pets?": []});
        assert_eq!(
            questions().decision(Button::Submit, answers.as_object(), None),
            Err(Refused::Incomplete)
        );
        assert_eq!(
            questions().decision(Button::Allow, None, None),
            Err(Refused::NotOffered)
        );
    }

    #[test]
    fn a_plan_is_approved_with_its_mode_or_rejected_with_feedback() {
        let plan = wait(
            "ExitPlanMode",
            json!({"plan": "# Plan", "planFilePath": "/p.md"}),
            Vec::new(),
        );
        let approved = decision_of(plan.decision(Button::Approve, None, None).unwrap());
        assert_eq!(approved["updatedInput"]["plan"], "# Plan");
        assert_eq!(approved["updatedPermissions"][0]["mode"], "acceptEdits");
        let reviewed = decision_of(
            plan.decision(Button::ApproveReviewEdits, None, None)
                .unwrap(),
        );
        assert_eq!(reviewed["updatedPermissions"][0]["mode"], "default");
        let changed = decision_of(
            plan.decision(Button::Change, None, Some(" shorter "))
                .unwrap(),
        );
        assert_eq!(changed, json!({"behavior": "deny", "message": "shorter"}));
        assert_eq!(
            plan.decision(Button::Change, None, Some("  ")),
            Err(Refused::Incomplete)
        );
    }

    #[test]
    fn a_permission_offers_always_allow_only_with_a_suggestion() {
        let rule = json!({"type": "addRules", "destination": "localSettings",
            "rules": [{"toolName": "Bash", "ruleContent": "npm test:*"}]});
        let bash = wait("Bash", json!({"command": "npm test"}), vec![rule.clone()]);
        let labels: Vec<String> = bash.buttons().into_iter().map(|b| b.label).collect();
        assert_eq!(
            labels,
            [
                "Allow",
                "Always allow Bash(npm test:*)",
                "Deny",
                "Deny with a note…"
            ]
        );
        let always = decision_of(bash.decision(Button::AlwaysAllow, None, None).unwrap());
        assert_eq!(always["updatedPermissions"], json!([rule]));
        assert_eq!(
            decision_of(bash.decision(Button::Deny, None, None).unwrap()),
            json!({"behavior": "deny"})
        );

        let plain = wait("Bash", json!({"command": "ls"}), Vec::new());
        assert!(!plain
            .buttons()
            .iter()
            .any(|b| b.button == Button::AlwaysAllow));
        assert_eq!(
            plain.decision(Button::AlwaysAllow, None, None),
            Err(Refused::NotOffered)
        );
    }
}
