//! Dependencies read from real Unreal packages (`target/unreal-test`, skipped when it is missing).

use std::path::Path;

use werk_assets::{AssetInput, DepKind};
use werk_git::Repo;

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().flatten() {
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn input(name: &str, members: &[&str]) -> AssetInput {
    AssetInput {
        name: name.into(),
        kind: "prop".into(),
        description: None,
        members: members.iter().map(|s| s.to_string()).collect(),
        thumbnail: None,
    }
}

#[test]
fn unreal_references_between_assets() {
    let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/unreal-test/Content");
    if !sample.is_dir() {
        eprintln!("skipped: {} is missing", sample.display());
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    copy_dir(&sample, &dir.path().join("Content"));
    let repo = Repo::init(dir.path()).unwrap();
    let cli = repo.cli();
    cli.run(&["config", "user.name", "Test"]).unwrap();
    cli.run(&["config", "user.email", "test@example.com"]).unwrap();
    cli.run(&["config", "commit.gpgsign", "false"]).unwrap();
    cli.run(&["add", "-A"]).unwrap();
    cli.run(&["commit", "-m", "content"]).unwrap();

    let blueprints = werk_assets::create(&repo, input("Characters", &["Content/Blueprints/**"])).unwrap();
    let materials = werk_assets::create(&repo, input("Materials", &["Content/Materials/**"])).unwrap();

    for a in [&blueprints, &materials] {
        let d = werk_assets::dependencies(&repo, &a.id).unwrap();
        eprintln!("== {}: scanned {}, failed {:?}, unreal {}", a.name, d.scanned, d.failed, d.unreal);
        for n in &d.uses {
            eprintln!("  uses {:?} {} ({} links)", n.kind, n.name, n.links.len());
        }
        for n in &d.used_by {
            eprintln!("  used by {} ({} links)", n.name, n.links.len());
        }
        assert!(d.unreal);
        assert!(d.failed.is_empty());
        // Its own two packages plus the other asset's two (for "used by").
        assert_eq!(d.scanned, 4);
        assert!(d.uses.iter().any(|n| n.kind == DepKind::External), "engine packages are referenced");
    }
}
