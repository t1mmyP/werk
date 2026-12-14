use std::io::Cursor;
use std::path::Path;

use base64::Engine as _;
use werk_assets::{thumbs, AssetInput};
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

fn write(root: &Path, path: &str, bytes: &[u8]) {
    let full = root.join(path);
    std::fs::create_dir_all(full.parent().unwrap()).unwrap();
    std::fs::write(full, bytes).unwrap();
}

fn png(w: u32, h: u32, rgb: [u8; 3]) -> Vec<u8> {
    let img = image::RgbImage::from_pixel(w, h, image::Rgb(rgb));
    let mut out = Vec::new();
    img.write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).unwrap();
    out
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

fn meta(root: &Path, file: &str, guid: &str) {
    write(root, &format!("{file}.meta"), format!("fileFormatVersion: 2\nguid: {guid}\n").as_bytes());
}

const G_PREFAB: &str = "11111111111111111111111111111111";
const G_MAT: &str = "22222222222222222222222222222222";
const G_COLOR: &str = "33333333333333333333333333333333";
const G_NORMAL: &str = "44444444444444444444444444444444";
const G_OTHER_MAT: &str = "55555555555555555555555555555555";
const G_OTHER: &str = "66666666666666666666666666666666";

#[test]
fn unity_uses_the_main_texture_of_the_most_used_material() {
    let (dir, repo) = setup();
    let root = dir.path();
    write(root, "Game/ProjectSettings/ProjectVersion.txt", b"m_EditorVersion: 6000.0.1f1\n");
    // The scene uses the prefab three times and the other material once.
    let scene = format!(
        "%YAML 1.1\n--- !u!1001 &1\nPrefabInstance:\n  m_SourcePrefab: {{fileID: 100100000, guid: {G_PREFAB}, type: 3}}\n\
         --- !u!1001 &2\nPrefabInstance:\n  m_SourcePrefab: {{fileID: 100100000, guid: {G_PREFAB}, type: 3}}\n\
         --- !u!1001 &3\nPrefabInstance:\n  m_SourcePrefab: {{fileID: 100100000, guid: {G_PREFAB}, type: 3}}\n\
         --- !u!23 &4\nMeshRenderer:\n  m_Materials:\n  - {{fileID: 2100000, guid: {G_OTHER_MAT}, type: 2}}\n"
    );
    write(root, "Game/Assets/Demo.unity", scene.as_bytes());
    meta(root, "Game/Assets/Demo.unity", "99999999999999999999999999999999");
    let prefab = format!("%YAML 1.1\n--- !u!23 &1\nMeshRenderer:\n  m_Materials:\n  - {{fileID: 2100000, guid: {G_MAT}, type: 2}}\n");
    write(root, "Game/Assets/Plane.prefab", prefab.as_bytes());
    meta(root, "Game/Assets/Plane.prefab", G_PREFAB);
    let mat = |main: &str, normal: Option<&str>| {
        let mut s = String::from("%YAML 1.1\n--- !u!21 &2100000\nMaterial:\n  m_SavedProperties:\n    m_TexEnvs:\n");
        if let Some(n) = normal {
            s += &format!("    - _BumpMap:\n        m_Texture: {{fileID: 2800000, guid: {n}, type: 3}}\n");
        }
        s += &format!("    - _BaseMap:\n        m_Texture: {{fileID: 2800000, guid: {main}, type: 3}}\n        m_Scale: {{x: 1, y: 1}}\n");
        s
    };
    write(root, "Game/Assets/Plane.mat", mat(G_COLOR, Some(G_NORMAL)).as_bytes());
    meta(root, "Game/Assets/Plane.mat", G_MAT);
    write(root, "Game/Assets/Ground.mat", mat(G_OTHER, None).as_bytes());
    meta(root, "Game/Assets/Ground.mat", G_OTHER_MAT);
    write(root, "Game/Assets/Textures/Plane_Color.png", &png(1024, 600, [200, 30, 30]));
    meta(root, "Game/Assets/Textures/Plane_Color.png", G_COLOR);
    write(root, "Game/Assets/Textures/Plane_Normal.png", &png(16, 16, [128, 128, 255]));
    meta(root, "Game/Assets/Textures/Plane_Normal.png", G_NORMAL);
    write(root, "Game/Assets/Textures/Ground.png", &png(16, 16, [10, 120, 10]));
    meta(root, "Game/Assets/Textures/Ground.png", G_OTHER);

    let pic = thumbs::auto_picture(&repo, &["Game/Assets/Demo.unity".into()]).unwrap().expect("a picture");
    assert_eq!(pic.source.as_deref(), Some("Game/Assets/Textures/Plane_Color.png"));
    assert_eq!(pic.mime, "image/jpeg");
    let img = image::load_from_memory(&pic.bytes).unwrap();
    assert_eq!((img.width(), img.height()), (512, 300));

    // A folder of textures: the color map, not the normal map.
    let pic = thumbs::auto_picture(&repo, &["Game/Assets/Textures/Plane_*".into()]).unwrap().unwrap();
    assert_eq!(pic.source.as_deref(), Some("Game/Assets/Textures/Plane_Color.png"));
}

#[test]
fn custom_picture_is_stored_committed_and_removed() {
    let (dir, repo) = setup();
    let root = dir.path();
    write(root, "art/rock.fbx", b"model");
    let data = format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(png(8, 8, [1, 2, 3])));
    let mut i = input("Rock", &["art/rock.fbx"]);
    i.thumbnail_image = Some(data.clone());
    let a = werk_assets::create(&repo, i).unwrap();
    let path = a.thumbnail.clone().expect("custom picture");
    assert!(path.starts_with(&format!(".werk/assets/thumbnails/{}-", a.id)) && path.ends_with(".png"), "{path}");
    assert!(root.join(&path).is_file());
    assert!(repo.in_head(&path), "committed with the manifest");
    let pic = thumbs::asset_picture(&repo, &a.id).unwrap().unwrap();
    assert_eq!(pic.source.as_deref(), Some(path.as_str()));

    // Saving with the same path keeps it; going back to automatic removes it.
    let mut keep = input("Rock", &["art/rock.fbx"]);
    keep.thumbnail = Some(path.clone());
    werk_assets::update(&repo, &a.id, keep).unwrap();
    assert!(root.join(&path).is_file());
    let auto = werk_assets::update(&repo, &a.id, input("Rock", &["art/rock.fbx"])).unwrap();
    assert_eq!(auto.thumbnail, None);
    assert!(!root.join(&path).exists());
    assert!(!repo.in_head(&path));

    // A new picture, then removing the asset takes it along.
    let mut again = input("Rock", &["art/rock.fbx"]);
    again.thumbnail_image = Some(data);
    let path = werk_assets::update(&repo, &a.id, again).unwrap().thumbnail.unwrap();
    assert!(repo.in_head(&path));
    werk_assets::delete(&repo, &a.id).unwrap();
    assert!(!root.join(&path).exists() && !repo.in_head(&path));
}

#[test]
fn rejects_other_formats_and_paths_outside() {
    let (dir, repo) = setup();
    write(dir.path(), "a.txt", b"x");
    let mut i = input("A", &["a.txt"]);
    i.thumbnail_image = Some("data:image/gif;base64,R0lGODlhAQABAAAAACw=".into());
    assert!(werk_assets::create(&repo, i).is_err());
    let mut i = input("A", &["a.txt"]);
    i.thumbnail = Some("../secret.png".into());
    assert!(werk_assets::create(&repo, i).is_err());
}
