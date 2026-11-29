use werk_git::{ChangeKind, Repo};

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
