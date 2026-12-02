//! Defaults shipped with werk. (git setup per program and starter templates).

use werk_project::EngineKind;

use crate::model::{Program, Template, TemplateFile};

const OS_IGNORE: &str = "\
# OS / editor clutter
.DS_Store
Thumbs.db
Desktop.ini
*.swp
*~
.vscode/
.idea/
";

const UNITY_IGNORE: &str = "\
# Unity generated
/[Ll]ibrary/
/[Tt]emp/
/[Oo]bj/
/[Bb]uild/
/[Bb]uilds/
/[Ll]ogs/
/[Uu]ser[Ss]ettings/
/[Mm]emoryCaptures/
/[Rr]ecordings/
/Assets/Plugins/Editor/JetBrains*
*.csproj
*.unityproj
*.sln
*.suo
*.user
*.userprefs
*.pidb
*.booproj
*.svd
*.pdb
*.mdb
*.opendb
*.VC.db
*.pidb.meta
*.pdb.meta
*.mdb.meta
sysinfo.txt
*.apk
*.aab
*.unitypackage
crashlytics-build.properties
/[Aa]ssets/[Ss]treamingAssets/aa/*
";

const UNREAL_IGNORE: &str = "\
# Unreal generated
Binaries/
DerivedDataCache/
Intermediate/
Saved/
Build/*/
!Build/*/*.ico
.vs/
*.sln
*.VC.db
*.opensdf
*.opendb
*.sdf
*.suo
*.xcodeproj
*.xcworkspace
Plugins/**/Binaries/
Plugins/**/Intermediate/
";

const TD_IGNORE: &str = "\
# TouchDesigner
Backup/
# Incremental saves (Project.12.toe); the main file has no number
*.[0-9]*.toe
*.[0-9]*.tox
CrashAutoSave*
";

const GODOT_IGNORE: &str = "\
# Godot
.godot/
.import/
export.cfg
export_credentials.cfg
*.translation
mono_crash.*.json
.mono/
data_*/
";

/// Media every interactive project tends to carry.
const MEDIA_LFS: &[&str] = &[
    "*.psd", "*.psb", "*.tif", "*.tiff", "*.exr", "*.hdr", "*.tga", "*.png", "*.jpg", "*.jpeg",
    "*.wav", "*.aif", "*.aiff", "*.mp3", "*.ogg", "*.flac", "*.mp4", "*.mov", "*.avi", "*.mkv",
    "*.fbx", "*.obj", "*.blend", "*.abc", "*.glb", "*.gltf", "*.usd", "*.usdz", "*.zip", "*.7z",
    "*.ttf", "*.otf", "*.pdf",
];

fn list(extra: &[&str]) -> Vec<String> {
    extra.iter().chain(MEDIA_LFS).map(|s| s.to_string()).collect()
}

fn strings(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// Built-in git defaults for a program (no installations).
pub fn program(kind: EngineKind) -> Program {
    let (ignore, lfs, lockable): (String, Vec<String>, Vec<String>) = match kind {
        EngineKind::Unity => (
            format!("{UNITY_IGNORE}\n{OS_IGNORE}"),
            list(&["*.cubemap", "*.unitypackage", "*.dll", "*.so", "*.a", "*.bundle"]),
            // Scenes/prefabs are YAML and merge poorly: lock them, but keep them out of LFS.
            strings(&["*.psd", "*.fbx", "*.blend"]),
        ),
        EngineKind::Unreal => (
            format!("{UNREAL_IGNORE}\n{OS_IGNORE}"),
            list(&["*.uasset", "*.umap", "*.ubulk", "*.uexp", "*.upk", "*.udk"]),
            strings(&["*.uasset", "*.umap"]),
        ),
        EngineKind::TouchDesigner => (
            format!("{TD_IGNORE}\n{OS_IGNORE}"),
            list(&["*.toe", "*.tox", "*.mov", "*.hap", "*.dds"]),
            strings(&["*.toe", "*.tox"]),
        ),
        EngineKind::Godot => (
            format!("{GODOT_IGNORE}\n{OS_IGNORE}"),
            list(&["*.res", "*.scn"]),
            strings(&["*.scn", "*.res"]),
        ),
        EngineKind::Generic => (OS_IGNORE.to_string(), list(&[]), Vec::new()),
    };
    Program {
        kind,
        installations: Vec::new(),
        hidden_installations: Vec::new(),
        default_installation: None,
        gitignore: ignore,
        lfs_patterns: lfs,
        lockable_patterns: lockable,
        customized: false,
    }
}

const README: &str = "# {{name}}\n\n{{program}} project{{version_suffix}}, managed with werk.\n\n\
## Getting started\n\n1. Clone the repository with werk. (Git LFS is set up automatically).\n\
2. Open the project in {{program}}.\n";

fn readme() -> TemplateFile {
    TemplateFile { path: "README.md".into(), content: README.into() }
}

fn file(path: &str, content: &str) -> TemplateFile {
    TemplateFile { path: path.into(), content: content.into() }
}

fn template(id: &str, name: &str, desc: &str, program: EngineKind) -> Template {
    Template {
        id: format!("builtin.{id}"),
        name: name.into(),
        description: desc.into(),
        program,
        folders: Vec::new(),
        files: vec![readme()],
        gitignore_extra: String::new(),
        lfs_extra: Vec::new(),
        source_dir: None,
        engine_folder: String::new(),
        create_engine_project: false,
        use_lfs: true,
        builtin: true,
    }
}

/// Templates shipped with werk.
pub fn templates() -> Vec<Template> {
    vec![
        Template {
            folders: strings(&["Assets/Art", "Assets/Audio", "Assets/Prefabs", "Assets/Scenes", "Assets/Scripts", "Docs"]),
            create_engine_project: true,
            ..template(
                "unity",
                "Unity project",
                "Unity project at the repository root with the usual asset folders. werk. lets the selected Unity editor create the project.",
                EngineKind::Unity,
            )
        },
        Template {
            folders: strings(&["Content", "Docs", "Source Assets"]),
            gitignore_extra: "# Raw source files outside the engine\n/Source Assets/**/*.tmp\n".into(),
            create_engine_project: true,
            ..template(
                "unreal",
                "Unreal project",
                "Blank Unreal Engine project (.uproject, default config, Content folder) with ignores and LFS + file locking for .uasset/.umap.",
                EngineKind::Unreal,
            )
        },
        Template {
            folders: strings(&["Media", "Components", "Scripts", "Docs"]),
            files: vec![
                readme(),
                file("Scripts/README.md", "Externalised Python/GLSL of {{name}} lives here so it can be diffed and reviewed.\n"),
            ],
            create_engine_project: true,
            ..template(
                "touchdesigner",
                "TouchDesigner show",
                "An empty .toe project with folders for media, externalised components (.tox) and scripts. Incremental saves and backups are ignored.",
                EngineKind::TouchDesigner,
            )
        },
        Template {
            folders: strings(&["assets", "scenes", "scripts"]),
            create_engine_project: true,
            ..template(
                "godot",
                "Godot project",
                "Godot 4 project with a minimal project.godot and the usual folders.",
                EngineKind::Godot,
            )
        },
        Template {
            folders: strings(&["Docs"]),
            use_lfs: false,
            ..template("empty", "Empty repository", "Just a README and the basic ignores. No engine.", EngineKind::Generic)
        },
        Template {
            folders: strings(&["Source", "Export", "Reference", "Docs"]),
            ..template(
                "assets",
                "Art / asset library",
                "Shared library of source art and exports with all common media formats in Git LFS.",
                EngineKind::Generic,
            )
        },
    ]
}
