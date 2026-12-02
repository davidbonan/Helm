//! Business E2E for the phone's chat (specs/conversation.md §10): the phone server
//! on the loopback, a fake `claude` drawing a permission menu in its PTY and
//! logging its input, its session's transcript written as Claude Code writes it.

use std::io::Write;
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use helm::agent_watch::probe;
use portable_pty::CommandBuilder;
use serde_json::{json, Value};
use tungstenite::{Message, WebSocket};

use crate::agent_watch_e2e::{claude_files, compile_agent, wait_until};
use crate::remote_e2e::{body_of, columns, wait_for, wait_for_each, wait_for_within, Fixture};

/// A permission menu redrawn at each arrow key; with `swap` as its second argument
/// the first `↓` draws another question. Every byte read is appended to `argv[1]`.
const PERMISSION_AGENT: &str = r#"#include <fcntl.h>
#include <stdio.h>
#include <string.h>
#include <termios.h>
#include <unistd.h>
static const char *OPTIONS[] = {"Yes", "Yes, and don't ask again for echo commands", "No"};
static void draw(int cursor, int swapped) {
  char frame[2048];
  int n = snprintf(frame, sizeof frame,
    "\033[H\033[2J Bash command\r\n\r\n   echo hi > out.txt\r\n\r\n %s\r\n",
    swapped ? "Do you want to make this edit?" : "Do you want to proceed?");
  for (int i = 0; i < 3; i++)
    n += snprintf(frame + n, sizeof frame - n, " %s %d. %s\r\n",
      i == cursor ? "\xe2\x9d\xaf" : " ", i + 1, OPTIONS[i]);
  n += snprintf(frame + n, sizeof frame - n, "\r\n Esc to cancel\r\n");
  write(1, frame, n);
}
int main(int argc, char **argv) {
  struct termios raw;
  tcgetattr(0, &raw);
  cfmakeraw(&raw);
  tcsetattr(0, TCSANOW, &raw);
  int swap = argc > 2 && strcmp(argv[2], "swap") == 0, cursor = 0, swapped = 0;
  draw(cursor, swapped);
  char b[64];
  ssize_t n;
  while ((n = read(0, b, sizeof b)) > 0) {
    int log = open(argv[1], O_WRONLY | O_CREAT | O_APPEND, 0644);
    write(log, b, n);
    close(log);
    if (n == 3 && memcmp(b, "\033[B", 3) == 0 && cursor < 2) { cursor++; swapped = swap; }
    if (n == 3 && memcmp(b, "\033[A", 3) == 0 && cursor > 0) cursor--;
    draw(cursor, swapped);
  }
  return 0;
}
"#;

const PAUSED_AGENT: &str = "#include <unistd.h>\nint main(void){pause();return 0;}\n";

const INPUT_LOG: &str = "input.log";
const CLAUDE_CONFIG: &str = "claude-config";
const DOWN: &str = "\x1b[B";

fn user_message(text: &str) -> Value {
    json!({"type": "user", "message": {"role": "user", "content": text}})
}

fn assistant_text(text: &str) -> Value {
    json!({"type": "assistant", "message": {"role": "assistant", "content": [
        {"type": "text", "text": text}
    ]}})
}

/// The `Bash` call the fake's menu asks permission for, still pending.
fn pending_bash() -> Value {
    json!({"type": "assistant", "message": {"role": "assistant", "content": [
        {"type": "tool_use", "id": "toolu_1", "name": "Bash",
         "input": {"command": "echo hi > out.txt", "description": "Write hi into out.txt"}}
    ]}})
}

fn append(transcript: &Path, lines: &[Value]) {
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(transcript)
        .unwrap();
    for line in lines {
        writeln!(file, "{line}").unwrap();
    }
}

fn send(ws: &mut WebSocket<TcpStream>, message: Value) {
    ws.send(Message::text(message.to_string())).unwrap();
}

struct ChatFixture {
    fixture: Fixture,
    transcript: PathBuf,
    cookie: String,
}

impl ChatFixture {
    /// The fake `claude` with a steady menu, its session holding `lines`.
    fn new(lines: &[Value]) -> Self {
        Self::drawing("steady", Some(lines))
    }

    /// The fake `claude` whose session has no transcript yet: Claude Code writes it
    /// at the first message.
    fn before_first_message() -> Self {
        Self::drawing("steady", None)
    }

    /// `menu` is the fake's second argument: `swap` changes the menu at the first `↓`.
    fn drawing(menu: &str, transcript: Option<&[Value]>) -> Self {
        let fixture = Fixture::with_agent_command(|dir| {
            let mut cmd = CommandBuilder::new(compile_agent(dir, "claude", PERMISSION_AGENT));
            cmd.arg(dir.join(INPUT_LOG));
            cmd.arg(menu);
            cmd.env("CLAUDE_CONFIG_DIR", dir.join(CLAUDE_CONFIG));
            cmd
        });
        let mut pid = None;
        assert!(wait_until(|| {
            pid = fixture
                .agent
                .foreground_pgid()
                .and_then(probe::foreground_agent_pid)
                .map(|(pid, _)| pid);
            pid.is_some()
        }));
        let config = fixture.dir.path().join(CLAUDE_CONFIG);
        let session = claude_files(&config, pid.unwrap(), &fixture.worktree());
        match transcript {
            Some(lines) => append(&session.transcript, lines),
            None => std::fs::remove_file(&session.transcript).unwrap(),
        }
        let uid = fixture.agent.uid();
        assert!(
            wait_until(|| fixture.registry.session(uid).is_some()),
            "the watcher resolves the fake's session"
        );
        let cookie = fixture.pair();
        Self {
            fixture,
            transcript: session.transcript,
            cookie,
        }
    }

    fn id(&self) -> u64 {
        self.fixture.agent.uid().get()
    }

    /// A phone following the fake's conversation.
    fn follow(&self) -> WebSocket<TcpStream> {
        let mut ws = self.fixture.connect(&self.cookie);
        send(&mut ws, json!({"type": "chat", "id": self.id()}));
        ws
    }

    /// The prompt the phone is offered, once it has buttons.
    fn offered_prompt(&self, ws: &mut WebSocket<TcpStream>) -> Value {
        let message = wait_for(ws, "chat_prompt", |m| m["prompt"]["kind"] == "permission")
            .expect("the menu and the pending call agree");
        message["prompt"].clone()
    }

    /// What the fake read from its PTY.
    fn typed(&self) -> String {
        std::fs::read_to_string(self.fixture.dir.path().join(INPUT_LOG)).unwrap_or_default()
    }

    fn close(self) {
        self.fixture.close();
    }
}

#[test]
fn following_a_chat_sends_its_meta_and_entries_then_the_appended_ones() {
    let chat = ChatFixture::new(&[user_message("Say hi"), assistant_text("Hi!")]);
    let mut ws = chat.follow();

    let [meta, first] = wait_for_each(
        &mut ws,
        [
            ("chat_meta", &|m: &Value| m["tier"] == "chat"),
            ("chat_entries", &|_: &Value| true),
        ],
    );
    append(&chat.transcript, &[pending_bash()]);
    let appended = wait_for(&mut ws, "chat_entries", |_| true);

    chat.close();
    let meta = meta.expect("the chat is available");
    assert!(meta["commands"]
        .as_array()
        .unwrap()
        .iter()
        .any(|command| command["name"] == "clear"));
    let first = first.expect("the entries so far");
    assert_eq!(first["total"], 2);
    assert_eq!(first["entries"][0]["kind"], "user");
    assert_eq!(first["entries"][1]["kind"], "assistant");
    let appended = appended.expect("the appended line becomes an entry");
    assert_eq!(appended["entries"][0]["index"], 2);
    assert_eq!(appended["entries"][0]["kind"], "tool");
}

#[test]
fn a_session_before_its_first_message_offers_the_chat_then_reads_its_transcript() {
    let chat = ChatFixture::before_first_message();
    let mut ws = chat.follow();

    let meta = wait_for(&mut ws, "chat_meta", |_| true);
    std::fs::write(&chat.transcript, "").unwrap();
    append(&chat.transcript, &[user_message("Say hi")]);
    let first = wait_for(&mut ws, "chat_entries", |m| m["total"] == 1);

    chat.close();
    assert_eq!(meta.expect("the phone learns the tier")["tier"], "chat");
    let first = first.expect("the first message once Claude writes it");
    assert_eq!(first["entries"][0]["kind"], "user");
}

#[test]
fn a_chat_gives_the_mac_its_size_back_and_typing_does_not_claim_it() {
    let chat = ChatFixture::new(&[user_message("Say hi")]);
    let mut ws = chat.fixture.connect(&chat.cookie);
    send(
        &mut ws,
        json!({"type": "watch", "id": chat.id(), "rows": 30, "cols": 50}),
    );
    let watched = wait_for(&mut ws, "screen", |m| m["cols"] == 50);

    send(&mut ws, json!({"type": "chat", "id": chat.id()}));
    wait_for(&mut ws, "chat_meta", |_| true);
    send(
        &mut ws,
        json!({"type": "key", "id": chat.id(), "key": "escape"}),
    );
    let typed = wait_until(|| chat.typed() == "\x1b");
    let cols = columns(&chat.fixture.agent);

    chat.close();
    assert!(watched.is_some(), "the watch claimed the phone's size");
    assert!(typed, "a key reaches the followed pane");
    assert_eq!(cols, 80, "the chat never claims the phone's size");
}

#[test]
fn a_permission_is_offered_and_chosen_in_a_closed_loop() {
    let chat = ChatFixture::new(&[user_message("Write hi"), pending_bash()]);
    let mut ws = chat.follow();

    let prompt = chat.offered_prompt(&mut ws);
    send(
        &mut ws,
        json!({"type": "choose", "id": chat.id(), "menu": prompt["menu"], "option": 1}),
    );
    let answered = wait_until(|| chat.typed() == format!("{DOWN}\r"));
    let typed = chat.typed();

    chat.close();
    let labels: Vec<&str> = prompt["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|option| option["label"].as_str().unwrap())
        .collect();
    assert_eq!(
        labels,
        ["Yes", "Yes, and don't ask again for echo commands", "No"]
    );
    assert_eq!(prompt["options"][0]["style"], "primary");
    assert_eq!(prompt["options"][2]["style"], "danger");
    assert!(answered, "one ↓ then Enter, got {typed:?}");
}

#[test]
fn a_menu_changed_mid_answer_stops_the_loop_and_types_nothing_more() {
    let chat = ChatFixture::drawing("swap", Some(&[user_message("Write hi"), pending_bash()]));
    let mut ws = chat.follow();

    let prompt = chat.offered_prompt(&mut ws);
    send(
        &mut ws,
        json!({"type": "choose", "id": chat.id(), "menu": prompt["menu"], "option": 2}),
    );
    let [failed, lowered] = wait_for_each(
        &mut ws,
        [
            ("choose_failed", &|_: &Value| true),
            ("chat_meta", &|m: &Value| m["tier"] == "menus_in_terminal"),
        ],
    );
    std::thread::sleep(Duration::from_millis(300));
    let typed = chat.typed();

    chat.close();
    assert_eq!(
        failed.expect("the loop stops")["reason"],
        "the menu changed"
    );
    assert!(lowered.is_some(), "the session's menus go to the terminal");
    assert_eq!(typed, DOWN, "nothing typed after the menu changed");
}

#[test]
fn a_tier_lowered_by_a_failed_answer_holds_for_the_next_follow() {
    let chat = ChatFixture::drawing("swap", Some(&[user_message("Write hi"), pending_bash()]));
    let mut ws = chat.follow();
    let prompt = chat.offered_prompt(&mut ws);
    send(
        &mut ws,
        json!({"type": "choose", "id": chat.id(), "menu": prompt["menu"], "option": 2}),
    );
    let [failed, lowered] = wait_for_each(
        &mut ws,
        [
            ("choose_failed", &|_: &Value| true),
            ("chat_meta", &|m: &Value| m["tier"] == "menus_in_terminal"),
        ],
    );
    assert!(failed.is_some() && lowered.is_some(), "the tier went down");

    send(&mut ws, json!({"type": "chat", "id": chat.id()}));
    let meta = wait_for(&mut ws, "chat_meta", |_| true);

    chat.close();
    assert_eq!(meta.expect("the tier")["tier"], "menus_in_terminal");
}

#[test]
fn a_chat_link_outside_the_worktree_opens_by_a_grant() {
    let dir = tempfile::tempdir().unwrap();
    let secret = dir.path().canonicalize().unwrap().join("secret.txt");
    let shot = dir.path().canonicalize().unwrap().join("shot.png");
    std::fs::write(&secret, "outside").unwrap();
    std::fs::write(&shot, "PNGDATA").unwrap();
    let text = format!("See {} and {}", secret.display(), shot.display());
    let chat = ChatFixture::new(&[user_message("Where?"), assistant_text(&text)]);
    let mut ws = chat.follow();
    let entries = wait_for(&mut ws, "chat_entries", |_| true).expect("the entries");

    send(
        &mut ws,
        json!({"type": "open_chat_link", "id": chat.id(), "link": 0}),
    );
    let link = wait_for(&mut ws, "link", |_| true);
    send(
        &mut ws,
        json!({"type": "chat_thumb", "id": chat.id(), "link": 0}),
    );
    let not_an_image = wait_for_within(&mut ws, Duration::from_millis(500), "chat_thumb", |_| true);
    send(
        &mut ws,
        json!({"type": "chat_thumb", "id": chat.id(), "link": 1}),
    );
    let thumb = wait_for(&mut ws, "chat_thumb", |_| true);
    let cookie = format!("Cookie: {}\r\n", chat.cookie);
    let served = |grant: &Value| {
        let query = format!("/file?pane={}&grant={}", chat.id(), grant.as_str().unwrap());
        chat.fixture.get_with(&query, &cookie)
    };
    let link = link.expect("a link outside the worktree opens");
    let file = served(&link["grant"]);
    let thumb = thumb.expect("an image thumbnail gets its grant");
    let image = served(&thumb["grant"]);

    chat.close();
    let html = entries["entries"][1]["html"].as_str().unwrap();
    assert!(html.contains("data-link=0"), "{html}");
    assert_eq!(link["name"], "secret.txt");
    assert_eq!(link.get("path"), None, "no path outside the worktree");
    assert!(file.starts_with("HTTP/1.1 200"), "{file}");
    assert_eq!(body_of(&file), "outside");
    assert_eq!(not_an_image, None, "only images get a thumbnail grant");
    assert_eq!(thumb["link"], 1);
    assert_eq!(body_of(&image), "PNGDATA");
}

#[test]
fn another_agents_pane_is_terminal_only() {
    let fixture = Fixture::with_agent_command(|dir| {
        CommandBuilder::new(compile_agent(dir, "codex", PAUSED_AGENT))
    });
    assert!(wait_until(|| !fixture.registry.agents().is_empty()));
    let mut ws = fixture.connect(&fixture.pair());

    send(
        &mut ws,
        json!({"type": "chat", "id": fixture.agent.uid().get()}),
    );
    let meta = wait_for(&mut ws, "chat_meta", |_| true);

    fixture.close();
    let meta = meta.expect("the phone learns why");
    assert_eq!(
        (&meta["tier"], &meta["reason"]),
        (&json!("terminal_only"), &json!("not Claude Code"))
    );
}
