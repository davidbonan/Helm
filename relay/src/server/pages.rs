//! The phone page's hosting (specs/relay.md §6.3): every released version under
//! `<pages>/<version>/`, read from disk at each request so an uploaded version
//! needs no restart. `/r/<room>` names the version matching the room's Mac.

use std::path::{Path, PathBuf};

use super::http::{Response, IMMUTABLE, NO_CACHE};

/// `GET /_v/<rest>`: a file of a version, never outside the pages dir.
pub fn versioned_file(pages: &Path, rest: &str) -> Response {
    let found = safe_relative_path(rest).and_then(|relative| regular_file_in(pages, &relative));
    let Some(path) = found else {
        return Response::status("404 Not Found");
    };
    match std::fs::read(&path) {
        Ok(body) => Response::new("200 OK", content_type(&path), body).cached(IMMUTABLE),
        Err(_) => Response::status("404 Not Found"),
    }
}

/// `GET /r/<room>`: the announced version's `index.html`, else the latest's.
pub fn room_page(pages: &Path, announced: Option<&str>) -> Response {
    let present = versions_in(pages);
    let Some(version) = pick_version(announced, &present) else {
        return Response::status("503 Service Unavailable");
    };
    match std::fs::read_to_string(pages.join(version).join("index.html")) {
        Ok(html) => Response::new(
            "200 OK",
            "text/html; charset=utf-8",
            with_base(&html, version).into_bytes(),
        )
        .cached(NO_CACHE),
        Err(_) => Response::status("503 Service Unavailable"),
    }
}

/// The path's components, each a plain name: no empty, `.`, `..` or separator.
fn safe_relative_path(rest: &str) -> Option<PathBuf> {
    let components: Vec<&str> = rest.split('/').collect();
    let is_safe = |component: &&str| {
        !component.is_empty()
            && *component != "."
            && *component != ".."
            && !component.contains(['\\', '\0'])
    };
    (components.len() >= 2 && components.iter().all(is_safe)).then(|| components.iter().collect())
}

/// A link leading out of the pages dir is refused like a missing file.
fn regular_file_in(pages: &Path, relative: &Path) -> Option<PathBuf> {
    let root = pages.canonicalize().ok()?;
    let path = root.join(relative).canonicalize().ok()?;
    (path.starts_with(&root) && path.is_file()).then_some(path)
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("json") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("woff2") => "font/woff2",
        _ => "application/octet-stream",
    }
}

/// The version dirs present, by name.
fn versions_in(pages: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(pages) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

/// The announced version when present, else the highest `x.y.z`.
fn pick_version<'a>(announced: Option<&str>, present: &'a [String]) -> Option<&'a str> {
    let announced = present
        .iter()
        .find(|version| Some(version.as_str()) == announced);
    let latest = || {
        present
            .iter()
            .filter_map(|version| Some((semver(version)?, version)))
            .max()
            .map(|(_, version)| version)
    };
    announced.or_else(latest).map(String::as_str)
}

fn semver(version: &str) -> Option<(u64, u64, u64)> {
    let mut parts = version.split('.').map(|part| part.parse().ok());
    let parsed = (parts.next()??, parts.next()??, parts.next()??);
    parts.next().is_none().then_some(parsed)
}

/// The page's relative asset URLs resolve inside its version.
fn with_base(html: &str, version: &str) -> String {
    html.replacen(
        "<head>",
        &format!("<head><base href=\"/_v/{version}/\">"),
        1,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn versions(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn the_announced_version_wins_when_present_else_the_highest() {
        let present = versions(&[
            "4.3.0", "4.10.0", "notes", "4.9.9", "9.9", "9.9.9.9", "9.x.9",
        ]);

        assert_eq!(pick_version(Some("4.3.0"), &present), Some("4.3.0"));
        assert_eq!(pick_version(Some("5.0.0"), &present), Some("4.10.0"));
        assert_eq!(pick_version(None, &present), Some("4.10.0"));
        assert_eq!(pick_version(None, &versions(&["notes", "1.2"])), None);
    }

    #[test]
    fn a_path_of_plain_names_is_kept_anything_else_refused() {
        assert_eq!(
            safe_relative_path("4.3.0/app.js"),
            Some(PathBuf::from("4.3.0/app.js"))
        );
        for refused in [
            "",
            "4.3.0",
            "4.3.0/",
            "../app.js",
            "4.3.0/../../etc/passwd",
            "4.3.0//app.js",
            "./4.3.0/app.js",
            "4.3.0/..\\app.js",
        ] {
            assert_eq!(safe_relative_path(refused), None, "{refused}");
        }
    }
}
