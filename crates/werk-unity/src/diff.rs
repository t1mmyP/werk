//! Compares two versions of a Unity file object by object (matched by file ID)
//! and property by property. Changes Unity makes on its own when saving
//! (float rounding, bookkeeping fields) are marked as `noise`.

use std::collections::HashMap;

use serde::Serialize;

use crate::flatten::{flatten, Flat, Resolver};
use crate::guid::GuidIndex;
use crate::{Object, UnityFile};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ChangeStatus {
    Added,
    Removed,
    /// Same file ID, different class.
    Changed,
}

/// One changed value. A missing side means the property is not in that version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PropertyChange {
    /// `m_SavedProperties.m_Floats._Glossiness`.
    pub name: String,
    pub before: Option<String>,
    pub after: Option<String>,
    /// Nobody changed this on purpose: Unity rewrote it while saving.
    pub noise: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectDiff {
    pub id: String,
    pub class: String,
    pub name: Option<String>,
    /// `None`: the object exists in both versions.
    pub status: Option<ChangeStatus>,
    pub stripped: bool,
    /// For added/removed objects: all their values (one side empty).
    pub changes: Vec<PropertyChange>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityDiff {
    /// Objects that were added, removed or have changed values, in file order.
    pub objects: Vec<ObjectDiff>,
    /// `.meta` files: the GUID changed, so every reference to the asset breaks.
    pub guid_changed: bool,
}

/// Fields Unity maintains itself; their changes are never interesting alone.
const NOISE_KEYS: &[&str] = &[
    "serializedVersion",
    "m_ObjectHideFlags",
    "m_CorrespondingSourceObject",
    "m_PrefabInstance",
    "m_PrefabAsset",
    "m_EditorHideFlags",
    "m_EditorClassIdentifier",
    "m_RootOrder",
    "fileFormatVersion",
];

/// Compares two versions; `None` means the file does not exist on that side.
/// With one side only, every object is listed as added (or removed) with all
/// its values — which is also how a single version is shown.
pub fn compare(before: Option<&UnityFile>, after: Option<&UnityFile>, index: Option<&GuidIndex>) -> UnityDiff {
    let empty = UnityFile { main_class: None, main_name: None, guid: None, objects: Vec::new(), warnings: Vec::new() };
    let b = before.unwrap_or(&empty);
    let a = after.unwrap_or(&empty);
    let rb = Resolver::new(b, index);
    let ra = Resolver::new(a, index);

    let before_by_id: HashMap<&str, &Object> = b.objects.iter().map(|o| (o.id.as_str(), o)).collect();
    let after_ids: std::collections::HashSet<&str> = a.objects.iter().map(|o| o.id.as_str()).collect();

    let mut objects = Vec::new();
    for o in &a.objects {
        let old = before_by_id.get(o.id.as_str()).copied();
        let status = match old {
            None => Some(ChangeStatus::Added),
            Some(old) if old.class != o.class => Some(ChangeStatus::Changed),
            Some(_) => None,
        };
        let changes = values(old, Some(o), &rb, &ra);
        if status.is_some() || !changes.is_empty() {
            objects.push(diff_object(o, status, changes));
        }
    }
    for o in b.objects.iter().filter(|o| !after_ids.contains(o.id.as_str())) {
        let changes = values(Some(o), None, &rb, &ra);
        objects.push(diff_object(o, Some(ChangeStatus::Removed), changes));
    }

    let guid_changed = matches!((&b.guid, &a.guid), (Some(x), Some(y)) if x != y);
    UnityDiff { objects, guid_changed }
}

fn diff_object(o: &Object, status: Option<ChangeStatus>, changes: Vec<PropertyChange>) -> ObjectDiff {
    ObjectDiff { id: o.id.clone(), class: o.class.clone(), name: o.name.clone(), status, stripped: o.stripped, changes }
}

fn flat(o: Option<&Object>, res: &Resolver) -> Vec<Flat> {
    let mut out = Vec::new();
    if let Some(o) = o {
        flatten(&o.value, res, &mut out);
    }
    out
}

fn values(before: Option<&Object>, after: Option<&Object>, rb: &Resolver, ra: &Resolver) -> Vec<PropertyChange> {
    let old = flat(before, rb);
    let new = flat(after, ra);
    let old_by_path: HashMap<&str, &Flat> = old.iter().map(|f| (f.path.as_str(), f)).collect();
    let new_paths: std::collections::HashSet<&str> = new.iter().map(|f| f.path.as_str()).collect();
    // Whole objects added or removed: leave out what is noise anyway.
    let whole = before.is_none() || after.is_none();

    let mut out = Vec::new();
    for n in &new {
        let o = old_by_path.get(n.path.as_str());
        if o.is_some_and(|o| o.raw == n.raw) {
            continue;
        }
        let noise = is_noise_key(&n.path) || o.is_some_and(|o| numbers_close(&o.raw, &n.raw));
        if whole && noise {
            continue;
        }
        out.push(PropertyChange {
            name: n.path.clone(),
            before: o.map(|o| o.display().to_string()),
            after: Some(n.display().to_string()),
            noise,
        });
    }
    for o in old.iter().filter(|o| !new_paths.contains(o.path.as_str())) {
        let noise = is_noise_key(&o.path);
        if whole && noise {
            continue;
        }
        out.push(PropertyChange { name: o.path.clone(), before: Some(o.display().to_string()), after: None, noise });
    }
    out
}

fn is_noise_key(path: &str) -> bool {
    let last = path.rsplit('.').next().unwrap_or(path);
    let last = last.split('[').next().unwrap_or(last);
    NOISE_KEYS.contains(&last)
}

/// Same text apart from float rounding: `0.29999998` vs `0.3`, `-0` vs `0`,
/// also inside vectors and colors.
fn numbers_close(a: &str, b: &str) -> bool {
    let split = |s: &str| s.split([',', '(', ')', ' ']).filter(|t| !t.is_empty()).map(str::to_string).collect::<Vec<_>>();
    let (ta, tb) = (split(a), split(b));
    if ta.len() != tb.len() || ta.is_empty() {
        return false;
    }
    ta.iter().zip(&tb).all(|(x, y)| {
        x == y
            || match (x.parse::<f64>(), y.parse::<f64>()) {
                (Ok(x), Ok(y)) => (x - y).abs() <= 1e-6 * x.abs().max(y.abs()).max(1.0),
                _ => false,
            }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn float_noise() {
        assert!(numbers_close("0.29999998", "0.3"));
        assert!(numbers_close("-0", "0"));
        assert!(numbers_close("RGBA(0.9, 0.29999998, 0.1, 1)", "RGBA(0.9, 0.3, 0.1, 1)"));
        assert!(!numbers_close("0.4", "0.65"));
        assert!(!numbers_close("RGBA(1, 0, 0, 1)", "(1, 0, 0, 1)"));
        assert!(!numbers_close("Door", "Window"));
    }

    #[test]
    fn noise_keys() {
        assert!(is_noise_key("serializedVersion"));
        assert!(is_noise_key("m_SavedProperties.serializedVersion"));
        assert!(!is_noise_key("m_Name"));
    }
}
