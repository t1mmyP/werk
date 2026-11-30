//! Bounds-checked little-endian reader over a byte slice.
//!
//! Every read fails with [`Error::Truncated`] instead of panicking, so a broken
//! or unknown file can never take the app down.

use crate::{Error, Result};

#[derive(Clone)]
pub(crate) struct Reader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    /// A reader positioned at `offset` (as stored in the file).
    pub fn at(data: &'a [u8], offset: i64) -> Result<Self> {
        let mut r = Self::new(data);
        r.seek(offset)?;
        Ok(r)
    }

    pub fn seek(&mut self, offset: i64) -> Result<()> {
        if offset < 0 || offset as u64 > self.data.len() as u64 {
            return Err(Error::Malformed(format!("offset {offset} is outside the file")));
        }
        self.pos = offset as usize;
        Ok(())
    }

    pub fn remaining(&self) -> usize {
        self.data.len() - self.pos
    }

    pub fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        if n > self.remaining() {
            return Err(Error::Truncated);
        }
        let s = &self.data[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    pub fn skip(&mut self, n: usize) -> Result<()> {
        self.bytes(n).map(|_| ())
    }

    fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.bytes(N)?.try_into().expect("length checked"))
    }

    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_le_bytes(self.array()?))
    }

    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_le_bytes(self.array()?))
    }

    pub fn i32(&mut self) -> Result<i32> {
        Ok(i32::from_le_bytes(self.array()?))
    }

    pub fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_le_bytes(self.array()?))
    }

    /// UE serializes `bool` as a 32-bit integer.
    pub fn bool32(&mut self) -> Result<bool> {
        Ok(self.u32()? != 0)
    }

    pub fn guid(&mut self) -> Result<[u8; 16]> {
        self.array()
    }

    /// An element count, checked against what is left so a corrupt count
    /// cannot make us allocate gigabytes. `min_size` is the smallest possible
    /// size of one element in bytes.
    pub fn count(&mut self, min_size: usize) -> Result<usize> {
        let n = self.i32()?;
        if n < 0 {
            return Err(Error::Malformed(format!("negative count {n}")));
        }
        let n = n as usize;
        if n.saturating_mul(min_size.max(1)) > self.remaining() {
            return Err(Error::Malformed(format!("count {n} exceeds the file size")));
        }
        Ok(n)
    }

    /// `FString`: length incl. terminator; positive = Latin-1, negative = UTF-16.
    pub fn fstring(&mut self) -> Result<String> {
        let len = self.i32()?;
        if len == 0 {
            return Ok(String::new());
        }
        if len > 0 {
            let raw = self.bytes(len as usize)?;
            let raw = raw.strip_suffix(&[0]).unwrap_or(raw);
            Ok(raw.iter().map(|&b| b as char).collect())
        } else {
            let n = len.unsigned_abs() as usize;
            let raw = self.bytes(n.checked_mul(2).ok_or(Error::Truncated)?)?;
            let units: Vec<u16> = raw.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            let units = units.strip_suffix(&[0]).unwrap_or(&units);
            Ok(String::from_utf16_lossy(units))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_strings() {
        let mut ansi = vec![4, 0, 0, 0];
        ansi.extend_from_slice(b"abc\0");
        assert_eq!(Reader::new(&ansi).fstring().unwrap(), "abc");

        let mut wide = (-3i32).to_le_bytes().to_vec();
        for u in "äb\0".encode_utf16() {
            wide.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(Reader::new(&wide).fstring().unwrap(), "äb");
    }

    #[test]
    fn truncated_reads_fail() {
        let mut r = Reader::new(&[1, 2]);
        assert!(matches!(r.u32(), Err(Error::Truncated)));
        let huge = 1_000_000i32.to_le_bytes();
        assert!(Reader::new(&huge).count(4).is_err());
        assert!(Reader::new(&huge).fstring().is_err());
    }
}
