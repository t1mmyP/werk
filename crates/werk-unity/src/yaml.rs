//! A small reader for the YAML subset Unity writes.
//!
//! Unity's emitter is very regular (two-space indentation, sequences at the
//! same indentation as their key, flow mappings for references and vectors),
//! so a dedicated reader is simpler and faster than a general YAML library
//! and keeps every scalar exactly as written: GUIDs like
//! `00000000000000001000000000000000` stay strings, floats keep their digits.
//!
//! Anything it does not understand ends up as a plain scalar; it never fails.

/// A YAML node. Mappings keep their key order.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    /// Plain or quoted scalar, already unquoted. An empty value (`key:`) is `""`.
    Scalar(String),
    Seq(Vec<Value>),
    Map(Vec<(String, Value)>),
}

impl Value {
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Map(m) => m.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Scalar(s) => Some(s),
            _ => None,
        }
    }
}

struct Line {
    indent: usize,
    text: String,
}

/// Parses one YAML document (a block mapping or sequence at column 0).
pub fn parse(text: &str) -> Value {
    let mut lines = logical_lines(text);
    let mut i = 0;
    if lines.is_empty() {
        return Value::Map(Vec::new());
    }
    let indent = lines[0].indent;
    block(&mut lines, &mut i, indent)
}

// ------------------------------------------------------------ lines ----

/// What the previous line left open, so that following lines continue it.
enum Open {
    /// Quoted scalar without its closing quote.
    Quote,
    /// Flow collection with unbalanced brackets.
    Flow,
    /// Plain scalar: more-indented lines continue it.
    Plain { min_indent: usize },
}

/// Splits the text into lines and joins multi-line scalars into the line that
/// starts them (separated by `\n`, folded later when the scalar is read).
fn logical_lines(text: &str) -> Vec<Line> {
    let mut out: Vec<Line> = Vec::new();
    let mut open: Option<Open> = None;
    let mut blanks = 0usize;
    for raw in text.lines() {
        let raw = raw.trim_end_matches(['\r', ' ', '\t']);
        if raw.trim().is_empty() {
            if open.is_some() {
                blanks += 1;
            }
            continue;
        }
        let indent = raw.len() - raw.trim_start_matches(' ').len();
        let content = raw.trim_start();
        let continues = match &open {
            Some(Open::Quote | Open::Flow) => true,
            Some(Open::Plain { min_indent }) => indent >= *min_indent,
            None => false,
        };
        if continues {
            let last = out.last_mut().expect("open implies a line");
            last.text.push('\n');
            for _ in 0..blanks {
                last.text.push('\n');
            }
            last.text.push_str(content);
            blanks = 0;
            open = match open {
                Some(Open::Plain { min_indent }) => Some(Open::Plain { min_indent }),
                _ => state_of(last),
            };
            continue;
        }
        blanks = 0;
        out.push(Line { indent, text: content.to_string() });
        open = state_of(out.last().unwrap());
    }
    out
}

fn state_of(line: &Line) -> Option<Open> {
    let mut col = line.indent;
    let mut rest = line.text.as_str();
    while let Some(r) = seq_item(rest) {
        col += rest.len() - r.len();
        rest = r;
    }
    let (value, key_col) = match split_key(rest) {
        Some((_, v)) => (v, col),
        None => (rest, line.indent),
    };
    let value = value.trim_start();
    if value.is_empty() {
        return None;
    }
    match value.as_bytes()[0] {
        b'\'' | b'"' => (quoted_end(value).is_none()).then_some(Open::Quote),
        b'{' | b'[' => (!flow_balanced(value)).then_some(Open::Flow),
        _ => Some(Open::Plain { min_indent: key_col + 1 }),
    }
}

/// `- rest` → `rest`; `-` alone → `""`.
fn seq_item(text: &str) -> Option<&str> {
    if text == "-" {
        Some("")
    } else {
        text.strip_prefix("- ").map(|r| r.trim_start_matches(' '))
    }
}

/// Splits `key: value` / `key:`; `None` when the text is not a mapping entry.
fn split_key(text: &str) -> Option<(String, &str)> {
    let bytes = text.as_bytes();
    match bytes.first()? {
        q @ (b'\'' | b'"') => {
            let end = quoted_end(text)?;
            let after = &text[end..];
            let rest = after.strip_prefix(':')?;
            if !(rest.is_empty() || rest.starts_with(' ')) {
                return None;
            }
            let key = unquote(&text[..end], *q);
            Some((key, rest.trim_start()))
        }
        b'{' | b'[' => None,
        _ => {
            let pos = text.find(": ").or_else(|| text.ends_with(':').then(|| text.len() - 1))?;
            Some((text[..pos].trim_end().to_string(), text[pos + 1..].trim_start()))
        }
    }
}

/// Byte index just past the closing quote of a quoted scalar starting at 0.
fn quoted_end(text: &str) -> Option<usize> {
    let bytes = text.as_bytes();
    let q = bytes[0];
    let mut i = 1;
    while i < bytes.len() {
        let b = bytes[i];
        if q == b'"' && b == b'\\' {
            i += 2;
            continue;
        }
        if b == q {
            if q == b'\'' && bytes.get(i + 1) == Some(&b'\'') {
                i += 2;
                continue;
            }
            return Some(i + 1);
        }
        i += 1;
    }
    None
}

fn flow_balanced(text: &str) -> bool {
    let mut depth = 0i32;
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'{' | b'[' => depth += 1,
            b'}' | b']' => depth -= 1,
            b'\'' | b'"' if i == 0 || matches!(bytes[i - 1], b' ' | b'{' | b'[' | b',' | b':') => {
                match quoted_end(&text[i..]) {
                    Some(n) => {
                        i += n;
                        continue;
                    }
                    None => return false,
                }
            }
            _ => {}
        }
        i += 1;
    }
    depth <= 0
}

// ------------------------------------------------------------ blocks ----

fn block(lines: &mut [Line], i: &mut usize, indent: usize) -> Value {
    if *i < lines.len() && seq_item(&lines[*i].text).is_some() {
        seq(lines, i, indent)
    } else {
        map(lines, i, indent)
    }
}

fn map(lines: &mut [Line], i: &mut usize, indent: usize) -> Value {
    let mut out = Vec::new();
    while *i < lines.len() {
        let line = &lines[*i];
        if line.indent < indent {
            break;
        }
        if line.indent > indent || seq_item(&line.text).is_some() {
            // Not expected here (stray indentation); skip it.
            if line.indent == indent {
                break;
            }
            *i += 1;
            continue;
        }
        let Some((key, value)) = split_key(&line.text) else {
            // A bare scalar where a key was expected: keep it under an empty key.
            out.push((String::new(), scalar(&line.text)));
            *i += 1;
            continue;
        };
        let value = value.to_string();
        *i += 1;
        if !value.is_empty() {
            out.push((key, inline(&value)));
            continue;
        }
        // Nested block: deeper, or a sequence at the same indentation.
        let child = match lines.get(*i) {
            Some(next) if next.indent > indent => {
                let ind = next.indent;
                block(lines, i, ind)
            }
            Some(next) if next.indent == indent && seq_item(&next.text).is_some() => seq(lines, i, indent),
            _ => Value::Scalar(String::new()),
        };
        out.push((key, child));
    }
    Value::Map(out)
}

fn seq(lines: &mut [Line], i: &mut usize, indent: usize) -> Value {
    let mut out = Vec::new();
    while *i < lines.len() && lines[*i].indent == indent {
        let Some(rest) = seq_item(&lines[*i].text) else { break };
        let offset = lines[*i].text.len() - rest.len();
        let rest = rest.to_string();
        if rest.is_empty() {
            *i += 1;
            let child = match lines.get(*i) {
                Some(next) if next.indent > indent => {
                    let ind = next.indent;
                    block(lines, i, ind)
                }
                _ => Value::Scalar(String::new()),
            };
            out.push(child);
        } else if seq_item(&rest).is_some() || split_key(&rest).is_some() {
            // `- key: value` starts a mapping (or nested sequence) whose
            // entries continue at the column after the dash.
            let col = indent + offset;
            lines[*i] = Line { indent: col, text: rest };
            out.push(block(lines, i, col));
        } else {
            out.push(inline(&rest));
            *i += 1;
        }
    }
    Value::Seq(out)
}

// ------------------------------------------------------------ inline ----

fn inline(text: &str) -> Value {
    let t = text.trim();
    if t.starts_with('{') || t.starts_with('[') {
        let flat = t.replace('\n', " ");
        let mut p = Flow { s: flat.as_bytes(), i: 0 };
        return p.value();
    }
    scalar(t)
}

fn scalar(text: &str) -> Value {
    let t = text.trim();
    let s = match t.as_bytes().first() {
        Some(&q @ (b'\'' | b'"')) => match quoted_end(t) {
            Some(end) => unquote(&t[..end], q),
            None => unquote(t, q),
        },
        _ => fold(t),
    };
    Value::Scalar(s)
}

/// Line folding: a single line break becomes a space, blank lines become `\n`.
fn fold(text: &str) -> String {
    let mut out = String::new();
    let mut breaks = 0;
    for (n, part) in text.split('\n').enumerate() {
        let part = part.trim();
        if part.is_empty() && n > 0 {
            breaks += 1;
            continue;
        }
        if n > 0 {
            if breaks == 0 {
                out.push(' ');
            } else {
                out.extend(std::iter::repeat('\n').take(breaks));
            }
        }
        breaks = 0;
        out.push_str(part);
    }
    out
}

/// `text` includes the quotes (the closing one may be missing).
fn unquote(text: &str, q: u8) -> String {
    let inner = &text[1..];
    let inner = inner.strip_suffix(q as char).unwrap_or(inner);
    if q == b'\'' {
        return fold(inner).replace("''", "'");
    }
    // Double quotes: an escaped line break joins without a space.
    let joined = inner.replace("\\\n", "");
    let folded = fold(&joined);
    let mut out = String::new();
    let mut chars = folded.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('0') => out.push('\0'),
            Some('x') => push_hex(&mut out, &mut chars, 2),
            Some('u') => push_hex(&mut out, &mut chars, 4),
            Some('U') => push_hex(&mut out, &mut chars, 8),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

fn push_hex(out: &mut String, chars: &mut std::str::Chars, n: usize) {
    let hex: String = chars.by_ref().take(n).collect();
    match u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
        Some(c) => out.push(c),
        None => out.push_str(&hex),
    }
}

struct Flow<'a> {
    s: &'a [u8],
    i: usize,
}

impl Flow<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && self.s[self.i].is_ascii_whitespace() {
            self.i += 1;
        }
    }

    fn value(&mut self) -> Value {
        self.ws();
        match self.s.get(self.i) {
            Some(b'{') => {
                self.i += 1;
                let mut out = Vec::new();
                loop {
                    self.ws();
                    match self.s.get(self.i) {
                        None => break,
                        Some(b'}') => {
                            self.i += 1;
                            break;
                        }
                        Some(b',') => {
                            self.i += 1;
                            continue;
                        }
                        _ => {}
                    }
                    let key = self.scalar(true);
                    self.ws();
                    let value = if self.s.get(self.i) == Some(&b':') {
                        self.i += 1;
                        self.value()
                    } else {
                        Value::Scalar(String::new())
                    };
                    out.push((key, value));
                }
                Value::Map(out)
            }
            Some(b'[') => {
                self.i += 1;
                let mut out = Vec::new();
                loop {
                    self.ws();
                    match self.s.get(self.i) {
                        None => break,
                        Some(b']') => {
                            self.i += 1;
                            break;
                        }
                        Some(b',') => {
                            self.i += 1;
                            continue;
                        }
                        _ => out.push(self.value()),
                    }
                }
                Value::Seq(out)
            }
            _ => Value::Scalar(self.scalar(false)),
        }
    }

    /// A scalar up to `,`, `}`, `]` (and `: ` for keys).
    fn scalar(&mut self, key: bool) -> String {
        self.ws();
        let start = self.i;
        if let Some(&q @ (b'\'' | b'"')) = self.s.get(self.i) {
            let text = std::str::from_utf8(&self.s[start..]).unwrap_or("");
            let end = quoted_end(text).unwrap_or(text.len());
            self.i += end;
            return unquote(&text[..end], q);
        }
        while self.i < self.s.len() {
            let b = self.s[self.i];
            if matches!(b, b',' | b'}' | b']') {
                break;
            }
            if key && b == b':' && self.s.get(self.i + 1).is_none_or(|n| n.is_ascii_whitespace()) {
                break;
            }
            self.i += 1;
        }
        String::from_utf8_lossy(&self.s[start..self.i]).trim().to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> Value {
        Value::Scalar(v.into())
    }

    #[test]
    fn unity_material_shape() {
        let v = parse(
            "Material:\n  m_Name: M_Test\n  m_Shader: {fileID: 46, guid: 0000000000000000f000000000000000, type: 0}\n  m_ValidKeywords:\n  - _EMISSION\n  - _NORMALMAP\n  m_InvalidKeywords: []\n  m_LockedProperties: \n  m_SavedProperties:\n    m_TexEnvs:\n    - _BumpMap:\n        m_Texture: {fileID: 0}\n        m_Scale: {x: 1, y: 1}\n    m_Floats:\n    - _Glossiness: 0.65\n    m_Colors:\n    - _Color: {r: 0.9, g: 0.3, b: 0.1, a: 1}\n",
        );
        let m = v.get("Material").unwrap();
        assert_eq!(m.get("m_Name"), Some(&s("M_Test")));
        assert_eq!(m.get("m_Shader").unwrap().get("guid"), Some(&s("0000000000000000f000000000000000")));
        assert_eq!(m.get("m_ValidKeywords"), Some(&Value::Seq(vec![s("_EMISSION"), s("_NORMALMAP")])));
        assert_eq!(m.get("m_InvalidKeywords"), Some(&Value::Seq(vec![])));
        assert_eq!(m.get("m_LockedProperties"), Some(&s("")));
        let saved = m.get("m_SavedProperties").unwrap();
        let Value::Seq(tex) = saved.get("m_TexEnvs").unwrap() else { panic!() };
        let bump = tex[0].get("_BumpMap").unwrap();
        assert_eq!(bump.get("m_Scale").unwrap().get("y"), Some(&s("1")));
        let Value::Seq(floats) = saved.get("m_Floats").unwrap() else { panic!() };
        assert_eq!(floats[0].get("_Glossiness"), Some(&s("0.65")));
        let Value::Seq(colors) = saved.get("m_Colors").unwrap() else { panic!() };
        assert_eq!(colors[0].get("_Color").unwrap().get("g"), Some(&s("0.3")));
    }

    #[test]
    fn multi_line_scalars() {
        let v = parse("A:\n  plain: one\n    two\n\n    three\n  quoted: 'it''s\n    folded'\n  dq: \"a\\tb\n    c\"\n  next: 1\n");
        let a = v.get("A").unwrap();
        assert_eq!(a.get("plain"), Some(&s("one two\nthree")));
        assert_eq!(a.get("quoted"), Some(&s("it's folded")));
        assert_eq!(a.get("dq"), Some(&s("a\tb c")));
        assert_eq!(a.get("next"), Some(&s("1")));
    }

    #[test]
    fn sequence_of_maps_and_nested_sequences() {
        let v = parse("A:\n  m_Children:\n  - {fileID: 1}\n  - {fileID: 2}\n  m_Modifications:\n  - target: {fileID: 3}\n    propertyPath: m_Name\n    value: Door\n  - target: {fileID: 4}\n    propertyPath: x\n    value: \n");
        let a = v.get("A").unwrap();
        let Value::Seq(kids) = a.get("m_Children").unwrap() else { panic!() };
        assert_eq!(kids.len(), 2);
        let Value::Seq(mods) = a.get("m_Modifications").unwrap() else { panic!() };
        assert_eq!(mods.len(), 2);
        assert_eq!(mods[0].get("value"), Some(&s("Door")));
        assert_eq!(mods[1].get("value"), Some(&s("")));
        assert_eq!(mods[1].get("target").unwrap().get("fileID"), Some(&s("4")));
    }

    #[test]
    fn colons_inside_values() {
        let v = parse("A:\n  m_EditorClassIdentifier: Unity.X::UnityEditor.Y\n  url: http://example.com\n");
        let a = v.get("A").unwrap();
        assert_eq!(a.get("m_EditorClassIdentifier"), Some(&s("Unity.X::UnityEditor.Y")));
        assert_eq!(a.get("url"), Some(&s("http://example.com")));
    }
}
