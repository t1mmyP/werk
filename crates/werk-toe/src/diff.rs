//! What changed between two versions, network by network.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;
use similar::{ChangeTag, TextDiff};

use crate::parse::{DataFile, Op, Param, Project, Rect};

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Added,
    Removed,
    Changed,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToeDiff {
    /// Every network (COMP contents), the root first (`path` "").
    pub networks: Vec<NetworkDiff>,
    /// Project-wide settings files.
    pub settings: Vec<DataChange>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkDiff {
    /// Path of the COMP whose network this is; "" for the root.
    pub path: String,
    /// The whole network was added or removed with its COMP.
    pub status: Option<Status>,
    pub nodes: Vec<NodeDiff>,
    pub links: Vec<LinkDiff>,
    /// Changed nodes and wires directly in this network.
    pub changes: usize,
    /// Changes in this network and every network inside it.
    pub total_changes: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NodeDiff {
    pub name: String,
    pub path: String,
    pub family: String,
    pub op_type: String,
    /// Tile in the newer version (the older one for removed nodes).
    pub tile: Rect,
    /// Tile in the older version when it moved or was resized.
    pub old_tile: Option<Rect>,
    pub color: Option<[f32; 3]>,
    pub flags: Vec<String>,
    pub viewer: bool,
    /// Operator this one is docked to.
    pub dock: Option<String>,
    pub status: Option<Status>,
    pub moved: bool,
    /// Type, flags, color and docking.
    pub props: Vec<PropChange>,
    /// Every parameter that is set in either version; `changed` marks differences.
    pub params: Vec<ParamChange>,
    /// DAT contents, custom parameter pages and stored data.
    pub data: Vec<DataChange>,
    /// Changes inside this COMP's network.
    pub inner_changes: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PropChange {
    pub name: String,
    pub before: Option<String>,
    pub after: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamChange {
    pub name: String,
    pub before: Option<Param>,
    pub after: Option<Param>,
    pub changed: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DataChange {
    pub kind: String,
    /// Content the user wrote (DAT text and tables, custom parameters) rather
    /// than state TouchDesigner stores as it runs (panel values, CHOP data).
    pub content: bool,
    pub status: Option<Status>,
    /// Current text, cut to a readable size; `None` for binary data.
    pub text: Option<String>,
    pub truncated: bool,
    /// Line diff with context when the text changed.
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    /// `' '`, `'+'`, `'-'`; `'…'` marks skipped unchanged lines.
    pub origin: char,
    pub text: String,
    pub old_no: Option<usize>,
    pub new_no: Option<usize>,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct LinkDiff {
    /// Node in this network the wire comes from, or the path written in the
    /// file when it comes from elsewhere (`external`).
    pub from: String,
    /// `out1` when the wire comes from an out operator inside the `from` COMP.
    pub from_output: Option<String>,
    pub to: String,
    pub index: u32,
    /// Wire into a COMP's input connector (from its `.network` file).
    pub comp: bool,
    pub external: bool,
    pub status: Option<Status>,
}

const MAX_TEXT: usize = 200_000;
const CONTEXT: usize = 3;

/// Compares two versions; a missing side did not exist (file added or deleted).
/// With only one side, everything in it is reported as added.
pub fn compare(before: Option<&Project>, after: Option<&Project>) -> ToeDiff {
    let empty = Project::default();
    let b = before.unwrap_or(&empty);
    let a = after.unwrap_or(&empty);
    let b_ops: HashMap<&str, &Op> = b.ops.iter().map(|o| (o.path.as_str(), o)).collect();
    let a_ops: HashMap<&str, &Op> = a.ops.iter().map(|o| (o.path.as_str(), o)).collect();

    // Networks: the root and every COMP that has operators inside.
    let mut nets: BTreeSet<&str> = BTreeSet::from([""]);
    for o in b.ops.iter().chain(&a.ops) {
        nets.insert(o.parent());
    }

    let mut networks: Vec<NetworkDiff> = nets
        .iter()
        .map(|&net| {
            let names: BTreeSet<&str> = b.ops.iter().chain(&a.ops).filter(|o| o.parent() == net).map(|o| o.path.as_str()).collect();
            let nodes: Vec<NodeDiff> = names.iter().map(|p| node_diff(b_ops.get(p).copied(), a_ops.get(p).copied())).collect();
            let links = link_diff(net, &b.ops, &a.ops);
            let changes =
                nodes.iter().filter(|n| n.status.is_some() || n.moved).count() + links.iter().filter(|l| l.status.is_some()).count();
            let status = if net.is_empty() {
                None
            } else {
                match (b_ops.contains_key(net), a_ops.contains_key(net)) {
                    (false, true) => Some(Status::Added),
                    (true, false) => Some(Status::Removed),
                    _ => None,
                }
            };
            NetworkDiff { path: net.to_string(), status, nodes, links, changes, total_changes: 0 }
        })
        .collect();

    // Roll change counts up to every enclosing network and COMP tile.
    let own: Vec<(String, usize)> = networks.iter().map(|n| (n.path.clone(), n.changes)).collect();
    let inside = |path: &str| -> usize {
        own.iter().filter(|(p, _)| p == path || p.starts_with(&format!("{path}/"))).map(|(_, c)| c).sum()
    };
    for n in &mut networks {
        n.total_changes = if n.path.is_empty() { own.iter().map(|(_, c)| c).sum() } else { inside(&n.path) };
        for node in &mut n.nodes {
            node.inner_changes = inside(&node.path);
        }
    }

    let settings = data_diff(&b.settings, &a.settings);
    ToeDiff { networks, settings }
}

fn node_diff(b: Option<&Op>, a: Option<&Op>) -> NodeDiff {
    let cur = a.or(b).expect("one side exists");
    let props = match (b, a) {
        (Some(b), Some(a)) => prop_diff(b, a),
        _ => Vec::new(),
    };
    let params = param_diff(b.map_or(&[][..], |o| &o.params), a.map_or(&[][..], |o| &o.params));
    let data = data_diff(b.map_or(&[][..], |o| &o.data), a.map_or(&[][..], |o| &o.data));
    let moved = matches!((b, a), (Some(b), Some(a)) if b.tile != a.tile);
    let status = match (b, a) {
        (None, _) => Some(Status::Added),
        (_, None) => Some(Status::Removed),
        _ if !props.is_empty() || params.iter().any(|p| p.changed) || data.iter().any(|d| d.content && d.status.is_some()) => {
            Some(Status::Changed)
        }
        _ => None,
    };
    NodeDiff {
        name: cur.name.clone(),
        path: cur.path.clone(),
        family: cur.family.clone(),
        op_type: cur.op_type.clone(),
        tile: cur.tile,
        old_tile: if moved { b.map(|o| o.tile) } else { None },
        color: cur.color,
        flags: cur.flags.clone(),
        viewer: cur.viewer,
        dock: cur.dock.clone(),
        status,
        moved,
        props,
        params,
        data,
        inner_changes: 0,
    }
}

fn prop_diff(b: &Op, a: &Op) -> Vec<PropChange> {
    let mut out = Vec::new();
    let mut push = |name: &str, x: Option<String>, y: Option<String>| {
        if x != y {
            out.push(PropChange { name: name.to_string(), before: x, after: y });
        }
    };
    let ty = |o: &Op| Some(format!("{} {}", o.op_type, o.family));
    push("Type", ty(b), ty(a));
    let flags = |o: &Op| (!o.flags.is_empty()).then(|| o.flags.join(", "));
    push("Flags", flags(b), flags(a));
    let color = |o: &Op| o.color.map(|c| format!("{:.3} {:.3} {:.3}", c[0], c[1], c[2]));
    push("Color", color(b), color(a));
    push("Docked to", b.dock.clone(), a.dock.clone());
    out
}

fn param_diff(b: &[Param], a: &[Param]) -> Vec<ParamChange> {
    let bm: BTreeMap<&str, &Param> = b.iter().map(|p| (p.name.as_str(), p)).collect();
    let am: BTreeMap<&str, &Param> = a.iter().map(|p| (p.name.as_str(), p)).collect();
    // Keep the order the file lists them in (it follows the parameter pages).
    let mut names: Vec<&str> = a.iter().map(|p| p.name.as_str()).collect();
    names.extend(b.iter().map(|p| p.name.as_str()).filter(|n| !am.contains_key(n)));
    names
        .into_iter()
        .map(|n| {
            let (x, y) = (bm.get(n).copied(), am.get(n).copied());
            ParamChange { name: n.to_string(), changed: x != y, before: x.cloned(), after: y.cloned() }
        })
        .collect()
}

fn data_diff(b: &[DataFile], a: &[DataFile]) -> Vec<DataChange> {
    let bm: BTreeMap<&str, &DataFile> = b.iter().map(|d| (d.kind.as_str(), d)).collect();
    let am: BTreeMap<&str, &DataFile> = a.iter().map(|d| (d.kind.as_str(), d)).collect();
    let kinds: BTreeSet<&str> = bm.keys().chain(am.keys()).copied().collect();
    kinds
        .into_iter()
        .map(|k| {
            let (x, y) = (bm.get(k).copied(), am.get(k).copied());
            let status = match (x, y) {
                (None, _) => Some(Status::Added),
                (_, None) => Some(Status::Removed),
                (Some(x), Some(y)) if x.bytes != y.bytes => Some(Status::Changed),
                _ => None,
            };
            let cur = y.or(x).expect("one side exists");
            let mut text = cur.text.clone();
            let truncated = text.as_ref().is_some_and(|t| t.len() > MAX_TEXT);
            if let Some(t) = text.as_mut().filter(|_| truncated) {
                let mut end = MAX_TEXT;
                while !t.is_char_boundary(end) {
                    end -= 1;
                }
                t.truncate(end);
            }
            let lines = match (status, x.and_then(|d| d.text.as_deref()), y.and_then(|d| d.text.as_deref())) {
                (Some(Status::Changed), Some(old), Some(new)) => line_diff(old, new),
                _ => Vec::new(),
            };
            DataChange { kind: k.to_string(), content: matches!(k, "text" | "table" | "cparm"), status, text, truncated, lines }
        })
        .collect()
}

fn line_diff(old: &str, new: &str) -> Vec<DiffLine> {
    if old.len() + new.len() > 2 * MAX_TEXT {
        return Vec::new();
    }
    let diff = TextDiff::from_lines(old, new);
    let mut out = Vec::new();
    for (g, group) in diff.grouped_ops(CONTEXT).iter().enumerate() {
        if g > 0 || group.first().is_some_and(|op| op.old_range().start > 0) {
            out.push(DiffLine { origin: '…', text: String::new(), old_no: None, new_no: None });
        }
        for op in group {
            for c in diff.iter_changes(op) {
                let origin = match c.tag() {
                    ChangeTag::Equal => ' ',
                    ChangeTag::Insert => '+',
                    ChangeTag::Delete => '-',
                };
                let text = c.value().trim_end_matches(['\n', '\r']).to_string();
                out.push(DiffLine { origin, text, old_no: c.old_index().map(|i| i + 1), new_no: c.new_index().map(|i| i + 1) });
            }
        }
    }
    out
}

/// Wire key `(to, index, comp)` → `(from, from_output, external)`.
type Wires = BTreeMap<(String, u32, bool), (String, Option<String>, bool)>;

fn wires(net: &str, ops: &[Op]) -> Wires {
    let mut out = Wires::new();
    for o in ops.iter().filter(|o| o.parent() == net) {
        for (comp, inputs) in [(false, &o.inputs), (true, &o.comp_inputs)] {
            for i in inputs {
                out.insert((o.name.clone(), i.index, comp), resolve(net, &i.source));
            }
        }
    }
    out
}

/// Where a wire written as `source` inside network `net` comes from.
fn resolve(net: &str, source: &str) -> (String, Option<String>, bool) {
    let mut parts: Vec<&str> = if source.starts_with('/') {
        Vec::new()
    } else {
        net.split('/').filter(|s| !s.is_empty()).collect()
    };
    for seg in source.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            s => parts.push(s),
        }
    }
    let depth = net.split('/').filter(|s| !s.is_empty()).count();
    let inside = parts.len() > depth && parts[..depth].iter().copied().eq(net.split('/').filter(|s| !s.is_empty()));
    match parts.len() - depth.min(parts.len()) {
        1 if inside => (parts[depth].to_string(), None, false),
        2 if inside => (parts[depth].to_string(), Some(parts[depth + 1].to_string()), false),
        _ => (source.to_string(), None, true),
    }
}

fn link_diff(net: &str, before: &[Op], after: &[Op]) -> Vec<LinkDiff> {
    let b = wires(net, before);
    let a = wires(net, after);
    let mut out = Vec::new();
    let link = |(to, index, comp): &(String, u32, bool), (from, out, ext): &(String, Option<String>, bool), status| LinkDiff {
        from: from.clone(),
        from_output: out.clone(),
        to: to.clone(),
        index: *index,
        comp: *comp,
        external: *ext,
        status,
    };
    for (k, v) in &a {
        match b.get(k) {
            Some(old) if old == v => out.push(link(k, v, None)),
            Some(old) => {
                out.push(link(k, old, Some(Status::Removed)));
                out.push(link(k, v, Some(Status::Added)));
            }
            None => out.push(link(k, v, Some(Status::Added))),
        }
    }
    for (k, v) in &b {
        if !a.contains_key(k) {
            out.push(link(k, v, Some(Status::Removed)));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::Input;

    fn op(path: &str, family: &str, ty: &str, x: f64) -> Op {
        Op {
            path: path.into(),
            name: path.rsplit('/').next().unwrap().into(),
            family: family.into(),
            op_type: ty.into(),
            tile: Rect { x, y: 0.0, w: 130.0, h: 90.0 },
            color: None,
            flags: vec![],
            viewer: true,
            inputs: vec![],
            comp_inputs: vec![],
            dock: None,
            params: vec![],
            data: vec![],
        }
    }
    fn param(name: &str, value: &str) -> Param {
        Param { name: name.into(), value: value.into(), expr: None, expression_mode: false }
    }
    fn project(ops: Vec<Op>) -> Project {
        Project { build: None, ops, settings: vec![] }
    }

    #[test]
    fn resolves_wire_sources() {
        assert_eq!(resolve("project1", "noise1"), ("noise1".into(), None, false));
        assert_eq!(resolve("project1", "comp1/out1"), ("comp1".into(), Some("out1".into()), false));
        assert_eq!(resolve("project1/a", "../x"), ("../x".into(), None, true));
        assert_eq!(resolve("project1", "/project1/noise1"), ("noise1".into(), None, false));
        assert_eq!(resolve("", "project1"), ("project1".into(), None, false));
    }

    #[test]
    fn finds_changes_and_counts_them_up() {
        let mut noise = op("project1/fx/noise1", "TOP", "noise", 0.0);
        noise.params = vec![param("period", "1")];
        let mut level = op("project1/fx/level1", "TOP", "level", 200.0);
        level.inputs = vec![Input { index: 0, source: "noise1".into() }];
        let before = project(vec![op("project1", "COMP", "container", 0.0), op("project1/fx", "COMP", "base", 0.0), noise.clone(), level.clone()]);

        let mut noise2 = noise.clone();
        noise2.params = vec![param("period", "2"), param("amp", "0.5")];
        let mut blur = op("project1/fx/blur1", "TOP", "blur", 400.0);
        blur.inputs = vec![Input { index: 0, source: "level1".into() }];
        let mut level2 = level.clone();
        level2.tile.x = 250.0;
        let after = project(vec![op("project1", "COMP", "container", 0.0), op("project1/fx", "COMP", "base", 0.0), noise2, level2, blur]);

        let d = compare(Some(&before), Some(&after));
        let fx = d.networks.iter().find(|n| n.path == "project1/fx").unwrap();
        let get = |name: &str| fx.nodes.iter().find(|n| n.name == name).unwrap();
        assert_eq!(get("noise1").status, Some(Status::Changed));
        assert_eq!(get("noise1").params.iter().filter(|p| p.changed).count(), 2);
        assert_eq!(get("blur1").status, Some(Status::Added));
        assert!(get("level1").moved && get("level1").status.is_none());
        assert_eq!(fx.links.iter().filter(|l| l.status == Some(Status::Added)).count(), 1);
        assert_eq!(fx.changes, 4);

        let root = &d.networks[0];
        assert_eq!(root.path, "");
        assert_eq!(root.total_changes, 4);
        let p1 = d.networks.iter().find(|n| n.path == "project1").unwrap();
        assert_eq!(p1.nodes.iter().find(|n| n.name == "fx").unwrap().inner_changes, 4);
    }

    #[test]
    fn text_dat_line_diff() {
        let lines = line_diff("a\nb\nc\n", "a\nB\nc\n");
        let s: String = lines.iter().map(|l| format!("{}{}|", l.origin, l.text)).collect();
        assert_eq!(s, " a|-b|+B| c|");
    }
}
