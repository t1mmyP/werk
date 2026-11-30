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
