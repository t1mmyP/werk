//! Pins a project's account for git network operations.
//!
//! For HTTPS remotes we reset git's credential helper list for the invocation
//! (`-c credential.helper=`) and register werk's own executable as the only
//! helper. Git then calls `werk credential-helper ... get`, and we answer with
//! the account's username and token from the keychain. For SSH remotes we point
//! `GIT_SSH_COMMAND` at the account's private key.

use std::io::{BufRead, Write};
use std::path::Path;

use werk_git::GitAuth;

use crate::model::Account;
use crate::remote::hosts_match;
use crate::secrets;

/// First CLI argument that switches the werk. executable into helper mode.
pub const HELPER_ARG: &str = "credential-helper";

/// Builds the git configuration that makes all CLI calls use `account`.
/// `helper_exe` is the path of the running werk. executable.
pub fn git_auth(account: &Account, helper_exe: &Path) -> GitAuth {
    let mut auth = GitAuth::default();
    if account.has_token {
        let exe = helper_exe.to_string_lossy().replace('\\', "/");
        let username = if account.username.is_empty() {
            account.provider.token_username().to_string()
        } else {
            account.username.clone()
        };
        let helper = format!(
            "!{} {HELPER_ARG} --account {} --host {} --username {}",
            sh_quote(&exe),
            sh_quote(&account.id),
            sh_quote(&account.host),
            sh_quote(&username),
        );
        // The empty value clears helpers from system/global config (e.g. a
        // credential manager holding a different account for the same host).
        auth.config.push(("credential.helper".into(), String::new()));
        auth.config.push(("credential.helper".into(), helper));
    }
    if let Some(key) = account.ssh_key_path.as_deref().filter(|k| !k.trim().is_empty()) {
        let key = key.trim().replace('\\', "/");
        auth.env.push((
            "GIT_SSH_COMMAND".into(),
            format!("ssh -i {} -o IdentitiesOnly=yes", sh_quote(&key)),
        ));
    }
    auth
}

/// Quotes a value for the POSIX shell git uses to run `!` helpers.
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Entry point for `werk credential-helper --account ID --host H --username U <op>`.
/// Implements git's credential helper protocol (only `get`; `store`/`erase` are no-ops
/// because the token is managed in werk's settings). Returns the process exit code.
pub fn run(args: &[String]) -> i32 {
    let arg = |name: &str| {
        args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned()
    };
    let (Some(account_id), Some(host), Some(username)) =
        (arg("--account"), arg("--host"), arg("--username"))
    else {
        eprintln!("werk credential-helper: missing --account/--host/--username");
        return 1;
    };
    let op = args.last().map(String::as_str).unwrap_or("");

    // Read the request (key=value lines until a blank line or EOF).
    let mut request = Vec::new();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once('=') {
            request.push((k.to_string(), v.to_string()));
        }
    }
    if op != "get" {
        return 0;
    }
    let get = |k: &str| request.iter().find(|(key, _)| key == k).map(|(_, v)| v.as_str());

    // Only answer for the account's own host; otherwise stay silent so git fails
    // instead of leaking the token to another server.
    if let Some(req_host) = get("host") {
        if !hosts_match(&host, req_host) {
            return 0;
        }
    }
    match secrets::get_token(&account_id) {
        Ok(Some(token)) => {
            let mut out = std::io::stdout().lock();
            let _ = writeln!(out, "username={username}");
            let _ = writeln!(out, "password={token}");
            let _ = writeln!(out);
            0
        }
        Ok(None) => 0,
        Err(e) => {
            eprintln!("werk credential-helper: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Provider;

    fn account() -> Account {
        Account {
            id: "abc".into(),
            label: "Work".into(),
            provider: Provider::GitLab,
            host: "gitlab.firma.de".into(),
            username: "tim".into(),
            author_name: String::new(),
            author_email: String::new(),
            ssh_key_path: Some(r"C:\Users\me\.ssh\id work".into()),
            has_token: true,
        }
    }

    #[test]
    fn auth_resets_helpers_and_sets_ssh_key() {
        let auth = git_auth(&account(), Path::new(r"C:\Program Files\werk\werk.exe"));
        assert_eq!(auth.config[0], ("credential.helper".into(), String::new()));
        assert_eq!(
            auth.config[1].1,
            "!'C:/Program Files/werk/werk.exe' credential-helper --account 'abc' --host 'gitlab.firma.de' --username 'tim'"
        );
        assert_eq!(auth.env[0].1, "ssh -i 'C:/Users/me/.ssh/id work' -o IdentitiesOnly=yes");
    }

    #[test]
    fn no_token_keeps_system_helpers() {
        let mut a = account();
        a.has_token = false;
        a.ssh_key_path = None;
        let auth = git_auth(&a, Path::new("werk"));
        assert!(auth.config.is_empty() && auth.env.is_empty());
    }

    #[test]
    fn quoting_escapes_single_quotes() {
        assert_eq!(sh_quote("it's"), r"'it'\''s'");
    }
}
