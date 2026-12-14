//! The picture of an asset.
//!
//! - A **custom** picture is a PNG or JPEG the user chose (and cropped) for the
//!   asset. It is stored next to the manifests as
//!   `.werk/assets/thumbnails/<id>-<time>.png` and committed with them; the manifest's
//!   `thumbnail` names it.
//! - The manifest's `thumbnail` may also name any project file: an image or an
//!   Unreal package (its editor thumbnail).
//! - Otherwise the picture is found in the asset's files, in this order:
//!   1. **Unreal:** the editor thumbnail of a member package (meshes and
//!      Blueprints before materials, textures last); without one, the
//!      thumbnail of the package the members use most (a level shows its most
//!      used mesh).
//!   2. **Unity:** the editor keeps no previews on disk, so the picture is the
//!      main texture (`_BaseMap`, `_MainTex`, …) of the material the asset's
//!      scenes, prefabs and models use most, following prefabs and model
//!      material remaps a few levels deep.
//!   3. The asset's own images, color maps before normal or mask maps.
//!
//! Images are made smaller ([`MAX_SIDE`]) and cached in memory by file size
//! and modification time.

use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine as _;
use image::DynamicImage;
use werk_git::{MemberSet, Repo};
use werk_project::assets as manifest;
use werk_unity::{GuidIndex, Location};

use crate::deps::{cached, is_package, read_refs, Cache, Mounts, LFS_POINTER};
use crate::{find, other, root, Result};

/// Longest side of a picture made from an image or texture.
pub const MAX_SIDE: u32 = 512;
/// Longest side of an image handed to the crop editor.
pub const EDIT_SIDE: u32 = 2048;
/// Folder (inside the manifest folder) of the custom pictures.
pub const CUSTOM_DIR: &str = "thumbnails";
/// Largest custom picture that is accepted.
const MAX_UPLOAD: usize = 8 * 1024 * 1024;
/// Package headers (with the thumbnail table) practically always fit in here.
const HEADER_BYTES: u64 = 16 * 1024 * 1024;

/// An encoded picture and the file it was made from.
#[derive(Debug, Clone)]
pub struct Picture {
    pub mime: &'static str,
    pub bytes: Arc<Vec<u8>>,
    /// Repo-relative file the picture shows (or was taken from).
    pub source: Option<String>,
}

impl Picture {
    pub fn data_url(&self) -> String {
        format!("data:{};base64,{}", self.mime, base64::engine::general_purpose::STANDARD.encode(self.bytes.as_slice()))
    }

    fn with_source(mut self, source: &str) -> Picture {
        self.source = Some(source.to_string());
        self
    }
}

// ---- custom pictures --------------------------------------------------------

/// Repo-relative folder of the custom pictures.
pub fn custom_dir_rel() -> String {
    format!("{}/{CUSTOM_DIR}", manifest::assets_dir_rel())
}

/// Whether `path` is a custom picture (managed by werk., removed with the asset).
pub fn is_custom(path: &str) -> bool {
    path.strip_prefix(&custom_dir_rel()).is_some_and(|rest| rest.starts_with('/'))
}

/// Where a new custom picture of asset `id` is stored. The name changes with
/// every picture (`<id>-<time>.png`), so a replaced one is seen as changed
/// everywhere it is shown.
pub fn custom_path(id: &str, ext: &str) -> String {
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format!("{}/{id}-{}.{ext}", custom_dir_rel(), base36(secs))
}

fn base36(mut n: u64) -> String {
    let mut out = Vec::new();
    loop {
        out.push(b"0123456789abcdefghijklmnopqrstuvwxyz"[(n % 36) as usize]);
        n /= 36;
        if n == 0 {
            break;
        }
    }
    out.reverse();
    String::from_utf8(out).unwrap()
}

/// A custom picture sent by the UI (a `data:` URL or plain base64) as file
/// extension and bytes. Only PNG and JPEG are taken.
pub fn decode_upload(data: &str) -> Result<(&'static str, Vec<u8>)> {
    let b64 = match data.split_once(',') {
        Some((head, rest)) if head.starts_with("data:") => rest,
        _ => data,
    };
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64.trim())
        .map_err(|e| crate::Error::Other(format!("the picture could not be read: {e}")))?;
    if bytes.len() > MAX_UPLOAD {
        return other("the picture is too large (at most 8 MB)");
    }
    match sniff(&bytes) {
        Some("image/png") => Ok(("png", bytes)),
        Some("image/jpeg") => Ok(("jpg", bytes)),
        _ => other("the picture must be a PNG or JPEG image"),
    }
}

fn sniff(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG") {
        Some("image/png")
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        Some("image/jpeg")
    } else {
        None
    }
}

// ---- the asset's picture ----------------------------------------------------

/// The picture of asset `id`: the one its manifest names, else one found in its files.
pub fn asset_picture(repo: &Repo, id: &str) -> Result<Option<Picture>> {
    let entry = find(repo, id)?;
    let root = root(repo);
    if let Some(path) = entry.manifest.thumbnail.as_deref() {
        if let Some(p) = file_picture(&root, path) {
            return Ok(Some(p));
        }
    }
    auto_picture(repo, &entry.manifest.members)
}

/// The picture found in the files that `members` cover (see the module docs).
pub fn auto_picture(repo: &Repo, members: &[String]) -> Result<Option<Picture>> {
    let members: Vec<String> = members.iter().map(|m| manifest::normalize_member(m)).filter(|m| !m.is_empty()).collect();
    if members.is_empty() {
        return Ok(None);
    }
    let root = root(repo);
    let files: Vec<String> = repo
        .member_paths_working(&MemberSet::new(&members))?
        .into_keys()
        .filter(|p| !werk_unity::is_meta(p))
        .collect();
    Ok(unreal_members(&root, &files)
        .or_else(|| unreal_references(&root, &files))
        .or_else(|| unity_picture(&root, &files))
        .or_else(|| own_images(&root, &files)))
}

/// The picture of one project file: an image (made smaller) or an Unreal
/// package's editor thumbnail. Custom pictures are returned as they are.
pub fn file_picture(root: &Path, path: &str) -> Option<Picture> {
    if path.split('/').any(|s| s == "..") {
        return None;
    }
    let full = root.join(path);
    if is_custom(path) {
        let bytes = std::fs::read(&full).ok()?;
        let mime = sniff(&bytes)?;
        return Some(Picture { mime, bytes: Arc::new(bytes), source: Some(path.to_string()) });
    }
    if is_package(path) {
        return package_thumbnail(&full).map(|t| t.picture.clone().with_source(path));
    }
    if is_image(path) {
        return image_picture(&full, false).map(|p| p.with_source(path));
    }
    None
}

// ---- Unreal -----------------------------------------------------------------

struct PackageThumb {
    class: String,
    picture: Picture,
}

/// Which editor thumbnails say most about an asset (lower is better).
fn class_rank(class: &str) -> u8 {
    match class {
        "SkeletalMesh" | "StaticMesh" | "GeometryCollection" => 0,
        "Blueprint" | "World" | "NiagaraSystem" | "ParticleSystem" | "LevelSequence" => 1,
        "Material" | "MaterialInstanceConstant" | "MaterialFunction" => 2,
        c if c.starts_with("Texture") => 4,
        _ => 3,
    }
}

/// The editor thumbnail of a package (the main asset's, as Unreal writes it).
fn package_thumbnail(full: &Path) -> Option<Arc<PackageThumb>> {
    static CACHE: OnceLock<Cache<Option<Arc<PackageThumb>>>> = OnceLock::new();
    let found = cached(CACHE.get_or_init(Default::default), full, |full, len| {
        let mut head = Vec::new();
        std::fs::File::open(full)
            .and_then(|f| f.take(HEADER_BYTES).read_to_end(&mut head))
            .map_err(|e| e.to_string())?;
        if head.starts_with(LFS_POINTER) {
            return Ok(None);
        }
        let thumbs = match werk_uasset::thumbnails(&head) {
            Ok(t) => t,
            Err(_) if len > HEADER_BYTES => werk_uasset::thumbnails(&std::fs::read(full).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?,
            Err(e) => return Err(e.to_string()),
        };
        // The package's own asset is named like the file.
        let stem = full.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        let best = thumbs.iter().position(|t| t.object_path == stem).unwrap_or(0);
        Ok(thumbs.into_iter().nth(best).map(|t| {
            Arc::new(PackageThumb {
                class: t.object_class,
                picture: Picture { mime: t.format.mime(), bytes: Arc::new(t.data), source: None },
            })
        }))
    });
    found.ok().and_then(|t| (*t).clone())
}

/// At most this many packages are read to find a thumbnail.
const MAX_PACKAGES: usize = 300;

/// The best editor thumbnail among the asset's own packages.
fn unreal_members(root: &Path, files: &[String]) -> Option<Picture> {
    let mut best: Option<(u8, &String, Arc<PackageThumb>)> = None;
    for path in files.iter().filter(|p| is_package(p)).take(MAX_PACKAGES) {
        let Some(t) = package_thumbnail(&root.join(path)) else { continue };
        let rank = class_rank(&t.class);
        if best.as_ref().is_none_or(|(r, _, _)| rank < *r) {
            best = Some((rank, path, t));
            if rank == 0 {
                break;
            }
        }
    }
    best.map(|(_, path, t)| t.picture.clone().with_source(path))
}

/// The thumbnail of the project package the asset's packages use most (for a
/// level without a thumbnail: its most used mesh or Blueprint).
fn unreal_references(root: &Path, files: &[String]) -> Option<Picture> {
    let packages: Vec<&String> = files.iter().filter(|p| is_package(p)).take(MAX_PACKAGES).collect();
    if packages.is_empty() {
        return None;
    }
    let mounts = Mounts::find(root);
    let mut used: HashMap<String, usize> = HashMap::new();
    for path in &packages {
        let Ok(refs) = read_refs(&root.join(path)) else { continue };
        for package in &refs.hard {
            if let Ok(file) = mounts.resolve(root, package) {
                if !files.contains(&file) {
                    *used.entry(file).or_default() += 1;
                }
            }
        }
    }
    let mut used: Vec<(String, usize)> = used.into_iter().collect();
    used.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let mut best: Option<(u8, String, Arc<PackageThumb>)> = None;
    for (path, _) in used.into_iter().take(60) {
        let Some(t) = package_thumbnail(&root.join(&path)) else { continue };
        let rank = class_rank(&t.class);
        if best.as_ref().is_none_or(|(r, _, _)| rank < *r) {
            best = Some((rank, path, t));
            if rank == 0 {
                break;
            }
        }
    }
    best.map(|(_, path, t)| t.picture.clone().with_source(&path))
}

// ---- Unity ------------------------------------------------------------------

/// The GUID index of the Unity projects below `root`, built at most every 30 seconds.
fn unity_index(root: &Path) -> Arc<GuidIndex> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, (Instant, Arc<GuidIndex>)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some((at, index)) = cache.lock().unwrap().get(root) {
        if at.elapsed() < Duration::from_secs(30) {
            return index.clone();
        }
    }
    let index = Arc::new(GuidIndex::build(root, &werk_unity::find_projects(root, 3)));
    cache.lock().unwrap().insert(root.to_path_buf(), (Instant::now(), index.clone()));
    index
}

const MODEL_EXTS: &[&str] = &["fbx", "obj", "blend", "dae", "max", "ma", "mb", "3ds", "dxf", "gltf", "glb"];

/// Texture properties that hold a material's color.
fn is_main_texture(prop: &str) -> bool {
    let p = prop.to_ascii_lowercase();
    ["basemap", "maintex", "basecolor", "base_color", "albedo", "diffuse", "colormap", "maintexture", "basetexture"]
        .iter()
        .any(|k| p.contains(k))
}

/// Texture properties that never look like the thing (normals, masks, …).
fn is_data_texture(prop: &str) -> bool {
    let p = prop.to_ascii_lowercase();
    ["normal", "bump", "mask", "metallic", "occlusion", "parallax", "height", "detail", "spec", "rough", "gloss", "lightmap", "noise"]
        .iter()
        .any(|k| p.contains(k))
}

/// How often each GUID appears in a Unity text asset (`guid: …`).
fn guid_counts(full: &Path) -> Option<Arc<HashMap<String, usize>>> {
    static CACHE: OnceLock<Cache<HashMap<String, usize>>> = OnceLock::new();
    cached(CACHE.get_or_init(Default::default), full, |full, _| {
        let bytes = std::fs::read(full).map_err(|e| e.to_string())?;
        if bytes.starts_with(LFS_POINTER) || !werk_unity::is_text(&bytes) {
            return Err("not a text asset".into());
        }
        let mut out: HashMap<String, usize> = HashMap::new();
        for r in werk_unity::references(&String::from_utf8_lossy(&bytes)) {
            out.insert(r.guid, 0);
        }
        // `references` lists each GUID once; count how often each is used.
        let text = String::from_utf8_lossy(&bytes);
        for (at, _) in text.match_indices("guid: ") {
            if let Some(g) = text.get(at + 6..at + 38) {
                if let Some(n) = out.get_mut(g) {
                    *n += 1;
                }
            }
        }
        for n in out.values_mut() {
            *n = (*n).max(1);
        }
        Ok(out)
    })
    .ok()
}

/// The textures of a material: (property, GUID), from `m_TexEnvs`.
fn material_textures(full: &Path) -> Option<Arc<Vec<(String, String)>>> {
    static CACHE: OnceLock<Cache<Vec<(String, String)>>> = OnceLock::new();
    cached(CACHE.get_or_init(Default::default), full, |full, _| {
        let text = std::fs::read_to_string(full).map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        let mut prop = String::new();
        for line in text.lines() {
            let t = line.trim();
            if let Some(name) = t.strip_prefix("- ").and_then(|n| n.strip_suffix(':')) {
                prop = name.trim().to_string();
            } else if t.starts_with("m_Texture:") {
                if let Some(at) = t.find("guid: ") {
                    let guid = t[at + 6..].chars().take_while(|c| c.is_ascii_hexdigit()).collect::<String>();
                    if guid.len() == 32 && !guid.bytes().all(|b| b == b'0') {
                        out.push((prop.clone(), guid.to_ascii_lowercase()));
                    }
                }
            }
        }
        Ok(out)
    })
    .ok()
}

/// The main texture of the material the asset uses most (see the module docs).
fn unity_picture(root: &Path, files: &[String]) -> Option<Picture> {
    let starts: Vec<&String> = files.iter().filter(|p| matches!(ext(p).as_str(), "unity" | "prefab" | "mat") || is_model(p)).collect();
    if starts.is_empty() {
        return None;
    }
    let index = unity_index(root);
    if index.is_empty() {
        return None;
    }
    let project_file = |guid: &str| match index.get(guid) {
        Some(Location::Project(p)) => Some(p.clone()),
        _ => None,
    };

    // Walk scenes → prefabs → materials, weighing each file by how often it is used.
    let mut level: HashMap<String, f64> = HashMap::new();
    for p in starts {
        let key = if is_model(p) { format!("{p}.meta") } else { p.clone() };
        *level.entry(key).or_default() += 1.0;
    }
    let mut seen: HashSet<String> = HashSet::new();
    let mut main: HashMap<String, f64> = HashMap::new();
    let mut other_tex: HashMap<String, f64> = HashMap::new();
    let mut sprites: HashMap<String, f64> = HashMap::new();
    let mut read = 0;
    for _depth in 0..5 {
        let mut next: HashMap<String, f64> = HashMap::new();
        for (path, weight) in level {
            if !seen.insert(path.clone()) || read >= 500 {
                continue;
            }
            read += 1;
            let full = root.join(&path);
            if ext(&path) == "mat" {
                for (prop, guid) in material_textures(&full).iter().flat_map(|t| t.iter()) {
                    let Some(tex) = project_file(guid).filter(|t| is_image(t)) else { continue };
                    if is_main_texture(prop) {
                        *main.entry(tex).or_default() += weight;
                    } else if !is_data_texture(prop) {
                        *other_tex.entry(tex).or_default() += weight;
                    }
                }
                continue;
            }
            let Some(counts) = guid_counts(&full) else { continue };
            for (guid, n) in counts.iter() {
                if werk_unity::is_builtin(guid) {
                    continue;
                }
                let Some(target) = project_file(guid) else { continue };
                let w = weight * *n as f64;
                match ext(&target).as_str() {
                    "mat" | "prefab" => *next.entry(target).or_default() += w,
                    _ if is_model(&target) => *next.entry(format!("{target}.meta")).or_default() += w,
                    _ if is_image(&target) => *sprites.entry(target).or_default() += w,
                    _ => {}
                }
            }
        }
        if next.is_empty() {
            break;
        }
        level = next;
    }

    // Most used first; among equally used ones the bigger texture (it covers
    // the larger surface, as a rule). Other images by name first: they are
    // often a model's normal or mask maps.
    let size = |p: &str| std::fs::metadata(root.join(p)).map(|m| m.len()).unwrap_or(0);
    // Material textures are opaque (their alpha is smoothness or a mask).
    for (candidates, opaque, by_name) in [(main, true, false), (other_tex, true, false), (sprites, false, true)] {
        let mut list: Vec<(String, f64, u64)> = candidates.into_iter().map(|(p, w)| { let s = size(&p); (p, w, s) }).collect();
        list.sort_by(|a, b| {
            let names = name_rank(&a.0).cmp(&name_rank(&b.0));
            let weights = b.1.total_cmp(&a.1);
            let (first, second) = if by_name { (names, weights) } else { (weights, names) };
            first.then(second).then(b.2.cmp(&a.2)).then_with(|| a.0.cmp(&b.0))
        });
        for (path, _, _) in list.into_iter().take(6) {
            if let Some(p) = image_picture(&root.join(&path), opaque) {
                return Some(p.with_source(&path));
            }
        }
    }
    None
}

fn is_model(path: &str) -> bool {
    MODEL_EXTS.contains(&ext(path).as_str())
}

// ---- images -----------------------------------------------------------------

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif", "bmp", "tga", "tif", "tiff", "psd"];

fn ext(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

pub fn is_image(path: &str) -> bool {
    IMAGE_EXTS.contains(&ext(path).as_str())
}

/// Color maps first, then other images, normal/mask/… maps last (lower is better).
fn name_rank(path: &str) -> u8 {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    let stem = name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&name);
    let color = ["albedo", "basecolor", "base_color", "diffuse", "color", "preview", "thumb", "icon"];
    let color_suffix = ["_d", "_bc", "_c", "_a", "_col"];
    let data = [
        "normal", "_nrm", "_nor", "mask", "rough", "metal", "_ao", "occlusion", "height", "_orm", "_mra", "_rma", "bump",
        "spec", "gloss", "emiss", "opacity", "disp", "_mr", "lightmap", "noise",
    ];
    let data_suffix = ["_n", "_h", "_m", "_r", "_e", "_s", "_o"];
    if data.iter().any(|k| stem.contains(k)) || data_suffix.iter().any(|s| stem.ends_with(s)) {
        2
    } else if color.iter().any(|k| stem.contains(k)) || color_suffix.iter().any(|s| stem.ends_with(s)) {
        0
    } else {
        1
    }
}

/// The asset's own images, best named first.
fn own_images(root: &Path, files: &[String]) -> Option<Picture> {
    let mut images: Vec<&String> = files.iter().filter(|p| is_image(p)).collect();
    images.sort_by_key(|p| name_rank(p));
    images.into_iter().take(8).find_map(|p| image_picture(&root.join(p), false).map(|pic| pic.with_source(p)))
}

/// An image file made smaller and encoded for the UI; `opaque` drops its alpha.
fn image_picture(full: &Path, opaque: bool) -> Option<Picture> {
    static CACHE: OnceLock<Cache<Picture>> = OnceLock::new();
    static OPAQUE: OnceLock<Cache<Picture>> = OnceLock::new();
    let cache = if opaque { &OPAQUE } else { &CACHE };
    cached(cache.get_or_init(Default::default), full, |full, _| {
        let img = load_image(full)?;
        let img = if img.width() > MAX_SIDE || img.height() > MAX_SIDE { img.thumbnail(MAX_SIDE, MAX_SIDE) } else { img };
        encode(&img, opaque)
    })
    .ok()
    .map(|p| (*p).clone())
}

/// Decodes an image file (PNG, JPEG, TGA, PSD, …).
fn load_image(full: &Path) -> std::result::Result<DynamicImage, String> {
    let bytes = std::fs::read(full).map_err(|e| e.to_string())?;
    if bytes.starts_with(LFS_POINTER) {
        return Err("stored in Git LFS and not downloaded".into());
    }
    let e = ext(&full.to_string_lossy());
    if e == "psd" || bytes.starts_with(b"8BPS") {
        return psd::decode(&bytes);
    }
    let format = image::guess_format(&bytes).ok().or_else(|| image::ImageFormat::from_extension(&e));
    let reader = match format {
        Some(f) => image::ImageReader::with_format(Cursor::new(&bytes), f),
        None => return Err("unknown image format".into()),
    };
    reader.decode().map_err(|e| e.to_string())
}

/// JPEG for opaque pictures (much smaller), PNG when transparency matters.
fn encode(img: &DynamicImage, opaque: bool) -> std::result::Result<Picture, String> {
    let transparent = !opaque && img.color().has_alpha() && img.to_rgba8().pixels().any(|p| p.0[3] < 250);
    let mut out = Vec::new();
    if transparent {
        img.to_rgba8().write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok(Picture { mime: "image/png", bytes: Arc::new(out), source: None })
    } else {
        let rgb = img.to_rgb8();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(&rgb).map_err(|e| e.to_string())?;
        Ok(Picture { mime: "image/jpeg", bytes: Arc::new(out), source: None })
    }
}

/// A PNG of the image for the crop editor: an image file (any supported
/// format) or an Unreal package's thumbnail, at most [`EDIT_SIDE`] wide.
pub fn editable_image(full: &Path) -> Result<Picture> {
    let name = full.to_string_lossy();
    if is_package(&name) {
        return package_thumbnail(full)
            .map(|t| t.picture.clone())
            .ok_or_else(|| crate::Error::Other("this package has no editor thumbnail".into()));
    }
    let img = load_image(full).map_err(|e| crate::Error::Other(format!("the image could not be read: {e}")))?;
    editable(img)
}

/// RGBA pixels (from the clipboard) as a PNG for the crop editor.
pub fn editable_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Result<Picture> {
    let img = image::RgbaImage::from_raw(width, height, rgba).ok_or_else(|| crate::Error::Other("the picture is damaged".into()))?;
    editable(DynamicImage::ImageRgba8(img))
}

fn editable(img: DynamicImage) -> Result<Picture> {
    let img = if img.width() > EDIT_SIDE || img.height() > EDIT_SIDE { img.thumbnail(EDIT_SIDE, EDIT_SIDE) } else { img };
    let mut out = Vec::new();
    img.to_rgba8()
        .write_to(&mut Cursor::new(&mut out), image::ImageFormat::Png)
        .map_err(|e| crate::Error::Other(e.to_string()))?;
    Ok(Picture { mime: "image/png", bytes: Arc::new(out), source: None })
}

/// The merged image of a Photoshop file (8 bit RGB or grayscale, raw or RLE),
/// which Photoshop stores at the end ("maximize compatibility").
mod psd {
    use image::{DynamicImage, RgbaImage};

    struct R<'a> {
        b: &'a [u8],
        at: usize,
    }

    impl R<'_> {
        fn take(&mut self, n: usize) -> Result<&[u8], String> {
            let end = self.at.checked_add(n).filter(|&e| e <= self.b.len()).ok_or("damaged PSD file")?;
            let s = &self.b[self.at..end];
            self.at = end;
            Ok(s)
        }
        fn u16(&mut self) -> Result<u16, String> {
            Ok(u16::from_be_bytes(self.take(2)?.try_into().unwrap()))
        }
        fn u32(&mut self) -> Result<u32, String> {
            Ok(u32::from_be_bytes(self.take(4)?.try_into().unwrap()))
        }
        fn skip_block(&mut self) -> Result<(), String> {
            let n = self.u32()? as usize;
            self.take(n).map(|_| ())
        }
    }

    pub fn decode(bytes: &[u8]) -> Result<DynamicImage, String> {
        let mut r = R { b: bytes, at: 0 };
        if r.take(4)? != b"8BPS" || r.u16()? != 1 {
            return Err("not a PSD file (or a large-document PSB)".into());
        }
        r.take(6)?;
        let channels = r.u16()? as usize;
        let height = r.u32()? as usize;
        let width = r.u32()? as usize;
        let depth = r.u16()?;
        let mode = r.u16()?;
        if depth != 8 || !(mode == 1 || mode == 3) || width == 0 || height == 0 || width * height > 64 << 20 {
            return Err("only 8 bit RGB and grayscale PSD files are supported".into());
        }
        r.skip_block()?; // color mode data
        r.skip_block()?; // image resources
        r.skip_block()?; // layers and masks
        let compression = r.u16()?;
        let used = if mode == 3 { channels.min(4) } else { channels.min(2) };
        let plane = width * height;
        let mut planes = vec![0u8; plane * used];
        match compression {
            0 => {
                for c in 0..used {
                    planes[c * plane..(c + 1) * plane].copy_from_slice(r.take(plane)?);
                }
            }
            1 => {
                let mut counts = Vec::with_capacity(channels * height);
                for _ in 0..channels * height {
                    counts.push(r.u16()? as usize);
                }
                for c in 0..used {
                    for y in 0..height {
                        let row = r.take(counts[c * height + y])?;
                        let out = &mut planes[c * plane + y * width..c * plane + (y + 1) * width];
                        unpack_bits(row, out)?;
                    }
                }
            }
            _ => return Err("compressed PSD image data is not supported".into()),
        }
        let mut rgba = vec![255u8; plane * 4];
        for i in 0..plane {
            let (rr, g, b, a) = if mode == 3 {
                let a = if used > 3 { planes[3 * plane + i] } else { 255 };
                (planes[i], planes[plane + i], planes[2 * plane + i], a)
            } else {
                let a = if used > 1 { planes[plane + i] } else { 255 };
                (planes[i], planes[i], planes[i], a)
            };
            rgba[i * 4..i * 4 + 4].copy_from_slice(&[rr, g, b, a]);
        }
        RgbaImage::from_raw(width as u32, height as u32, rgba).map(DynamicImage::ImageRgba8).ok_or_else(|| "damaged PSD file".into())
    }

    /// PackBits, as used by PSD rows.
    fn unpack_bits(mut src: &[u8], out: &mut [u8]) -> Result<(), String> {
        let mut at = 0;
        while at < out.len() && !src.is_empty() {
            let n = src[0] as i8;
            src = &src[1..];
            if n >= 0 {
                let len = n as usize + 1;
                if src.len() < len || at + len > out.len() {
                    return Err("damaged PSD file".into());
                }
                out[at..at + len].copy_from_slice(&src[..len]);
                src = &src[len..];
                at += len;
            } else if n != -128 {
                let len = (1 - n as isize) as usize;
                let Some(&v) = src.first() else { return Err("damaged PSD file".into()) };
                src = &src[1..];
                if at + len > out.len() {
                    return Err("damaged PSD file".into());
                }
                out[at..at + len].fill(v);
                at += len;
            }
        }
        Ok(())
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn packbits() {
            let mut out = [0u8; 6];
            super::unpack_bits(&[2, 1, 2, 3, 0xFE, 9], &mut out).unwrap();
            assert_eq!(out, [1, 2, 3, 9, 9, 9]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_color_maps_first() {
        assert_eq!(name_rank("T/Hull_BaseColor.png"), 0);
        assert_eq!(name_rank("T/Hull_D.tga"), 0);
        assert_eq!(name_rank("T/Hull_Normal.png"), 2);
        assert_eq!(name_rank("T/Hull_N.png"), 2);
        assert_eq!(name_rank("T/Hull.png"), 1);
    }

    #[test]
    fn texture_properties() {
        assert!(is_main_texture("_BaseMap") && is_main_texture("_MainTex") && is_main_texture("_BaseColorMap"));
        assert!(!is_main_texture("_BumpMap") && is_data_texture("_BumpMap") && is_data_texture("_MetallicGlossMap"));
    }

    #[test]
    fn custom_paths() {
        let p = custom_path("01ABC", "png");
        assert!(p.starts_with(".werk/assets/thumbnails/01ABC-") && p.ends_with(".png"), "{p}");
        assert_eq!(base36(0), "0");
        assert_eq!(base36(36 * 36 + 35), "10z");
        assert!(is_custom(".werk/assets/thumbnails/01ABC.png"));
        assert!(!is_custom(".werk/assets/thumbnailsX/a.png") && !is_custom("Content/a.png"));
    }

    #[test]
    fn uploads_png_only() {
        let png = base64::engine::general_purpose::STANDARD.encode(b"\x89PNG\r\n\x1a\n....");
        assert_eq!(decode_upload(&format!("data:image/png;base64,{png}")).unwrap().0, "png");
        assert!(decode_upload("data:image/gif;base64,R0lGODlh").is_err());
    }
}
