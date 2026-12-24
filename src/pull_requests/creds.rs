//! Bitbucket token storage in the macOS Keychain via the `security` CLI
//! (pull-requests.md §3, service `helm.bitbucket`). The non-secret email lives
//! in `Prefs`; the token is read/written here and never persisted to TOML.

use std::io::Write;
use std::process::{Command, Stdio};

const SERVICE: &str = "helm.bitbucket";

/// `security find-generic-password -s helm.bitbucket -a <email> -w` — prints the
/// token to stdout, exits non-zero when the item is absent.
pub fn read_args(email: &str) -> Vec<String> {
    vec![
        "find-generic-password".into(),
        "-s".into(),
        SERVICE.into(),
        "-a".into(),
        email.into(),
        "-w".into(),
    ]
}

/// The line `security -i` reads on its stdin to store the token, which an argv would
/// show to any `ps`. `-U` replaces an existing item instead of failing; `-X` takes the
/// token as hex, so only the email needs quoting. `None` when it would end the line.
pub fn store_line(email: &str, token: &str) -> Option<String> {
    if email.contains(char::is_control) {
        return None;
    }
    let email = email.replace('\\', "\\\\").replace('"', "\\\"");
    let token: String = token.bytes().map(|byte| format!("{byte:02x}")).collect();
    Some(format!(
        "add-generic-password -U -s {SERVICE} -a \"{email}\" -X {token}\n"
    ))
}

/// Read the stored token for `email`; `None` when absent or `security` fails.
pub fn read_token(email: &str) -> Option<String> {
    let out = Command::new("security")
        .args(read_args(email))
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let token = String::from_utf8_lossy(&out.stdout).trim().to_owned();
    (!token.is_empty()).then_some(token)
}

/// Store (or replace) the token for `email`; returns whether it reads back, `security -i`
/// exiting zero whatever became of its commands.
pub fn store_token(email: &str, token: &str) -> bool {
    let Some(line) = store_line(email, token) else {
        return false;
    };
    let Ok(mut child) = Command::new("security")
        .arg("-i")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
    else {
        return false;
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(line.as_bytes());
    }
    child.wait().is_ok() && read_token(email).as_deref() == Some(token)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn read_args_query_the_helm_service_and_account() {
        assert_eq!(
            read_args("me@corp.com"),
            vec![
                "find-generic-password",
                "-s",
                "helm.bitbucket",
                "-a",
                "me@corp.com",
                "-w",
            ]
        );
    }

    #[test]
    fn the_stored_token_is_one_quoted_command_line() {
        assert_eq!(
            store_line("me@corp.com", "s3").unwrap(),
            "add-generic-password -U -s helm.bitbucket -a \"me@corp.com\" -X 7333\n"
        );
        assert!(store_line("a\" -A \\", "s")
            .unwrap()
            .contains(r#"-a "a\" -A \\" -X"#));
        assert_eq!(store_line("me\ndelete-keychain", "s"), None);
    }
}
