use werk_git::{ChangeKind, Repo, TreeEntryKind, WORKTREE_ID};

fn setup() -> (tempfile::TempDir, Repo) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    let cli = repo.cli();
    cli.run(&["config", "user.name", "Test"]).unwrap();
    cli.run(&["config", "user.email", "test@example.com"]).unwrap();
    cli.run(&["config", "commit.gpgsign", "false"]).unwrap();
    (dir, repo)
}

#[test]
fn stage_commit_and_read_history() {
    let (dir, repo) = setup();
    assert!(repo.info().unwrap().is_unborn);
    assert!(repo.log(100).unwrap().is_empty());

    std::fs::write(dir.path().join("scene.txt"), "hello\n").unwrap();
    let status = repo.status().unwrap();
    assert_eq!(status.len(), 1);
    assert_eq!(status[0].unstaged, Some(ChangeKind::Untracked));

    let diff = repo.working_file_diff("scene.txt", false).unwrap().unwrap();
    assert_eq!(diff.hunks[0].lines[0].content, "hello");

    repo.stage(&["scene.txt".into()]).unwrap();
    assert_eq!(repo.status().unwrap()[0].staged, Some(ChangeKind::Added));
    // Unstaging works even before the first commit.
    repo.unstage(&["scene.txt".into()]).unwrap();
    assert_eq!(repo.status().unwrap()[0].staged, None);

    repo.stage(&["scene.txt".into()]).unwrap();
    repo.commit("Initial commit", false).unwrap();
    assert!(repo.status().unwrap().is_empty());

    std::fs::write(dir.path().join("scene.txt"), "hello\nworld\n").unwrap();
    repo.stage(&["scene.txt".into()]).unwrap();
    repo.commit("Second", false).unwrap();

    let log = repo.log(100).unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].commit.summary, "Second");
    assert!(log[0].commit.refs.iter().any(|r| r.is_head));

    // Uncommitted changes: a pseudo row on top, on HEAD's lane, pointing at HEAD.
    let wt = repo.log_graph(100, true).unwrap();
    assert_eq!(wt.len(), 3);
    assert_eq!(wt[0].commit.id, WORKTREE_ID);
    assert_eq!(wt[0].commit.parents, vec![log[0].commit.id.clone()]);
    assert_eq!(wt[0].column, wt[1].column);

    let details = repo.commit_details(&log[0].commit.id).unwrap();
    assert_eq!(details.files.len(), 1);
    let fd = repo.commit_file_diff(&log[0].commit.id, "scene.txt").unwrap().unwrap();
    assert!(fd.hunks[0].lines.iter().any(|l| l.origin == '+' && l.content == "world"));

    // Discard removes both modifications and untracked files.
    std::fs::write(dir.path().join("scene.txt"), "changed\n").unwrap();
    std::fs::write(dir.path().join("tmp.txt"), "x").unwrap();
    repo.discard(&["scene.txt".into(), "tmp.txt".into()]).unwrap();
    assert!(repo.status().unwrap().is_empty());
    assert!(!dir.path().join("tmp.txt").exists());

    repo.cli().create_branch("feature", None, true).unwrap();
    assert_eq!(repo.info().unwrap().head_branch.as_deref(), Some("feature"));
    assert_eq!(repo.branches().unwrap().len(), 2);
}

#[test]
fn clone_reports_progress_and_failures() {
    let (src, repo) = setup();
    std::fs::write(src.path().join("a.txt"), "a\n").unwrap();
    repo.stage(&["a.txt".into()]).unwrap();
    repo.commit("Initial", false).unwrap();

    let parent = tempfile::tempdir().unwrap();
    let dest = parent.path().join("copy");
    let url = format!("file://{}", src.path().display().to_string().replace('\\', "/"));
    let mut lines = Vec::new();
    werk_git::GitCli::new(parent.path())
        .run_with_progress(&["clone", "--progress", "--", &url, dest.to_str().unwrap()], |l| lines.push(l.to_string()))
        .unwrap();
    assert!(dest.join("a.txt").exists());
    assert!(lines.iter().any(|l| l.starts_with("Cloning into")), "{lines:?}");

    let err = werk_git::GitCli::new(parent.path())
        .run_with_progress(&["clone", "--", "file:///does/not/exist", "x"], |_| {})
        .unwrap_err();
    assert!(err.to_string().contains("does not exist") || err.to_string().contains("fatal"), "{err}");
}

#[test]
fn browse_commit_tree() {
    let (dir, repo) = setup();
    std::fs::create_dir_all(dir.path().join("Assets/Scenes")).unwrap();
    std::fs::write(dir.path().join("Assets/Scenes/main.unity"), "scene v1\n").unwrap();
    std::fs::write(dir.path().join("readme.md"), "# hi\n").unwrap();
    std::fs::write(dir.path().join("icon.bin"), [0u8, 1, 2, 0, 255]).unwrap();
    repo.stage(&["Assets".into(), "readme.md".into(), "icon.bin".into()]).unwrap();
    repo.commit("Initial", false).unwrap();
    let id = repo.log(1).unwrap()[0].commit.id.clone();

    let root = repo.commit_tree_dir(&id, "").unwrap();
    let names: Vec<_> = root.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, ["Assets", "icon.bin", "readme.md"]);
    assert_eq!(root[0].kind, TreeEntryKind::Dir);
    assert_eq!(root[2].size, Some(5));

    let scenes = repo.commit_tree_dir(&id, "Assets/Scenes").unwrap();
    assert_eq!(scenes[0].path, "Assets/Scenes/main.unity");

    let text = repo.commit_file_content(&id, "Assets/Scenes/main.unity").unwrap();
    assert_eq!(text.text.as_deref(), Some("scene v1\n"));
    let bin = repo.commit_file_content(&id, "icon.bin").unwrap();
    assert!(bin.is_binary && bin.text.is_none());
    assert!(repo.commit_file_content(&id, "missing.txt").is_err());
    assert_eq!(repo.commit_tree_dir("HEAD", "").unwrap().len(), 3);
}

#[test]
fn create_push_and_delete_tags() {
    use werk_git::RefKind;
    let (dir, repo) = setup();
    std::fs::write(dir.path().join("a.txt"), "a\n").unwrap();
    repo.stage(&["a.txt".into()]).unwrap();
    repo.commit("First", false).unwrap();
    let first = repo.log(10).unwrap()[0].commit.id.clone();
    std::fs::write(dir.path().join("a.txt"), "b\n").unwrap();
    repo.stage(&["a.txt".into()]).unwrap();
    repo.commit("Second", false).unwrap();

    let tags_on = |id: &str| -> Vec<String> {
        repo.log(10)
            .unwrap()
            .into_iter()
            .find(|r| r.commit.id == id)
            .unwrap()
            .commit
            .refs
            .into_iter()
            .filter(|r| r.kind == RefKind::Tag)
            .map(|r| r.name)
            .collect()
    };

    // Lightweight and annotated tags both show up on the tagged commit.
    repo.create_tag("v0.1", &first, None, false).unwrap();
    repo.create_tag("v0.1-notes", &first, Some("Release notes"), false).unwrap();
    let mut tags = tags_on(&first);
    tags.sort();
    assert_eq!(tags, ["v0.1", "v0.1-notes"]);
    assert!(repo.create_tag("  ", &first, None, false).is_err());
    // Pushing without a remote fails, but the local tag exists.
    assert!(repo.create_tag("v0.2", "HEAD", None, true).is_err());

    // With a remote, the tag lands there too, and remote deletion removes it.
    let remote = tempfile::tempdir().unwrap();
    werk_git::GitCli::new(remote.path()).run(&["init", "--bare", "-q"]).unwrap();
    repo.cli().run(&["remote", "add", "origin", remote.path().to_str().unwrap()]).unwrap();
    repo.create_tag("v1.0", "HEAD", Some("One"), true).unwrap();
    let remote_tags = || werk_git::GitCli::new(remote.path()).run(&["tag"]).unwrap();
    assert_eq!(remote_tags().trim(), "v1.0");

    repo.delete_tag("v1.0", true).unwrap();
    assert_eq!(remote_tags().trim(), "");
    repo.delete_tag("v0.1", false).unwrap();
    assert_eq!(tags_on(&first), ["v0.1-notes"]);
}

#[test]
fn working_file_bytes_reads_head_index_and_workdir() {
    let (dir, repo) = setup();
    std::fs::create_dir(dir.path().join("tex")).unwrap();
    std::fs::write(dir.path().join("tex/a.bin"), b"v1").unwrap();
    repo.stage(&["tex/a.bin".into()]).unwrap();
    repo.commit("Initial", false).unwrap();

    std::fs::write(dir.path().join("tex/a.bin"), b"v2").unwrap();
    repo.stage(&["tex/a.bin".into()]).unwrap();
    std::fs::write(dir.path().join("tex/a.bin"), b"v3").unwrap();

    assert_eq!(repo.working_file_bytes("tex/a.bin", "head").unwrap(), b"v1");
    assert_eq!(repo.working_file_bytes("tex/a.bin", "index").unwrap(), b"v2");
    assert_eq!(repo.working_file_bytes("tex/a.bin", "workdir").unwrap(), b"v3");

    assert!(repo.working_file_bytes("../outside", "workdir").is_err());
    assert!(repo.working_file_bytes("tex/missing.bin", "index").is_err());
    assert!(repo.working_file_bytes("tex/a.bin", "nope").is_err());
}

fn write_commit(dir: &std::path::Path, repo: &Repo, file: &str, content: &str, msg: &str) -> String {
    let full = dir.join(file);
    if let Some(parent) = full.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    std::fs::write(full, content).unwrap();
    repo.stage(&[file.into()]).unwrap();
    repo.commit(msg, false).unwrap();
    repo.info().unwrap().head_commit.unwrap()
}

fn read(dir: &std::path::Path, file: &str) -> String {
    std::fs::read_to_string(dir.join(file)).unwrap()
}

#[test]
fn merge_conflict_resolve_and_continue() {
    for keep in ["mine", "theirs"] {
        let (dir, repo) = setup();
        write_commit(dir.path(), &repo, "scene.txt", "base\n", "base");
        let main = repo.info().unwrap().head_branch.unwrap();
        repo.cli().create_branch("feature", None, true).unwrap();
        write_commit(dir.path(), &repo, "scene.txt", "feature\n", "feature change");
        repo.cli().checkout(&main).unwrap();
        write_commit(dir.path(), &repo, "scene.txt", "main\n", "main change");

        let err = repo.merge("feature", false).unwrap_err().to_string();
        assert!(err.contains("CONFLICT"), "{err}");
        assert_eq!(repo.info().unwrap().state.as_deref(), Some("merge"));
        let status = repo.status().unwrap();
        assert_eq!(status[0].unstaged, Some(ChangeKind::Conflicted));
        let sides = status[0].conflict.unwrap();
        assert!(sides.base && sides.ours && sides.theirs);
        // Not finished while conflicts are left.
        assert!(repo.continue_operation().is_err());

        repo.resolve_conflicts(&["scene.txt".into()], keep).unwrap();
        assert_eq!(read(dir.path(), "scene.txt"), if keep == "mine" { "main\n" } else { "feature\n" });
        repo.continue_operation().unwrap();
        assert_eq!(repo.info().unwrap().state, None);
        assert!(repo.status().unwrap().is_empty());
        let log = repo.log(10).unwrap();
        assert_eq!(log[0].commit.parents.len(), 2);
    }
}

#[test]
fn stash_pop_conflict_mine_is_the_stash() {
    let (dir, repo) = setup();
    write_commit(dir.path(), &repo, "a.txt", "base\n", "base");
    std::fs::write(dir.path().join("a.txt"), "stashed\n").unwrap();
    repo.stash_push("my work", &[]).unwrap();
    write_commit(dir.path(), &repo, "a.txt", "committed\n", "other");
    assert!(repo.cli().stash_apply(0, true).is_err());
    repo.resolve_conflicts(&["a.txt".into()], "mine").unwrap();
    assert_eq!(read(dir.path(), "a.txt"), "stashed\n");
}

#[test]
fn deleted_side_resolves_by_removing() {
    let (dir, repo) = setup();
    write_commit(dir.path(), &repo, "a.txt", "base\n", "base");
    let main = repo.info().unwrap().head_branch.unwrap();
    repo.cli().create_branch("feature", None, true).unwrap();
    repo.cli().remove(&["a.txt".into()]).unwrap();
    repo.commit("delete", false).unwrap();
    repo.cli().checkout(&main).unwrap();
    write_commit(dir.path(), &repo, "a.txt", "changed\n", "change");
    assert!(repo.merge("feature", false).is_err());
    let sides = repo.status().unwrap()[0].conflict.unwrap();
    assert!(sides.ours && !sides.theirs);
    repo.resolve_conflicts(&["a.txt".into()], "theirs").unwrap();
    assert!(!dir.path().join("a.txt").exists());
    repo.continue_operation().unwrap();
    assert!(repo.status().unwrap().is_empty());
}

#[test]
fn revert_reset_and_restore() {
    let (dir, repo) = setup();
    let c1 = write_commit(dir.path(), &repo, "a.txt", "one\n", "one");
    let c2 = write_commit(dir.path(), &repo, "a.txt", "two\n", "two");
    write_commit(dir.path(), &repo, "b.txt", "b\n", "add b");

    // Restore a file as it was in a commit: an unstaged change.
    repo.restore_files(&c1, &["a.txt".into()], false).unwrap();
    assert_eq!(read(dir.path(), "a.txt"), "one\n");
    assert_eq!(repo.status().unwrap()[0].unstaged, Some(ChangeKind::Modified));
    repo.discard(&["a.txt".into()]).unwrap();
    // "Before" a commit that added the file deletes it.
    let head = repo.info().unwrap().head_commit.unwrap();
    repo.restore_files(&head, &["b.txt".into()], true).unwrap();
    assert!(!dir.path().join("b.txt").exists());
    repo.discard(&["b.txt".into()]).unwrap();

    repo.revert(&c2).unwrap();
    assert_eq!(read(dir.path(), "a.txt"), "one\n");
    assert_eq!(repo.log(10).unwrap()[0].commit.summary, "Revert \"two\"");

    // Soft reset keeps the undone changes staged.
    repo.reset(&head, "soft").unwrap();
    assert_eq!(repo.status().unwrap()[0].staged, Some(ChangeKind::Modified));
    repo.reset(&c1, "hard").unwrap();
    assert!(repo.status().unwrap().is_empty());
    assert_eq!(repo.info().unwrap().head_commit.unwrap(), c1);
    assert!(repo.reset(&c1, "bogus").is_err());
}

#[test]
fn stash_list_apply_drop() {
    let (dir, repo) = setup();
    write_commit(dir.path(), &repo, "a.txt", "a\n", "base");
    assert!(repo.stash_push("nothing", &[]).is_err());
    std::fs::write(dir.path().join("a.txt"), "changed\n").unwrap();
    std::fs::write(dir.path().join("new.txt"), "new\n").unwrap();
    repo.stash_push("only new", &["new.txt".into()]).unwrap();
    repo.stash_push("", &[]).unwrap();
    assert!(repo.status().unwrap().is_empty());

    let list = repo.stashes().unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].message, "only new");
    assert!(list[1].branch.is_some());
    assert_eq!(list[0].index, 0);

    repo.cli().stash_apply(1, false).unwrap();
    assert!(dir.path().join("new.txt").exists());
    assert_eq!(repo.stashes().unwrap().len(), 2);
    repo.cli().stash_drop(1).unwrap();
    repo.discard(&["new.txt".into()]).unwrap();
    repo.cli().stash_apply(0, true).unwrap();
    assert_eq!(read(dir.path(), "a.txt"), "changed\n");
    assert!(repo.stashes().unwrap().is_empty());
}

#[test]
fn file_log_follows_renames() {
    let (dir, repo) = setup();
    write_commit(dir.path(), &repo, "old.txt", "line one\nline two\nline three\n", "add");
    write_commit(dir.path(), &repo, "other.txt", "x\n", "unrelated");
    std::fs::create_dir_all(dir.path().join("dir")).unwrap();
    repo.cli().run(&["mv", "old.txt", "dir/new name.txt"]).unwrap();
    repo.commit("rename", false).unwrap();
    write_commit(dir.path(), &repo, "dir/new name.txt", "line one\nline two\nline 3\n", "edit");

    let log = repo.file_log("dir/new name.txt", 100).unwrap();
    let summaries: Vec<_> = log.iter().map(|e| e.commit.summary.as_str()).collect();
    assert_eq!(summaries, ["edit", "rename", "add"]);
    assert_eq!(log[0].kind, ChangeKind::Modified);
    assert_eq!(log[1].kind, ChangeKind::Renamed);
    assert_eq!(log[1].old_path.as_deref(), Some("old.txt"));
    assert_eq!(log[2].path, "old.txt");
    assert_eq!(log[2].kind, ChangeKind::Added);
}

#[test]
fn remotes_tags_and_force_push() {
    let (dir, repo) = setup();
    let bare = tempfile::tempdir().unwrap();
    werk_git::GitCli::new(bare.path()).run(&["init", "--bare"]).unwrap();
    let url = bare.path().to_string_lossy().to_string();

    repo.cli().remote_add("backup", "https://example.invalid/x.git").unwrap();
    repo.cli().remote_rename("backup", "origin").unwrap();
    repo.cli().remote_set_url("origin", &url).unwrap();
    let remotes = repo.remotes_info().unwrap();
    assert_eq!(remotes.len(), 1);
    assert_eq!(remotes[0].name, "origin");
    assert_eq!(remotes[0].url, url);

    write_commit(dir.path(), &repo, "a.txt", "a\n", "first");
    let branch = repo.info().unwrap().head_branch.unwrap();
    repo.push_to("origin", &branch, "published", false, true, false).unwrap();
    assert_eq!(repo.head_upstream().as_deref(), Some("origin/published"));

    // Amend, then a normal push is rejected and a force push goes through.
    std::fs::write(dir.path().join("a.txt"), "amended\n").unwrap();
    repo.stage(&["a.txt".into()]).unwrap();
    repo.commit("first (amended)", true).unwrap();
    assert!(repo.push_to("origin", &branch, "published", false, false, false).is_err());
    repo.push_to("origin", &branch, "published", true, false, false).unwrap();

    repo.create_tag("v1", "HEAD", Some("Release one"), false).unwrap();
    repo.create_tag("light", "HEAD", None, false).unwrap();
    let tags = repo.tags().unwrap();
    assert_eq!(tags.len(), 2);
    let v1 = tags.iter().find(|t| t.name == "v1").unwrap();
    assert_eq!(v1.message.as_deref(), Some("Release one"));
    assert_eq!(v1.target, repo.info().unwrap().head_commit.unwrap());

    let local = |repo: &werk_git::Repo| repo.branches().unwrap().into_iter().find(|b| b.name == branch).unwrap();
    assert!(!local(&repo).upstream_gone);

    // Deleted on the remote: the local branch still names it as upstream, now "gone".
    repo.cli().delete_remote_branch("origin", "published").unwrap();
    let after = local(&repo);
    assert_eq!(after.upstream, None);
    assert!(after.upstream_gone);

    repo.cli().remote_remove("origin").unwrap();
    assert!(repo.remotes_info().unwrap().is_empty());
}

#[test]
fn restore_renamed_file_under_current_name() {
    let (dir, repo) = setup();
    let c1 = write_commit(dir.path(), &repo, "old.txt", "first\nsecond\nthird\n", "add");
    repo.cli().run(&["mv", "old.txt", "new.txt"]).unwrap();
    repo.commit("rename", false).unwrap();
    write_commit(dir.path(), &repo, "new.txt", "first\nsecond\nchanged\n", "edit");
    repo.restore_file_as(&c1, "old.txt", "new.txt", false).unwrap();
    assert_eq!(read(dir.path(), "new.txt"), "first\nsecond\nthird\n");
    assert!(!dir.path().join("old.txt").exists());
}
