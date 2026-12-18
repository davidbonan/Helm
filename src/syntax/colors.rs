use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use syntect::highlighting::{Highlighter, Theme, ThemeSet};
use syntect::parsing::Scope;

/// The tree-sitter captures colored, each with the TextMate scopes that stand for it
/// in a theme, most specific first. A capture the queries use that is not listed
/// falls back to its longest listed prefix (`function.call` → `function`).
#[rustfmt::skip]
pub(super) const CAPTURES: &[(&str, &[&str])] = &[
    ("attribute", &["entity.other.attribute-name", "meta.attribute"]),
    ("boolean", &["constant.language.boolean", "constant.language"]),
    ("character", &["constant.character", "string"]),
    ("comment", &["comment"]),
    ("conditional", &["keyword.control.conditional", "keyword.control", "keyword"]),
    ("comment.documentation", &["comment.block.documentation", "comment"]),
    ("constant", &["variable.other.constant", "constant.other", "constant"]),
    ("constant.builtin", &["constant.language", "constant"]),
    ("constant.numeric", &["constant.numeric"]),
    ("delimiter", &["punctuation.separator", "punctuation"]),
    ("constructor", &["entity.name.function.constructor", "support.class", "entity.name.class", "entity.name.type"]),
    ("embedded", &[]),
    ("escape", &["constant.character.escape"]),
    ("field", &["variable.other.member", "variable.other.property", "support.type.property-name"]),
    ("function", &["entity.name.function", "support.function"]),
    ("function.builtin", &["support.function.builtin", "support.function", "entity.name.function"]),
    ("function.macro", &["entity.name.function.macro", "support.function.macro", "entity.name.function"]),
    ("function.method", &["entity.name.function.method", "entity.name.function"]),
    ("keyword", &["keyword.control", "keyword", "storage.type"]),
    ("keyword.operator", &["keyword.operator.word", "keyword.operator", "keyword"]),
    ("label", &["entity.name.label", "storage.modifier.lifetime", "entity.name.tag"]),
    ("method", &["entity.name.function.method", "entity.name.function"]),
    ("module", &["entity.name.namespace", "entity.name.module"]),
    ("namespace", &["entity.name.namespace", "entity.name.module"]),
    ("number", &["constant.numeric"]),
    ("operator", &["keyword.operator"]),
    ("parameter", &["variable.parameter"]),
    ("preproc", &["meta.preprocessor", "keyword.control.import", "keyword"]),
    ("property", &["variable.other.member", "variable.other.property", "support.type.property-name", "entity.other.attribute-name"]),
    ("punctuation", &["punctuation"]),
    ("punctuation.special", &["punctuation.definition.template-expression", "punctuation.section.embedded", "keyword.operator"]),
    ("repeat", &["keyword.control.loop", "keyword.control", "keyword"]),
    ("string", &["string.quoted", "string"]),
    ("string.escape", &["constant.character.escape"]),
    ("string.regex", &["string.regexp", "string"]),
    ("string.regexp", &["string.regexp", "string"]),
    ("string.special", &["string.regexp", "constant.other.symbol", "string"]),
    ("string.special.regex", &["string.regexp", "string"]),
    ("string.special.key", &["support.type.property-name", "entity.name.tag", "string"]),
    ("string.special.symbol", &["constant.other.symbol", "string"]),
    ("tag", &["entity.name.tag"]),
    ("tag.attribute", &["entity.other.attribute-name"]),
    ("text.emphasis", &["markup.italic"]),
    ("text.literal", &["markup.raw.inline", "markup.raw", "string"]),
    ("text.reference", &["markup.underline.link", "string.other.link"]),
    ("text.strong", &["markup.bold"]),
    ("text.title", &["markup.heading", "entity.name.section"]),
    ("text.uri", &["markup.underline.link", "string.other.link"]),
    ("type", &["entity.name.type", "support.type", "storage.type", "entity.name.class"]),
    ("type.builtin", &["entity.name.type", "support.type", "storage.type"]),
    ("variable", &[]),
    ("variable.builtin", &["variable.language"]),
    ("variable.member", &["variable.other.member", "variable.other.property", "support.type.property-name"]),
    ("variable.parameter", &["variable.parameter"]),
];

/// A syntect theme read for tree-sitter: the theme's text color, and each of
/// [`CAPTURES`]' colors, `None` where the theme has no rule for any of its scopes —
/// the enclosing capture's color shows through.
#[derive(Debug)]
pub(super) struct CaptureColors {
    pub(super) text: egui::Color32,
    pub(super) captures: Vec<Option<egui::Color32>>,
}

impl CaptureColors {
    pub(super) fn of(theme_name: &'static str) -> Arc<Self> {
        static CACHE: OnceLock<Mutex<HashMap<&'static str, Arc<CaptureColors>>>> = OnceLock::new();
        let cache = CACHE.get_or_init(Default::default);
        let mut cache = cache.lock().unwrap_or_else(|poison| poison.into_inner());
        Arc::clone(
            cache
                .entry(theme_name)
                .or_insert_with(|| Arc::new(Self::resolve(theme(theme_name)))),
        )
    }

    fn resolve(theme: &Theme) -> Self {
        let highlighter = Highlighter::new(theme);
        let captures = CAPTURES
            .iter()
            .map(|(_, scopes)| {
                scopes.iter().find_map(|scope| {
                    let scope = Scope::new(scope).ok()?;
                    highlighter
                        .style_mod_for_stack(&[scope])
                        .foreground
                        .map(egui_color)
                })
            })
            .collect();
        Self {
            text: text_color(theme),
            captures,
        }
    }
}

pub(super) fn text_color(theme: &Theme) -> egui::Color32 {
    egui_color(
        theme
            .settings
            .foreground
            .unwrap_or(syntect::highlighting::Color::BLACK),
    )
}

pub(super) fn egui_color(color: syntect::highlighting::Color) -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(color.r, color.g, color.b, color.a)
}

pub(super) fn themes() -> &'static ThemeSet {
    static THEMES: OnceLock<ThemeSet> = OnceLock::new();
    // two-face set (bat themes): covers the presets' `Palette::syntax` names,
    // including Catppuccin Latte/Mocha and OneHalf exactly.
    THEMES.get_or_init(|| ThemeSet::from(two_face::theme::extra()))
}

pub(super) fn theme(name: &str) -> &'static Theme {
    themes()
        .themes
        .get(name)
        .or_else(|| themes().themes.values().next())
        .expect("two-face embeds at least one theme")
}
