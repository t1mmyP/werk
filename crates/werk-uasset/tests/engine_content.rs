//! Reads every package of a local Unreal Engine install as a robustness test.
//!
//! Engine content is not ours to commit, so this test uses the installed engine:
//! `WERK_UE_DIR` (default `C:/Program Files/Epic Games/UE_5.3`). Without an
//! install the test passes without checking anything.

use std::path::{Path, PathBuf};

fn engine_dir() -> Option<PathBuf> {
    let dir = std::env::var_os("WERK_UE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:/Program Files/Epic Games/UE_5.3"));
    dir.is_dir().then_some(dir)
}

fn packages(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            packages(&p, out);
        } else if matches!(p.extension().and_then(|x| x.to_str()), Some("uasset" | "umap")) {
            out.push(p);
        }
    }
}

#[test]
fn reads_all_engine_packages() {
    let Some(root) = engine_dir() else {
        eprintln!("no Unreal Engine install found, skipping");
        return;
    };
    let mut files = Vec::new();
    for sub in ["Templates", "Engine/Content"] {
        packages(&root.join(sub), &mut files);
    }
    assert!(!files.is_empty());

    let (mut ok, mut unsupported, mut with_thumb, mut with_class) = (0, 0, 0, 0);
    let mut failures = Vec::new();
    for f in &files {
        let data = std::fs::read(f).unwrap();
        match werk_uasset::read(&data) {
            Ok(info) => {
                ok += 1;
                with_thumb += info.thumbnail.is_some() as usize;
                with_class += info.asset_class.is_some() as usize;
                // Packages last saved before UE 4.20 (file version 518) keep some
                // long-gone layouts (pins as objects, old animation data); their
                // properties may be partly unreadable, which is reported, not fatal.
                if !info.warnings.is_empty() && info.file_version_ue4 >= 518 {
                    failures.push(format!("{}: {:?}", f.display(), info.warnings));
                }
            }
            Err(werk_uasset::Error::Unsupported(_)) => unsupported += 1,
            Err(e) => failures.push(format!("{}: {e}", f.display())),
        }
    }
    eprintln!(
        "{} packages: {ok} read ({with_class} with asset class, {with_thumb} with thumbnail), {unsupported} unsupported",
        files.len()
    );
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn reads_a_blueprint() {
    let Some(root) = engine_dir() else { return };
    let path = root.join("Templates/TP_ThirdPersonBP/Content/ThirdPerson/Blueprints/BP_ThirdPersonCharacter.uasset");
    let Ok(data) = std::fs::read(path) else { return };
    let info = werk_uasset::read(&data).unwrap();
    assert_eq!(info.asset_class.as_deref(), Some("Blueprint"));
    assert_eq!(info.asset_name.as_deref(), Some("BP_ThirdPersonCharacter"));
    assert!(info.objects.iter().any(|o| o.class == "EdGraph" && o.path.ends_with(":EventGraph")));
    assert!(info.references.iter().any(|r| r == "/Script/Engine"));
    assert!(info.saved_by.as_deref().unwrap_or("").starts_with("5."));
}
