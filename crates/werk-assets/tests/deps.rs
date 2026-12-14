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
        thumbnail_image: None,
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

fn write(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
}

fn meta(guid: &str) -> String {
    format!("fileFormatVersion: 2\nguid: {guid}\nNativeFormatImporter:\n  mainObjectFileID: 0\n")
}

const ROCK_FBX: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const ROCK_MAT: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const ROCK_TEX: &str = "cccccccccccccccccccccccccccccccc";
const ROCK_PREFAB: &str = "dddddddddddddddddddddddddddddddd";
const LIT: &str = "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee";
const GONE: &str = "ffffffffffffffffffffffffffffffff";

#[test]
fn unity_references_between_assets() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "Game/ProjectSettings/ProjectVersion.txt", "m_EditorVersion: 6000.0.23f1\n");
    write(root, "Game/Library/PackageCache/com.unity.render-pipelines.universal@17.0.3/Shaders/Lit.shader.meta", &meta(LIT));
    // Props: a model whose import settings remap its material, the material, its texture.
    write(root, "Game/Assets/Props/Rock.fbx", "binary model");
    write(
        root,
        "Game/Assets/Props/Rock.fbx.meta",
        &format!(
            "fileFormatVersion: 2\nguid: {ROCK_FBX}\nModelImporter:\n  externalObjects:\n  - first:\n      type: UnityEngine:Material\n    second: {{fileID: 2100000, guid: {ROCK_MAT}, type: 2}}\n"
        ),
    );
    write(
        root,
        "Game/Assets/Props/M_Rock.mat",
        &format!(
            "%YAML 1.1\n--- !u!21 &2100000\nMaterial:\n  m_Shader: {{fileID: 4800000, guid: {LIT}, type: 3}}\n  m_Texture: {{fileID: 2800000, guid: {ROCK_TEX}, type: 3}}\n  m_Other: {{fileID: 2800000, guid: {GONE}, type: 3}}\n"
        ),
    );
    write(root, "Game/Assets/Props/M_Rock.mat.meta", &meta(ROCK_MAT));
    write(root, "Game/Assets/Props/T_Rock.png", "png");
    write(root, "Game/Assets/Props/T_Rock.png.meta", &meta(ROCK_TEX));
    // Level: a prefab that uses the model and the built-in cube.
    write(
        root,
        "Game/Assets/Level/Rocks.prefab",
        &format!(
            "%YAML 1.1\n--- !u!33 &1\nMeshFilter:\n  m_Mesh: {{fileID: 4300000, guid: {ROCK_FBX}, type: 3}}\n--- !u!33 &2\nMeshFilter:\n  m_Mesh: {{fileID: 10202, guid: 0000000000000000e000000000000000, type: 0}}\n"
        ),
    );
    write(root, "Game/Assets/Level/Rocks.prefab.meta", &meta(ROCK_PREFAB));
    write(root, "Game/Assets/Level/Binary.asset", "\0\0\0\x16binary");
    write(root, "Game/Assets/Level/Binary.asset.meta", &meta("12121212121212121212121212121212"));

    let repo = Repo::init(root).unwrap();
    let cli = repo.cli();
    cli.run(&["config", "user.name", "Test"]).unwrap();
    cli.run(&["config", "user.email", "test@example.com"]).unwrap();
    cli.run(&["config", "commit.gpgsign", "false"]).unwrap();
    std::fs::write(root.join(".gitignore"), "Library/\n").unwrap();
    cli.run(&["add", "-A"]).unwrap();
    cli.run(&["commit", "-m", "content"]).unwrap();

    let props = werk_assets::create(&repo, input("Props", &["Game/Assets/Props/**"])).unwrap();
    let level = werk_assets::create(&repo, input("Level", &["Game/Assets/Level/**"])).unwrap();

    let d = werk_assets::dependencies(&repo, &props.id).unwrap();
    assert!(d.unity && !d.unreal);
    // Files of other assets are read too (for "used by"), the binary one among them.
    assert_eq!(d.failed.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["Game/Assets/Level/Binary.asset"]);
    let internal: Vec<_> = d.internal.iter().map(|l| (l.from.as_str(), l.to.as_str())).collect();
    assert!(internal.contains(&("Game/Assets/Props/Rock.fbx", "Game/Assets/Props/M_Rock.mat")), "{internal:?}");
    assert!(internal.contains(&("Game/Assets/Props/M_Rock.mat", "Game/Assets/Props/T_Rock.png")), "{internal:?}");
    let shader = d.uses.iter().find(|n| n.kind == DepKind::External).expect("the URP shader");
    assert_eq!(shader.id, "com.unity.render-pipelines.universal/Shaders/Lit.shader");
    assert!(d.uses.iter().any(|n| n.kind == DepKind::Missing && n.id == format!("GUID {GONE}")));
    assert_eq!(d.used_by.len(), 1);
    assert_eq!(d.used_by[0].id, level.id);
    assert_eq!(d.used_by[0].links[0].from, "Game/Assets/Level/Rocks.prefab");
    assert_eq!(d.used_by[0].links[0].to, "Game/Assets/Props/Rock.fbx");

    let d = werk_assets::dependencies(&repo, &level.id).unwrap();
    let asset = d.uses.iter().find(|n| n.kind == DepKind::Asset).expect("uses Props");
    assert_eq!(asset.id, props.id);
    assert!(d.uses.iter().any(|n| n.kind == DepKind::External && n.name == "Unity built-in resources"));
    assert_eq!(d.failed.len(), 1, "the binary asset");
    assert!(d.failed[0].1.contains("Force Text"));
}
