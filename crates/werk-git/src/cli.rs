//! Thin wrapper around the `git` executable for all mutating and network
//! operations. Using the real CLI means hooks, credential helpers (e.g. Git
//! Credential Manager), `.gitattributes` filters and Git LFS all just work.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crate::error::{Error, Result};

#[derive(Debug, Clone)]
pub struct GitCli {
    workdir: PathBuf,
    auth: GitAuth,
}

/// Extra configuration injected into every git invocation, e.g. to pin a
/// specific account's credentials or SSH key for one repository.
#[derive(Debug, Clone, Default)]
pub struct GitAuth {
    /// Passed as `-c key=value` (in order; an empty value resets multi-valued keys).
    pub config: Vec<(String, String)>,
    pub env: Vec<(String, String)>,
}

/// Output of `git --version`, or an error if git is not installed.
pub fn git_version() -> Result<String> {
    GitCli::new(".").run(&["--version"]).map(|s| s.trim().to_string())
}

impl GitCli {
    pub fn new(workdir: impl AsRef<Path>) -> Self {
        Self { workdir: workdir.as_ref().to_path_buf(), auth: GitAuth::default() }
    }

    pub fn with_auth(mut self, auth: GitAuth) -> Self {
        self.auth = auth;
        self
    }

    fn command(&self) -> Command {
        let mut cmd = Command::new("git");
        cmd.current_dir(&self.workdir)
            // Treat paths literally (no globbing) – file names in game projects get creative.
            .arg("--literal-pathspecs")
            .arg("-c")
            .arg("core.quotepath=off")
            // Never block on a terminal prompt; GUI credential helpers still work.
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_MERGE_AUTOEDIT", "no")
            // Never wait for an editor (rebase --continue, revert, ...): keep git's message.
            .env("GIT_EDITOR", "true")
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        for (k, v) in &self.auth.config {
            cmd.arg("-c").arg(format!("{k}={v}"));
        }
        cmd.envs(self.auth.env.iter().map(|(k, v)| (k, v)));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd
    }

    /// Runs `git <args>` and returns stdout.
    pub fn run(&self, args: &[&str]) -> Result<String> {
        self.run_with_input(args, None)
    }

    /// Runs `git <args>`, writing `input` to stdin, and returns stdout.
    pub fn run_with_input(&self, args: &[&str], input: Option<&[u8]>) -> Result<String> {
        let mut cmd = self.command();
        cmd.args(args);
        if input.is_some() {
            cmd.stdin(Stdio::piped());
        }
        let mut child = cmd.spawn().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::GitNotFound,
            _ => Error::Io(e),
        })?;
        if let Some(data) = input {
            // Dropping stdin afterwards closes the pipe so git sees EOF.
            child.stdin.take().expect("piped").write_all(data)?;
        }
        let out = child.wait_with_output()?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            // Merges report conflicts ("CONFLICT (content): …") on stdout, while
            // stderr only holds the fetch lines; keep both so the UI can explain it.
            let mut stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if stderr.is_empty() {
                stderr = stdout;
            } else if !stdout.is_empty() && !stderr.contains(&stdout) {
                stderr = format!("{stderr}
{stdout}");
            }
            Err(Error::Command { command: args.join(" "), stderr })
        }
    }

    /// Runs `git <args>` and calls `on_progress` with every progress line git
    /// writes to stderr (lines end in `\r` or `\n`). Returns stdout.
    pub fn run_with_progress(&self, args: &[&str], mut on_progress: impl FnMut(&str)) -> Result<String> {
        use std::io::Read;
        let mut cmd = self.command();
        cmd.args(args);
        let mut child = cmd.spawn().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => Error::GitNotFound,
            _ => Error::Io(e),
        })?;
        // Drain stdout on its own thread so a full pipe never blocks git.
        let mut stdout = child.stdout.take().expect("piped");
        let out_thread = std::thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stdout.read_to_end(&mut buf);
            buf
        });
        let mut stderr = child.stderr.take().expect("piped");
        let mut all = Vec::new();
        let mut line = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let n = stderr.read(&mut chunk)?;
            if n == 0 {
                break;
            }
            for &b in &chunk[..n] {
                if b == b'\r' || b == b'\n' {
                    if !line.is_empty() {
                        on_progress(String::from_utf8_lossy(&line).trim());
                        all.extend_from_slice(&line);
                        all.push(b'\n');
                        line.clear();
                    }
                } else {
                    line.push(b);
                }
            }
        }
        if !line.is_empty() {
            on_progress(String::from_utf8_lossy(&line).trim());
            all.extend_from_slice(&line);
        }
        let status = child.wait()?;
        let stdout = out_thread.join().unwrap_or_default();
        if status.success() {
            Ok(String::from_utf8_lossy(&stdout).into_owned())
        } else {
            // Progress lines repeat a lot; keep the messages that explain the failure.
            let text = String::from_utf8_lossy(&all);
            let stderr: Vec<&str> = text
                .lines()
                .filter(|l| !l.contains('%') || l.starts_with("fatal") || l.starts_with("error"))
                .collect();
            Err(Error::Command { command: args.join(" "), stderr: stderr.join("\n").trim().to_string() })
        }
    }

    /// Runs a command that takes pathspecs, passing them NUL-separated on stdin
    /// so we never hit the command-line length limit on Windows.
    pub(crate) fn run_with_paths(&self, args: &[&str], paths: &[String]) -> Result<String> {
        let mut input = Vec::new();
        for p in paths {
            input.extend_from_slice(p.as_bytes());
            input.push(0);
        }
        let mut all = args.to_vec();
        all.extend(["--pathspec-from-file=-", "--pathspec-file-nul"]);
        self.run_with_input(&all, Some(&input))
    }

    pub fn stage(&self, paths: &[String]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        self.run_with_paths(&["add", "--all"], paths).map(drop)
    }

    pub fn stage_all(&self) -> Result<()> {
        self.run(&["add", "--all"]).map(drop)
    }

    /// Removes paths from the index. `unborn` must be true when HEAD has no commit yet.
    pub fn unstage(&self, paths: &[String], unborn: bool) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        if unborn {
            self.run_with_paths(&["rm", "--cached", "-r", "-q", "--ignore-unmatch"], paths)
        } else {
            self.run_with_paths(&["restore", "--staged"], paths)
        }
        .map(drop)
    }

    /// Reverts tracked files in the working tree to their index version.
    pub fn restore_worktree(&self, paths: &[String]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        self.run_with_paths(&["restore", "--worktree"], paths).map(drop)
    }

    /// Deletes untracked files.
    pub fn clean(&self, paths: &[String]) -> Result<()> {
        // `git clean` has no --pathspec-from-file, so batch the arguments.
        for chunk in paths.chunks(100) {
            let mut args = vec!["clean", "-f", "-q", "--"];
            args.extend(chunk.iter().map(String::as_str));
            self.run(&args)?;
        }
        Ok(())
    }

    pub fn commit(&self, message: &str, amend: bool) -> Result<String> {
        let mut args = vec!["commit", "--file=-", "--cleanup=strip"];
        if amend {
            args.push("--amend");
        }
        self.run_with_input(&args, Some(message.as_bytes()))
    }

    pub fn checkout(&self, branch: &str) -> Result<()> {
        self.run(&["switch", branch]).map(drop)
    }

    /// Creates a local branch tracking `remote_branch` (e.g. `origin/feature`) and switches to it.
    pub fn checkout_remote(&self, remote_branch: &str) -> Result<()> {
        self.run(&["switch", "--track", remote_branch]).map(drop)
    }

    pub fn create_branch(&self, name: &str, start: Option<&str>, checkout: bool) -> Result<()> {
        let mut args = if checkout { vec!["switch", "-c", name] } else { vec!["branch", name] };
        if let Some(s) = start {
            args.push(s);
        }
        self.run(&args).map(drop)
    }

    pub fn delete_branch(&self, name: &str, force: bool) -> Result<()> {
        self.run(&["branch", if force { "-D" } else { "-d" }, name]).map(drop)
    }

    /// Creates a tag on `target` (a commit id or ref). With a message it is an
    /// annotated tag, otherwise a lightweight one.
    pub fn create_tag(&self, name: &str, target: &str, message: Option<&str>) -> Result<()> {
        match message.map(str::trim).filter(|m| !m.is_empty()) {
            Some(m) => self.run_with_input(&["tag", "--annotate", "--file=-", "--", name, target], Some(m.as_bytes())),
            None => self.run(&["tag", "--", name, target]),
        }
        .map(drop)
    }

    pub fn delete_tag(&self, name: &str) -> Result<()> {
        self.run(&["tag", "--delete", "--", name]).map(drop)
    }

    /// Pushes a single tag to `remote`.
    pub fn push_tag(&self, remote: &str, name: &str) -> Result<String> {
        self.run(&["push", remote, &format!("refs/tags/{name}")])
    }

    /// Removes a tag from `remote`.
    pub fn delete_remote_tag(&self, remote: &str, name: &str) -> Result<String> {
        self.run(&["push", "--delete", remote, &format!("refs/tags/{name}")])
    }

    /// Stashes the changes (untracked files included) to `paths`, or to every
    /// file when `paths` is empty.
    pub fn stash_push(&self, message: &str, paths: &[String]) -> Result<()> {
        let args = ["stash", "push", "--include-untracked", "--message", message];
        if paths.is_empty() {
            self.run(&args).map(drop)
        } else {
            self.run_with_paths(&args, paths).map(drop)
        }
    }

    /// Re-applies the newest stash and drops it (kept by git when it conflicts).
    pub fn stash_pop(&self) -> Result<String> {
        self.run(&["stash", "pop"])
    }

    /// Re-applies `stash@{index}`; with `drop` removes it afterwards (git keeps
    /// it when applying conflicts). `--index` is not used: restaging is rarely
    /// what people want and makes conflicts more likely.
    pub fn stash_apply(&self, index: usize, drop: bool) -> Result<String> {
        let r = format!("stash@{{{index}}}");
        self.run(&["stash", if drop { "pop" } else { "apply" }, &r])
    }

    pub fn stash_drop(&self, index: usize) -> Result<()> {
        self.run(&["stash", "drop", &format!("stash@{{{index}}}")]).map(drop)
    }

    /// Merges `rev` (a branch, remote branch or commit) into the current branch.
    pub fn merge(&self, rev: &str, no_ff: bool) -> Result<String> {
        let mut args = vec!["merge", "--no-edit"];
        if no_ff {
            args.push("--no-ff");
        }
        args.push(rev);
        self.run(&args)
    }

    /// Creates a commit that undoes commit `id`. A merge commit is reverted
    /// against its first parent (the branch it was merged into).
    pub fn revert(&self, id: &str, is_merge: bool) -> Result<String> {
        let mut args = vec!["revert", "--no-edit"];
        if is_merge {
            args.extend(["-m", "1"]);
        }
        args.push(id);
        self.run(&args)
    }

    /// Moves the current branch to `id`. `mode`: "soft" keeps changes staged,
    /// "mixed" keeps them unstaged, "hard" throws them away.
    pub fn reset(&self, id: &str, mode: &str) -> Result<()> {
        let flag = match mode {
            "soft" => "--soft",
            "mixed" => "--mixed",
            "hard" => "--hard",
            other => return Err(Error::Other(format!("unknown reset mode: {other}"))),
        };
        self.run(&["reset", flag, id]).map(drop)
    }

    /// Writes `paths` as they are in commit `source` into the working tree
    /// (not staged, so the change shows up in Changes like any other edit).
    pub fn restore_from(&self, source: &str, paths: &[String]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let src = format!("--source={source}");
        self.run_with_paths(&["restore", &src, "--worktree"], paths).map(drop)
    }

    /// Takes one side of a conflict for `paths` (`side`: "ours" or "theirs").
    pub fn checkout_side(&self, side: &str, paths: &[String]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        let flag = if side == "ours" { "--ours" } else { "--theirs" };
        // `checkout` has --pathspec-from-file too, but `--` keeps it readable.
        for chunk in paths.chunks(100) {
            let mut args = vec!["checkout", flag, "--"];
            args.extend(chunk.iter().map(String::as_str));
            self.run(&args)?;
        }
        Ok(())
    }

    /// Removes `paths` from the index and the disk (a conflict resolved by deleting).
    pub fn remove(&self, paths: &[String]) -> Result<()> {
        if paths.is_empty() {
            return Ok(());
        }
        self.run_with_paths(&["rm", "-f", "-q", "--ignore-unmatch"], paths).map(drop)
    }

    /// Finishes a merge / rebase / cherry-pick / revert after its conflicts are
    /// resolved, keeping git's prepared message (no editor is opened).
    pub fn continue_op(&self, what: &str) -> Result<String> {
        if what == "merge" {
            self.run(&["commit", "--no-edit"])
        } else {
            self.run(&[what, "--continue"])
        }
    }

    // ---- remotes ------------------------------------------------------------

    pub fn remote_add(&self, name: &str, url: &str) -> Result<()> {
        self.run(&["remote", "add", "--", name, url]).map(drop)
    }

    pub fn remote_remove(&self, name: &str) -> Result<()> {
        self.run(&["remote", "remove", name]).map(drop)
    }

    pub fn remote_rename(&self, old: &str, new: &str) -> Result<()> {
        self.run(&["remote", "rename", old, new]).map(drop)
    }

    pub fn remote_set_url(&self, name: &str, url: &str) -> Result<()> {
        self.run(&["remote", "set-url", "--", name, url]).map(drop)
    }

    /// Fetches a single remote.
    pub fn fetch_remote(&self, name: &str) -> Result<String> {
        self.run(&["fetch", "--prune", name])
    }

    /// Deletes `branch` on `remote`.
    pub fn delete_remote_branch(&self, remote: &str, branch: &str) -> Result<String> {
        self.run(&["push", "--delete", remote, &format!("refs/heads/{branch}")])
    }

    /// Pushes local `branch` to `remote_branch` on `remote`. `force` uses
    /// `--force-with-lease`, which refuses when the remote has commits we have not seen.
    pub fn push_to(
        &self,
        remote: &str,
        branch: &str,
        remote_branch: &str,
        force: bool,
        set_upstream: bool,
        tags: bool,
    ) -> Result<String> {
        let mut args = vec!["push"];
        if force {
            args.push("--force-with-lease");
        }
        if set_upstream {
            args.push("--set-upstream");
        }
        if tags {
            args.push("--follow-tags");
        }
        let refspec = format!("refs/heads/{branch}:refs/heads/{remote_branch}");
        args.push(remote);
        args.push(&refspec);
        self.run(&args)
    }

    /// Stops an unfinished merge / rebase / cherry-pick / revert (`what` is the
    /// git command) and returns to the state before it.
    pub fn abort(&self, what: &str) -> Result<()> {
        self.run(&[what, "--abort"]).map(drop)
    }

    pub fn fetch(&self) -> Result<String> {
        self.run(&["fetch", "--all", "--prune"])
    }

    /// Pulls the upstream. `rebase`: `None` follows the user's config (`pull.rebase`),
    /// `Some(false)` merges, `Some(true)` rebases – the answer to "divergent branches".
    pub fn pull(&self, rebase: Option<bool>) -> Result<String> {
        match rebase {
            None => self.run(&["pull", "--no-edit"]),
            Some(false) => self.run(&["pull", "--no-edit", "--no-rebase"]),
            Some(true) => self.run(&["pull", "--no-edit", "--rebase"]),
        }
    }

    /// Pushes the current branch. Without an upstream, sets one on `remote`.
    pub fn push(&self, set_upstream: Option<(&str, &str)>) -> Result<String> {
        match set_upstream {
            Some((remote, branch)) => self.run(&["push", "--set-upstream", remote, branch]),
            None => self.run(&["push"]),
        }
    }

    /// Reads the effective value of a config key (local, global or system).
    pub fn config_get(&self, key: &str) -> Option<String> {
        self.run(&["config", "--get", key]).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
    }

    /// Writes (or with `None` removes) a value in the repository-local config.
    pub fn config_set_local(&self, key: &str, value: Option<&str>) -> Result<()> {
        match value {
            Some(v) => self.run(&["config", "--local", key, v]).map(drop),
            // Exit code 5 = key did not exist, which is fine.
            None => match self.run(&["config", "--local", "--unset", key]) {
                Ok(_) | Err(Error::Command { .. }) => Ok(()),
                Err(e) => Err(e),
            },
        }
    }

    pub fn lfs_version(&self) -> Option<String> {
        self.run(&["lfs", "version"]).ok().map(|s| s.trim().to_string())
    }
}
