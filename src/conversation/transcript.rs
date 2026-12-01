//! The conversation a Claude Code transcript holds (specs/conversation.md §3): one
//! JSON object per line, Claude's internal format. Only known shapes are read;
//! anything else — an unparsable line, an unknown type or block — is skipped.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// `toolUseResult` of a call the user declined at the permission prompt.
const DECLINED: &str = "User rejected tool use";
const INTERRUPTED: &str = "[Request interrupted";
const IMAGE_TAG: &str = "[Image #";
const IMAGE_SOURCE: &str = "[Image: source: ";
const HIDDEN_TOOLS: [&str; 1] = ["ToolSearch"];
/// A path outside the cwd longer than this shows as `…/<last two>`.
const LONG_PATH: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolStatus {
    Pending,
    Done,
    Error,
    Declined,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSource {
    /// Pasted without a path: the bytes as the transcript holds them.
    Base64(String),
    File(PathBuf),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub media_type: String,
    pub source: ImageSource,
}

/// What a tool call works on, as its row names it (§3.1).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Subject {
    Prose(String),
    Code(String),
    /// `shown` is relative to the session's cwd, else `~/…`, else shortened.
    File {
        path: PathBuf,
        shown: String,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub name: String,
    pub subject: Option<Subject>,
    /// The command of a `Bash` call.
    pub detail: Option<String>,
    pub status: ToolStatus,
    /// The image a `Read` returned, served from the file read.
    pub image: Option<Image>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub header: String,
    pub text: String,
    pub options: Vec<String>,
    pub multi_select: bool,
    pub answer: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Entry {
    User {
        text: String,
        images: Vec<Image>,
    },
    Assistant(String),
    Tool(ToolCall),
    /// An `AskUserQuestion`; declined reads as skipped.
    Questions {
        questions: Vec<Question>,
        status: ToolStatus,
    },
    /// An `ExitPlanMode`; done reads as approved, declined as rejected.
    Plan {
        markdown: String,
        status: ToolStatus,
    },
    Compacted,
    Interrupted,
    Error(String),
}

impl Entry {
    /// The outcome of a tool call, `None` for an entry that is not one.
    pub fn status(&self) -> Option<ToolStatus> {
        match self {
            Entry::Tool(call) => Some(call.status),
            Entry::Questions { status, .. } | Entry::Plan { status, .. } => Some(*status),
            _ => None,
        }
    }
}

/// Plan mode's plan file as its `Write` and `Edit` calls left it.
struct PlanFile {
    path: String,
    markdown: String,
    /// Written since the last `ExitPlanMode`: no Plan entry shows it yet.
    unshown: bool,
}

impl PlanFile {
    /// The file after `edit`, `None` when its text is not found: what the file
    /// holds is unknown then.
    fn edited(mut self, edit: &Value) -> Option<Self> {
        let old = str_field(edit, "old_string").filter(|old| !old.is_empty())?;
        let new = str_field(edit, "new_string")?;
        if !self.markdown.contains(old) {
            return None;
        }
        self.markdown = if flag(edit, "replace_all") {
            self.markdown.replace(old, new)
        } else {
            self.markdown.replacen(old, new, 1)
        };
        self.unshown = true;
        Some(self)
    }
}

/// The entries of one session, in transcript order: an entry's index never moves,
/// a tool result updates the entry it closes in place.
pub struct Transcript {
    cwd: PathBuf,
    home: PathBuf,
    entries: Vec<Entry>,
    plan_file: Option<PlanFile>,
    /// Entry of each call still waiting for its result, by `tool_use` id.
    open_calls: HashMap<String, usize>,
    /// Earlier entries the line being ingested changed.
    updated: Vec<usize>,
    /// A `user` and an `assistant` line were read: a conversation took place.
    read_user: bool,
    read_assistant: bool,
}

impl Transcript {
    /// `cwd` is the session's, `home` the user's: both shorten the paths shown.
    pub fn new(cwd: PathBuf, home: PathBuf) -> Self {
        Self {
            cwd,
            home,
            entries: Vec::new(),
            plan_file: None,
            open_calls: HashMap::new(),
            updated: Vec::new(),
            read_user: false,
            read_assistant: false,
        }
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The plan plan mode wrote to its file, while no `ExitPlanMode` shows it: Claude
    /// Code may draw the approval menu before it writes that call.
    pub fn drafted_plan(&self) -> Option<&str> {
        self.plan_file
            .as_ref()
            .filter(|file| file.unshown)
            .map(|file| file.markdown.as_str())
    }

    /// A conversation took place yet none of it reads as an entry: Claude Code
    /// changed its format (specs/conversation.md §5.1).
    pub fn is_unrecognized(&self) -> bool {
        self.read_user && self.read_assistant && self.entries.is_empty()
    }

    /// Reads one transcript line; returns the indices of the entries it added or
    /// changed, ascending.
    pub fn ingest(&mut self, line: &str) -> Vec<usize> {
        let first_new = self.entries.len();
        if let Ok(value) = serde_json::from_str::<Value>(line) {
            match value.get("type").and_then(Value::as_str) {
                Some("user") => {
                    self.read_user = true;
                    self.ingest_user(&value);
                }
                Some("assistant") => {
                    self.read_assistant = true;
                    self.ingest_assistant(&value);
                }
                _ => {}
            }
        }
        let mut changed = std::mem::take(&mut self.updated);
        changed.extend(first_new..self.entries.len());
        changed.sort_unstable();
        changed.dedup();
        changed
    }

    fn ingest_user(&mut self, line: &Value) {
        let Some(content) = line.pointer("/message/content") else {
            return;
        };
        // A compact summary is also flagged visible-in-transcript-only.
        if flag(line, "isCompactSummary") {
            self.entries.push(Entry::Compacted);
        } else if flag(line, "isMeta") {
            self.name_images(&texts(content));
        } else if !flag(line, "isVisibleInTranscriptOnly") {
            for result in blocks(content, "tool_result") {
                self.close_call(result, line.get("toolUseResult"));
            }
            let images = blocks(content, "image").filter_map(pasted_image).collect();
            self.push_user_message(&texts(content), images);
        }
    }

    fn push_user_message(&mut self, texts: &[&str], images: Vec<Image>) {
        let mut typed = Vec::new();
        for text in texts {
            if text.starts_with(INTERRUPTED) {
                self.push_interrupted();
            } else if !text.starts_with('<') {
                typed.push(without_image_tags(text));
            }
        }
        let text = typed.join("\n").trim().to_owned();
        if !text.is_empty() || !images.is_empty() {
            self.entries.push(Entry::User { text, images });
        }
    }

    /// Declining a call interrupts the turn: the declined row already says so.
    fn push_interrupted(&mut self) {
        let after_decline = self
            .entries
            .last()
            .is_some_and(|entry| entry.status() == Some(ToolStatus::Declined));
        if !after_decline {
            self.entries.push(Entry::Interrupted);
        }
    }

    /// `[Image: source: <path>]` lines name the pasted images of the last user
    /// message, in order.
    fn name_images(&mut self, texts: &[&str]) {
        let Some(index) = self
            .entries
            .iter()
            .rposition(|entry| matches!(entry, Entry::User { .. }))
        else {
            return;
        };
        let Entry::User { images, .. } = &mut self.entries[index] else {
            return;
        };
        let sources = texts
            .iter()
            .filter_map(|text| between(text, IMAGE_SOURCE, "]"));
        let unnamed = images
            .iter_mut()
            .filter(|image| matches!(image.source, ImageSource::Base64(_)));
        let mut named = false;
        for (image, source) in unnamed.zip(sources) {
            image.source = ImageSource::File(PathBuf::from(source));
            named = true;
        }
        if named {
            self.updated.push(index);
        }
    }

    fn close_call(&mut self, block: &Value, result: Option<&Value>) {
        let Some(index) = block
            .get("tool_use_id")
            .and_then(Value::as_str)
            .and_then(|id| self.open_calls.remove(id))
        else {
            return;
        };
        let outcome = if result.and_then(Value::as_str) == Some(DECLINED) {
            ToolStatus::Declined
        } else if flag(block, "is_error") {
            ToolStatus::Error
        } else {
            ToolStatus::Done
        };
        match &mut self.entries[index] {
            Entry::Tool(call) => {
                call.status = outcome;
                call.image = read_image(call, block);
            }
            Entry::Questions { questions, status } => {
                *status = outcome;
                record_answers(questions, result);
            }
            Entry::Plan { status, .. } => *status = outcome,
            _ => {}
        }
        self.updated.push(index);
    }

    fn ingest_assistant(&mut self, line: &Value) {
        let Some(content) = line.pointer("/message/content") else {
            return;
        };
        let api_error = flag(line, "isApiErrorMessage");
        for block in content.as_array().into_iter().flatten() {
            match block.get("type").and_then(Value::as_str) {
                Some("text") => {
                    let Some(text) = block.get("text").and_then(Value::as_str) else {
                        continue;
                    };
                    if text.trim().is_empty() {
                        continue;
                    }
                    self.entries.push(if api_error {
                        Entry::Error(text.to_owned())
                    } else {
                        Entry::Assistant(text.to_owned())
                    });
                }
                Some("tool_use") => self.open_call(block),
                _ => {}
            }
        }
    }

    fn open_call(&mut self, block: &Value) {
        let (Some(id), Some(name)) = (str_field(block, "id"), str_field(block, "name")) else {
            return;
        };
        let input = block.get("input").unwrap_or(&Value::Null);
        if writes_plan_file(name, input) {
            self.record_plan_write(name, input);
            return;
        }
        if HIDDEN_TOOLS.contains(&name) {
            return;
        }
        if name == "ExitPlanMode" {
            if let Some(file) = &mut self.plan_file {
                file.unshown = false;
            }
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
        self.open_calls.insert(id.to_owned(), self.entries.len());
        self.entries.push(entry);
    }

    fn record_plan_write(&mut self, tool: &str, input: &Value) {
        let path = str_field(input, "file_path").unwrap_or_default();
        self.plan_file = match tool {
            "Write" => str_field(input, "content").map(|content| PlanFile {
                path: path.to_owned(),
                markdown: content.to_owned(),
                unshown: true,
            }),
            _ => self
                .plan_file
                .take()
                .filter(|file| file.path == path)
                .and_then(|file| file.edited(input)),
        };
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
        Subject::File {
            shown: self.shown_path(&path),
            path,
        }
    }

    fn shown_path(&self, path: &Path) -> String {
        match path.strip_prefix(&self.cwd) {
            Ok(inside) => inside.display().to_string(),
            Err(_) => shortened_path(path, &self.home),
        }
    }
}

/// A path as shown outside the session's cwd: from `~/` under `home`, and
/// `…/<last two>` when long.
pub fn shortened_path(path: &Path, home: &Path) -> String {
    let shown = match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    };
    let parts: Vec<&str> = shown.split('/').collect();
    if shown.chars().count() <= LONG_PATH || parts.len() <= 3 {
        return shown;
    }
    format!("…/{}", parts[parts.len() - 2..].join("/"))
}

fn flag(value: &Value, key: &str) -> bool {
    value.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn str_field<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// The blocks of a message content of one `type`.
fn blocks<'a>(content: &'a Value, kind: &'a str) -> impl Iterator<Item = &'a Value> {
    content
        .as_array()
        .into_iter()
        .flatten()
        .filter(move |block| str_field(block, "type") == Some(kind))
}

/// A message's texts: the content itself when a string, else its text blocks.
fn texts(content: &Value) -> Vec<&str> {
    match content {
        Value::String(text) => vec![text.as_str()],
        _ => blocks(content, "text")
            .filter_map(|block| str_field(block, "text"))
            .collect(),
    }
}

fn pasted_image(block: &Value) -> Option<Image> {
    let source = block.get("source")?;
    if str_field(source, "type")? != "base64" {
        return None;
    }
    Some(Image {
        media_type: str_field(source, "media_type")?.to_owned(),
        source: ImageSource::Base64(str_field(source, "data")?.to_owned()),
    })
}

fn read_image(call: &ToolCall, result: &Value) -> Option<Image> {
    let Some(Subject::File { path, .. }) = &call.subject else {
        return None;
    };
    if call.name != "Read" {
        return None;
    }
    let block = blocks(result.get("content")?, "image").next()?;
    Some(Image {
        media_type: str_field(block.get("source")?, "media_type")?.to_owned(),
        source: ImageSource::File(path.clone()),
    })
}

fn record_answers(questions: &mut [Question], result: Option<&Value>) {
    let Some(answers) = result
        .and_then(|result| result.get("answers"))
        .and_then(Value::as_object)
    else {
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
            multi_select: flag(item, "multiSelect"),
            answer: None,
        })
        .collect()
}

/// Plan mode drafts its plan into `<config>/plans/*.md`: the Plan entry shows it,
/// the waiting sheet until then.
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

fn between<'a>(text: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let start = text.find(open)? + open.len();
    let end = text[start..].find(close)? + start;
    Some(text[start..end].trim())
}

fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or_default().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    const FINISHED: &str = include_str!("../../tests/fixtures/conversation/finished.jsonl");
    const IMAGES: &str = include_str!("../../tests/fixtures/conversation/images.jsonl");
    const MULTI_SKIPPED: &str =
        include_str!("../../tests/fixtures/conversation/multi_skipped.jsonl");
    const PLAN_APPROVED: &str =
        include_str!("../../tests/fixtures/conversation/plan_approved.jsonl");
    const ERROR_COMPACT: &str =
        include_str!("../../tests/fixtures/conversation/error_compact.jsonl");

    /// `finished.jsonl` cut once the plan file is written, before `ExitPlanMode`.
    const PLAN_DRAFTED: usize = 21;

    fn transcript() -> Transcript {
        Transcript::new("/Users/me/dev/demo".into(), "/Users/me".into())
    }

    /// A `tool` call on plan mode's file, `fields` added to its `file_path`.
    fn plan_call(tool: &str, fields: &str) -> String {
        format!(
            r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"toolu_{tool}","name":"{tool}","input":{{"file_path":"/Users/me/.claude/plans/demo.md",{fields}}}}}]}}}}"#
        )
    }

    fn read(fixture: &str) -> Vec<Entry> {
        let mut transcript = transcript();
        for line in fixture.lines() {
            transcript.ingest(line);
        }
        transcript.entries().to_vec()
    }

    fn tool_calls(entries: &[Entry]) -> Vec<&ToolCall> {
        entries
            .iter()
            .filter_map(|entry| match entry {
                Entry::Tool(call) => Some(call),
                _ => None,
            })
            .collect()
    }

    fn png(source: ImageSource) -> Image {
        Image {
            media_type: "image/png".into(),
            source,
        }
    }

    #[test]
    fn a_conversation_without_any_entry_is_unrecognized() {
        let mut changed = transcript();
        changed.ingest(r#"{"type":"user","message":{"parts":["hi"]}}"#);
        changed.ingest(r#"{"type":"assistant","message":{"parts":["hello"]}}"#);
        let mut known = transcript();
        for line in FINISHED.lines() {
            known.ingest(line);
        }
        let mut starting = transcript();
        starting.ingest(r#"{"type":"permission-mode","permissionMode":"default"}"#);

        assert!(changed.is_unrecognized());
        assert!(!known.is_unrecognized());
        assert!(!starting.is_unrecognized(), "no conversation yet");
    }

    #[test]
    fn a_pasted_image_is_named_by_the_meta_source_line_that_follows() {
        let entries = read(IMAGES);

        assert_eq!(
            entries[0],
            Entry::User {
                text: "What does this screenshot show? One sentence.".into(),
                images: vec![png(ImageSource::File(
                    "/Users/me/dev/demo/question.png".into()
                ))],
            }
        );
    }

    #[test]
    fn a_pasted_image_without_source_keeps_its_bytes() {
        let first_line = IMAGES.lines().next().unwrap();
        let mut transcript = transcript();
        transcript.ingest(first_line);

        let Entry::User { images, .. } = &transcript.entries()[0] else {
            panic!("a user message");
        };
        assert!(
            matches!(&images[0].source, ImageSource::Base64(bytes) if bytes.starts_with("iVBOR"))
        );
    }

    #[test]
    fn an_image_read_shows_the_file_read() {
        let entries = read(IMAGES);

        let read_png = tool_calls(&entries)[0];
        assert_eq!(
            read_png.subject,
            Some(Subject::File {
                path: "/Users/me/dev/demo/shots/plan.png".into(),
                shown: "shots/plan.png".into(),
            })
        );
        assert_eq!(
            read_png.image,
            Some(png(ImageSource::File(
                "/Users/me/dev/demo/shots/plan.png".into()
            )))
        );
    }

    #[test]
    fn a_bash_call_shows_its_description_and_command_once_done() {
        let entries = read(FINISHED);

        assert_eq!(
            *tool_calls(&entries)[0],
            ToolCall {
                name: "Bash".into(),
                subject: Some(Subject::Prose("Write \"spike\" into spike.txt".into())),
                detail: Some("echo spike > spike.txt".into()),
                status: ToolStatus::Done,
                image: None,
            }
        );
    }

    #[test]
    fn a_failed_call_reads_as_error() {
        let entries = read(ERROR_COMPACT);

        assert_eq!(tool_calls(&entries)[0].status, ToolStatus::Error);
    }

    #[test]
    fn a_declined_call_reads_as_declined_and_drops_the_interrupt_after_it() {
        let entries = read(FINISHED);

        let last = entries.last().unwrap();
        assert_eq!(last.status(), Some(ToolStatus::Declined));
    }

    #[test]
    fn an_interrupted_answer_ends_with_an_interrupted_line() {
        let entries = read(FINISHED);

        let essay = entries
            .iter()
            .position(|entry| matches!(entry, Entry::Assistant(text) if text.starts_with("# The Keepers")))
            .unwrap();
        assert_eq!(entries[essay + 1], Entry::Interrupted);
    }

    #[test]
    fn an_answered_question_records_its_answer() {
        let entries = read(FINISHED);

        let Some(Entry::Questions { questions, status }) = entries
            .iter()
            .find(|entry| matches!(entry, Entry::Questions { .. }))
        else {
            panic!("a Questions entry");
        };
        assert_eq!(*status, ToolStatus::Done);
        assert_eq!(questions[0].header, "Color");
        assert_eq!(questions[0].options, ["Red", "Blue"]);
        assert_eq!(questions[0].answer.as_deref(), Some("Blue"));
    }

    #[test]
    fn declined_questions_read_as_skipped_without_answers() {
        let entries = read(MULTI_SKIPPED);

        let Some(Entry::Questions { questions, status }) = entries.last() else {
            panic!("the Questions entry, the interrupt after it dropped");
        };
        assert_eq!(*status, ToolStatus::Declined);
        assert!(questions[1].multi_select);
        assert_eq!(questions[1].options, ["Cats", "Dogs", "Fish"]);
        assert!(questions.iter().all(|question| question.answer.is_none()));
    }

    #[test]
    fn a_rejected_plan_reads_as_declined() {
        let entries = read(FINISHED);

        let Some(Entry::Plan { markdown, status }) = entries
            .iter()
            .find(|entry| matches!(entry, Entry::Plan { .. }))
        else {
            panic!("a Plan entry");
        };
        assert!(markdown.starts_with("# Create hello.txt"));
        assert_eq!(*status, ToolStatus::Declined);
    }

    #[test]
    fn an_approved_plan_reads_as_done() {
        let entries = read(PLAN_APPROVED);

        assert_eq!(entries.last().unwrap().status(), Some(ToolStatus::Done));
    }

    #[test]
    fn tool_search_and_the_plan_file_write_leave_no_row() {
        let entries = read(FINISHED);

        let names: Vec<&str> = tool_calls(&entries)
            .iter()
            .map(|call| call.name.as_str())
            .collect();
        assert_eq!(names, ["Bash", "Bash"]);
    }

    #[test]
    fn the_plan_file_written_before_any_exit_plan_mode_is_the_drafted_plan() {
        let mut transcript = transcript();
        for line in FINISHED.lines().take(PLAN_DRAFTED) {
            transcript.ingest(line);
        }

        let plan = transcript.drafted_plan().expect("a drafted plan");
        assert!(plan.starts_with("# Create hello.txt"));
    }

    #[test]
    fn exit_plan_mode_shows_the_draft_in_its_entry_instead() {
        let mut transcript = transcript();
        for line in FINISHED.lines() {
            transcript.ingest(line);
        }

        assert_eq!(transcript.drafted_plan(), None);
    }

    #[test]
    fn an_edit_of_the_plan_file_is_replayed_on_the_draft() {
        let mut transcript = transcript();
        transcript.ingest(&plan_call("Write", r##""content":"# Plan\n1. Run it.\n""##));
        transcript.ingest(&plan_call(
            "Edit",
            r#""old_string":"Run it.","new_string":"Run it twice.""#,
        ));

        assert_eq!(
            transcript.drafted_plan(),
            Some("# Plan\n1. Run it twice.\n")
        );
    }

    #[test]
    fn an_edit_not_found_in_the_draft_leaves_no_draft() {
        let mut transcript = transcript();
        transcript.ingest(&plan_call("Write", r##""content":"# Plan""##));
        transcript.ingest(&plan_call(
            "Edit",
            r#""old_string":"Elsewhere","new_string":"Here""#,
        ));

        assert_eq!(transcript.drafted_plan(), None);
    }

    #[test]
    fn a_compact_summary_becomes_a_divider() {
        let entries = read(ERROR_COMPACT);

        assert_eq!(entries.last(), Some(&Entry::Compacted));
    }

    #[test]
    fn an_api_error_message_becomes_an_error_line() {
        let entries = read(ERROR_COMPACT);

        assert!(entries.contains(&Entry::Error(
            "API Error: Can't reach the API. Check your connection.".into()
        )));
    }

    #[test]
    fn unknown_lines_and_blocks_are_skipped() {
        let entries = read(concat!(
            "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"te\n",
            "{\"type\":\"future-kind\",\"message\":{\"content\":\"hi\"}}\n",
            "{\"type\":\"assistant\",\"message\":{\"content\":[{\"type\":\"server_tool_use\"},",
            "{\"type\":\"text\",\"text\":\"kept\"}]}}\n",
        ));

        assert_eq!(entries, [Entry::Assistant("kept".into())]);
    }

    #[test]
    fn a_result_updates_its_call_in_place() {
        let mut transcript = transcript();
        let mut lines = FINISHED.lines();
        let is_pending = |entry: &Entry| entry.status() == Some(ToolStatus::Pending);
        while !transcript.entries().iter().any(is_pending) {
            transcript.ingest(lines.next().unwrap());
        }
        let call_at = transcript.entries().len() - 1;

        let changed = transcript.ingest(lines.next().unwrap());

        assert_eq!(changed, [call_at]);
        assert_eq!(
            transcript.entries()[call_at].status(),
            Some(ToolStatus::Done)
        );
    }

    #[test]
    fn the_meta_source_line_updates_the_user_message_in_place() {
        let mut lines = IMAGES.lines();
        let mut transcript = transcript();
        assert_eq!(transcript.ingest(lines.next().unwrap()), [0]);

        assert_eq!(transcript.ingest(lines.next().unwrap()), [0]);
    }

    #[test]
    fn paths_outside_the_cwd_show_from_home_or_shortened() {
        let mut transcript = transcript();
        for (id, path) in [
            ("a", "/Users/me/notes/todo.md"),
            ("b", "/opt/build/cache/deep/out/main.rs"),
        ] {
            transcript.ingest(&format!(
                r#"{{"type":"assistant","message":{{"content":[{{"type":"tool_use","id":"{id}","name":"Read","input":{{"file_path":"{path}"}}}}]}}}}"#
            ));
        }

        let shown: Vec<&str> = tool_calls(transcript.entries())
            .iter()
            .filter_map(|call| match &call.subject {
                Some(Subject::File { shown, .. }) => Some(shown.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(shown, ["~/notes/todo.md", "…/out/main.rs"]);
    }
}
