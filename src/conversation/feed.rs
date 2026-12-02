//! One session's entries, built from its hook events (specs/conversation.md §4.1).
//! A result updates the entry it closes in place. Every change bumps a revision,
//! so each reader asks for what changed since its own last look.

use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::conversation::entry::{
    shortened_path, Entry, Image, Question, Subject, ToolCall, ToolStatus,
};
use crate::conversation::event::HookEvent;
use crate::conversation::render::is_image;

const HIDDEN_TOOLS: [&str; 1] = ["ToolSearch"];
const IMAGE_TAG: &str = "[Image #";

pub struct Feed {
    cwd: PathBuf,
    home: PathBuf,
    entries: Vec<Entry>,
    /// Revision of each entry's last change.
    changed_at: Vec<u64>,
    revision: u64,
    /// Entry of each call still waiting for its result, by `tool_use_id`.
    open_calls: HashMap<String, usize>,
    /// Entry of each message and its pieces so far, by `message_id`.
    messages: HashMap<String, (usize, BTreeMap<u64, String>)>,
    working: bool,
}

impl Feed {
    /// `cwd` is the session's, `home` the user's: both shorten the paths shown.
    pub fn new(cwd: PathBuf, home: PathBuf) -> Self {
        Self {
            cwd,
            home,
            entries: Vec::new(),
            changed_at: Vec::new(),
            revision: 0,
            open_calls: HashMap::new(),
            messages: HashMap::new(),
            working: false,
        }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Entries added or changed after `revision`, ascending.
    pub fn changed_since(&self, revision: u64) -> Vec<usize> {
        (0..self.entries.len())
            .filter(|&index| self.changed_at[index] > revision)
            .collect()
    }

    /// Between the user's message and the end of Claude's turn.
    pub fn is_working(&self) -> bool {
        self.working
    }

    /// The pending call a permission request is about: the latest one of that tool.
    pub fn pending_call(&self, tool_name: &str) -> Option<&str> {
        self.open_calls
            .iter()
            .filter(|(_, &index)| self.call_name(index) == Some(tool_name))
            .max_by_key(|(_, &index)| index)
            .map(|(id, _)| id.as_str())
    }

    /// The row of a call still waiting for its result.
    pub fn call(&self, tool_use_id: &str) -> Option<&ToolCall> {
        match &self.entries[*self.open_calls.get(tool_use_id)?] {
            Entry::Tool(call) => Some(call),
            _ => None,
        }
    }

    /// Helm denied the call from the phone: no hook will close it.
    pub fn decline(&mut self, tool_use_id: &str) {
        self.close_call(tool_use_id, ToolStatus::Declined);
    }

    pub fn push_earlier_in_terminal(&mut self) {
        self.push(Entry::EarlierInTerminal);
    }

    pub fn apply(&mut self, event: &HookEvent) {
        match event {
            HookEvent::UserPrompt { prompt, images } => {
                self.close_open_calls();
                self.push_user_message(prompt, images);
                self.working = true;
            }
            HookEvent::Message {
                message_id,
                index,
                delta,
            } => self.add_text(message_id, *index, delta),
            HookEvent::ToolStart {
                tool_use_id,
                tool_name,
                tool_input,
            } => self.open_call(tool_use_id, tool_name, tool_input),
            HookEvent::ToolDone {
                tool_use_id,
                answers,
            } => self.complete_call(tool_use_id, answers.as_ref()),
            HookEvent::ToolFailed {
                tool_use_id,
                interrupted,
            } => {
                let outcome = if *interrupted {
                    ToolStatus::Interrupted
                } else {
                    ToolStatus::Error
                };
                self.close_call(tool_use_id, outcome);
            }
            HookEvent::Stop | HookEvent::SessionEnd => {
                self.close_open_calls();
                self.working = false;
            }
            HookEvent::Compacted => {
                self.push(Entry::Compacted);
            }
            HookEvent::SessionStart { .. }
            | HookEvent::PermissionRequest { .. }
            | HookEvent::Notification { .. } => {}
        }
    }

    fn push(&mut self, entry: Entry) -> usize {
        self.revision += 1;
        self.entries.push(entry);
        self.changed_at.push(self.revision);
        self.entries.len() - 1
    }

    /// Entries from `at` move down one, and count as changed.
    fn insert(&mut self, at: usize, entry: Entry) -> usize {
        self.revision += 1;
        self.entries.insert(at, entry);
        self.changed_at.insert(at, self.revision);
        for index in &mut self.changed_at[at..] {
            *index = self.revision;
        }
        let moved = |index: &mut usize| {
            if *index >= at {
                *index += 1;
            }
        };
        self.open_calls.values_mut().for_each(moved);
        self.messages
            .values_mut()
            .for_each(|(index, _)| moved(index));
        at
    }

    /// Claude's text and the calls of the same response: their hooks fire before
    /// it shows, and no later response starts while they run.
    fn new_message_slot(&self) -> usize {
        let running = self
            .entries
            .iter()
            .rev()
            .take_while(|entry| entry.status() == Some(ToolStatus::Pending))
            .count();
        self.entries.len() - running
    }

    fn touch(&mut self, index: usize) {
        self.revision += 1;
        self.changed_at[index] = self.revision;
    }

    fn call_name(&self, index: usize) -> Option<&str> {
        match &self.entries[index] {
            Entry::Tool(call) => Some(call.name.as_str()),
            Entry::Questions { .. } => Some("AskUserQuestion"),
            Entry::Plan { .. } => Some("ExitPlanMode"),
            _ => None,
        }
    }

    /// `[Image #n]` tags stand for the images helm pasted, in order; past them, for
    /// images pasted on the Mac without a path.
    fn push_user_message(&mut self, prompt: &str, pasted_files: &[PathBuf]) {
        let mut files = pasted_files.iter();
        let images: Vec<Image> = (0..prompt.matches(IMAGE_TAG).count())
            .map(|_| {
                files
                    .next()
                    .map_or(Image::Pasted, |path| Image::File(path.clone()))
            })
            .collect();
        let text = without_image_tags(prompt).trim().to_owned();
        if !text.is_empty() || !images.is_empty() {
            self.push(Entry::User { text, images });
        }
    }

    fn add_text(&mut self, message_id: &str, index: u64, delta: &str) {
        let entry = match self.messages.get(message_id) {
            Some((entry, _)) => *entry,
            None => self.insert(self.new_message_slot(), Entry::Assistant(String::new())),
        };
        let (_, pieces) = self
            .messages
            .entry(message_id.to_owned())
            .or_insert_with(|| (entry, BTreeMap::new()));
        pieces.insert(index, delta.to_owned());
        let text: String = pieces.values().map(String::as_str).collect();
        self.entries[entry] = Entry::Assistant(text);
        self.touch(entry);
    }

    fn open_call(&mut self, id: &str, name: &str, input: &Value) {
        if HIDDEN_TOOLS.contains(&name) || writes_plan_file(name, input) {
            return;
        }
        let entry = match name {
            "AskUserQuestion" => Entry::Questions {
                questions: questions(input),
                status: ToolStatus::Pending,
            },
            "ExitPlanMode" => Entry::Plan {
                markdown: str_field(input, "plan").unwrap_or_default().to_owned(),
                status: ToolStatus::Pending,
            },
            _ => Entry::Tool(ToolCall {
                name: name.to_owned(),
                subject: self.subject(name, input),
                detail: (name == "Bash")
                    .then(|| str_field(input, "command").map(str::to_owned))
                    .flatten(),
                status: ToolStatus::Pending,
                image: None,
            }),
        };
        let index = self.push(entry);
        self.open_calls.insert(id.to_owned(), index);
    }

    fn complete_call(&mut self, id: &str, answers: Option<&Map<String, Value>>) {
        let Some(&index) = self.open_calls.get(id) else {
            return;
        };
        match &mut self.entries[index] {
            Entry::Tool(call) => {
                call.image = read_image(call);
            }
            Entry::Questions { questions, .. } => record_answers(questions, answers),
            _ => {}
        }
        self.close_call(id, ToolStatus::Done);
    }

    fn close_call(&mut self, id: &str, outcome: ToolStatus) {
        let Some(index) = self.open_calls.remove(id) else {
            return;
        };
        if self.entries[index].close(outcome) {
            self.touch(index);
        }
    }

    fn close_open_calls(&mut self) {
        let open: Vec<String> = self.open_calls.keys().cloned().collect();
        for id in open {
            self.close_call(&id, ToolStatus::NotRun);
        }
    }

    fn subject(&self, tool: &str, input: &Value) -> Option<Subject> {
        let field = |key: &str| str_field(input, key).map(str::to_owned);
        match tool {
            "Bash" => field("description")
                .map(Subject::Prose)
                .or_else(|| field("command").map(|command| Subject::Code(first_line(&command)))),
            "Read" | "Edit" | "Write" => field("file_path").map(|path| self.file_subject(path)),
            "NotebookEdit" => field("notebook_path").map(|path| self.file_subject(path)),
            "Grep" | "Glob" => field("pattern").map(Subject::Code),
            "WebFetch" => field("url").map(Subject::Code),
            "WebSearch" => field("query").map(Subject::Prose),
            "Task" | "Agent" => field("description").map(Subject::Prose),
            // serde_json keeps object keys sorted: `args` would come first.
            "Skill" => field("skill").map(Subject::Code),
            _ => input
                .as_object()
                .and_then(|fields| fields.values().find_map(Value::as_str))
                .map(|text| Subject::Prose(text.to_owned())),
        }
    }

    fn file_subject(&self, path: String) -> Subject {
        let path = PathBuf::from(path);
        let shown = match path.strip_prefix(&self.cwd) {
            Ok(inside) => inside.display().to_string(),
            Err(_) => shortened_path(&path, &self.home),
        };
        Subject::File { path, shown }
    }
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

fn read_image(call: &ToolCall) -> Option<Image> {
    match &call.subject {
        Some(Subject::File { path, .. }) if call.name == "Read" && is_image(path) => {
            Some(Image::File(path.clone()))
        }
        _ => None,
    }
}

/// A multiSelect's labels arrive joined by `", "`, a free answer as typed.
fn record_answers(questions: &mut [Question], answers: Option<&Map<String, Value>>) {
    let Some(answers) = answers else {
        return;
    };
    for question in questions {
        question.answer = answers
            .get(&question.text)
            .and_then(Value::as_str)
            .map(str::to_owned);
    }
}

fn questions(input: &Value) -> Vec<Question> {
    let items = input.get("questions").and_then(Value::as_array);
    items
        .into_iter()
        .flatten()
        .map(|item| Question {
            header: str_field(item, "header").unwrap_or_default().to_owned(),
            text: str_field(item, "question").unwrap_or_default().to_owned(),
            options: item
                .get("options")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|option| str_field(option, "label").map(str::to_owned))
                .collect(),
            multi_select: item
                .get("multiSelect")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            answer: None,
        })
        .collect()
}

/// Plan mode drafts its plan into `<config>/plans/*.md`: the Plan entry shows it.
fn writes_plan_file(tool: &str, input: &Value) -> bool {
    if !matches!(tool, "Write" | "Edit") {
        return false;
    }
    let Some(path) = str_field(input, "file_path").map(Path::new) else {
        return false;
    };
    path.parent().is_some_and(|dir| dir.ends_with("plans"))
        && path
            .components()
            .any(|part| part.as_os_str().to_string_lossy().starts_with(".claude"))
}

fn without_image_tags(text: &str) -> String {
    let mut rest = text;
    let mut kept = String::new();
    while let Some(start) = rest.find(IMAGE_TAG) {
        let Some(len) = rest[start..].find(']') else {
            break;
        };
        kept.push_str(&rest[..start]);
        rest = &rest[start + len + 1..];
    }
    kept.push_str(rest);
    kept
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().to_owned()
}
