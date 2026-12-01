//! Materials saved by Unity 6 (built-in and URP), see `tests/data/*/`.
//! Each pair differs by the changes `MakeTestData.cs` made between the saves.

use std::path::{Path, PathBuf};

use werk_unity::{compare, read, GuidIndex, PropertyChange, UnityDiff};

fn data(set: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(set)
}

fn diff(set: &str, file: &str, index: &GuidIndex) -> UnityDiff {
    let load = |side: &str| {
        let bytes = std::fs::read(data(set).join(side).join(file)).unwrap();
        read(&bytes, file).unwrap()
    };
    compare(Some(&load("before")), Some(&load("after")), Some(index))
}

/// Real changes of the only object that has any, as (name, before, after).
fn real(d: &UnityDiff) -> Vec<(String, Option<String>, Option<String>)> {
    let mut objects = d.objects.iter().filter(|o| o.changes.iter().any(|c| !c.noise));
    let o = objects.next().expect("one changed object");
    assert!(objects.next().is_none(), "only one object changed: {:#?}", d.objects);
    o.changes.iter().filter(|c| !c.noise).map(|c: &PropertyChange| (c.name.clone(), c.before.clone(), c.after.clone())).collect()
}

fn s(v: &str) -> Option<String> {
    Some(v.to_string())
}

#[test]
fn builtin_material_changes() {
    let index = GuidIndex::scan(&data("unity6-builtin").join("after"));
    assert_eq!(index.len(), 5);
    let d = diff("unity6-builtin", "Assets/Materials/M_Test.mat", &index);
    let mut changes = real(&d);
    changes.sort();
    assert_eq!(
        changes,
        vec![
            ("m_CustomRenderQueue".into(), s("-1"), s("2450")),
            (
                "m_SavedProperties.m_Colors._Color".into(),
                s("RGBA(0.8, 0.2, 0.1, 1)"),
                s("RGBA(0.9, 0.3, 0.1, 1)")
            ),
            ("m_SavedProperties.m_Colors._EmissionColor".into(), s("RGBA(0, 0, 0, 1)"), s("RGBA(1, 0.5, 0, 1)")),
            ("m_SavedProperties.m_Floats._Glossiness".into(), s("0.4"), s("0.65")),
            ("m_SavedProperties.m_TexEnvs._BumpMap.m_Texture".into(), s("None"), s("Assets/Textures/T_Normal.png")),
            (
                "m_SavedProperties.m_TexEnvs._MainTex.m_Texture".into(),
                s("Assets/Textures/T_Brick.png"),
                s("Assets/Textures/T_Wall.png")
            ),
            ("m_ValidKeywords".into(), s(""), s("_EMISSION, _NORMALMAP")),
        ]
    );
}

#[test]
fn builtin_shader_swap() {
    let d = diff("unity6-builtin", "Assets/Materials/M_Swap.mat", &GuidIndex::default());
    assert_eq!(real(&d), vec![("m_Shader".into(), s("Standard (built-in)"), s("Unlit/Color (built-in)"))]);
}

#[test]
fn urp_material_changes() {
    let mut index = GuidIndex::scan(&data("unity6-urp").join("after"));
    // Shaders live in the package cache, which is not part of the test data.
    index.insert("933532a4fcc9baf4fa0491de14d08ed7", "Packages/com.unity.render-pipelines.universal/Shaders/Lit.shader");
    let d = diff("unity6-urp", "Assets/Materials/M_Test.mat", &index);
    let changes = real(&d);
    let get = |n: &str| changes.iter().find(|c| c.0 == n).map(|c| (c.1.clone(), c.2.clone()));
    assert_eq!(get("m_SavedProperties.m_Floats._Smoothness"), Some((s("0.4"), s("0.65"))));
    assert_eq!(
        get("m_SavedProperties.m_TexEnvs._BaseMap.m_Texture"),
        Some((s("Assets/Textures/T_Brick.png"), s("Assets/Textures/T_Wall.png")))
    );
    assert_eq!(get("m_SavedProperties.m_Colors._BaseColor"), Some((s("RGBA(0.8, 0.2, 0.1, 1)"), s("RGBA(0.9, 0.3, 0.1, 1)"))));
    assert_eq!(get("m_ValidKeywords"), Some((s(""), s("_EMISSION, _NORMALMAP"))));
    // URP keeps an AssetVersion MonoBehaviour in the file; it did not change.
    assert!(d.objects.iter().all(|o| o.class == "Material"));
}

#[test]
fn urp_shader_swap_resolves_package_shaders() {
    let mut index = GuidIndex::default();
    index.insert("933532a4fcc9baf4fa0491de14d08ed7", "Packages/com.unity.render-pipelines.universal/Shaders/Lit.shader");
    index.insert("650dd9526735d5b46b79224bc6e94025", "Packages/com.unity.render-pipelines.universal/Shaders/Unlit.shader");
    let d = diff("unity6-urp", "Assets/Materials/M_Swap.mat", &index);
    let changes = real(&d);
    assert!(changes.contains(&(
        "m_Shader".into(),
        s("Packages/com.unity.render-pipelines.universal/Shaders/Lit.shader"),
        s("Packages/com.unity.render-pipelines.universal/Shaders/Unlit.shader")
    )));
}

#[test]
fn reads_material_and_meta_headers() {
    let dir = data("unity6-urp").join("after/Assets/Materials");
    let mat = read(&std::fs::read(dir.join("M_Test.mat")).unwrap(), "M_Test.mat").unwrap();
    assert_eq!(mat.main_class.as_deref(), Some("Material"));
    assert_eq!(mat.main_name.as_deref(), Some("M_Test"));
    assert_eq!(mat.objects.len(), 2);
    assert!(mat.warnings.is_empty());

    let meta = read(&std::fs::read(dir.join("M_Test.mat.meta")).unwrap(), "M_Test.mat.meta").unwrap();
    assert_eq!(meta.main_class.as_deref(), Some("NativeFormatImporter"));
    assert_eq!(meta.guid.as_deref(), Some("1dc33ecfc848a4a1496f150578c0a290"));
}

#[test]
fn meta_guid_change_is_flagged() {
    let text = std::fs::read_to_string(data("unity6-urp").join("after/Assets/Materials/M_Test.mat.meta")).unwrap();
    let before = read(text.as_bytes(), "M_Test.mat.meta").unwrap();
    let changed = text.replace("1dc33ecfc848a4a1496f150578c0a290", "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    let after = read(changed.as_bytes(), "M_Test.mat.meta").unwrap();
    let d = compare(Some(&before), Some(&after), None);
    assert!(d.guid_changed);
}

#[test]
fn added_file_lists_values_without_noise() {
    let bytes = std::fs::read(data("unity6-builtin").join("after/Assets/Materials/M_Test.mat")).unwrap();
    let f = read(&bytes, "M_Test.mat").unwrap();
    let d = compare(None, Some(&f), None);
    assert_eq!(d.objects.len(), 1);
    let o = &d.objects[0];
    assert!(o.changes.iter().all(|c| c.before.is_none() && !c.noise));
    assert!(o.changes.iter().any(|c| c.name == "m_Name" && c.after.as_deref() == Some("M_Test")));
    assert!(!o.changes.iter().any(|c| c.name == "serializedVersion"));
}
