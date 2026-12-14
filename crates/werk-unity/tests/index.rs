//! GUID index over a small Unity project written to a temp folder.

use std::path::Path;

use werk_unity::{find_projects, GuidIndex, Location};

fn write(root: &Path, path: &str, text: &str) {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, text).unwrap();
}

fn meta(guid: &str) -> String {
    format!("fileFormatVersion: 2\nguid: {guid}\nDefaultImporter:\n")
}

#[test]
fn index_of_a_project() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    write(root, "Game/ProjectSettings/ProjectVersion.txt", "m_EditorVersion: 6000.0.23f1\n");
    write(root, "Game/Assets/Props/Rock.fbx.meta", &meta("11111111111111111111111111111111"));
    write(root, "Game/Assets/Props.meta", &meta("22222222222222222222222222222222"));
    write(root, "Game/Assets/Ignored~/X.mat.meta", &meta("33333333333333333333333333333333"));
    write(root, "Game/Packages/com.studio.tools/Runtime/Tool.cs.meta", &meta("44444444444444444444444444444444"));
    write(
        root,
        "Game/Library/PackageCache/com.unity.render-pipelines.universal@17.0.3/Shaders/Lit.shader.meta",
        &meta("55555555555555555555555555555555"),
    );
    write(root, "Other/Assets/Not.meta", &meta("66666666666666666666666666666666"));

    // The ProjectSettings marker wins over a bare Assets folder.
    let projects = find_projects(root, 3);
    assert_eq!(projects, ["Game"]);

    let index = GuidIndex::build(root, &projects);
    assert_eq!(index.get("11111111111111111111111111111111"), Some(&Location::Project("Game/Assets/Props/Rock.fbx".into())));
    assert_eq!(index.get("22222222222222222222222222222222"), Some(&Location::Project("Game/Assets/Props".into())));
    assert_eq!(index.get("33333333333333333333333333333333"), None);
    assert_eq!(
        index.get("44444444444444444444444444444444"),
        Some(&Location::Project("Game/Packages/com.studio.tools/Runtime/Tool.cs".into()))
    );
    assert_eq!(
        index.get("55555555555555555555555555555555"),
        Some(&Location::Package("com.unity.render-pipelines.universal/Shaders/Lit.shader".into()))
    );
    assert_eq!(index.guid_of("Game/Assets/Props/Rock.fbx"), Some("11111111111111111111111111111111"));
    assert_eq!(index.len(), 4);
}

#[test]
fn bare_assets_folder() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "Assets/Rock.mat.meta", &meta("11111111111111111111111111111111"));
    assert_eq!(find_projects(dir.path(), 2), [""]);
}
