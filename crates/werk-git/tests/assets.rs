use std::path::Path;

use werk_git::{MemberSet, Repo};

fn configure(repo: &Repo) {
    let cli = repo.cli();
    cli.run(&["config", "user.name", "Test"]).unwrap();
    cli.run(&["config", "user.email", "test@example.com"]).unwrap();
    cli.run(&["config", "commit.gpgsign", "false"]).unwrap();
    cli.run(&["config", "tag.gpgsign", "false"]).unwrap();
}

fn setup() -> (tempfile::TempDir, Repo) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    configure(&repo);
    (dir, repo)
}

fn write(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
}

fn read(root: &Path, path: &str) -> Option<String> {
    std::fs::read_to_string(root.join(path)).ok()
}

fn commit_all(repo: &Repo, msg: &str) {
    repo.cli().stage_all().unwrap();
    repo.commit(msg, false).unwrap();
}

#[test]
fn versions_restore_and_commit_paths() {
    let (dir, repo) = setup();
    let root = dir.path();
    let hero = MemberSet::new(&["Content/Hero/**"]);

    write(root, "Content/Hero/SK_Hero.uasset", "mesh 1");
    write(root, "Content/Hero/M_Skin.uasset", "skin 1");
    write(root, "Content/Other.uasset", "other 1");
    commit_all(&repo, "first");

    let (v1, err) = repo.create_asset_version("HERO", "Hero", "Erster Stand", true).unwrap();
    assert!(err.is_none());
    assert_eq!((v1.number, v1.label.as_str(), v1.note.as_str()), (1, "v001", "Erster Stand"));
    assert_eq!(v1.asset_name.as_deref(), Some("Hero"));
    assert_eq!(v1.published, None, "no remote");

    write(root, "Content/Hero/SK_Hero.uasset", "mesh 2");
    write(root, "Content/Hero/T_New.uasset", "new");
    write(root, "Content/Other.uasset", "other 2");
    commit_all(&repo, "second");
    let (v2, _) = repo.create_asset_version("HERO", "Hero", "", false).unwrap();
    assert_eq!(v2.label, "v002");
    assert_eq!(v2.note, "");

    let versions = repo.asset_versions("HERO").unwrap();
    assert_eq!(versions.iter().map(|v| v.number).collect::<Vec<_>>(), vec![2, 1]);
    assert_eq!(repo.member_commits(&hero, 10).unwrap().len(), 2);
    // Version refs stay out of the tag list.
    assert!(repo.tags().unwrap().is_empty());

    // Test v001: working copy only, other files untouched, new file removed.
    let touched = repo.restore_members(&v1.commit, &hero).unwrap();
    assert_eq!(touched, vec!["Content/Hero/SK_Hero.uasset".to_string(), "Content/Hero/T_New.uasset".to_string()]);
    assert_eq!(read(root, "Content/Hero/SK_Hero.uasset").as_deref(), Some("mesh 1"));
    assert_eq!(read(root, "Content/Hero/T_New.uasset"), None);
    assert_eq!(read(root, "Content/Other.uasset").as_deref(), Some("other 2"));
    assert_eq!(repo.member_status(&hero).unwrap().len(), 2);

    // Something unrelated is staged: overwriting must not commit it.
    write(root, "Content/Other.uasset", "other 3");
    repo.stage(&["Content/Other.uasset".into()]).unwrap();
    repo.commit_paths(&touched, "Hero auf v001 zurückgesetzt").unwrap();
    assert!(repo.member_status(&hero).unwrap().is_empty());
    let status = repo.status().unwrap();
    assert_eq!(status.len(), 1);
    assert_eq!(status[0].path, "Content/Other.uasset");

    // Restoring the state we are at changes nothing.
    assert!(repo.restore_members(&v1.commit, &hero).unwrap().is_empty());
}

#[test]
fn versions_sync_and_renumber() {
    let remote_dir = tempfile::tempdir().unwrap();
    werk_git::GitCli::new(remote_dir.path()).run(&["init", "--bare", "-b", "main"]).unwrap();
    let url = remote_dir.path().to_string_lossy().into_owned();

    let (a_dir, a) = setup();
    write(a_dir.path(), "Assets/Rock.prefab", "rock 1");
    commit_all(&a, "rock");
    a.cli().run(&["remote", "add", "origin", &url]).unwrap();
    a.cli().run(&["push", "-u", "origin", "HEAD:main"]).unwrap();

    let b_dir = tempfile::tempdir().unwrap();
    werk_git::GitCli::new(b_dir.path()).run(&["clone", &url, "."]).unwrap();
    let b = Repo::open(b_dir.path()).unwrap();
    configure(&b);

    // Both publish v001 while offline from each other: A uploads first.
    let (va, err) = a.create_asset_version("ROCK", "Rock", "von A", true).unwrap();
    assert!(err.is_none(), "{err:?}");
    assert_eq!((va.number, va.published), (1, Some(true)));

    // B counted v001 too (no fetch yet), so its upload is renumbered to v002.
    write(b_dir.path(), "Assets/Rock.prefab", "rock B");
    commit_all(&b, "rock B");
    b.cli().run(&["update-ref", "refs/werk/remote/assets/ROCK/v001", "-d"]).ok();
    let (vb, err) = b.create_asset_version("ROCK", "Rock", "von B", true).unwrap();
    assert!(err.is_none(), "{err:?}");
    assert_eq!(vb.number, 2, "fetched before counting");

    // Force a real collision: B makes a local-only v003 while A publishes v003.
    let (va3, _) = a.create_asset_version("ROCK", "Rock", "A drei", false).unwrap();
    let (vb3, _) = b.create_asset_version("ROCK", "Rock", "B drei", false).unwrap();
    assert_eq!((va3.number, vb3.number), (3, 3));
    a.sync_asset_versions(true).unwrap();
    let report = b.sync_asset_versions(true).unwrap();
    assert_eq!(report.renumbered, vec![("ROCK".to_string(), 3, 4)]);
    let notes: Vec<(u32, String, Option<bool>)> =
        b.asset_versions("ROCK").unwrap().into_iter().map(|v| (v.number, v.note, v.published)).collect();
    assert_eq!(
        notes,
        vec![
            (4, "B drei".into(), Some(true)),
            (3, "A drei".into(), Some(true)),
            (2, "von B".into(), Some(true)),
            (1, "von A".into(), Some(true)),
        ]
    );

    // A gets B's versions on its next sync.
    a.sync_asset_versions(false).unwrap();
    assert_eq!(a.asset_versions("ROCK").unwrap().len(), 4);
}
