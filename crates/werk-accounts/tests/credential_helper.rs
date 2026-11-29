//! End-to-end check of the credential helper through real git and the real OS
//! keychain. Needs the built app binary, so it is ignored by default:
//!
//!   cargo build -p werk
//!   WERK_EXE=$PWD/target/debug/werk(.exe) cargo test -p werk-accounts -- --ignored

use std::io::Write;
use std::process::{Command, Stdio};

use werk_accounts::{git_auth, secrets, Account, Provider};

fn credential_fill(auth: &werk_git::GitAuth, host: &str) -> String {
    let mut cmd = Command::new("git");
    for (k, v) in &auth.config {
        cmd.arg("-c").arg(format!("{k}={v}"));
    }
    let mut child = cmd
        .args(["credential", "fill"])
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    write!(child.stdin.take().unwrap(), "protocol=https\nhost={host}\n\n").unwrap();
    let out = child.wait_with_output().unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
#[ignore]
fn git_receives_token_only_for_account_host() {
    let exe = std::env::var("WERK_EXE").expect("set WERK_EXE to the built werk binary");
    let exe = std::path::PathBuf::from(exe);
    assert!(exe.is_absolute() && exe.exists(), "WERK_EXE must be an absolute path to the binary");
    let id = "werk-selftest-account";
    secrets::set_token(id, "s3cr3t-token").unwrap();

    let account = Account {
        id: id.into(),
        label: "Selftest".into(),
        provider: Provider::GitLab,
        host: "git.example.com".into(),
        username: "tim".into(),
        author_name: String::new(),
        author_email: String::new(),
        ssh_key_path: None,
        has_token: true,
    };
    let auth = git_auth(&account, &exe);

    let ok = credential_fill(&auth, "git.example.com");
    let other = credential_fill(&auth, "github.com");
    secrets::delete_token(id).unwrap();

    assert!(ok.contains("username=tim"), "got: {ok}");
    assert!(ok.contains("password=s3cr3t-token"), "got: {ok}");
    assert!(!other.contains("s3cr3t-token"), "token leaked to other host: {other}");
}
