//! Engine presets: the project templates an installed engine version ships
//! with (Unreal's `Templates/TP_*`, Unity's `ProjectTemplates/*.tgz`), plus a
//! "Blank" preset for every engine werk. can create a project for.
//!
//! Creating a project from a preset follows what the engine's own project
//! browser does, so the result opens like a project made in the engine.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use serde::Serialize;
use werk_project::EngineKind;

use crate::error::{Error, Result};
use crate::scaffold::Vars;

/// Id of the preset every engine has: an empty project.
pub const BLANK: &str = "blank";

/// One starting point offered for an engine version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnginePreset {
    /// Unreal: template folder (`TP_ThirdPersonBP`), Unity: package file name, else [`BLANK`].
    pub id: String,
    pub name: String,
    pub description: String,
    /// Group in the list ("Games", "Architecture", ...); `None` = ungrouped.
    pub category: Option<String>,
    /// Needs a C++ compiler before the project opens (Unreal C++ templates).
    pub cpp: bool,
    /// The empty project, preselected.
    pub blank: bool,
    /// The engine has a preview image for it (see [`thumbnail`]).
    pub has_thumbnail: bool,
}

impl EnginePreset {
    fn blank(description: &str) -> Self {
        Self {
            id: BLANK.into(),
            name: "Blank".into(),
            description: description.into(),
            category: None,
            cpp: false,
            blank: true,
            has_thumbnail: false,
        }
    }
}

/// Presets for `kind` with the installation at `exe` (editor executable / .app).
/// Empty when werk. cannot create an engine project for this program.
pub fn list(kind: EngineKind, exe: Option<&Path>) -> Vec<EnginePreset> {
    match kind {
        EngineKind::Unreal => match exe.and_then(unreal_templates_dir) {
            Some(dir) => unreal_list(&dir),
            None => vec![EnginePreset::blank("An empty project with the default configuration.")],
        },
        EngineKind::Unity => match exe {
            Some(exe) => unity_list(exe),
            None => Vec::new(),
        },
        EngineKind::Godot => vec![EnginePreset::blank("A project.godot with the Forward+ renderer.")],
        EngineKind::TouchDesigner => vec![EnginePreset::blank("An empty .toe – the file TouchDesigner itself starts a new project from.")],
        EngineKind::Generic => Vec::new(),
    }
}

/// Preview image of a preset, if the engine ships one.
pub fn thumbnail(kind: EngineKind, exe: Option<&Path>, id: &str) -> Option<PathBuf> {
    if kind != EngineKind::Unreal || !is_plain_name(id) {
        return None;
    }
    let dir = unreal_templates_dir(exe?)?.join(id).join("Media");
    [format!("{id}.png"), format!("{id}_Preview.png")].into_iter().map(|f| dir.join(f)).find(|p| p.is_file())
}

/// Creates the engine project for `preset` (default: blank) in `dir`.
pub fn create(kind: EngineKind, exe: Option<&Path>, preset: Option<&str>, dir: &Path, vars: &Vars) -> Result<()> {
    let preset = preset.filter(|p| !p.is_empty()).unwrap_or(BLANK);
    std::fs::create_dir_all(dir)?;
    match kind {
        EngineKind::Unreal => match exe.and_then(unreal_templates_dir) {
            Some(templates) => {
                let id = if preset == BLANK { blank_unreal_template(&templates).ok_or_else(|| missing("Blank"))? } else { preset.to_string() };
                if !is_plain_name(&id) || !templates.join(&id).is_dir() {
                    return Err(missing(&id));
                }
                unreal_create(&templates, &id, dir, vars)
            }
            None if preset == BLANK => unreal_fallback(dir, vars),
            None => Err(Error::Invalid("pick an Unreal installation to create the project from this template".into())),
        },
        EngineKind::Unity => unity_create(exe, preset, dir),
        EngineKind::Godot => godot_create(dir, vars),
        EngineKind::TouchDesigner => touchdesigner_create(exe, dir, vars),
        EngineKind::Generic => Ok(()),
    }
}

fn missing(id: &str) -> Error {
    Error::Invalid(format!("template {id} not found in this engine installation"))
}

/// A single path component, so ids from the UI cannot point elsewhere.
fn is_plain_name(s: &str) -> bool {
    !s.is_empty() && s != "." && s != ".." && !s.contains(['/', '\\', ':'])
}

// ---------------------------------------------------------------- Unreal ----

/// `<UE_5.7>/Templates` for the editor executable in `<UE_5.7>/Engine/Binaries/<Platform>/`.
fn unreal_templates_dir(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().map(|a| a.join("Templates")).find(|t| t.join("TemplateResources").is_dir() || t.join("TP_Blank").is_dir())
}

fn blank_unreal_template(templates: &Path) -> Option<String> {
    ["TP_BlankBP", "TP_Blank"].into_iter().find(|t| templates.join(t).is_dir()).map(str::to_string)
}

const CATEGORIES: &[(&str, &str)] = &[
    ("games", "Games"),
    ("me", "Film, Video & Live Events"),
    ("aec", "Architecture"),
    ("mfg", "Automotive & Product Design"),
    ("sim", "Simulation"),
];

fn unreal_list(templates: &Path) -> Vec<EnginePreset> {
    let mut out: Vec<(usize, String, EnginePreset)> = Vec::new();
    for entry in std::fs::read_dir(templates).into_iter().flatten().flatten() {
        let id = entry.file_name().to_string_lossy().into_owned();
        let dir = entry.path();
        let Ok(text) = std::fs::read_to_string(dir.join("Config").join("TemplateDefs.ini")) else { continue };
        let defs = Defs::parse(&text);
        let category_key = defs.first("Categories").unwrap_or("Games").to_ascii_lowercase();
        let category_rank = CATEGORIES.iter().position(|(k, _)| *k == category_key).unwrap_or(CATEGORIES.len());
        let category = CATEGORIES.get(category_rank).map(|(_, l)| l.to_string()).unwrap_or_else(|| category_key.clone());
        let blank = defs.first("bIsBlank").is_some_and(|v| v.eq_ignore_ascii_case("true"));
        let name = defs.localized("LocalizedDisplayNames").unwrap_or_else(|| id.trim_start_matches("TP_").to_string());
        let sort = defs.first("SortKey").map(|s| s.trim_matches('"').to_string()).unwrap_or_else(|| name.clone());
        let preset = EnginePreset {
            has_thumbnail: dir.join("Media").join(format!("{id}.png")).is_file(),
            description: defs.localized("LocalizedDescriptions").unwrap_or_default(),
            cpp: dir.join("Source").is_dir(),
            category: Some(category),
            blank,
            name,
            id,
        };
        out.push((category_rank, sort, preset));
    }
    // The games blank first (the default), then by category and the engine's sort key;
    // Blueprint before C++ for the same template.
    out.sort_by(|a, b| {
        let key = |(rank, sort, p): &(usize, String, EnginePreset)| {
            (!(p.blank && *rank == 0), *rank, !p.blank, sort.to_ascii_lowercase(), p.name.clone(), p.cpp)
        };
        key(a).cmp(&key(b))
    });
    out.into_iter().map(|(_, _, p)| p).collect()
}

/// `Config/TemplateDefs.ini` of an Unreal template: repeated `Key=Value` lines.
struct Defs {
    entries: Vec<(String, String)>,
}

impl Defs {
    fn parse(text: &str) -> Self {
        let entries = text
            .lines()
            .map(str::trim)
            .filter(|l| !l.starts_with(';') && !l.starts_with('['))
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect();
        Self { entries }
    }

    fn all(&self, key: &str) -> Vec<&str> {
        self.entries.iter().filter(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str()).collect()
    }

    fn first(&self, key: &str) -> Option<&str> {
        self.all(key).into_iter().next()
    }

    /// The English text of a `(Language="en",Text="…")` entry.
    fn localized(&self, key: &str) -> Option<String> {
        let mut any = None;
        for v in self.all(key) {
            let text = quoted(v, "Text");
            if quoted(v, "Language").as_deref() == Some("en") {
                return text;
            }
            any = any.or(text);
        }
        any
    }
}

/// Position right after `key=` in an Unreal struct literal, matching whole keys only.
fn after_key(s: &str, key: &str) -> Option<usize> {
    let pat = format!("{key}=");
    let mut from = 0;
    while let Some(i) = s[from..].find(&pat).map(|i| i + from) {
        let before = s[..i].chars().next_back();
        if before.is_none_or(|c| c == '(' || c == ',' || c.is_whitespace()) {
            return Some(i + pat.len());
        }
        from = i + pat.len();
    }
    None
}

/// `Key="value"` inside `(…)`.
fn quoted(s: &str, key: &str) -> Option<String> {
    let rest = s[after_key(s, key)?..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => out.push('\n'),
                Some(c) => out.push(c),
                None => break,
            },
            '"' => return Some(out),
            c => out.push(c),
        }
    }
    None
}

/// `Key=(a,"b")` inside `(…)`, quotes removed. A bare value is a list of one.
fn list_of(s: &str, key: &str) -> Vec<String> {
    let Some(i) = after_key(s, key) else { return Vec::new() };
    let rest = s[i..].trim_start();
    let inner = match rest.strip_prefix('(') {
        Some(r) => &r[..r.find(')').unwrap_or(r.len())],
        None => &rest[..rest.find([',', ')']).unwrap_or(rest.len())],
    };
    inner.split(',').map(|p| p.trim().trim_matches('"').to_string()).filter(|p| !p.is_empty()).collect()
}

fn flag(s: &str, key: &str) -> bool {
    after_key(s, key).is_some_and(|i| s[i..].trim_start().to_ascii_lowercase().starts_with("true"))
}

struct Replacement {
    extensions: Vec<String>,
    from: String,
    to: String,
    case_sensitive: bool,
}

impl Replacement {
    fn applies_to(&self, path: &Path) -> bool {
        let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        self.extensions.iter().any(|e| e.eq_ignore_ascii_case(&ext))
    }

    fn apply(&self, text: &str) -> String {
        if self.case_sensitive {
            text.replace(&self.from, &self.to)
        } else {
            replace_ignore_case(text, &self.from, &self.to)
        }
    }
}

fn replace_ignore_case(text: &str, from: &str, to: &str) -> String {
    if from.is_empty() {
        return text.to_string();
    }
    let lower = text.to_ascii_lowercase();
    let needle = from.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut last = 0;
    for (i, _) in lower.match_indices(&needle) {
        if i < last {
            continue;
        }
        out.push_str(&text[last..i]);
        out.push_str(to);
        last = i + from.len();
    }
    out.push_str(&text[last..]);
    out
}

/// Fills in `%TEMPLATENAME%`, `%PROJECTNAME%` and their `_UPPERCASE`/`_LOWERCASE` forms.
fn placeholders(s: &str, template: &str, project: &str) -> String {
    s.replace("%TEMPLATENAME_UPPERCASE%", &template.to_uppercase())
        .replace("%TEMPLATENAME_LOWERCASE%", &template.to_lowercase())
        .replace("%TEMPLATENAME%", template)
        .replace("%PROJECTNAME_UPPERCASE%", &project.to_uppercase())
        .replace("%PROJECTNAME_LOWERCASE%", &project.to_lowercase())
        .replace("%PROJECTNAME%", project)
}

/// Copies an Unreal template the way the editor's project browser does: skips
/// what `TemplateDefs.ini` ignores, renames folders, files and names inside
/// source/config files, adds the shared content packs and writes the .uproject.
fn unreal_create(templates: &Path, id: &str, dir: &Path, vars: &Vars) -> Result<()> {
    let src = templates.join(id);
    let name = unreal_name(&vars.name);
    let defs = Defs::parse(&std::fs::read_to_string(src.join("Config").join("TemplateDefs.ini")).unwrap_or_default());
    let ph = |s: &str| placeholders(s, id, &name);

    let folders_to_ignore: Vec<String> = defs.all("FoldersToIgnore").into_iter().map(|f| ph(f.trim_matches('"')).replace('\\', "/")).collect();
    let mut files_to_ignore: Vec<String> = defs.all("FilesToIgnore").into_iter().map(|f| ph(f.trim_matches('"')).replace('\\', "/")).collect();
    files_to_ignore.push(format!("{id}.uproject"));
    let folder_renames: Vec<(String, String)> = defs
        .all("FolderRenames")
        .into_iter()
        .filter_map(|v| Some((ph(&quoted(v, "From")?), ph(&quoted(v, "To")?))))
        .collect();
    let rules = |key: &str| -> Vec<Replacement> {
        defs.all(key)
            .into_iter()
            .filter_map(|v| {
                Some(Replacement {
                    extensions: list_of(v, "Extensions"),
                    from: ph(&quoted(v, "From")?),
                    to: ph(&quoted(v, "To")?),
                    case_sensitive: flag(v, "bCaseSensitive"),
                })
            })
            .collect()
    };
    let filename_rules = rules("FilenameReplacements");
    let content_rules = rules("ReplacementsInFiles");

    let mut files = Vec::new();
    walk(&src, &mut files)?;
    let mut classes = Vec::new();
    for file in files {
        let rel = file.strip_prefix(&src).map_err(|e| Error::Invalid(e.to_string()))?.to_string_lossy().replace('\\', "/");
        let ignored_folder = folders_to_ignore.iter().any(|f| {
            let f = f.trim_end_matches('/');
            rel.len() > f.len() && rel[..f.len()].eq_ignore_ascii_case(f) && rel.as_bytes()[f.len()] == b'/'
        });
        if ignored_folder || files_to_ignore.iter().any(|f| f.eq_ignore_ascii_case(&rel)) {
            continue;
        }
        let mut target = rel.clone();
        for (from, to) in &folder_renames {
            if target.len() > from.len() && target[..from.len()].eq_ignore_ascii_case(from) && target.as_bytes()[from.len()] == b'/' {
                target = format!("{to}{}", &target[from.len()..]);
            }
        }
        let (folder, file_name) = target.rsplit_once('/').map(|(d, f)| (Some(d.to_string()), f.to_string())).unwrap_or((None, target.clone()));
        let mut new_name = file_name;
        for r in filename_rules.iter().filter(|r| r.applies_to(&file)) {
            new_name = r.apply(&new_name);
        }
        let dest = match folder {
            Some(d) => dir.join(d).join(new_name),
            None => dir.join(new_name),
        };
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let edits: Vec<&Replacement> = content_rules.iter().filter(|r| r.applies_to(&file)).collect();
        if edits.is_empty() {
            std::fs::copy(&file, &dest)?;
            continue;
        }
        let text = std::fs::read_to_string(&file)?;
        if rel.starts_with("Source/") && rel.ends_with(".h") {
            classes.extend(renamed_classes(&text, id));
        }
        let text = edits.iter().fold(text, |t, r| r.apply(&t));
        std::fs::write(&dest, text)?;
    }

    // Shared content packs, mounted as Content/<MountName>/ like the project browser does.
    let preferred = defs.first("EditDetailLevelPreference").map(|s| s.trim_matches('"').to_string());
    for pack in defs.all("SharedContentPacks") {
        let Some(mount) = quoted(pack, "MountName") else { continue };
        let levels = list_of(pack, "DetailLevels");
        let level = preferred.clone().filter(|p| levels.contains(p)).or_else(|| levels.first().cloned()).unwrap_or_else(|| "Standard".into());
        let content = templates.join("TemplateResources").join(&level).join(&mount).join("Content");
        if content.is_dir() {
            copy_tree(&content, &dir.join("Content").join(&mount))?;
        }
    }

    // Project thumbnail, as werk. and the project browser show it.
    let thumb = src.join("Media").join(format!("{id}.png"));
    if thumb.is_file() {
        std::fs::copy(&thumb, dir.join(format!("{name}.png")))?;
    }

    // .uproject: the template's, with the engine version and renamed code modules.
    let mut uproject = std::fs::read_to_string(src.join(format!("{id}.uproject")))
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .unwrap_or_else(|| serde_json::json!({ "FileVersion": 3, "Category": "", "Description": "" }));
    uproject["EngineAssociation"] = serde_json::Value::String(association(vars));
    if let Some(modules) = uproject.get_mut("Modules").and_then(|m| m.as_array_mut()) {
        for m in modules {
            if let Some(n) = m.get("Name").and_then(|n| n.as_str()) {
                m["Name"] = serde_json::Value::String(replace_ignore_case(n, id, &name));
            }
        }
    }
    std::fs::write(dir.join(format!("{name}.uproject")), to_json(&uproject))?;

    set_project_id(&dir.join("Config").join("DefaultGame.ini"), &vars.name)?;

    // C++: assets saved in the template reference its module and class names.
    if src.join("Source").is_dir() {
        let mut lines = vec![
            String::new(),
            "[/Script/Engine.Engine]".to_string(),
            format!("+ActiveGameNameRedirects=(OldGameName=\"{id}\",NewGameName=\"/Script/{name}\")"),
            format!("+ActiveGameNameRedirects=(OldGameName=\"/Script/{id}\",NewGameName=\"/Script/{name}\")"),
        ];
        classes.sort();
        classes.dedup();
        for class in classes {
            let new = replace_ignore_case(&class, id, &name);
            lines.push(format!("+ActiveClassRedirects=(OldClassName=\"{class}\",NewClassName=\"{new}\")"));
        }
        append_lines(&dir.join("Config").join("DefaultEngine.ini"), &lines)?;
    }
    Ok(())
}

/// Class names (without the A/U prefix) declared in a template header that contain the template name.
fn renamed_classes(header: &str, template: &str) -> Vec<String> {
    let needle = template.to_ascii_lowercase();
    let mut out = Vec::new();
    for line in header.lines() {
        let mut words = line.split_whitespace();
        if words.next() != Some("class") {
            continue;
        }
        // `class [MODULE_API] AName : …` (the export macro is optional).
        let Some(mut class) = words.next() else { continue };
        if class.ends_with("_API") {
            let Some(next) = words.next() else { continue };
            class = next;
        }
        let class = class.trim_end_matches([':', '{', ';']);
        let bare = class.strip_prefix(['A', 'U']).filter(|_| class.len() > 1).unwrap_or(class);
        if bare.to_ascii_lowercase().contains(&needle) {
            out.push(bare.to_string());
        }
    }
    out
}

fn association(vars: &Vars) -> String {
    // Launcher installs are associated by "major.minor".
    vars.version.as_deref().map(|v| v.split('.').take(2).collect::<Vec<_>>().join(".")).unwrap_or_default()
}

fn to_json(v: &serde_json::Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_default() + "\n"
}

/// Sets a fresh `ProjectID` (and the project name) in DefaultGame.ini.
fn set_project_id(ini: &Path, project_name: &str) -> Result<()> {
    const SECTION: &str = "[/Script/EngineSettings.GeneralProjectSettings]";
    let id = uuid::Uuid::new_v4().simple().to_string().to_ascii_uppercase();
    let project_name = project_name.replace(['\r', '\n'], " ");
    let text = std::fs::read_to_string(ini).unwrap_or_default();
    let mut out: Vec<String> = Vec::new();
    let mut in_section = false;
    let mut found = false;
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            in_section = t.eq_ignore_ascii_case(SECTION);
            out.push(line.to_string());
            if in_section {
                found = true;
                out.push(format!("ProjectID={id}"));
                out.push(format!("ProjectName={project_name}"));
            }
            continue;
        }
        if in_section && (t.starts_with("ProjectID=") || t.starts_with("ProjectName=")) {
            continue;
        }
        out.push(line.to_string());
    }
    if !found {
        if out.last().is_some_and(|l| !l.trim().is_empty()) {
            out.push(String::new());
        }
        out.push(SECTION.into());
        out.push(format!("ProjectID={id}"));
        out.push(format!("ProjectName={project_name}"));
    }
    std::fs::create_dir_all(ini.parent().unwrap_or(Path::new(".")))?;
    std::fs::write(ini, out.join("\n") + "\n")?;
    Ok(())
}

fn append_lines(file: &Path, lines: &[String]) -> Result<()> {
    let mut text = std::fs::read_to_string(file).unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    text.push_str(&lines.join("\n"));
    text.push('\n');
    std::fs::write(file, text)?;
    Ok(())
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            walk(&entry.path(), out)?;
        } else {
            out.push(entry.path());
        }
    }
    Ok(())
}

fn copy_tree(src: &Path, dst: &Path) -> Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Without an installation: the files Unreal's Blank template consists of.
fn unreal_fallback(dir: &Path, vars: &Vars) -> Result<()> {
    let name = unreal_name(&vars.name);
    std::fs::create_dir_all(dir.join("Config"))?;
    std::fs::create_dir_all(dir.join("Content"))?;
    let uproject = serde_json::json!({
        "FileVersion": 3,
        "EngineAssociation": association(vars),
        "Category": "",
        "Description": "",
    });
    std::fs::write(dir.join(format!("{name}.uproject")), to_json(&uproject))?;
    std::fs::write(
        dir.join("Config").join("DefaultEngine.ini"),
        "[/Script/EngineSettings.GameMapsSettings]\n\
         GameDefaultMap=/Engine/Maps/Templates/OpenWorld\n\
         EditorStartupMap=/Engine/Maps/Templates/OpenWorld\n\n\
         [/Script/Engine.RendererSettings]\n\
         r.GenerateMeshDistanceFields=True\n\
         r.DynamicGlobalIlluminationMethod=1\n\
         r.ReflectionMethod=1\n\
         r.Shadow.Virtual.Enable=1\n\
         r.DefaultFeature.AutoExposure.ExtendDefaultLuminanceRange=True\n\n\
         [/Script/WindowsTargetPlatform.WindowsTargetSettings]\n\
         DefaultGraphicsRHI=DefaultGraphicsRHI_DX12\n",
    )?;
    set_project_id(&dir.join("Config").join("DefaultGame.ini"), &vars.name)
}

/// Unreal project names: letters, digits and `_`, starting with a letter, at most 20 characters.
/// "Moon Fall: Demo!" -> "MoonFallDemo".
pub fn unreal_name(name: &str) -> String {
    let mut out = pascal_name(name);
    out.truncate(20);
    out
}

/// "Moon Fall: Demo!" -> "MoonFallDemo": letters, digits and `_`, starting with a letter.
fn pascal_name(name: &str) -> String {
    let mut out = String::new();
    for word in name.split(|c: char| !c.is_alphanumeric() && c != '_') {
        let mut chars = word.chars();
        if let Some(first) = chars.next() {
            for c in first.to_uppercase().chain(chars) {
                match c {
                    'ä' => out.push_str("ae"),
                    'Ä' => out.push_str("Ae"),
                    'ö' => out.push_str("oe"),
                    'Ö' => out.push_str("Oe"),
                    'ü' => out.push_str("ue"),
                    'Ü' => out.push_str("Ue"),
                    'ß' => out.push_str("ss"),
                    c if c.is_ascii_alphanumeric() || c == '_' => out.push(c),
                    _ => {}
                }
            }
        }
    }
    if !out.starts_with(|c: char| c.is_ascii_alphabetic()) {
        out.insert(0, 'P');
    }
    if out == "P" {
        "MyProject".into()
    } else {
        out
    }
}

// ----------------------------------------------------------------- Unity ----

/// `<Editor>/Data/Resources/PackageManager/ProjectTemplates` (Windows/Linux) or inside the .app (macOS).
fn unity_templates_dir(exe: &Path) -> Option<PathBuf> {
    let base = if exe.extension().is_some_and(|e| e == "app") {
        exe.join("Contents")
    } else {
        exe.parent()?.join("Data")
    };
    let dir = base.join("Resources").join("PackageManager").join("ProjectTemplates");
    dir.is_dir().then_some(dir)
}

fn unity_list(exe: &Path) -> Vec<EnginePreset> {
    let mut out = vec![EnginePreset::blank("Empty project with the built-in render pipeline, as Unity creates it without a template.")];
    let Some(dir) = unity_templates_dir(exe) else { return out };
    let mut found: Vec<EnginePreset> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".tgz"))
        .map(|e| {
            let id = e.file_name().to_string_lossy().into_owned();
            let (name, description) = unity_package_info(&e.path()).unwrap_or_else(|| (pretty_unity_name(&id), String::new()));
            EnginePreset { id, name, description, category: None, cpp: false, blank: false, has_thumbnail: false }
        })
        .collect();
    found.sort_by(|a, b| a.name.cmp(&b.name));
    out.extend(found);
    out
}

/// `displayName` and `description` from the package.json inside a template package.
/// Reading means unpacking up to the file, so results are cached per file.
fn unity_package_info(tgz: &Path) -> Option<(String, String)> {
    static CACHE: Mutex<Option<HashMap<PathBuf, (String, String)>>> = Mutex::new(None);
    if let Some(hit) = CACHE.lock().ok()?.get_or_insert_with(HashMap::new).get(tgz) {
        return Some(hit.clone());
    }
    let file = std::fs::File::open(tgz).ok()?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(file));
    let mut info = None;
    for entry in archive.entries().ok()? {
        let mut entry = entry.ok()?;
        if entry.path().ok()?.to_string_lossy() != "package/package.json" {
            continue;
        }
        let mut text = String::new();
        std::io::Read::read_to_string(&mut entry, &mut text).ok()?;
        let v: serde_json::Value = serde_json::from_str(&text).ok()?;
        let s = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
        info = Some((s("displayName"), s("description"))).filter(|(n, _)| !n.is_empty());
        break;
    }
    let info = info?;
    CACHE.lock().ok()?.get_or_insert_with(HashMap::new).insert(tgz.to_path_buf(), info.clone());
    Some(info)
}

/// "com.unity.template.3d-cross-platform-17.0.14.tgz" -> "3d cross platform".
fn pretty_unity_name(file: &str) -> String {
    let base = file.trim_end_matches(".tgz").trim_start_matches("com.unity.template.");
    let parts: Vec<&str> = base.split('-').collect();
    let keep = parts.iter().position(|p| p.chars().next().is_some_and(|c| c.is_ascii_digit()) && p.contains('.')).unwrap_or(parts.len());
    parts[..keep].join(" ")
}

fn unity_create(exe: Option<&Path>, preset: &str, dir: &Path) -> Result<()> {
    let Some(exe) = exe else {
        return Err(Error::Invalid("no Unity editor selected – add one under Settings › Programs".into()));
    };
    let binary = if exe.extension().is_some_and(|e| e == "app") { exe.join("Contents").join("MacOS").join("Unity") } else { exe.to_path_buf() };
    let mut cmd = Command::new(&binary);
    cmd.args(["-batchmode", "-quit", "-nographics", "-createProject"]).arg(dir);
    if preset != BLANK {
        let template = unity_templates_dir(exe).map(|d| d.join(preset)).filter(|p| is_plain_name(preset) && p.is_file()).ok_or_else(|| missing(preset))?;
        cmd.arg("-cloneFromTemplate").arg(template);
    }
    let out = cmd.output().map_err(|e| Error::Invalid(format!("could not start Unity ({}): {e}", binary.display())))?;
    if !dir.join("ProjectSettings").is_dir() {
        let log = String::from_utf8_lossy(&out.stdout);
        let tail: Vec<&str> = log.lines().rev().take(15).collect();
        let tail: Vec<&str> = tail.into_iter().rev().collect();
        return Err(Error::Invalid(format!("Unity did not create the project.\n{}", tail.join("\n"))));
    }
    Ok(())
}

// --------------------------------------------------------- TouchDesigner ----

/// The empty project TouchDesigner opens for File > New, relative to the install root
/// (`Derivative/TouchDesigner` on Windows, `TouchDesigner.app/Contents/Resources/tfs` on macOS).
const TD_NEW_PROJECT: [&str; 4] = ["Samples", "Setup", "Base", "NewProject.toe"];

/// `NewProject.toe` of the installation at `exe` (TouchDesigner.exe, the .app or a file inside it).
fn touchdesigner_new_project(exe: &Path) -> Option<PathBuf> {
    exe.ancestors().find_map(|dir| {
        [dir.to_path_buf(), dir.join("Contents").join("Resources").join("tfs")]
            .into_iter()
            .map(|root| TD_NEW_PROJECT.iter().fold(root, |p, part| p.join(part)))
            .find(|f| f.is_file())
    })
}

/// Copies TouchDesigner's own empty project to `<Name>.toe`, so the project
/// opens as a saved file instead of an untitled one. Without an installation
/// the newest detected TouchDesigner is used.
fn touchdesigner_create(exe: Option<&Path>, dir: &Path, vars: &Vars) -> Result<()> {
    let source = exe.and_then(touchdesigner_new_project).or_else(|| {
        crate::install::detect(EngineKind::TouchDesigner)
            .into_iter()
            .find_map(|i| touchdesigner_new_project(Path::new(&i.path)))
    });
    let Some(source) = source else {
        return Err(Error::Invalid(
            "TouchDesigner's empty project (Samples/Setup/Base/NewProject.toe) was not found – install TouchDesigner or pick an installation".into(),
        ));
    };
    // No dots: `Name.12.toe` is what TouchDesigner calls its incremental saves.
    std::fs::copy(source, dir.join(format!("{}.toe", pascal_name(&vars.name))))?;
    Ok(())
}

// ----------------------------------------------------------------- Godot ----

fn godot_create(dir: &Path, vars: &Vars) -> Result<()> {
    let features = vars
        .version
        .as_deref()
        .and_then(|v| {
            let mut p = v.split('.');
            Some(format!("{}.{}", p.next()?, p.next().unwrap_or("0")))
        })
        .unwrap_or_else(|| "4.3".into());
    let text = format!(
        "; Engine configuration file.\nconfig_version=5\n\n[application]\n\nconfig/name=\"{}\"\nconfig/features=PackedStringArray(\"{features}\", \"Forward Plus\")\n",
        vars.name.replace('"', "'")
    );
    std::fs::write(dir.join("project.godot"), text)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unreal_names() {
        assert_eq!(unreal_name("Moon Fall: Demo!"), "MoonFallDemo");
        assert_eq!(unreal_name("über größe"), "UeberGroesse");
        assert_eq!(unreal_name("3d test"), "P3dTest");
        assert_eq!(unreal_name("!!!"), "MyProject");
        assert_eq!(unreal_name("a very long project name here").len(), 20);
    }

    #[test]
    fn struct_values() {
        let v = r#"(Language="en", Text="Third \"Person\"")"#;
        assert_eq!(quoted(v, "Language").as_deref(), Some("en"));
        assert_eq!(quoted(v, "Text").as_deref(), Some("Third \"Person\""));
        let r = r#"(Extensions=("cpp","h","ini","cs"), From="%TEMPLATENAME%", To="%PROJECTNAME%", bCaseSensitive=false)"#;
        assert_eq!(list_of(r, "Extensions"), vec!["cpp", "h", "ini", "cs"]);
        assert!(!flag(r, "bCaseSensitive"));
        assert_eq!(list_of(r#"(MountName="Input",DetailLevels=("High"))"#, "DetailLevels"), vec!["High"]);
    }

    #[test]
    fn replaces_ignoring_case() {
        assert_eq!(replace_ignore_case("TP_Blank tp_blank X", "tp_blank", "Moon"), "Moon Moon X");
    }

    #[test]
    fn finds_renamed_classes() {
        let h = "UCLASS()\nclass TP_THIRDPERSON_API ATP_ThirdPersonCharacter : public ACharacter\nclass TP_THIRDPERSON_API UOther : public UObject\nclass ATP_ThirdPersonGameMode : public AGameModeBase";
        assert_eq!(renamed_classes(h, "TP_ThirdPerson"), vec!["TP_ThirdPersonCharacter", "TP_ThirdPersonGameMode"]);
    }

    /// A miniature Unreal install: Engine/Binaries/Win64/UnrealEditor.exe + Templates.
    fn fake_unreal(root: &Path) -> PathBuf {
        let w = |p: &str, t: &str| {
            let p = root.join(p);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, t).unwrap();
        };
        w("Engine/Binaries/Win64/UnrealEditor.exe", "");
        let defs = r#"[/Script/GameProjectGeneration.TemplateProjectDefs]
Categories=Games
LocalizedDisplayNames=(Language="en",Text="Third Person")
LocalizedDescriptions=(Language="en",Text="A character.")
FoldersToIgnore=Media
FilesToIgnore="%TEMPLATENAME%.uproject"
FilesToIgnore="Config/TemplateDefs.ini"
FolderRenames=(From="Source/%TEMPLATENAME%",To="Source/%PROJECTNAME%")
FilenameReplacements=(Extensions=("cpp","h","ini","cs"),From="%TEMPLATENAME%",To="%PROJECTNAME%",bCaseSensitive=false)
ReplacementsInFiles=(Extensions=("cpp","h","ini","cs"),From="%TEMPLATENAME%",To="%PROJECTNAME%",bCaseSensitive=false)
SharedContentPacks=(MountName="Input",DetailLevels=("High"))
"#;
        w("Templates/TP_Third/Config/TemplateDefs.ini", defs);
        w("Templates/TP_Third/Config/DefaultEngine.ini", "[Redirects]\nGameName=TP_Third\n");
        w("Templates/TP_Third/Config/DefaultGame.ini", "[/Script/EngineSettings.GeneralProjectSettings]\nProjectID=OLD\n");
        w("Templates/TP_Third/Content/Map.umap", "map");
        w("Templates/TP_Third/Media/TP_Third.png", "png");
        w("Templates/TP_Third/Source/TP_Third/TP_ThirdCharacter.h", "class TP_THIRD_API ATP_ThirdCharacter : public ACharacter {};");
        w("Templates/TP_Third/Source/TP_Third.Target.cs", "class TP_ThirdTarget {}");
        w(
            "Templates/TP_Third/TP_Third.uproject",
            r#"{"FileVersion":3,"EngineAssociation":"","Modules":[{"Name":"TP_Third","Type":"Runtime"}]}"#,
        );
        w("Templates/TP_BlankBP/Config/TemplateDefs.ini", "bIsBlank=True\nSortKey=\"_1\"\nLocalizedDisplayNames=(Language=\"en\",Text=\"Blank\")\n");
        w("Templates/TemplateResources/High/Input/Content/IMC_Default.uasset", "imc");
        root.join("Engine/Binaries/Win64/UnrealEditor.exe")
    }

    #[test]
    fn lists_and_creates_unreal_templates() {
        let t = tempfile::tempdir().unwrap();
        let exe = fake_unreal(&t.path().join("UE_5.7"));
        let presets = list(EngineKind::Unreal, Some(&exe));
        assert_eq!(presets.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), ["TP_BlankBP", "TP_Third"]);
        assert!(presets[0].blank && !presets[0].cpp);
        assert!(presets[1].cpp && presets[1].has_thumbnail);
        assert_eq!(presets[1].name, "Third Person");

        let dir = t.path().join("proj");
        let vars = Vars::new("Moon Fall", EngineKind::Unreal, Some("5.7".into()));
        create(EngineKind::Unreal, Some(&exe), Some("TP_Third"), &dir, &vars).unwrap();
        let up: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(dir.join("MoonFall.uproject")).unwrap()).unwrap();
        assert_eq!(up["EngineAssociation"], "5.7");
        assert_eq!(up["Modules"][0]["Name"], "MoonFall");
        assert!(dir.join("Content/Map.umap").is_file());
        assert!(dir.join("Content/Input/IMC_Default.uasset").is_file());
        assert!(dir.join("MoonFall.png").is_file());
        assert!(!dir.join("Media").exists());
        assert!(!dir.join("Config/TemplateDefs.ini").exists());
        assert!(std::fs::read_to_string(dir.join("Source/MoonFall/MoonFallCharacter.h")).unwrap().contains("AMoonFallCharacter"));
        assert!(dir.join("Source/MoonFall.Target.cs").is_file());
        let engine = std::fs::read_to_string(dir.join("Config/DefaultEngine.ini")).unwrap();
        assert!(engine.contains("GameName=MoonFall"), "{engine}");
        assert!(engine.contains(r#"+ActiveGameNameRedirects=(OldGameName="/Script/TP_Third",NewGameName="/Script/MoonFall")"#), "{engine}");
        assert!(engine.contains(r#"+ActiveClassRedirects=(OldClassName="TP_ThirdCharacter",NewClassName="MoonFallCharacter")"#), "{engine}");
        let game = std::fs::read_to_string(dir.join("Config/DefaultGame.ini")).unwrap();
        assert!(!game.contains("OLD") && game.contains("ProjectName=Moon Fall"), "{game}");
    }

    #[test]
    fn unreal_blank_without_installation() {
        let t = tempfile::tempdir().unwrap();
        let vars = Vars::new("X", EngineKind::Unreal, None);
        assert_eq!(list(EngineKind::Unreal, None).len(), 1);
        create(EngineKind::Unreal, None, None, t.path(), &vars).unwrap();
        assert!(t.path().join("X.uproject").is_file());
    }

    #[test]
    fn unity_template_names() {
        assert_eq!(pretty_unity_name("com.unity.template.3d-cross-platform-17.0.14.tgz"), "3d cross platform");
    }
}

/// Against a real installation: `WERK_UE_EXE=…/UnrealEditor.exe WERK_OUT=<empty dir> cargo test -p werk-settings real_unreal -- --ignored --nocapture`
#[cfg(test)]
#[test]
#[ignore]
fn real_unreal() {
    let exe = PathBuf::from(std::env::var("WERK_UE_EXE").unwrap());
    let out = PathBuf::from(std::env::var("WERK_OUT").unwrap());
    let version = crate::install::guess_version(&exe);
    for p in list(EngineKind::Unreal, Some(&exe)) {
        println!("{:<22} {:<30} {:<28} cpp={} blank={} thumb={}", p.id, p.name, p.category.unwrap_or_default(), p.cpp, p.blank, p.has_thumbnail);
    }
    for id in ["TP_BlankBP", "TP_ThirdPersonBP", "TP_ThirdPerson"] {
        let vars = Vars::new(&format!("Werk Test {id}"), EngineKind::Unreal, version.clone());
        create(EngineKind::Unreal, Some(&exe), Some(id), &out.join(id), &vars).unwrap();
    }
}

#[cfg(test)]
mod td_real {
    /// `cargo test -p werk-settings -- --ignored` on a machine with TouchDesigner.
    #[test]
    #[ignore]
    fn creates_toe_from_installed_touchdesigner() {
        let t = tempfile::tempdir().unwrap();
        let vars = super::Vars::new("Night Show", super::EngineKind::TouchDesigner, None);
        super::create(super::EngineKind::TouchDesigner, None, None, t.path(), &vars).unwrap();
        assert!(t.path().join("NightShow.toe").metadata().unwrap().len() > 0);
    }
}
