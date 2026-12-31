//! Where helm is, and keeps its own, on this machine (architecture §4).

use std::path::{Path, PathBuf};

/// `.app` containing the current executable; `None` under `cargo run`/tests.
pub fn bundle_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // macOS returns the path the process was exec'd with, symlinks intact: the
    // installed CLI is `/usr/local/bin/helm -> …/helm.app/Contents/MacOS/helm`,
    // and unresolved it reads as unbundled (wrong support dir, wrong socket).
    bundle_path_from(&exe.canonicalize().unwrap_or(exe))
}

/// Pure resolution: `<App>.app/Contents/MacOS/<bin>` ⇒ `<App>.app`.
pub fn bundle_path_from(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    if macos.file_name()? != "MacOS" {
        return None;
    }
    let contents = macos.parent()?;
    if contents.file_name()? != "Contents" {
        return None;
    }
    let app = contents.parent()?;
    (app.extension()? == "app").then(|| app.to_path_buf())
}

/// Application Support folder, named apart for an unbundled build so `cargo run`
/// and the installed `.app` never share state (cli.md §6): the prefs are rewritten
/// whole, and one support dir means one `instance.lock` — the dev build could not
/// even start while the `.app` was open.
pub fn support_dir_name() -> &'static str {
    support_dir_name_for(bundle_path().is_some())
}

fn support_dir_name_for(bundled: bool) -> &'static str {
    if bundled {
        "helm"
    } else {
        "helm-dev"
    }
}

/// A file of helm's own in the support dir (prefs, paired phones, …).
pub fn support_file(name: &str) -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", support_dir_name())
        .map(|dirs| dirs.config_dir().join(name))
}

/// Writes `content` to `path`, its folders made; leaves a file already holding it
/// untouched — an agent watching it reloads nothing.
pub fn write_changed(path: &Path, content: &str) -> std::io::Result<()> {
    if std::fs::read_to_string(path).is_ok_and(|current| current == content) {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, content)
}

/// helm's cache dir (macOS: `~/Library/Caches/helm`): what can be lost.
pub fn cache_dir() -> Option<PathBuf> {
    directories::ProjectDirs::from("", "", support_dir_name())
        .map(|dirs| dirs.cache_dir().to_path_buf())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundle_path_resolves_the_app_containing_the_executable() {
        assert_eq!(
            bundle_path_from(Path::new("/Applications/helm.app/Contents/MacOS/helm")),
            Some(PathBuf::from("/Applications/helm.app"))
        );
    }

    #[test]
    fn a_symlink_to_the_bundled_binary_still_resolves_the_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let macos = dir.path().join("helm.app/Contents/MacOS");
        std::fs::create_dir_all(&macos).unwrap();
        let exe = macos.join("helm");
        std::fs::write(&exe, b"").unwrap();
        let link = dir.path().join("helm");
        std::os::unix::fs::symlink(&exe, &link).unwrap();

        let bundle = dir.path().join("helm.app").canonicalize().unwrap();
        assert_eq!(bundle_path_from(&link), None);
        assert_eq!(
            bundle_path_from(&link.canonicalize().unwrap()),
            Some(bundle)
        );
    }

    #[test]
    fn bundle_path_is_none_outside_an_app_bundle() {
        for exe in [
            "/usr/bin/ls",
            "/Users/me/dev/helm-studio/target/debug/helm",
            "/Applications/helm.app/Contents/Helpers/tool",
            "/Applications/not-a-bundle/Contents/MacOS/bin",
            "helm",
        ] {
            assert_eq!(bundle_path_from(Path::new(exe)), None, "accepted {exe}");
        }
    }

    #[test]
    fn an_unbundled_build_gets_its_own_support_dir() {
        assert_eq!(support_dir_name_for(true), "helm");
        assert_eq!(support_dir_name_for(false), "helm-dev");
        assert_ne!(support_dir_name_for(true), support_dir_name_for(false));
    }
}
