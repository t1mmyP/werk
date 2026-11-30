//! Editor thumbnails embedded in the package (`FObjectThumbnail`).
//!
//! The table at `ThumbnailTableOffset` lists one entry per object:
//! `{ ObjectClassName: FString, ObjectPath: FString, FileOffset: i32 }`.
//! At `FileOffset`: `Width: i32, Height: i32, Data: TArray<u8>`, where the data
//! is a PNG, or a JPEG when the height is stored negative.

use serde::Serialize;

use crate::reader::Reader;
use crate::Result;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    Png,
    Jpeg,
}

impl ImageFormat {
    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Thumbnail {
    /// Class and path (below the package) of the object it shows.
    pub object_class: String,
    pub object_path: String,
    pub width: u32,
    pub height: u32,
    pub format: ImageFormat,
    pub data: Vec<u8>,
}

/// Reads all non-empty thumbnails of the package (usually one, for the asset).
pub(crate) fn read(data: &[u8], table_offset: i32) -> Result<Vec<Thumbnail>> {
    if table_offset <= 0 {
        return Ok(Vec::new());
    }
    let mut r = Reader::at(data, table_offset as i64)?;
    let n = r.count(12)?;
    let mut entries = Vec::with_capacity(n);
    for _ in 0..n {
        let class = r.fstring()?;
        let path = r.fstring()?;
        let offset = r.i32()?;
        entries.push((class, path, offset));
    }
    let mut out = Vec::new();
    for (object_class, object_path, offset) in entries {
        let mut r = Reader::at(data, offset as i64)?;
        let width = r.i32()?;
        let height = r.i32()?;
        let len = r.count(1)?;
        let bytes = r.bytes(len)?;
        if width <= 0 || height == 0 || bytes.is_empty() {
            continue; // placeholder entry without an image
        }
        let format = if height < 0 { ImageFormat::Jpeg } else { ImageFormat::Png };
        // Trust the bytes over the flag: they are what the UI will decode.
        let format = sniff(bytes).unwrap_or(format);
        out.push(Thumbnail {
            object_class,
            object_path,
            width: width as u32,
            height: height.unsigned_abs(),
            format,
            data: bytes.to_vec(),
        });
    }
    Ok(out)
}

fn sniff(bytes: &[u8]) -> Option<ImageFormat> {
    if bytes.starts_with(b"\x89PNG") {
        Some(ImageFormat::Png)
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        Some(ImageFormat::Jpeg)
    } else {
        None
    }
}
