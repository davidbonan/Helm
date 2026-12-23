use std::time::Duration;

use super::*;

const THEME: &str = "OneHalfDark";

fn color_of(lines: &[LineSpans], line: usize, token: &str) -> egui::Color32 {
    lines[line]
        .iter()
        .find(|span| span.text.contains(token))
        .unwrap_or_else(|| panic!("no span holds {token:?} in {:?}", lines[line]))
        .color
}

fn line_texts(lines: &[LineSpans]) -> Vec<String> {
    lines
        .iter()
        .map(|spans| spans.iter().map(|span| span.text.as_str()).collect())
        .collect()
}

#[test]
fn every_grammar_compiles_its_queries() {
    for grammar in language::all() {
        assert!(
            grammar.config().is_some(),
            "{}: a query does not compile against its grammar",
            grammar.name()
        );
    }
}

#[test]
fn every_preset_syntax_theme_resolves_in_the_two_face_set() {
    for preset in &crate::theme::PRESETS {
        assert!(
            colors::themes().themes.contains_key(preset.palette.syntax),
            "{}: syntect theme \"{}\" missing from the two-face set",
            preset.name,
            preset.palette.syntax
        );
    }
}

#[test]
fn comments_read_on_the_canvas_of_every_preset() {
    for preset in &crate::theme::PRESETS {
        let palette = &preset.palette;
        let lines = highlight_text("a.rs", palette.syntax, "// why").expect("Rust is supported");
        for span in &lines[0] {
            let ratio = crate::theme::contrast(span.color, palette.bg_canvas);
            assert!(ratio >= 3.0, "{}: comment at {ratio:.2}:1", preset.name);
        }
    }
}

#[test]
fn spans_rebuild_every_line_exactly() {
    let samples = [
        (
            "a.rs",
            "/* multi\n   line */ fn é() {\n    println!(\"{}\\n\", 'ü');\r\n}\n",
        ),
        (
            "a.tsx",
            "const a = <div className=\"x\">{`t\n${b}`}</div>;\n\n",
        ),
        ("a.md", "# Title\n\n```rust\nlet x = 1;\n```\n*em* `code`"),
        (
            "a.html",
            "<script>\nlet a = 1;\n</script>\n<style>p { color: red }</style>",
        ),
        ("Dockerfile", "# comment\nRUN echo hi\n"),
    ];
    for (path, text) in samples {
        let lines = highlight_text(path, THEME, text).expect("known syntax");
        let expected: Vec<&str> = text.split('\n').collect();
        assert_eq!(line_texts(&lines), expected, "{path}");
    }
}

#[test]
fn rust_colors_what_its_tree_knows() {
    let lines = highlight_text(
        "src/lib.rs",
        THEME,
        "fn run(items: Vec<u8>) {\n    println!(\"{}\", items.len());\n}",
    )
    .unwrap();
    let text = text_color(THEME);
    let keyword = color_of(&lines, 0, "fn");
    let function = color_of(&lines, 0, "run");
    let parameter = color_of(&lines, 0, "items");
    let ty = color_of(&lines, 0, "Vec");
    let string = color_of(&lines, 1, "\"{}\"");
    for (name, color) in [
        ("keyword", keyword),
        ("function", function),
        ("parameter", parameter),
        ("type", ty),
        ("string", string),
    ] {
        assert_ne!(color, text, "{name} is left plain");
    }
    assert_ne!(keyword, function);
    assert_ne!(ty, function);
    assert_eq!(
        color_of(&lines, 1, "println!"),
        function,
        "a macro reads as a call"
    );
    assert_eq!(
        color_of(&lines, 1, "len"),
        function,
        "a method call reads as a call"
    );
}

#[test]
fn a_call_reads_as_a_call_in_every_language() {
    let samples = [
        ("a.rs", "fn f() { run(); }"),
        ("a.go", "func f() { run() }"),
        ("a.py", "def f():\n    run()"),
        ("a.js", "function f() { run(); }"),
        ("a.ts", "function f(): void { run(); }"),
        ("a.c", "void f() { run(); }"),
        ("a.java", "class A { void f() { run(); } }"),
        ("a.rb", "def f\n  run()\nend"),
    ];
    for (path, text) in samples {
        let lines = highlight_text(path, THEME, text).unwrap();
        let line = lines.len() - 1 - usize::from(path.ends_with(".rb"));
        assert_ne!(
            color_of(&lines, line, "run"),
            text_color(THEME),
            "{path}: the call is left plain"
        );
    }
}

#[test]
fn a_fenced_block_is_highlighted_in_its_language() {
    let markdown =
        highlight_text("README.md", THEME, "Text\n\n```rust\nfn main() {}\n```").unwrap();
    let rust = highlight_text("main.rs", THEME, "fn main() {}").unwrap();

    assert_eq!(color_of(&markdown, 3, "fn"), color_of(&rust, 0, "fn"));
    assert_eq!(color_of(&markdown, 3, "main"), color_of(&rust, 0, "main"));
    assert_eq!(
        color_of(&markdown, 3, "()"),
        text_color(THEME),
        "code no capture colors reads as text, not as the fence"
    );
}

#[test]
fn a_textmate_line_comment_ends_with_its_line() {
    let lines = highlight_text("query.sql", THEME, "-- comment\nSELECT 1").unwrap();

    assert_ne!(
        color_of(&lines, 1, "SELECT"),
        color_of(&lines, 0, "comment")
    );
}

#[test]
fn unknown_extension_has_no_syntax() {
    assert!(!has_syntax("notes.unknownsyntax"));
    assert!(highlight_text("notes.unknownsyntax", THEME, "plain").is_none());
}

#[test]
fn a_job_lands_its_texts_in_order_as_one_list() {
    let texts = ["fn a() {}\nlet b = 1;", "", "struct C;"];
    let mut job = HighlightJob::spawn(
        "lib.rs",
        THEME,
        texts.iter().map(|text| (*text).to_owned()).collect(),
        || {},
    )
    .unwrap();
    job.settle(Duration::MAX);

    assert!(job.is_finished());
    let expected: Vec<LineSpans> = texts
        .iter()
        .flat_map(|text| highlight_text("lib.rs", THEME, text).unwrap())
        .collect();
    assert_eq!(job.take_lines(), expected);
}

#[test]
fn a_dropped_job_stops_its_worker() {
    let (notified, notifications) = crossbeam_channel::unbounded();
    let big = "fn f() { let x = 1; }\n".repeat(200_000);
    let job = HighlightJob::spawn("lib.rs", THEME, vec![big], move || {
        let _ = notified.send(());
    })
    .unwrap();
    drop(job);

    let stopped =
        std::iter::from_fn(|| notifications.recv_timeout(Duration::from_secs(5)).ok()).count();
    assert!(
        stopped < 200_000 / 256,
        "the worker ran to the end: {stopped} batches"
    );
}
