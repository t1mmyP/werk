//! Turns the unpacked files into operators.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::dat;
use crate::expand::Files;

/// One version of a `.toe` / `.tox`.
#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Project {
    /// TouchDesigner build that saved it, e.g. `2025.33230`.
    pub build: Option<String>,
    /// Every operator, sorted by path.
    pub ops: Vec<Op>,
    /// Project-wide files (`.start`, `.parm`, …) shown as settings.
    pub settings: Vec<DataFile>,
}

/// Tile position and size in network units. TouchDesigner's y axis points up;
/// `(x, y)` is the lower left corner.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Default)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Input {
    /// Input connector, from 0.
    pub index: u32,
    /// Operator wired in, as written: `noise1`, `comp1/out1`, `../in1`.
    pub source: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Param {
    pub name: String,
    /// Constant value, as stored.
    pub value: String,
    /// Python expression, if one is stored.
    pub expr: Option<String>,
    /// The parameter evaluates its expression (rather than the constant).
    pub expression_mode: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DataFile {
    /// File extension: `text`, `table`, `cparm`, `panel`, `chop`, …
    pub kind: String,
    /// Readable contents; `None` for binary data.
    pub text: Option<String>,
    pub size: usize,
    #[serde(skip)]
    pub bytes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Op {
    /// Path below the root, `project1/audio/noise1`.
    pub path: String,
    pub name: String,
    /// `TOP`, `CHOP`, `SOP`, `DAT`, `MAT`, `COMP`, `POP`.
    pub family: String,
    /// Operator type within the family: `noise`, `container`, …
    pub op_type: String,
    pub tile: Rect,
    pub color: Option<[f32; 3]>,
    /// Flags that are on, e.g. `display`, `render`, `bypass`, `lock`.
    pub flags: Vec<String>,
    /// The node viewer is shown on the tile.
    pub viewer: bool,
    pub inputs: Vec<Input>,
    /// Inputs of a COMP (wired to its in operators).
    pub comp_inputs: Vec<Input>,
    /// Operator this one is docked to.
    pub dock: Option<String>,
    pub params: Vec<Param>,
    /// Other stored files: DAT contents, custom parameter pages, locked data, …
    pub data: Vec<DataFile>,
}

impl Op {
    pub fn parent(&self) -> &str {
        self.path.rsplit_once('/').map_or("", |(p, _)| p)
    }
    pub fn is_comp(&self) -> bool {
        self.family == "COMP"
    }
}

/// Flags that only record selection in the editor.
const UI_FLAGS: &[&str] = &["picked", "current", "pickable", "showDocked", "parlanguage"];

pub fn parse(files: &Files) -> Project {
    // Group files by operator path: `project1/noise1.parm` → (`project1/noise1`, `parm`).
    let mut by_op: BTreeMap<&str, BTreeMap<&str, &[u8]>> = BTreeMap::new();
    let mut settings = Vec::new();
    for (path, bytes) in files {
        let (dir, file) = path.rsplit_once('/').map_or(("", path.as_str()), |(d, f)| (d, f));
        let Some((stem, ext)) = file.split_once('.') else { continue };
        if stem.is_empty() {
            // `.start`, `.parm`, `.grps` … at the root are project settings;
            // `.build` is read below, `.root` is only the editor's view.
            if dir.is_empty() && !matches!(ext, "build" | "root" | "toc") {
                settings.push(data_file(ext, bytes));
            }
            continue;
        }
        let base = &path[..path.len() - file.len() + stem.len()];
        by_op.entry(base).or_default().insert(ext, bytes);
    }

    let build = files
        .get(".build")
        .and_then(|b| String::from_utf8_lossy(b).lines().find_map(|l| l.strip_prefix("build ").map(|v| v.trim().to_string())));

    let mut ops = Vec::new();
    for (path, parts) in by_op {
        let Some(n) = parts.get("n") else { continue };
        let mut op = parse_node(path, &String::from_utf8_lossy(n));
        if let Some(p) = parts.get("parm") {
            op.params = parse_params(&String::from_utf8_lossy(p));
        }
        if let Some(net) = parts.get("network") {
            op.comp_inputs = parse_comp_inputs(&String::from_utf8_lossy(net));
        }
        for (ext, bytes) in parts {
            if !matches!(ext, "n" | "parm" | "network") {
                op.data.push(data_file(ext, bytes));
            }
        }
        ops.push(op);
    }
    Project { build, ops, settings }
}

fn data_file(ext: &str, bytes: &[u8]) -> DataFile {
    DataFile { kind: ext.to_string(), text: dat::text(ext, bytes), size: bytes.len(), bytes: bytes.to_vec() }
}

fn parse_node(path: &str, text: &str) -> Op {
    let name = path.rsplit('/').next().unwrap_or(path).to_string();
    let mut op = Op {
        path: path.to_string(),
        name,
        family: String::new(),
        op_type: String::new(),
        tile: Rect::default(),
        color: None,
        flags: Vec::new(),
        viewer: false,
        inputs: Vec::new(),
        comp_inputs: Vec::new(),
        dock: None,
        params: Vec::new(),
        data: Vec::new(),
    };
    let mut lines = text.lines();
    if let Some(first) = lines.next() {
        let (family, ty) = first.trim().split_once(':').unwrap_or((first.trim(), ""));
        op.family = family.to_string();
        op.op_type = ty.to_string();
    }
    while let Some(line) = lines.next() {
        let line = line.trim_end();
        let (key, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        match key {
            "tile" => {
                let v: Vec<f64> = rest.split_whitespace().filter_map(|s| s.parse().ok()).collect();
                if v.len() >= 4 {
                    op.tile = Rect { x: v[0], y: v[1], w: v[2], h: v[3] };
                }
            }
            "color" => {
                let v: Vec<f32> = rest.split_whitespace().filter_map(|s| s.parse().ok()).collect();
                if v.len() >= 3 {
                    op.color = Some([v[0], v[1], v[2]]);
                }
            }
            "flags" => {
                let toks: Vec<&str> = rest.trim_start_matches(|c: char| c == '=' || c.is_whitespace()).split_whitespace().collect();
                for pair in toks.chunks(2) {
                    let [flag, value] = pair else { continue };
                    if *flag == "viewer" {
                        op.viewer = *value == "1";
                    } else if !UI_FLAGS.contains(flag) && (*value == "on" || *value == "1") {
                        op.flags.push(flag.to_string());
                    }
                }
                op.flags.sort();
            }
            "dock" => op.dock = Some(rest.trim().to_string()),
            "inputs" => op.inputs = read_block(&mut lines),
            _ => {}
        }
    }
    op
}

/// Reads `{ 0 \tnoise1 … }` after an `inputs` line.
fn read_block<'a>(lines: &mut impl Iterator<Item = &'a str>) -> Vec<Input> {
    let mut out = Vec::new();
    for line in lines {
        let t = line.trim();
        if t == "{" {
            continue;
        }
        if t == "}" {
            break;
        }
        if let Some((i, src)) = t.split_once(char::is_whitespace) {
            if let Ok(index) = i.parse() {
                out.push(Input { index, source: src.trim().to_string() });
            }
        }
    }
    out
}

/// `.network` of a COMP: `compinputs { 0 \tmath2 \n\tin1 \n\tCHOP }`.
fn parse_comp_inputs(text: &str) -> Vec<Input> {
    let mut lines = text.lines();
    while let Some(l) = lines.next() {
        if l.trim() == "compinputs" {
            return read_block(&mut lines.by_ref().filter(|l| !l.starts_with('\t') || l.trim() == "}"));
        }
    }
    Vec::new()
}

/// `.parm`: lines of `name flags value [expression]` between `?` markers.
fn parse_params(text: &str) -> Vec<Param> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() || line == "?" {
            continue;
        }
        let toks = tokens(line);
        if toks.len() < 2 {
            continue;
        }
        let Ok(flags) = toks[1].parse::<i64>() else { continue };
        if toks[0] == "pageindex" {
            continue;
        }
        let value = toks.get(2).cloned().unwrap_or_default();
        let expr = toks.get(3).cloned().filter(|e| !e.is_empty());
        out.push(Param {
            name: toks[0].clone(),
            value,
            expression_mode: flags & 1 == 1 && expr.is_some(),
            expr,
        });
    }
    out
}

/// Splits on whitespace; `"quoted strings"` stay together, `\x` escapes `x`.
fn tokens(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    loop {
        while chars.peek().is_some_and(|c| c.is_whitespace()) {
            chars.next();
        }
        let Some(&c) = chars.peek() else { break };
        let mut tok = String::new();
        if c == '"' {
            chars.next();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => tok.extend(chars.next()),
                    '"' => break,
                    c => tok.push(c),
                }
            }
        } else {
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                chars.next();
                tok.push(c);
            }
        }
        out.push(tok);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(list: &[(&str, &str)]) -> Files {
        list.iter().map(|(p, t)| (p.to_string(), t.as_bytes().to_vec())).collect()
    }

    #[test]
    fn reads_operators() {
        let p = parse(&files(&[
            (".build", "version 099\nbuild 2025.33230\n"),
            (".start", "cookrate 60\n"),
            ("project1.n", "COMP:container\nv 1 2 3\ntile 150 0 400 244\nflags =  picked on current on viewer 1 parlanguage 0\ncolor 0.56 0.56 0.56 \nend\n"),
            ("project1/math1.n", "CHOP:math\ntile 10 20 130 90\nflags =  viewer 0 display on bypass on parlanguage 0\ninputs\n{\n0 \tnoise1\n1 \tcomp1/out1\n}\ncolor 0.5 0.5 0.5 \nend\n"),
            ("project1/math1.parm", "?\npageindex 0 1\npreoff 49 0 parent().par.Add\nlabel 0 \"two words\"\n?\n"),
            ("project1/comp1.n", "COMP:base\ntile 0 0 130 90\nflags = viewer 1\nend\n"),
            ("project1/comp1.network", "1\ncompinputs\n{\n0 \tmath2\n\tin1\n\tCHOP\n}\nend\n"),
        ]));
        assert_eq!(p.build.as_deref(), Some("2025.33230"));
        assert_eq!(p.settings.len(), 1);
        let paths: Vec<_> = p.ops.iter().map(|o| o.path.as_str()).collect();
        assert_eq!(paths, ["project1", "project1/comp1", "project1/math1"]);

        let math = &p.ops[2];
        assert_eq!((math.family.as_str(), math.op_type.as_str()), ("CHOP", "math"));
        assert_eq!(math.tile, Rect { x: 10.0, y: 20.0, w: 130.0, h: 90.0 });
        assert_eq!(math.flags, ["bypass", "display"]);
        assert!(!math.viewer);
        assert_eq!(math.inputs[1], Input { index: 1, source: "comp1/out1".into() });
        assert_eq!(math.parent(), "project1");
        assert_eq!(math.params[0].expr.as_deref(), Some("parent().par.Add"));
        assert!(math.params[0].expression_mode);
        assert_eq!(math.params[1].value, "two words");

        assert!(p.ops[0].flags.is_empty(), "selection flags are not kept");
        assert_eq!(p.ops[1].comp_inputs, [Input { index: 0, source: "math2".into() }]);
    }

    #[test]
    fn tokens_unescape() {
        assert_eq!(tokens(r#"a 17 "" "x \"y\" \\n""#), ["a", "17", "", r#"x "y" \n"#]);
    }
}
