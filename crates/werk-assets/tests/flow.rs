use std::path::Path;

use werk_assets::{AssetInput, DirtyAction, RestoreMode};
use werk_git::Repo;

fn setup() -> (tempfile::TempDir, Repo) {
    let dir = tempfile::tempdir().unwrap();
    let repo = Repo::init(dir.path()).unwrap();
    let cli = repo.cli();
    cli.run(&["config", "user.name", "Test"]).unwrap();
    cli.run(&["config", "user.email", "test@example.com"]).unwrap();
    cli.run(&["config", "commit.gpgsign", "false"]).unwrap();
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

fn input(name: &str, members: &[&str]) -> AssetInput {
    AssetInput {
        name: name.into(),
        kind: "character".into(),
        description: None,
        members: members.iter().map(|s| s.to_string()).collect(),
        thumbnail: None,
        thumbnail_image: None,
    }
}

#[test]
fn create_rename_publish_test_and_overwrite() {
    let (dir, repo) = setup();
    let root = dir.path();
    write(root, "Unity/Assets/Hero/Hero.prefab", "prefab 1");
    write(root, "Unity/Assets/Hero/Hero.prefab.meta", "guid");
    write(root, "source/hero.blend", "blend 1");
    write(root, "README.md", "hi");
    repo.cli().stage_all().unwrap();
    repo.commit("init", false).unwrap();

    let hero = werk_assets::create(&repo, input("Hero", &["Unity/Assets/Hero/", "source/*.blend"])).unwrap();
    assert_eq!(hero.path, ".werk/assets/hero.toml");
    assert!(!hero.manifest_dirty, "manifest is committed");
    assert!(repo.status().unwrap().is_empty());
    assert!(werk_assets::create(&repo, input("hero", &["x"])).is_err(), "names are unique");

    let v1 = werk_assets::publish(&repo, &hero.id, "Blockout", None, true).unwrap().version;
    assert_eq!(v1.label, "v001");

    // Change the asset; publishing needs a commit message for the open changes.
    write(root, "Unity/Assets/Hero/Hero.prefab", "prefab 2");
    write(root, "source/hero.blend", "blend 2");
    assert!(werk_assets::publish(&repo, &hero.id, "", None, false).is_err());
    let v2 = werk_assets::publish(&repo, &hero.id, "Final", Some("Hero detail pass"), false).unwrap().version;
    assert_eq!(v2.label, "v002");

    // Rename: versions stay, the file follows the name.
    let renamed = werk_assets::update(&repo, &hero.id, input("Hero Main", &["Unity/Assets/Hero/", "source/*.blend"])).unwrap();
    assert_eq!(renamed.path, ".werk/assets/hero-main.toml");
    assert_eq!(renamed.version_count, 2);
    assert!(!root.join(".werk/assets/hero.toml").exists());
    let d = werk_assets::detail(&repo, &hero.id).unwrap();
    assert_eq!(d.versions[1].asset_name.as_deref(), Some("Hero"), "name at that time");
    // Hero.prefab (its .meta counts with it) and hero.blend.
    assert_eq!(d.files.count, 2);
    assert_eq!(d.files.paths.len(), 3);
    assert!(!d.asset.changed_since_latest);

    // Test v001 with a local edit in the way: stash it, then discard the test.
    write(root, "source/hero.blend", "blend local");
    assert!(werk_assets::restore(&repo, &hero.id, 1, RestoreMode::Test, DirtyAction::Abort).is_err());
    let r = werk_assets::restore(&repo, &hero.id, 1, RestoreMode::Test, DirtyAction::Stash).unwrap();
    assert!(r.stashed);
    assert_eq!(read(root, "source/hero.blend").as_deref(), Some("blend 1"));
    assert_eq!(read(root, "Unity/Assets/Hero/Hero.prefab").as_deref(), Some("prefab 1"));
    let test = werk_assets::test_state(&repo).unwrap().unwrap();
    assert_eq!((test.asset_name.as_str(), test.label.as_str()), ("Hero Main", "v001"));
    assert!(werk_assets::restore(&repo, &hero.id, 2, RestoreMode::Overwrite, DirtyAction::Discard).is_err(), "one test at a time");

    werk_assets::discard_test(&repo).unwrap();
    assert!(werk_assets::test_state(&repo).unwrap().is_none());
    assert_eq!(read(root, "source/hero.blend").as_deref(), Some("blend local"), "earlier change is back");
    assert_eq!(read(root, "Unity/Assets/Hero/Hero.prefab").as_deref(), Some("prefab 2"));

    // Test again (throwing the local edit away) and keep it.
    werk_assets::restore(&repo, &hero.id, 1, RestoreMode::Test, DirtyAction::Discard).unwrap();
    werk_assets::keep_test(&repo).unwrap();
    assert!(repo.status().unwrap().is_empty());
    assert_eq!(read(root, "source/hero.blend").as_deref(), Some("blend 1"));
    let head = repo.log(1).unwrap();
    assert_eq!(head[0].commit.summary, "Restore Hero Main to v001");
    assert!(werk_assets::detail(&repo, &hero.id).unwrap().asset.changed_since_latest);

    // Overwrite with v002 commits right away.
    werk_assets::restore(&repo, &hero.id, 2, RestoreMode::Overwrite, DirtyAction::Abort).unwrap();
    assert!(repo.status().unwrap().is_empty());
    assert_eq!(read(root, "source/hero.blend").as_deref(), Some("blend 2"));
    assert!(werk_assets::restore(&repo, &hero.id, 2, RestoreMode::Overwrite, DirtyAction::Abort).is_err(), "nothing to do");

    werk_assets::delete(&repo, &hero.id).unwrap();
    assert!(werk_assets::list(&repo).unwrap().assets.is_empty());
    assert_eq!(read(root, "source/hero.blend").as_deref(), Some("blend 2"), "files stay");
}
