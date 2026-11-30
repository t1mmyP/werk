//! Compares two versions of a package (stage 1: which objects and references
//! were added or removed).

use std::collections::BTreeMap;

use serde::Serialize;

use crate::AssetInfo;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeStatus {
    Added,
    Removed,
    /// Same path, different class.
    Changed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub path: String,
    pub status: ChangeStatus,
    /// Class after the change (before, for removed objects); `None` for references.
    pub class: Option<String>,
    /// Class before the change, only for [`ChangeStatus::Changed`].
    pub old_class: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetDiff {
    pub objects: Vec<Change>,
    pub references: Vec<Change>,
}

impl AssetDiff {
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty() && self.references.is_empty()
    }
}

/// Differences between two versions. A missing side counts as empty, so a new
/// asset lists all its objects as added.
pub fn compare(before: Option<&AssetInfo>, after: Option<&AssetInfo>) -> AssetDiff {
    let objects_of = |a: Option<&AssetInfo>| -> BTreeMap<String, String> {
        a.map(|a| a.objects.iter().map(|o| (o.path.clone(), o.class.clone())).collect())
            .unwrap_or_default()
    };
    let refs_of = |a: Option<&AssetInfo>| -> BTreeMap<String, String> {
        a.map(|a| a.references.iter().map(|r| (r.clone(), String::new())).collect())
            .unwrap_or_default()
    };
    AssetDiff {
        objects: diff_maps(&objects_of(before), &objects_of(after), true),
        references: diff_maps(&refs_of(before), &refs_of(after), false),
    }
}

fn diff_maps(old: &BTreeMap<String, String>, new: &BTreeMap<String, String>, classes: bool) -> Vec<Change> {
    let class = |c: &String| classes.then(|| c.clone());
    let mut out = Vec::new();
    for (path, c) in old {
        match new.get(path) {
            None => out.push(Change { path: path.clone(), status: ChangeStatus::Removed, class: class(c), old_class: None }),
            Some(n) if n != c => out.push(Change {
                path: path.clone(),
                status: ChangeStatus::Changed,
                class: class(n),
                old_class: class(c),
            }),
            Some(_) => {}
        }
    }
    for (path, c) in new {
        if !old.contains_key(path) {
            out.push(Change { path: path.clone(), status: ChangeStatus::Added, class: class(c), old_class: None });
        }
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Object;

    fn info(objects: &[(&str, &str)], refs: &[&str]) -> AssetInfo {
        AssetInfo {
            asset_class: None,
            asset_name: None,
            saved_by: None,
            file_version_ue4: 522,
            file_version_ue5: 1009,
            objects: objects.iter().map(|(p, c)| Object { path: p.to_string(), class: c.to_string() }).collect(),
            references: refs.iter().map(|r| r.to_string()).collect(),
            thumbnail: None,
            warnings: Vec::new(),
        }
    }

    #[test]
    fn finds_added_removed_and_changed() {
        let a = info(&[("BP", "Blueprint"), ("BP:G.N1", "K2Node_Event"), ("BP:G.N2", "K2Node_A")], &["/Game/T1"]);
        let b = info(&[("BP", "Blueprint"), ("BP:G.N2", "K2Node_B"), ("BP:G.N3", "K2Node_A")], &["/Game/T2"]);
        let d = compare(Some(&a), Some(&b));
        let summary: Vec<_> = d.objects.iter().map(|c| (c.path.as_str(), c.status)).collect();
        assert_eq!(
            summary,
            [("BP:G.N1", ChangeStatus::Removed), ("BP:G.N2", ChangeStatus::Changed), ("BP:G.N3", ChangeStatus::Added)]
        );
        assert_eq!(d.objects[1].old_class.as_deref(), Some("K2Node_A"));
        assert_eq!(d.references.len(), 2);
    }

    #[test]
    fn missing_side_is_empty() {
        let a = info(&[("M", "Material")], &[]);
        let d = compare(None, Some(&a));
        assert_eq!(d.objects[0].status, ChangeStatus::Added);
        assert!(compare(Some(&a), Some(&a)).is_empty());
    }
}
