//! Compares two versions of a package: which objects and references were
//! added or removed, and which property values changed.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::material::{self, MaterialParameter, ParameterKind};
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

/// One changed property value. A missing side means the property was not saved
/// there (it had its default value, or the object did not exist).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertyChange {
    /// Flattened path, e.g. `ScalarParameterValues[0].ParameterValue`.
    pub name: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

/// Property changes of one object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectPropertyChanges {
    pub path: String,
    pub class: String,
    /// `None` when the object exists in both versions.
    pub status: Option<ChangeStatus>,
    pub changes: Vec<PropertyChange>,
}

/// One material-instance parameter in either version. Parameters that are not
/// overridden do not exist in the file; `None` on a side means "uses the parent's value".
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParameterChange {
    pub kind: ParameterKind,
    pub name: String,
    pub before: Option<String>,
    pub after: Option<String>,
    /// `None`: same in both versions.
    pub status: Option<ChangeStatus>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetDiff {
    pub objects: Vec<Change>,
    pub references: Vec<Change>,
    /// Changed property values per object, in the order the objects appear in the file.
    pub properties: Vec<ObjectPropertyChanges>,
    /// Material instances: every parameter of both versions, changed or not.
    pub parameters: Vec<ParameterChange>,
    /// Node graphs (material graph, Blueprint graphs): both versions merged, with changes marked.
    pub graphs: Vec<crate::GraphDiff>,
}

impl AssetDiff {
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
            && self.references.is_empty()
            && self.properties.is_empty()
            && self.parameters.iter().all(|p| p.status.is_none())
    }
}

/// Properties that change on every save or only record editor view state;
/// showing them would bury the real changes.
const IGNORED: &[&str] = &["LastEditedDocuments", "StateId", "LightingGuid", "ThumbnailInfo"];

pub(crate) fn ignored(name: &str) -> bool {
    let top = name.split(['.', '[']).next().unwrap_or(name);
    IGNORED.contains(&top)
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
        properties: diff_properties(before, after),
        parameters: diff_parameters(before, after),
        graphs: crate::graph::diff(before, after),
    }
}

fn diff_parameters(before: Option<&AssetInfo>, after: Option<&AssetInfo>) -> Vec<ParameterChange> {
    fn params(a: Option<&AssetInfo>) -> Option<&[MaterialParameter]> {
        a.and_then(|a| a.material_parameters.as_deref())
    }
    if params(before).is_none() && params(after).is_none() {
        return Vec::new();
    }
    let map = |p: Option<&[MaterialParameter]>| -> BTreeMap<(ParameterKind, String), String> {
        p.unwrap_or(&[]).iter().map(|p| ((p.kind, p.name.clone()), p.value.clone())).collect()
    };
    let (old, new) = (map(params(before)), map(params(after)));
    let mut keys: Vec<_> = old.keys().chain(new.keys()).cloned().collect();
    keys.sort();
    keys.dedup();
    keys.into_iter()
        .map(|key| {
            let (b, a) = (old.get(&key).cloned(), new.get(&key).cloned());
            let status = match (&b, &a) {
                (None, Some(_)) => Some(ChangeStatus::Added),
                (Some(_), None) => Some(ChangeStatus::Removed),
                (Some(x), Some(y)) if x != y => Some(ChangeStatus::Changed),
                _ => None,
            };
            ParameterChange { kind: key.0, name: key.1, before: b, after: a, status }
        })
        .collect()
}

/// Property changes of objects in both versions. When both versions exist, the
/// properties of added and removed objects are listed too, so a new node shows
/// what it is set to; for an added or deleted asset that would only repeat
/// everything, so it is left out.
fn diff_properties(before: Option<&AssetInfo>, after: Option<&AssetInfo>) -> Vec<ObjectPropertyChanges> {
    let (Some(before), Some(after)) = (before, after) else { return Vec::new() };
    let old: BTreeMap<&str, &crate::Object> = before.objects.iter().map(|o| (o.path.as_str(), o)).collect();
    let new_paths: BTreeMap<&str, ()> = after.objects.iter().map(|o| (o.path.as_str(), ())).collect();
    let mut out = Vec::new();
    // Material instance parameters get their own table; don't list them twice.
    let skip = |o: &crate::Object, name: &str| {
        material::is_material_instance(&o.class)
            && material::COVERED.contains(&name.split(['.', '[']).next().unwrap_or(name))
    };
    for o in &after.objects {
        let skip = |name: &str| skip(o, name);
        let (status, changes) = match old.get(o.path.as_str()) {
            Some(prev) => match (&prev.properties, &o.properties) {
                (Some(a), Some(b)) => (None, diff_lists(a, b, &skip)),
                _ => continue, // unreadable on one side: nothing reliable to say
            },
            None => (Some(ChangeStatus::Added), diff_lists(&[], o.properties.as_deref().unwrap_or(&[]), &skip)),
        };
        if !changes.is_empty() {
            out.push(ObjectPropertyChanges { path: o.path.clone(), class: o.class.clone(), status, changes });
        }
    }
    for o in &before.objects {
        if !new_paths.contains_key(o.path.as_str()) {
            let changes = diff_lists(o.properties.as_deref().unwrap_or(&[]), &[], &|n| skip(o, n));
            if !changes.is_empty() {
                out.push(ObjectPropertyChanges {
                    path: o.path.clone(),
                    class: o.class.clone(),
                    status: Some(ChangeStatus::Removed),
                    changes,
                });
            }
        }
    }
    out
}

/// Compares two flattened property lists, keeping the file order (new order first,
/// then names that only exist in the old version).
fn diff_lists(old: &[(String, String)], new: &[(String, String)], skip: &dyn Fn(&str) -> bool) -> Vec<PropertyChange> {
    let old_map: BTreeMap<&str, &str> = old.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let new_map: BTreeMap<&str, &str> = new.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut out = Vec::new();
    for (k, v) in new {
        if ignored(k) || skip(k) {
            continue;
        }
        match old_map.get(k.as_str()) {
            Some(prev) if *prev == v.as_str() => {}
            prev => out.push(PropertyChange { name: k.clone(), before: prev.map(|p| p.to_string()), after: Some(v.clone()) }),
        }
    }
    for (k, v) in old {
        if !ignored(k) && !skip(k) && !new_map.contains_key(k.as_str()) {
            out.push(PropertyChange { name: k.clone(), before: Some(v.clone()), after: None });
        }
    }
    out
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
            objects: objects.iter().map(|(p, c)| Object { path: p.to_string(), class: c.to_string(), class_path: String::new(), properties: None, tree: None, pins: None }).collect(),
            references: refs.iter().map(|r| r.to_string()).collect(),
            material_parameters: None,
            graphs: Vec::new(),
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
    fn finds_property_changes() {
        let props = |v: &[(&str, &str)]| Some(v.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect());
        let mut a = info(&[("MI", "StaticMeshComponent"), ("MI:Gone", "X")], &[]);
        a.objects[0].properties = props(&[("Parent", "M_A"), ("ScalarParameterValues[0].ParameterValue", "0.4"), ("StateId", "1")]);
        a.objects[1].properties = props(&[("Foo", "1")]);
        let mut b = info(&[("MI", "StaticMeshComponent"), ("MI:New", "Y")], &[]);
        b.objects[0].properties = props(&[("Parent", "M_A"), ("ScalarParameterValues[0].ParameterValue", "0.65"), ("StateId", "2"), ("bOverride", "true")]);
        b.objects[1].properties = props(&[("Bar", "2")]);
        let d = compare(Some(&a), Some(&b));
        let mi = &d.properties[0];
        assert_eq!(mi.path, "MI");
        assert_eq!(mi.status, None);
        assert_eq!(
            mi.changes,
            [
                PropertyChange { name: "ScalarParameterValues[0].ParameterValue".into(), before: Some("0.4".into()), after: Some("0.65".into()) },
                PropertyChange { name: "bOverride".into(), before: None, after: Some("true".into()) },
            ]
        );
        assert_eq!(d.properties[1].status, Some(ChangeStatus::Added));
        assert_eq!(d.properties[2].status, Some(ChangeStatus::Removed));
        // A brand-new asset does not repeat every property.
        assert!(compare(None, Some(&b)).properties.is_empty());
    }

    #[test]
    fn missing_side_is_empty() {
        let a = info(&[("M", "Material")], &[]);
        let d = compare(None, Some(&a));
        assert_eq!(d.objects[0].status, ChangeStatus::Added);
        assert!(compare(Some(&a), Some(&a)).is_empty());
    }
}
