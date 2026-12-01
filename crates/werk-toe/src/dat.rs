//! Contents of DAT operators (`.text`, `.table`) and other stored data.
//!
//! DATs are stored as a small header line (`2\n*`) followed by a big-endian
//! table: `u32 ?, u32 rows, u32 cols, u32 ?`, then `rows × cols` cells of
//! `u32 type, u32 length, bytes`. A Text DAT is a 1×1 table.

/// Reads a DAT file into rows of cells. `None` when it is not laid out as expected.
pub fn cells(bytes: &[u8]) -> Option<Vec<Vec<String>>> {
    let star = bytes.iter().take(8).position(|&b| b == b'*')?;
    let mut r = Reader { b: bytes, pos: star + 1 };
    let _ = r.u32()?;
    let rows = r.u32()? as usize;
    let cols = r.u32()? as usize;
    let _ = r.u32()?;
    if rows.checked_mul(cols)? > bytes.len() {
        return None;
    }
    let mut out = Vec::with_capacity(rows);
    for _ in 0..rows {
        let mut row = Vec::with_capacity(cols);
        for _ in 0..cols {
            let _ty = r.u32()?;
            let len = r.u32()? as usize;
            row.push(String::from_utf8_lossy(r.take(len)?).into_owned());
        }
        out.push(row);
    }
    Some(out)
}

/// Text shown for a stored file: DAT contents as text, tables tab-separated,
/// everything else as written. `None` for binary data.
pub fn text(ext: &str, bytes: &[u8]) -> Option<String> {
    if ext == "text" || ext == "table" {
        if let Some(rows) = cells(bytes) {
            return Some(if ext == "text" {
                rows.into_iter().flatten().collect::<Vec<_>>().join("\n")
            } else {
                rows.into_iter().map(|r| r.join("\t")).collect::<Vec<_>>().join("\n")
            });
        }
    }
    if bytes.contains(&0) {
        return None;
    }
    Some(String::from_utf8_lossy(bytes).replace("\r\n", "\n"))
}

struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let s = self.b.get(self.pos..self.pos.checked_add(n)?)?;
        self.pos += n;
        Some(s)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|s| u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dat(head: &str, rows: u32, cols: u32, cells: &[&str]) -> Vec<u8> {
        let mut b = head.as_bytes().to_vec();
        for v in [1, rows, cols, 0] {
            b.extend(v.to_be_bytes());
        }
        for c in cells {
            b.extend(2u32.to_be_bytes());
            b.extend((c.len() as u32).to_be_bytes());
            b.extend(c.as_bytes());
        }
        b
    }

    #[test]
    fn text_dat() {
        let b = dat("2\n*", 1, 1, &["# me - this DAT\nprint(1)"]);
        assert_eq!(text("text", &b).unwrap(), "# me - this DAT\nprint(1)");
    }

    #[test]
    fn table_dat() {
        let b = dat("1\n*", 2, 2, &["name", "value", "speed", "0.5"]);
        assert_eq!(text("table", &b).unwrap(), "name\tvalue\nspeed\t0.5");
    }

    #[test]
    fn broken_dat_falls_back_to_text() {
        assert_eq!(text("text", b"plain").unwrap(), "plain");
        assert_eq!(text("chop", b"a\0b"), None);
    }
}
