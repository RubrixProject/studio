//! A project owns one canonical document. Generated files are confined to its
//! ignored cache. Never trust a path, including a reference inside a glTF.
use super::*;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

pub const CACHE: &str = ".studio-cache";
pub const MAX_DOCUMENT: u64 = 256 << 20;
pub fn digest(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}
pub fn hash_key(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn relative(name: &str) -> Result<()> {
    if name.is_empty() || name.len() > 512 {
        return Err("expected a short relative file name".into());
    }
    for part in name.split('/') {
        let stem = part.split('.').next().unwrap_or("").trim_end().to_ascii_uppercase();
        if part.is_empty()
            || part.ends_with(['.', ' '])
            || part.chars().any(|c| c.is_control() || r#"\:*?"<>|"#.contains(c))
            || matches!(stem.as_str(), "CON" | "PRN" | "NUL" | "AUX" | "CONIN$" | "CONOUT$")
            || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.chars().count() == 4)
        {
            return Err(format!("invalid project path {name:?}, use / and stay inside the project"));
        }
    }
    Ok(())
}
pub fn path(root: &Path, name: &str) -> Result<PathBuf> {
    relative(name)?;
    let mut at = root.to_owned();
    for piece in name.split('/') {
        at.push(piece);
        if let Ok(meta) = std::fs::symlink_metadata(&at) {
            if meta.is_symlink() {
                return Err(format!("links are not allowed in {name}"));
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(format!("reparse point in {name}"));
                }
            }
        }
    }
    Ok(at)
}
/// Lets only one Studio at a time work with a project. The file has no content, and it is free again when the program
/// ends, however that happens.
pub fn claim(root: &Path) -> Result<File> {
    cache_dir(root)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path(root, ".studio-cache/studio.lock")?)
        .map_err(|e| e.to_string())?;
    file.try_lock().map_err(|_| "this project is open in another window of Studio".to_string())?;
    Ok(file)
}
pub fn read(root: &Path, name: &str, limit: u64) -> Result<Vec<u8>> {
    let p = path(root, name)?;
    if !p.is_file() {
        return Err(format!("missing file {name}"));
    }
    let mut bytes = Vec::new();
    File::open(p)
        .and_then(|f| f.take(limit + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("reading {name}: {e}"))?;
    if bytes.len() as u64 > limit {
        return Err(format!("{name} exceeds {limit} bytes"));
    }
    Ok(bytes)
}
/// The first bytes of a file, at most so many.
pub(super) fn beginning(root: &Path, name: &str, most: u64) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let file = File::open(path(root, name)?);
    file.and_then(|f| f.take(most).read_to_end(&mut bytes)).map_err(|e| format!("reading {name}: {e}"))?;
    Ok(bytes)
}
pub fn cache_dir(root: &Path) -> Result<PathBuf> {
    let p = path(root, CACHE)?;
    std::fs::create_dir_all(&p).map_err(|e| format!("creating cache: {e}"))?;
    let ignore = p.join(".gitignore");
    if !ignore.exists() {
        match File::create_new(&ignore) {
            Ok(mut f) => f.write_all(b"*\n").map_err(|e| e.to_string())?,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(p)
}
pub fn lock(root: &Path) -> Result<File> {
    cache_dir(root)?;
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(path(root, ".studio-cache/write.lock")?)
        .map_err(|e| e.to_string())?;
    file.try_lock().map_err(|_| "another editor is saving, retry this edit".to_string())?;
    Ok(file)
}
pub fn write(root: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    static SERIAL: AtomicU64 = AtomicU64::new(0);
    let dst = path(root, name)?;
    let tmp = dst.with_file_name(format!(".writing-{}-{}", std::process::id(), SERIAL.fetch_add(1, Ordering::Relaxed)));
    let mut file = File::create_new(&tmp).map_err(|e| format!("creating {name}: {e}"))?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = result.and_then(|_| std::fs::rename(&tmp, &dst)) {
        let _ = std::fs::remove_file(tmp);
        return Err(format!("saving {name}: {e}"));
    }
    Ok(())
}
/// Adds to the end of a file, and returns when it is there even if the power fails.
pub fn append(root: &Path, name: &str, bytes: &[u8]) -> Result<()> {
    OpenOptions::new()
        .create(true)
        .append(true)
        .open(path(root, name)?)
        .and_then(|mut file| file.write_all(bytes).and_then(|_| file.sync_data()))
        .map_err(|e| format!("writing {name}: {e}"))
}
/// Deletes a file of the cache, if it is there. Nobody needs it, so nobody has to know if that fails.
pub fn remove(root: &Path, name: &str) {
    if name.starts_with(CACHE)
        && let Ok(file) = path(root, name)
    {
        let _ = std::fs::remove_file(file);
    }
}
/// Size and time of a file.
pub fn stamp(root: &Path, name: &str) -> Option<(u64, std::time::SystemTime)> {
    let meta = std::fs::metadata(path(root, name).ok()?).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}
pub fn canonical(project: &Project) -> Result<Vec<u8>> {
    let mut data = serde_json::to_vec_pretty(project).map_err(|e| e.to_string())?;
    data.push(b'\n');
    if data.len() as u64 > MAX_DOCUMENT {
        return Err("project exceeds 256 MiB".into());
    }
    Ok(data)
}
/// Imports a file from anywhere. It is copied into the project, but only if it can be read.
///
/// Returns the name of the file in the project, and what was imported.
pub fn import_from(root: &Path, file: &Path) -> Result<(String, Asset)> {
    let (source, new) = bring_in(root, file)?;
    let asset = model_asset(root, &source);
    if asset.is_err() {
        new.iter().for_each(|file| drop(std::fs::remove_file(file)));
        // The folders are empty now, if nobody else has put something there.
        let all = root.join("assets");
        for folder in new.iter().flat_map(|file| file.ancestors().skip(1).take_while(|folder| *folder != all)) {
            let _ = std::fs::remove_dir(folder);
        }
    }
    Ok((source, asset?))
}
/// Copies a file from anywhere into the project. Files that a glTF scene names come along. Nothing that is there already
/// is replaced: the same content is used again, and another one gets another name.
///
/// Returns the name of the file in the project, and the files that were not there before.
pub fn bring_in(root: &Path, file: &Path) -> Result<(String, Vec<PathBuf>)> {
    let short = |p: &Path| p.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let whole = file.canonicalize().map_err(|e| format!("{}: {e}", short(file)))?;
    if let Ok(inside) = whole.strip_prefix(root) {
        let name = inside.to_string_lossy().replace('\\', "/");
        relative(&name)?;
        return Ok((name, Vec::new()));
    }
    let name = short(&whole);
    relative(&name)?;
    let take = |path: &Path| -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|f| f.take(MAX_DOCUMENT + 1).read_to_end(&mut bytes))
            .map_err(|e| format!("{}: {e}", short(path)))?;
        if bytes.len() as u64 > MAX_DOCUMENT {
            return Err(format!("{} is larger than 256 MiB", short(path)));
        }
        Ok(bytes)
    };
    let first = take(&whole)?;
    let mut files = vec![(name.clone(), first)];
    if extension(&name) == "gltf" {
        let scene: Value = serde_json::from_slice(&files[0].1).map_err(|e| format!("{name}: {e}"))?;
        let from = whole.parent().unwrap_or(root);
        for part in ["buffers", "images"] {
            for uri in scene[part].as_array().into_iter().flatten().filter_map(|b| b["uri"].as_str()) {
                if uri.starts_with("data:") {
                    continue;
                }
                let other = plain(uri).ok_or_else(|| format!("{name} names a file in a way that is not allowed"))?;
                relative(&other)?;
                if files.iter().all(|(known, _)| *known != other) {
                    let bytes = take(&from.join(&other))?;
                    files.push((other, bytes));
                }
            }
        }
    }
    // Several files stay together in a folder of their own.
    let (stem, ending) = name.rsplit_once('.').unwrap_or((&name, ""));
    for n in 1..1000 {
        let tail = if n == 1 { String::new() } else { format!("-{n}") };
        let place = |file: &str| {
            if files.len() > 1 {
                format!("assets/{stem}{tail}/{file}")
            } else {
                format!("assets/{stem}{tail}.{ending}")
            }
        };
        let mut same = true;
        for (file, bytes) in &files {
            let there = path(root, &place(file))?;
            same &= !there.exists() || read(root, &place(file), MAX_DOCUMENT).is_ok_and(|old| old == *bytes);
        }
        if !same {
            continue;
        }
        let mut new = Vec::new();
        for (file, bytes) in &files {
            let there = path(root, &place(file))?;
            if !there.exists() {
                if let Some(folder) = there.parent() {
                    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
                }
                write(root, &place(file), bytes)?;
                new.push(there);
            }
        }
        return Ok((place(&name), new));
    }
    Err(format!("there are a thousand files like {name} already"))
}
/// The name of a file as it is meant in a glTF scene, where `%20` is a space.
fn plain(uri: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut rest = uri.strip_prefix("./").unwrap_or(uri).bytes();
    while let Some(b) = rest.next() {
        bytes.push(if b == b'%' {
            let digits = [rest.next()?, rest.next()?];
            u8::from_str_radix(std::str::from_utf8(&digits).ok()?, 16).ok()?
        } else {
            b
        });
    }
    String::from_utf8(bytes).ok()
}
pub fn model_asset(root: &Path, source: &str) -> Result<Asset> {
    let base = source.rsplit_once('/').map_or("", |(base, _)| base);
    let mut dependencies = BTreeMap::new();
    let mut size = 0u64;
    let mut get = |file: &str| -> Result<Vec<u8>> {
        let data = read(root, file, MAX_DOCUMENT.saturating_sub(size))?;
        size += data.len() as u64;
        dependencies.insert(file.to_owned(), digest(&data));
        Ok(data)
    };
    let original = get(source)?;
    let mut model = asset_cache::Model::default();
    let mut notes = Vec::new();
    let (mut width, mut height) = (0, 0);
    match extension(source).as_str() {
        "glb" | "gltf" => {
            let m = import::model_from(&original, &import::Settings::default(), &mut |p| {
                let mut file = p.to_string_lossy().replace('\\', "/");
                if !base.is_empty() {
                    file = format!("{base}/{file}");
                }
                get(&file).map_err(import::Error)
            })
            .map_err(|e| format!("{source}: {e}"))?;
            notes = m.notes;
            model.meshes = m.parts.into_iter().map(|p| (p.mesh, p.materials)).collect();
            model.materials = m.materials;
            model.textures = m.textures;
            if model.meshes.is_empty() {
                return Err(format!("{source} has no meshes"));
            }
        }
        "png" | "jpg" | "jpeg" => {
            let image = import::image(&original).map_err(|e| format!("{source}: {e}"))?;
            (width, height) = (image.width(), image.height());
            model
                .textures
                .push(compress::texture(image, assets::Meaning::Colour, 0., 2048).map_err(|e| e.to_string())?);
        }
        _ => return Err(format!("unsupported asset {source}, use glTF, GLB, PNG or JPEG")),
    }
    let triangles = model.meshes.iter().map(|(m, _)| u64::from(m.triangles(0))).sum();
    let data = model.pack()?;
    if data.len() as u64 > MAX_DOCUMENT {
        return Err("cooked asset exceeds size limit".into());
    }
    let hash = digest(&data);
    cache_dir(root)?;
    write(root, &format!("{CACHE}/{hash}.asset"), &data)?;
    Ok(Asset {
        source: source.into(),
        hash,
        dependencies,
        bytes: size,
        triangles,
        textures: model.textures.len() as u32,
        width,
        height,
        notes,
    })
}
pub fn extension(s: &str) -> String {
    s.rsplit_once('.').map_or(String::new(), |(_, e)| e.to_ascii_lowercase())
}
pub fn sources(root: &Path, a: &Asset) -> Result<()> {
    for (name, expected) in &a.dependencies {
        let bytes = read(root, name, MAX_DOCUMENT)?;
        if digest(&bytes) != *expected {
            return Err(format!("{name} changed, reimport {}", a.source));
        }
    }
    Ok(())
}
/// Is there a file with the result of this import? Says nothing about what is in it.
pub fn is_cached(root: &Path, a: &Asset) -> bool {
    hash_key(&a.hash) && path(root, &format!("{CACHE}/{}.asset", a.hash)).is_ok_and(|p| p.is_file())
}
pub fn cached(root: &Path, a: &Asset) -> Result<Vec<u8>> {
    if !hash_key(&a.hash) {
        return Err("invalid asset key".into());
    }
    let data = read(root, &format!("{CACHE}/{}.asset", a.hash), MAX_DOCUMENT)
        .map_err(|_| format!("missing cache, reimport {}", a.source))?;
    if digest(&data) != a.hash {
        return Err(format!("damaged cache, reimport {}", a.source));
    }
    Ok(data)
}

pub fn check_game(root: &Path, file: &str) -> Result<()> {
    use game_interface::description::{Description, find};
    relative(file)?;
    if extension(file) != "wasm" {
        return Err("select a .wasm file in the project".into());
    }
    let bytes = read(root, file, 32 << 20)?;
    find(&bytes).and_then(Description::parse).map_err(|why| format!("{file}: {why}"))?;
    Ok(())
}
