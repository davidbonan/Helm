//! What the path of a changed file says of it (pull-requests.md §11).

const TEST_FOLDERS: [&str; 4] = ["test", "tests", "fixtures", "__mocks__"];
const TEST_FOLDER_PREFIXES: [&str; 3] = ["__test", "__fixture", "__snapshot"];

const LOCK_FILES: [&str; 12] = [
    "bun.lock",
    "cargo.lock",
    "composer.lock",
    "gemfile.lock",
    "go.sum",
    "npm-shrinkwrap.json",
    "package-lock.json",
    "pnpm-lock.yaml",
    "podfile.lock",
    "poetry.lock",
    "uv.lock",
    "yarn.lock",
];

/// Tests and what only serves them: mocks, fixtures, snapshots.
pub fn is_test_path(path: &str) -> bool {
    let path = path.to_lowercase();
    let (mut folders, name) = folders_and_name(&path);
    folders.any(|folder| {
        TEST_FOLDERS.contains(&folder)
            || TEST_FOLDER_PREFIXES
                .iter()
                .any(|prefix| folder.starts_with(prefix))
    }) || name.contains(".test.")
        || name.contains(".spec.")
        || name.starts_with("test_")
        || name.ends_with("_test.rs")
        || name.ends_with("_spec.rb")
        || name.ends_with(".snap")
}

/// Written by a tool, by convention of its name: lock files, generated and minified code.
pub fn is_generated_path(path: &str) -> bool {
    let path = path.to_lowercase();
    let (mut folders, name) = folders_and_name(&path);
    folders.any(|folder| folder.starts_with("__generated"))
        || LOCK_FILES.contains(&name)
        || name.contains(".generated.")
        || name.contains(".min.")
}

fn folders_and_name(path: &str) -> (impl Iterator<Item = &str>, &str) {
    let (folders, name) = path.rsplit_once('/').unwrap_or(("", path));
    (folders.split('/'), name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mocks_and_fixtures_are_tests_like_the_specs_they_serve() {
        for path in [
            "tests/login.rs",
            "src/login.spec.ts",
            "src/__mocks__/user.ts",
            "src/config/__tests_utils__/application.yml",
            "src/__snapshots__/menu.tsx.snap",
        ] {
            assert!(is_test_path(path), "{path}");
        }
        for path in ["src/latest/login.rs", "src/testing_grounds.rs"] {
            assert!(!is_test_path(path), "{path}");
        }
    }

    #[test]
    fn lock_files_and_generated_folders_are_generated_but_not_code_that_generates() {
        for path in [
            "common/pnpm-lock.yaml",
            "Cargo.lock",
            "src/__generated_queries/EU/clients.ts",
            "src/schema.generated.ts",
        ] {
            assert!(is_generated_path(path), "{path}");
        }
        for path in ["src/generated/report.ts", "src/lock.rs"] {
            assert!(!is_generated_path(path), "{path}");
        }
    }
}
