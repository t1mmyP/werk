use serde::{Deserialize, Serialize};

/// Current version of the `.werk/project.toml` format.
pub const SCHEMA: u32 = 1;

/// Contents of `.werk/project.toml`. Keys are snake_case in the file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectFile {
    #[serde(default = "default_schema")]
    pub schema: u32,
    #[serde(default)]
    pub project: ProjectSection,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub engine: Option<Engine>,
}

fn default_schema() -> u32 {
    SCHEMA
}

impl Default for ProjectFile {
    fn default() -> Self {
        Self { schema: SCHEMA, project: ProjectSection::default(), engine: None }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSection {
    /// Display name; defaults to the repository folder name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Repo-relative path of the project icon (png, svg, jpg, ico, webp).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EngineKind {
    Unreal,
    Unity,
    #[serde(rename = "touchdesigner")]
    TouchDesigner,
    Godot,
    /// No engine: a plain project (code, assets, ...).
    Generic,
}

impl EngineKind {
    pub fn label(self) -> &'static str {
        match self {
            EngineKind::Unreal => "Unreal Engine",
            EngineKind::Unity => "Unity",
            EngineKind::TouchDesigner => "TouchDesigner",
            EngineKind::Godot => "Godot",
            EngineKind::Generic => "Generic",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Engine {
    pub kind: EngineKind,
    /// Version as the engine writes it: "5.4", "6000.0.23f1", "2025.33230", "4.3".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    /// Repo-relative path of the engine's project: the .uproject, the Unity
    /// project folder, the main .toe, or the folder holding project.godot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project_file: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_toml() {
        let file = ProjectFile {
            schema: SCHEMA,
            project: ProjectSection { name: Some("Moonfall".into()), icon: Some(".werk/icon.png".into()) },
            engine: Some(Engine {
                kind: EngineKind::TouchDesigner,
                version: Some("2025.33230".into()),
                project_file: Some("Show/Main.toe".into()),
            }),
        };
        let text = toml::to_string_pretty(&file).unwrap();
        assert!(text.contains("kind = \"touchdesigner\""), "{text}");
        assert!(text.contains("project_file = \"Show/Main.toe\""), "{text}");
        assert_eq!(toml::from_str::<ProjectFile>(&text).unwrap(), file);
    }

    #[test]
    fn minimal_file_parses() {
        let file: ProjectFile = toml::from_str("").unwrap();
        assert_eq!(file, ProjectFile::default());
    }
}
