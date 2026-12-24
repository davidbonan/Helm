//! The phone's HTML for a conversation (specs/conversation.md §7): one fragment per
//! entry, inserted as is by the phone. Every text is untrusted — the model's, the
//! user's, a tool's — so all of it is escaped, attributes included.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use crate::conversation::background::{actions_label, BACKGROUND_TAG, MONITOR_EVENT, TASK_END};
use crate::conversation::entry::{
    shortened_path, shown_tool_name, Entry, Image, Question, Subject, TaskEnd, ToolCall, ToolStatus,
};
use crate::conversation::shell::shown_command;
use crate::conversation::wait::{ButtonStyle, Wait, WaitKind};
use crate::remote::links::{tapped, Tapped, TappedLink};
use crate::terminal::links::{links_in_text, path_link, LinkAction};

const IMAGE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "webp", "heic", "svg"];
const IMAGE_TILE: &str = "<span class='thumb tile'>Image</span>";
/// The class of a row whose task still runs in the background.
const RUNNING_CLASS: &str = "background";
/// Added to a row the phone never folds away.
const AT_WORK_CLASS: &str = " at-work";
/// `encodeURIComponent`'s set with `/` kept: the phone decodes either.
const PATH_IN_URL: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'/')
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// Where a conversation's paths lead.
pub struct Scope {
    pub pane: u64,
    /// The agent's workspace entry: what the phone's file routes serve.
    pub worktree: PathBuf,
    /// The session's: relative paths resolve against it.
    pub cwd: PathBuf,
    pub home: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedEntry {
    /// `user`, `assistant`, `tool`, `questions`, `plan`, `compacted` or `earlier`.
    pub kind: &'static str,
    pub html: String,
}

/// Renders the entries of one conversation and numbers the files outside the
/// worktree they link: a `data-link` the phone sends back in `open_chat_link`.
pub struct Renderer {
    scope: Scope,
    outside: LinkTable,
}

/// Files outside the worktree by `data-link` number; the same file keeps its number.
#[derive(Default)]
struct LinkTable {
    links: Vec<TappedLink>,
    numbers: HashMap<TappedLink, usize>,
}

impl LinkTable {
    fn number(&mut self, link: TappedLink) -> usize {
        if let Some(&number) = self.numbers.get(&link) {
            return number;
        }
        let number = self.links.len();
        self.numbers.insert(link.clone(), number);
        self.links.push(link);
        number
    }
}

enum Target {
    Web(String),
    /// `path` relative to the worktree.
    Worktree {
        path: String,
        dir: bool,
        line: Option<u32>,
    },
    Outside {
        link: usize,
    },
}

impl Renderer {
    pub fn new(scope: Scope) -> Self {
        Self {
            scope,
            outside: LinkTable::default(),
        }
    }

    pub fn entry(&mut self, entry: &Entry) -> RenderedEntry {
        let (kind, html) = match entry {
            Entry::User { text, images } => ("user", self.user_message(text, images)),
            Entry::Shell(command) => ("user", self.user_message(&shown_command(command), &[])),
            Entry::Assistant(text) => ("assistant", self.assistant_message(text)),
            Entry::Tool(call) => ("tool", self.tool_row(call)),
            Entry::Background(end) => ("tool", self.task_end_row(end)),
            Entry::MonitorEvent(event) => ("tool", monitor_event_row(event)),
            Entry::Questions { questions, status } => {
                ("questions", questions_card(questions, *status))
            }
            Entry::Plan { markdown, status } => ("plan", self.plan_card(markdown, *status)),
            Entry::Compacted => (
                "compacted",
                "<div class=sep>Conversation compacted</div>".to_owned(),
            ),
            Entry::EarlierInTerminal => (
                "earlier",
                "<div class=sep>Earlier messages are in the terminal</div>".to_owned(),
            ),
            Entry::Choices(options) => ("choices", choices(options)),
            Entry::CommandFailed(said) => (
                "command-failed",
                format!("<div class=sep>{}</div>", escape(said)),
            ),
        };
        RenderedEntry { kind, html }
    }

    /// The waiting sheet's head: *Allow <tool>?* over the context card of `call`
    /// (the feed's row of it), the plan, or a line over the questions the phone
    /// lays out itself.
    pub fn wait_head(&mut self, wait: &Wait, call: Option<&ToolCall>) -> String {
        match wait.kind() {
            WaitKind::Permission => match call {
                Some(call) => self.permission_head(call),
                None => format!(
                    "<p class=ask>Allow {}?</p>",
                    escape(&shown_tool_name(&wait.tool_name))
                ),
            },
            WaitKind::Questions => {
                format!("<p class=ask>{} has a question</p>", wait.agent().name())
            }
            WaitKind::Plan => format!(
                "<p class=ask>{} has a plan</p><div class='ctx plan'><div class=claude>{}</div></div>",
                wait.agent().name(),
                self.markdown(wait.plan().unwrap_or_default()).0
            ),
        }
    }

    /// The file outside the worktree a `data-link` number names.
    pub fn outside_link(&self, link: usize) -> Option<&TappedLink> {
        self.outside.links.get(link)
    }

    fn user_message(&mut self, text: &str, images: &[Image]) -> String {
        let thumbs: Vec<String> = images.iter().map(|image| self.image_thumb(image)).collect();
        let bubble = if text.is_empty() {
            String::new()
        } else {
            format!("<div class='user claude'>{}</div>", self.markdown(text).0)
        };
        format!("<div class=mine>{}{bubble}</div>", thumbs_html(&thumbs, ""))
    }

    /// The images its text names show below it.
    fn assistant_message(&mut self, text: &str) -> String {
        let (html, images) = self.markdown(text);
        let thumbs: Vec<String> = images.iter().map(|path| self.path_thumb(path)).collect();
        format!("<div class=claude>{html}{}</div>", thumbs_html(&thumbs, ""))
    }

    /// One row per call: the phone groups consecutive rows of a turn itself.
    fn tool_row(&mut self, call: &ToolCall) -> String {
        let declined = call
            .status
            .tag()
            .map(|tag| format!("<em class=declined>{tag}</em>"))
            .unwrap_or_default();
        let background = call
            .background
            .map(|_| format!("<em class=bgtag>{BACKGROUND_TAG}</em>"))
            .unwrap_or_default();
        let subagent = call.subagent.as_ref();
        let count = subagent
            .filter(|subagent| subagent.calls > 0)
            .map(|subagent| format!("<span class=count>{}</span>", actions_label(subagent.calls)))
            .unwrap_or_default();
        let (class, glyph) = if call.runs_in_background() {
            (RUNNING_CLASS, mark(ToolStatus::Pending))
        } else {
            (status_class(call.status), mark(call.status))
        };
        let summary = format!(
            "<span class=mark>{glyph}</span><span class=tname>{}</span>{}{declined}{background}{count}",
            escape(&shown_tool_name(&call.name)),
            self.subject_html(call.subject.as_ref())
        );
        let row = match &call.detail {
            Some(detail) => format!(
                "<details><summary class=sum>{summary}</summary><pre>{}</pre></details>",
                escape(detail)
            ),
            None => format!("<div class=sum>{summary}</div>"),
        };
        let latest = subagent
            .and_then(|subagent| subagent.latest.as_ref())
            .map(|latest| format!("<div class=last>{}</div>", escape(latest)))
            .unwrap_or_default();
        let at_work = if call.is_at_work() { AT_WORK_CLASS } else { "" };
        let thumbs: Vec<String> = call
            .image
            .iter()
            .map(|image| self.image_thumb(image))
            .collect();
        format!(
            "<div class='tool {class}{at_work}'>{row}{latest}{}</div>",
            thumbs_html(&thumbs, " small")
        )
    }

    fn task_end_row(&mut self, end: &TaskEnd) -> String {
        let status = end.outcome();
        format!(
            "<div class='tool {}'><div class=sum><span class=mark>{}</span><span class=tname>{TASK_END}</span>{}<em class=bgtag>{}</em></div></div>",
            status_class(status),
            mark(status),
            self.subject_html(end.subject.as_ref()),
            escape(&end.status)
        )
    }

    fn plan_card(&mut self, markdown: &str, status: ToolStatus) -> String {
        let footer = status.plan_footer();
        format!(
            "<div class='card plan'><div class=chip>Plan</div><div class=claude>{}</div><div class='cardfoot {}'>{footer}</div></div>",
            self.markdown(markdown).0,
            status_class(status)
        )
    }

    fn permission_head(&mut self, call: &ToolCall) -> String {
        let name = escape(&shown_tool_name(&call.name));
        let detail = call
            .detail
            .as_ref()
            .map(|detail| format!("<pre>{}</pre>", escape(detail)))
            .unwrap_or_default();
        format!(
            "<p class=ask>Allow {name}?</p><div class=ctx><div class=ctxhead><span class=tname>{name}</span>{}</div>{detail}</div>",
            self.subject_html(call.subject.as_ref())
        )
    }

    fn subject_html(&mut self, subject: Option<&Subject>) -> String {
        match subject {
            None => String::new(),
            Some(Subject::Prose(text)) => format!("<span class=subj>{}</span>", escape(text)),
            Some(Subject::Code(text)) => {
                let code = format!("<code class=subj>{}</code>", escape(text));
                if is_web(text) {
                    self.anchor(&Target::Web(text.clone()), &code)
                } else {
                    code
                }
            }
            Some(Subject::File { path, shown }) => {
                let label = format!("<span class=subj>{}</span>", escape(shown));
                match self.file_target(path) {
                    Some(target) => self.anchor(&target, &label),
                    None => label,
                }
            }
        }
    }

    /// `source` as HTML, and the image files its links name, in order.
    fn markdown(&mut self, source: &str) -> (String, Vec<PathBuf>) {
        let mut html = String::new();
        let mut images = Vec::new();
        let mut links_open: Vec<bool> = Vec::new();
        let mut in_code_block = false;
        let mut in_image = false;
        let mut in_table_head = false;
        let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH;
        for event in Parser::new_ext(source, options) {
            let in_link = links_open.last() == Some(&true);
            match event {
                Event::Start(Tag::Link { dest_url, .. }) => {
                    let target = self.token_target(&dest_url, &mut images);
                    links_open.push(target.is_some());
                    if let Some(target) = target {
                        html.push_str(&self.open_anchor(&target));
                    }
                }
                Event::End(TagEnd::Link) => {
                    if links_open.pop() == Some(true) {
                        html.push_str("</a>");
                    }
                }
                Event::Start(Tag::Image { dest_url, .. }) => {
                    in_image = true;
                    self.token_target(&dest_url, &mut images);
                }
                Event::End(TagEnd::Image) => in_image = false,
                Event::Start(Tag::CodeBlock(_)) => {
                    in_code_block = true;
                    html.push_str(
                        "<div class=codeblock><button class=copy>Copy</button><pre><code>",
                    );
                }
                Event::End(TagEnd::CodeBlock) => {
                    in_code_block = false;
                    html.push_str("</code></pre></div>");
                }
                Event::Start(Tag::TableHead) => {
                    in_table_head = true;
                    html.push_str("<thead><tr>");
                }
                Event::End(TagEnd::TableHead) => {
                    in_table_head = false;
                    html.push_str("</tr></thead><tbody>");
                }
                Event::Start(Tag::TableCell) => {
                    html.push_str(if in_table_head { "<th>" } else { "<td>" })
                }
                Event::End(TagEnd::TableCell) => {
                    html.push_str(if in_table_head { "</th>" } else { "</td>" })
                }
                Event::Start(tag) => html.push_str(open_tag(&tag)),
                Event::End(tag) => html.push_str(close_tag(tag)),
                Event::Text(_) if in_image => {}
                Event::Text(text) if in_code_block || in_link => html.push_str(&escape(&text)),
                Event::Text(text) => html.push_str(&self.linkified(&text, &mut images)),
                Event::Code(code) if in_link => {
                    html.push_str(&format!("<code>{}</code>", escape(&code)));
                }
                Event::Code(code) => html.push_str(&self.inline_code(&code, &mut images)),
                Event::Html(raw) | Event::InlineHtml(raw) => html.push_str(&escape(&raw)),
                Event::SoftBreak | Event::HardBreak => html.push_str("<br>"),
                Event::Rule => html.push_str("<hr>"),
                _ => {}
            }
        }
        (html, images)
    }

    /// `text` with each URL and existing path it names as a link.
    fn linkified(&mut self, text: &str, images: &mut Vec<PathBuf>) -> String {
        let mut html = String::new();
        let mut done = 0;
        for (range, action) in links_in_text(text, &self.scope.cwd) {
            let Some(target) = self.target(action, images) else {
                continue;
            };
            let label = escape(&self.label(&text[range.clone()]));
            html.push_str(&escape(&text[done..range.start]));
            html.push_str(&self.anchor(&target, &label));
            done = range.end;
        }
        html.push_str(&escape(&text[done..]));
        html
    }

    fn inline_code(&mut self, code: &str, images: &mut Vec<PathBuf>) -> String {
        match self.token_target(code.trim(), images) {
            Some(target) => {
                let label = format!("<code>{}</code>", escape(&self.label(code.trim())));
                self.anchor(&target, &label)
            }
            None => format!("<code>{}</code>", escape(code)),
        }
    }

    /// What a whole token — a markdown link's destination, an inline-code span —
    /// links to: an `http(s)` URL or an existing path.
    fn token_target(&mut self, token: &str, images: &mut Vec<PathBuf>) -> Option<Target> {
        let action = if is_web(token) {
            LinkAction::Url(token.to_owned())
        } else {
            path_link(token, &self.scope.cwd)?
        };
        self.target(action, images)
    }

    /// Where `action` leads from the phone — `None` for a folder outside the
    /// worktree or anything under a `.git` — an image file noted in `images`.
    fn target(&mut self, action: LinkAction, images: &mut Vec<PathBuf>) -> Option<Target> {
        let image = match &action {
            LinkAction::File { path, .. } if is_image(path) => Some(path.clone()),
            _ => None,
        };
        let target = self.place(action)?;
        if let Some(path) = image.filter(|path| !images.contains(path)) {
            images.push(path);
        }
        Some(target)
    }

    fn place(&mut self, action: LinkAction) -> Option<Target> {
        if let LinkAction::Url(url) = action {
            return Some(Target::Web(url));
        }
        let link = tapped(action, &self.scope.worktree)?;
        Some(match &link.target {
            Tapped::InWorktree { path, dir } => Target::Worktree {
                path: path.clone(),
                dir: *dir,
                line: link.line,
            },
            Tapped::Elsewhere(_) => Target::Outside {
                link: self.outside.number(link),
            },
        })
    }

    fn file_target(&mut self, path: &Path) -> Option<Target> {
        let path = self.scope.cwd.join(path);
        let action = if path.is_dir() {
            LinkAction::Folder(path)
        } else {
            LinkAction::File {
                path,
                line: None,
                column: None,
            }
        };
        self.place(action)
    }

    /// A path as a link reads: from `~/` and shortened when absolute.
    fn label(&self, text: &str) -> String {
        let text = text.strip_prefix("file://").unwrap_or(text);
        if text.starts_with('/') || text.starts_with("~/") {
            shortened_path(Path::new(text), &self.scope.home)
        } else {
            text.to_owned()
        }
    }

    fn anchor(&self, target: &Target, label_html: &str) -> String {
        format!("{}{label_html}</a>", self.open_anchor(target))
    }

    /// A file outside the worktree has no href: its grant is minted at the tap.
    fn open_anchor(&self, target: &Target) -> String {
        match target {
            Target::Web(url) => format!(
                "<a class='link web' href='{}' target=_blank rel=noopener>",
                escape(url)
            ),
            Target::Worktree {
                path, dir: true, ..
            } => format!(
                "<a class='link dir' href='{}'>",
                escape(&self.route("files", path, None))
            ),
            Target::Worktree {
                path,
                dir: false,
                line,
            } => {
                let image = if is_image(Path::new(path)) {
                    format!(
                        " data-image='{}' data-name='{}'",
                        escape(&self.file_src(path)),
                        escape(&file_name(Path::new(path)))
                    )
                } else {
                    String::new()
                };
                format!(
                    "<a class='link file' href='{}'{image}>",
                    escape(&self.route("file", path, *line))
                )
            }
            Target::Outside { link } => format!("<a class='link file' data-link={link}>"),
        }
    }

    /// A thumbnail opens the lightbox on its `<img>`; one outside the worktree gets
    /// its `src` once the phone holds a grant for its `data-link`.
    fn image_thumb(&mut self, image: &Image) -> String {
        match image {
            Image::File(path) => self.path_thumb(path),
            Image::Pasted => IMAGE_TILE.to_owned(),
        }
    }

    fn path_thumb(&mut self, path: &Path) -> String {
        let name = escape(&file_name(path));
        match self.file_target(path) {
            Some(Target::Worktree { path, .. }) => format!(
                "<button class=thumb data-name='{name}' data-href='{}'><img src='{}' alt=''></button>",
                escape(&self.route("file", &path, None)),
                escape(&self.file_src(&path))
            ),
            Some(Target::Outside { link }) => format!(
                "<button class=thumb data-link={link} data-name='{name}'><img alt=''></button>"
            ),
            _ => IMAGE_TILE.to_owned(),
        }
    }

    /// The phone's route to a path of the worktree (specs/remote.md §7.3).
    fn route(&self, view: &str, path: &str, line: Option<u32>) -> String {
        let line = line.map(|n| format!("?line={n}")).unwrap_or_default();
        format!(
            "#/pane/{}/{view}/{}{line}",
            self.scope.pane,
            utf8_percent_encode(path, PATH_IN_URL)
        )
    }

    fn file_src(&self, path: &str) -> String {
        format!(
            "/file?pane={}&path={}",
            self.scope.pane,
            utf8_percent_encode(path, PATH_IN_URL)
        )
    }
}

/// The `style` the phone styles a button by.
pub fn button_style(style: ButtonStyle) -> &'static str {
    match style {
        ButtonStyle::Primary => "primary",
        ButtonStyle::Broader => "broader",
        ButtonStyle::Danger => "danger",
        ButtonStyle::Minor => "minor",
    }
}

/// Text made inert in HTML, inside an element or a quoted attribute.
fn escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '\'' => escaped.push_str("&#39;"),
            '"' => escaped.push_str("&quot;"),
            _ => escaped.push(c),
        }
    }
    escaped
}

fn questions_card(questions: &[Question], status: ToolStatus) -> String {
    let body: String = questions.iter().map(answered_question).collect();
    let footer = status.questions_footer();
    format!(
        "<div class=card>{body}<div class='cardfoot {}'>{footer}</div></div>",
        status_class(status)
    )
}

/// Each option as a pill the phone sends as a message.
fn choices(options: &[String]) -> String {
    let pills: String = options
        .iter()
        .map(|option| {
            let option = escape(option);
            format!("<button class='pill choice' data-send='{option}'>{option}</button>")
        })
        .collect();
    format!("<div class=choices>{pills}</div>")
}

/// Its options as pills, the chosen ones marked; a typed answer as a pill of its own.
fn answered_question(question: &Question) -> String {
    let mut pills: String = question
        .options
        .iter()
        .map(|option| {
            let class = if question.is_chosen(option) {
                "pill chosen"
            } else {
                "pill"
            };
            format!("<span class='{class}'>{}</span>", escape(option))
        })
        .collect();
    if let Some(answer) = question.free_answer() {
        pills.push_str(&format!(
            "<span class='pill chosen'>{}</span>",
            escape(answer)
        ));
    }
    format!(
        "<div class=chip>{}</div><div class=qtext>{}</div><div class=pills>{pills}</div>",
        escape(&question.header),
        escape(&question.text)
    )
}

fn thumbs_html(thumbs: &[String], class: &str) -> String {
    if thumbs.is_empty() {
        return String::new();
    }
    format!("<div class='thumbs{class}'>{}</div>", thumbs.concat())
}

fn open_tag(tag: &Tag) -> &'static str {
    match tag {
        Tag::Paragraph | Tag::HtmlBlock => "<p>",
        Tag::Heading { level, .. } => match level {
            HeadingLevel::H1 => "<h1>",
            HeadingLevel::H2 => "<h2>",
            HeadingLevel::H3 => "<h3>",
            _ => "<h4>",
        },
        Tag::Table(_) => "<div class=table><table>",
        Tag::TableRow => "<tr>",
        Tag::Strikethrough => "<del>",
        Tag::List(Some(_)) => "<ol>",
        Tag::List(None) => "<ul>",
        Tag::Item => "<li>",
        Tag::Emphasis => "<em>",
        Tag::Strong => "<strong>",
        Tag::BlockQuote(_) => "<blockquote>",
        _ => "",
    }
}

fn close_tag(tag: TagEnd) -> &'static str {
    match tag {
        TagEnd::Paragraph | TagEnd::HtmlBlock => "</p>",
        TagEnd::Heading(level) => match level {
            HeadingLevel::H1 => "</h1>",
            HeadingLevel::H2 => "</h2>",
            HeadingLevel::H3 => "</h3>",
            _ => "</h4>",
        },
        TagEnd::Table => "</tbody></table></div>",
        TagEnd::TableRow => "</tr>",
        TagEnd::Strikethrough => "</del>",
        TagEnd::List(true) => "</ol>",
        TagEnd::List(false) => "</ul>",
        TagEnd::Item => "</li>",
        TagEnd::Emphasis => "</em>",
        TagEnd::Strong => "</strong>",
        TagEnd::BlockQuote(_) => "</blockquote>",
        _ => "",
    }
}

fn monitor_event_row(event: &str) -> String {
    format!(
        "<div class=tool><div class=sum><span class=mark>•</span><span class=tname>{MONITOR_EVENT}</span><span class=subj>{}</span></div></div>",
        escape(event)
    )
}

fn status_class(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Pending => "pending",
        ToolStatus::Done => "ok",
        ToolStatus::Error => "failed",
        ToolStatus::Declined | ToolStatus::Interrupted | ToolStatus::NotRun => "rejected",
    }
}

fn mark(status: ToolStatus) -> &'static str {
    match status {
        ToolStatus::Pending => "◌",
        ToolStatus::Done => "✓",
        ToolStatus::Error => "✗",
        ToolStatus::Declined | ToolStatus::Interrupted | ToolStatus::NotRun => "⊘",
    }
}

fn is_web(token: &str) -> bool {
    ["https://", "http://"].iter().any(|scheme| {
        token
            .strip_prefix(scheme)
            .is_some_and(|rest| !rest.is_empty())
    })
}

/// An image the phone shows as a thumbnail, by its extension.
pub fn is_image(path: &Path) -> bool {
    path.extension()
        .map(|ext| ext.to_string_lossy().to_lowercase())
        .is_some_and(|ext| IMAGE_EXTENSIONS.contains(&ext.as_str()))
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conversation::entry::{BackgroundRun, Subagent};
    use crate::conversation::wait::{Asker, Wait};

    const PANE: u64 = 7;

    /// A worktree with a source file, a folder, an image and a `.git`; beside it a
    /// folder with a report and a shot.
    struct Disk {
        root: tempfile::TempDir,
    }

    impl Disk {
        fn new() -> Self {
            let root = tempfile::tempdir().unwrap();
            for file in [
                "worktree/src/a.rs",
                "worktree/shots/home.png",
                "worktree/.git/config",
                "outside/report.pdf",
                "outside/shot.png",
            ] {
                let path = root.path().join(file);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, "").unwrap();
            }
            Self { root }
        }

        fn path(&self, relative: &str) -> PathBuf {
            self.root.path().join(relative)
        }

        fn renderer(&self) -> Renderer {
            self.renderer_in("worktree")
        }

        fn renderer_in(&self, cwd: &str) -> Renderer {
            Renderer::new(Scope {
                pane: PANE,
                worktree: self.path("worktree"),
                cwd: self.path(cwd),
                home: self.path("home"),
            })
        }
    }

    fn assistant(renderer: &mut Renderer, text: &str) -> String {
        renderer.entry(&Entry::Assistant(text.to_owned())).html
    }

    fn user_images(images: Vec<Image>) -> Entry {
        Entry::User {
            text: String::new(),
            images,
        }
    }

    fn tool(name: &str, status: ToolStatus) -> ToolCall {
        ToolCall {
            lines: None,
            name: name.into(),
            subject: Some(Subject::Prose("Run the tests".into())),
            detail: Some("cargo test <all>".into()),
            status,
            image: None,
            subagent: None,
            background: None,
        }
    }

    fn question(text: &str, multi_select: bool, answer: Option<&str>) -> Question {
        Question {
            header: "Color".into(),
            text: text.into(),
            options: vec!["Red".into(), "Blue".into()],
            multi_select,
            answer: answer.map(str::to_owned),
        }
    }

    #[test]
    fn headings_keep_their_level() {
        let disk = Disk::new();

        let html = assistant(
            &mut disk.renderer(),
            "# One\n\n## Two\n\n### Three\n\n#### Four",
        );

        assert!(
            html.contains("<h1>One</h1><h2>Two</h2><h3>Three</h3><h4>Four</h4>"),
            "{html}"
        );
    }

    #[test]
    fn a_table_renders_with_its_header_row() {
        let disk = Disk::new();

        let html = assistant(
            &mut disk.renderer(),
            "| Name | Size |\n|------|-----:|\n| a<b | ~~1~~ |",
        );

        assert!(
            html.contains("<div class=table><table><thead><tr><th>Name</th><th>Size</th></tr></thead><tbody><tr><td>a&lt;b</td><td><del>1</del></td></tr></tbody></table></div>"),
            "{html}"
        );
    }

    #[test]
    fn a_script_and_raw_html_render_as_text() {
        let disk = Disk::new();

        let html = assistant(
            &mut disk.renderer(),
            "<script>alert(1)</script>\n\nHi <b onclick=\"x()\">there</b>",
        );

        assert!(!html.contains("<script") && !html.contains("<b "), "{html}");
        assert!(
            html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"),
            "{html}"
        );
        assert!(html.contains("&lt;b onclick=&quot;x()&quot;&gt;"), "{html}");
    }

    #[test]
    fn a_link_neither_web_nor_local_keeps_only_its_text() {
        let disk = Disk::new();

        let html = assistant(
            &mut disk.renderer(),
            "[click](javascript:alert(1)) and [page](data:text/html,x)",
        );

        assert!(!html.contains("<a"), "{html}");
        assert!(html.contains("click and page"), "{html}");
    }

    #[test]
    fn a_quote_in_a_url_cannot_leave_its_attribute() {
        let disk = Disk::new();

        let html = assistant(
            &mut disk.renderer(),
            "[x](https://e.com/'onmouseover='alert(1))",
        );

        assert!(
            html.contains("href='https://e.com/&#39;onmouseover=&#39;alert(1)'"),
            "{html}"
        );
    }

    #[test]
    fn a_url_opens_in_a_new_tab() {
        let disk = Disk::new();

        let html = assistant(&mut disk.renderer(), "See https://example.com/x.");

        assert!(
            html.contains("<a class='link web' href='https://example.com/x' target=_blank rel=noopener>https://example.com/x</a>."),
            "{html}"
        );
    }

    #[test]
    fn a_file_inside_the_worktree_opens_the_viewer_at_its_line() {
        let disk = Disk::new();

        let html = assistant(&mut disk.renderer(), "Fixed (src/a.rs:12).");

        assert!(
            html.contains(
                "(<a class='link file' href='#/pane/7/file/src/a.rs?line=12'>src/a.rs:12</a>)."
            ),
            "{html}"
        );
    }

    #[test]
    fn a_folder_inside_the_worktree_opens_the_files_view() {
        let disk = Disk::new();

        let html = assistant(&mut disk.renderer(), "Look in `src/`");

        assert!(
            html.contains("<a class='link dir' href='#/pane/7/files/src'><code>src/</code></a>"),
            "{html}"
        );
    }

    #[test]
    fn a_relative_path_resolves_from_the_session_cwd_not_the_worktree() {
        let disk = Disk::new();

        let html = assistant(&mut disk.renderer_in("worktree/src"), "See a.rs");

        assert!(html.contains("href='#/pane/7/file/src/a.rs'"), "{html}");
    }

    #[test]
    fn a_file_outside_the_worktree_is_a_numbered_link_without_href() {
        let disk = Disk::new();
        let mut renderer = disk.renderer();
        let report = disk.path("outside/report.pdf");

        let html = assistant(&mut renderer, &format!("Wrote {}", report.display()));

        assert!(html.contains("<a class='link file' data-link=0>"), "{html}");
        assert_eq!(
            renderer.outside_link(0),
            Some(&TappedLink {
                target: Tapped::Elsewhere(report.canonicalize().unwrap()),
                line: None
            })
        );
    }

    #[test]
    fn the_same_outside_file_keeps_its_number() {
        let disk = Disk::new();
        let mut renderer = disk.renderer();
        let report = disk.path("outside/report.pdf").display().to_string();

        assistant(
            &mut renderer,
            &format!("{report} {}", disk.path("outside/shot.png").display()),
        );
        let again = assistant(&mut renderer, &format!("`{report}`"));

        assert!(again.contains("data-link=0"), "{again}");
    }

    #[test]
    fn a_missing_path_git_and_a_folder_outside_stay_text() {
        let disk = Disk::new();

        let html = assistant(
            &mut disk.renderer(),
            &format!("missing.rs .git/config {}", disk.path("outside").display()),
        );

        assert!(!html.contains("<a"), "{html}");
    }

    #[test]
    fn a_code_block_gets_a_copy_button_over_its_escaped_code() {
        let disk = Disk::new();

        let html = assistant(&mut disk.renderer(), "```html\n<div>src/a.rs</div>\n```");

        assert!(
            html.contains("<div class=codeblock><button class=copy>Copy</button><pre><code>&lt;div&gt;src/a.rs&lt;/div&gt;\n</code></pre></div>"),
            "{html}"
        );
    }

    #[test]
    fn an_attached_image_in_the_worktree_is_served_by_its_path() {
        let disk = Disk::new();
        let image = Image::File(disk.path("worktree/shots/home.png"));

        let html = disk.renderer().entry(&user_images(vec![image])).html;

        assert!(
            html.contains("<button class=thumb data-name='home.png' data-href='#/pane/7/file/shots/home.png'><img src='/file?pane=7&amp;path=shots/home.png' alt=''></button>"),
            "{html}"
        );
    }

    #[test]
    fn an_image_pasted_without_a_path_is_a_placeholder_tile() {
        let disk = Disk::new();

        let html = disk
            .renderer()
            .entry(&user_images(vec![Image::Pasted]))
            .html;

        assert!(html.contains(IMAGE_TILE), "{html}");
    }

    #[test]
    fn an_image_read_outside_the_worktree_shows_by_its_link() {
        let disk = Disk::new();
        let mut read = tool("Read", ToolStatus::Done);
        read.image = Some(Image::File(disk.path("outside/shot.png")));

        let html = disk.renderer().entry(&Entry::Tool(read)).html;

        assert!(
            html.contains("<div class='thumbs small'><button class=thumb data-link=0 data-name='shot.png'><img alt=''></button></div>"),
            "{html}"
        );
    }

    #[test]
    fn an_image_path_in_claudes_text_shows_below_the_message() {
        let disk = Disk::new();

        let html = assistant(&mut disk.renderer(), "Captured shots/home.png");

        assert!(
            html.ends_with("<div class='thumbs'><button class=thumb data-name='home.png' data-href='#/pane/7/file/shots/home.png'><img src='/file?pane=7&amp;path=shots/home.png' alt=''></button></div></div>"),
            "{html}"
        );
    }

    #[test]
    fn a_declined_command_row_keeps_its_command_and_says_declined() {
        let disk = Disk::new();

        let html = disk
            .renderer()
            .entry(&Entry::Tool(tool("Bash", ToolStatus::Declined)))
            .html;

        assert_eq!(
            html,
            "<div class='tool rejected'><details><summary class=sum><span class=mark>⊘</span><span class=tname>Bash</span><span class=subj>Run the tests</span><em class=declined>declined</em></summary><pre>cargo test &lt;all&gt;</pre></details></div>"
        );
    }

    #[test]
    fn a_background_agent_shows_its_tag_its_count_and_its_latest_call_then_its_end() {
        let disk = Disk::new();
        let mut agent = tool("Agent", ToolStatus::Done);
        agent.detail = None;
        agent.subagent = Some(Subagent {
            calls: 9,
            latest: Some("Read <a.rs>".into()),
        });
        agent.background = Some(BackgroundRun {
            opened_at: std::time::SystemTime::UNIX_EPOCH,
            running: true,
        });
        let end = Entry::Background(TaskEnd {
            subject: agent.subject.clone(),
            status: "failed".into(),
        });

        let running = disk.renderer().entry(&Entry::Tool(agent)).html;
        let ended = disk.renderer().entry(&end);

        assert_eq!(
            running,
            "<div class='tool background at-work'><div class=sum><span class=mark>◌</span><span class=tname>Agent</span><span class=subj>Run the tests</span><em class=bgtag>background</em><span class=count>9 actions</span></div><div class=last>Read &lt;a.rs&gt;</div></div>"
        );
        assert_eq!(ended.kind, "tool", "grouped with the calls");
        assert_eq!(
            ended.html,
            "<div class='tool failed'><div class=sum><span class=mark>✗</span><span class=tname>Background</span><span class=subj>Run the tests</span><em class=bgtag>failed</em></div></div>"
        );
    }

    #[test]
    fn a_monitor_event_is_a_neutral_row_grouped_with_the_calls() {
        let disk = Disk::new();

        let event = disk
            .renderer()
            .entry(&Entry::MonitorEvent("rows=1 <ERR>".to_owned()));

        assert_eq!(event.kind, "tool");
        assert_eq!(
            event.html,
            "<div class=tool><div class=sum><span class=mark>•</span><span class=tname>Monitor</span><span class=subj>rows=1 &lt;ERR&gt;</span></div></div>"
        );
    }

    #[test]
    fn an_mcp_tool_reads_as_its_server_and_tool() {
        let disk = Disk::new();

        let html = disk
            .renderer()
            .entry(&Entry::Tool(tool(
                "mcp__chrome__navigate",
                ToolStatus::Done,
            )))
            .html;

        assert!(
            html.contains("<span class=tname>chrome · navigate</span>"),
            "{html}"
        );
    }

    #[test]
    fn an_answer_marks_its_options_and_a_typed_one_shows_as_its_own() {
        let disk = Disk::new();
        let entry = Entry::Questions {
            questions: vec![
                question("Which?", true, Some("Red, Blue")),
                question("Other?", false, Some("Green")),
            ],
            status: ToolStatus::Done,
        };

        let html = disk.renderer().entry(&entry).html;

        assert_eq!(
            html.matches("<span class='pill chosen'>").count(),
            3,
            "{html}"
        );
        assert!(
            html.contains("<span class='pill chosen'>Green</span>"),
            "{html}"
        );
    }

    #[test]
    fn each_entry_names_its_kind() {
        let disk = Disk::new();
        let mut renderer = disk.renderer();
        let entries = [
            Entry::User {
                text: "hi".into(),
                images: Vec::new(),
            },
            Entry::Assistant("hello".into()),
            Entry::Tool(tool("Bash", ToolStatus::Pending)),
            Entry::Questions {
                questions: Vec::new(),
                status: ToolStatus::Declined,
            },
            Entry::Plan {
                markdown: "# Plan".into(),
                status: ToolStatus::Done,
            },
            Entry::Compacted,
            Entry::EarlierInTerminal,
            Entry::Choices(vec!["Bash".into()]),
            Entry::CommandFailed("opencode did not stop: <offline>".into()),
        ];

        let kinds: Vec<&str> = entries
            .iter()
            .map(|entry| renderer.entry(entry).kind)
            .collect();

        assert_eq!(
            kinds,
            [
                "user",
                "assistant",
                "tool",
                "questions",
                "plan",
                "compacted",
                "earlier",
                "choices",
                "command-failed"
            ]
        );
        let said = renderer.entry(entries.last().unwrap()).html;
        assert_eq!(
            said,
            "<div class=sep>opencode did not stop: &lt;offline&gt;</div>"
        );
    }

    #[test]
    fn an_agent_s_options_are_pills_the_phone_sends() {
        let disk = Disk::new();
        let mut renderer = disk.renderer();

        let html = renderer
            .entry(&Entry::Choices(vec!["Python".into(), "<Bash>".into()]))
            .html;

        assert_eq!(
            html,
            "<div class=choices><button class='pill choice' data-send='Python'>Python</button>\
             <button class='pill choice' data-send='&lt;Bash&gt;'>&lt;Bash&gt;</button></div>"
        );
    }

    #[test]
    fn a_shell_command_shows_as_the_user_s_code_untouched() {
        let disk = Disk::new();
        let mut renderer = disk.renderer();
        let quoted = renderer.entry(&Entry::Shell("echo `<b>hi</b>`".into()));
        let multiline = renderer.entry(&Entry::Shell("echo a\n\n# done\n```".into()));

        assert_eq!(quoted.kind, "user");
        assert!(
            quoted
                .html
                .contains("<pre><code>! echo `&lt;b&gt;hi&lt;/b&gt;`\n</code></pre>"),
            "{}",
            quoted.html
        );
        assert!(
            multiline
                .html
                .contains("<pre><code>! echo a\n\n# done\n```\n</code></pre>"),
            "{}",
            multiline.html
        );
    }

    fn wait(tool_name: &str, tool_input: serde_json::Value) -> Wait {
        Wait {
            request: 1,
            tool_name: tool_name.into(),
            tool_input,
            asker: Asker::Claude {
                suggestions: Vec::new(),
                agent_id: None,
            },
            tool_use_id: None,
        }
    }

    #[test]
    fn a_permission_head_asks_for_the_tool_over_its_context_card() {
        let disk = Disk::new();
        let call = tool("Bash", ToolStatus::Pending);

        let head = disk
            .renderer()
            .wait_head(&wait("Bash", serde_json::Value::Null), Some(&call));

        assert_eq!(
            head,
            "<p class=ask>Allow Bash?</p><div class=ctx><div class=ctxhead><span class=tname>Bash</span><span class=subj>Run the tests</span></div><pre>cargo test &lt;all&gt;</pre></div>"
        );
    }

    #[test]
    fn a_plan_head_renders_the_plan_escaped() {
        let disk = Disk::new();
        let plan = wait("ExitPlanMode", serde_json::json!({"plan": "# Ship <it>"}));

        let head = disk.renderer().wait_head(&plan, None);

        assert!(head.contains("<h1>Ship &lt;it&gt;</h1>"), "{head}");
    }
}
