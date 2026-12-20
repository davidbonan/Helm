use std::path::Path;
use std::sync::OnceLock;

use tree_sitter_highlight::HighlightConfiguration;
use tree_sitter_language::LanguageFn;

use super::colors::CAPTURES;

/// A tree-sitter grammar with its queries, picked by file name or by the name an
/// injection asks for (a fenced block's info string, an HTML `<script>`).
pub(super) struct Grammar {
    name: &'static str,
    aliases: &'static [&'static str],
    extensions: &'static [&'static str],
    file_names: &'static [&'static str],
    queries: fn() -> Queries,
    config: OnceLock<Option<HighlightConfiguration>>,
}

struct Queries {
    language: LanguageFn,
    /// Concatenated in order: for a node two patterns match, the last one wins.
    highlights: &'static [&'static str],
    injections: &'static str,
    locals: &'static [&'static str],
}

impl Grammar {
    /// The compiled queries, built once (~10 ms for the bigger grammars); `None` if a
    /// query does not compile against its grammar.
    pub(super) fn config(&self) -> Option<&HighlightConfiguration> {
        self.config
            .get_or_init(|| {
                let queries = (self.queries)();
                let mut config = HighlightConfiguration::new(
                    queries.language.into(),
                    self.name,
                    &queries.highlights.concat(),
                    queries.injections,
                    &queries.locals.concat(),
                )
                .ok()?;
                let names: Vec<&str> = CAPTURES.iter().map(|(name, _)| *name).collect();
                config.configure(&names);
                Some(config)
            })
            .as_ref()
    }

    pub(super) fn extension(&self) -> Option<&'static str> {
        self.extensions.first().copied()
    }

    #[cfg(test)]
    pub(super) fn name(&self) -> &'static str {
        self.name
    }
}

pub(super) fn for_path(path: &str) -> Option<&'static Grammar> {
    let path = Path::new(path);
    let file_name = path.file_name()?.to_str()?;
    if let Some(grammar) = GRAMMARS.iter().find(|g| g.file_names.contains(&file_name)) {
        return Some(grammar);
    }
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    GRAMMARS
        .iter()
        .find(|g| g.extensions.contains(&extension.as_str()))
}

pub(super) fn for_injection(name: &str) -> Option<&'static Grammar> {
    let name = name.trim().to_ascii_lowercase();
    GRAMMARS.iter().find(|g| {
        g.name == name
            || g.aliases.contains(&name.as_str())
            || g.extensions.contains(&name.as_str())
    })
}

/// Builds every grammar's queries, so the first file of a language opens without
/// paying for it.
pub(super) fn compile_all() {
    for grammar in &GRAMMARS {
        grammar.config();
    }
}

#[cfg(test)]
pub(super) fn all() -> &'static [Grammar] {
    &GRAMMARS
}

macro_rules! grammar {
    ($name:literal, aliases: $aliases:expr, extensions: $extensions:expr, file_names: $file_names:expr, $queries:expr) => {
        Grammar {
            name: $name,
            aliases: $aliases,
            extensions: $extensions,
            file_names: $file_names,
            queries: $queries,
            config: OnceLock::new(),
        }
    };
}

static GRAMMARS: [Grammar; 22] = [
    grammar!("rust", aliases: &["rs"], extensions: &["rs"], file_names: &[], || Queries {
        language: tree_sitter_rust::LANGUAGE,
        highlights: &[tree_sitter_rust::HIGHLIGHTS_QUERY, include_str!("queries/rust.scm")],
        injections: tree_sitter_rust::INJECTIONS_QUERY,
        locals: &[],
    }),
    grammar!("typescript", aliases: &["ts"], extensions: &["ts", "mts", "cts"], file_names: &[], || Queries {
        language: tree_sitter_typescript::LANGUAGE_TYPESCRIPT,
        highlights: &[
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            tree_sitter_typescript::HIGHLIGHTS_QUERY,
        ],
        injections: tree_sitter_javascript::INJECTIONS_QUERY,
        locals: &[tree_sitter_typescript::LOCALS_QUERY, tree_sitter_javascript::LOCALS_QUERY],
    }),
    grammar!("tsx", aliases: &[], extensions: &["tsx"], file_names: &[], || Queries {
        language: tree_sitter_typescript::LANGUAGE_TSX,
        highlights: &[
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
            tree_sitter_typescript::HIGHLIGHTS_QUERY,
        ],
        injections: tree_sitter_javascript::INJECTIONS_QUERY,
        locals: &[tree_sitter_typescript::LOCALS_QUERY, tree_sitter_javascript::LOCALS_QUERY],
    }),
    grammar!("javascript", aliases: &["js", "jsx", "node"], extensions: &["js", "mjs", "cjs", "jsx"], file_names: &[], || Queries {
        language: tree_sitter_javascript::LANGUAGE,
        highlights: &[
            tree_sitter_javascript::HIGHLIGHT_QUERY,
            tree_sitter_javascript::JSX_HIGHLIGHT_QUERY,
        ],
        injections: tree_sitter_javascript::INJECTIONS_QUERY,
        locals: &[tree_sitter_javascript::LOCALS_QUERY],
    }),
    grammar!("python", aliases: &["py"], extensions: &["py", "pyi", "pyw"], file_names: &[], || Queries {
        language: tree_sitter_python::LANGUAGE,
        highlights: &[tree_sitter_python::HIGHLIGHTS_QUERY, include_str!("queries/python.scm")],
        injections: "",
        locals: &[],
    }),
    grammar!("go", aliases: &["golang"], extensions: &["go"], file_names: &[], || Queries {
        language: tree_sitter_go::LANGUAGE,
        highlights: &[tree_sitter_go::HIGHLIGHTS_QUERY, include_str!("queries/go.scm")],
        injections: "",
        locals: &[],
    }),
    grammar!("json", aliases: &["jsonc", "json5"], extensions: &["json", "jsonc", "json5", "webmanifest"], file_names: &[".prettierrc", ".eslintrc", ".babelrc", "flake.lock"], || Queries {
        language: tree_sitter_json::LANGUAGE,
        highlights: &[tree_sitter_json::HIGHLIGHTS_QUERY],
        injections: "",
        locals: &[],
    }),
    grammar!("toml", aliases: &[], extensions: &["toml"], file_names: &["Cargo.lock", "Pipfile", "poetry.lock", "uv.lock"], || Queries {
        language: tree_sitter_toml_ng::LANGUAGE,
        highlights: &[tree_sitter_toml_ng::HIGHLIGHTS_QUERY],
        injections: "",
        locals: &[],
    }),
    grammar!("yaml", aliases: &["yml"], extensions: &["yaml", "yml"], file_names: &[".clang-format", ".clangd"], || Queries {
        language: tree_sitter_yaml::LANGUAGE,
        highlights: &[tree_sitter_yaml::HIGHLIGHTS_QUERY],
        injections: "",
        locals: &[],
    }),
    grammar!("bash", aliases: &["sh", "shell", "zsh", "console", "shellscript"], extensions: &["sh", "bash", "zsh", "command"], file_names: &[".bashrc", ".bash_profile", ".zshrc", ".zprofile", ".zshenv", ".profile", ".envrc"], || Queries {
        language: tree_sitter_bash::LANGUAGE,
        highlights: &[tree_sitter_bash::HIGHLIGHT_QUERY],
        injections: "",
        locals: &[],
    }),
    grammar!("css", aliases: &[], extensions: &["css"], file_names: &[], || Queries {
        language: tree_sitter_css::LANGUAGE,
        highlights: &[tree_sitter_css::HIGHLIGHTS_QUERY],
        injections: "",
        locals: &[],
    }),
    grammar!("html", aliases: &["htm", "xhtml"], extensions: &["html", "htm", "xhtml"], file_names: &[], || Queries {
        language: tree_sitter_html::LANGUAGE,
        highlights: &[tree_sitter_html::HIGHLIGHTS_QUERY],
        injections: tree_sitter_html::INJECTIONS_QUERY,
        locals: &[],
    }),
    grammar!("c", aliases: &[], extensions: &["c", "h"], file_names: &[], || Queries {
        language: tree_sitter_c::LANGUAGE,
        highlights: &[tree_sitter_c::HIGHLIGHT_QUERY],
        injections: "",
        locals: &[],
    }),
    grammar!("cpp", aliases: &["c++"], extensions: &["cpp", "cc", "cxx", "hpp", "hh", "hxx", "ipp"], file_names: &[], || Queries {
        language: tree_sitter_cpp::LANGUAGE,
        highlights: &[tree_sitter_c::HIGHLIGHT_QUERY, tree_sitter_cpp::HIGHLIGHT_QUERY],
        injections: "",
        locals: &[],
    }),
    grammar!("java", aliases: &[], extensions: &["java"], file_names: &[], || Queries {
        language: tree_sitter_java::LANGUAGE,
        highlights: &[tree_sitter_java::HIGHLIGHTS_QUERY],
        injections: "",
        locals: &[],
    }),
    grammar!("ruby", aliases: &["rb"], extensions: &["rb", "rake", "gemspec", "ru"], file_names: &["Gemfile", "Rakefile", "Podfile", "Fastfile", "Brewfile"], || Queries {
        language: tree_sitter_ruby::LANGUAGE,
        highlights: &[tree_sitter_ruby::HIGHLIGHTS_QUERY],
        injections: "",
        locals: &[tree_sitter_ruby::LOCALS_QUERY],
    }),
    grammar!("lua", aliases: &[], extensions: &["lua"], file_names: &[], || Queries {
        language: tree_sitter_lua::LANGUAGE,
        highlights: &[tree_sitter_lua::HIGHLIGHTS_QUERY],
        injections: "",
        locals: &[tree_sitter_lua::LOCALS_QUERY],
    }),
    grammar!("swift", aliases: &[], extensions: &["swift"], file_names: &[], || Queries {
        language: tree_sitter_swift::LANGUAGE,
        highlights: &[tree_sitter_swift::HIGHLIGHTS_QUERY],
        injections: "",
        locals: &[tree_sitter_swift::LOCALS_QUERY],
    }),
    grammar!("c_sharp", aliases: &["csharp", "c#"], extensions: &["cs", "csx"], file_names: &[], || Queries {
        language: tree_sitter_c_sharp::LANGUAGE,
        highlights: &[tree_sitter_c_sharp::HIGHLIGHTS_QUERY],
        injections: "",
        locals: &[],
    }),
    grammar!("php", aliases: &[], extensions: &["php", "phtml"], file_names: &[], || Queries {
        language: tree_sitter_php::LANGUAGE_PHP,
        highlights: &[tree_sitter_php::HIGHLIGHTS_QUERY],
        injections: tree_sitter_php::INJECTIONS_QUERY,
        locals: &[],
    }),
    grammar!("markdown", aliases: &["md"], extensions: &["md", "markdown", "mdx"], file_names: &[], || Queries {
        language: tree_sitter_md::LANGUAGE,
        highlights: &[tree_sitter_md::HIGHLIGHT_QUERY_BLOCK, include_str!("queries/markdown.scm")],
        injections: include_str!("queries/markdown-injections.scm"),
        locals: &[],
    }),
    grammar!("markdown_inline", aliases: &[], extensions: &[], file_names: &[], || Queries {
        language: tree_sitter_md::INLINE_LANGUAGE,
        highlights: &[tree_sitter_md::HIGHLIGHT_QUERY_INLINE],
        injections: tree_sitter_md::INJECTION_QUERY_INLINE,
        locals: &[],
    }),
];
