//! Build, exercise and sign an immutable snapshot. The project never chooses
//! a key, a destination outside its cache, or a program to execute.
use crate::runtime;
use authoring::{Editor, Id, Result, storage};
use package_format::{Blob, CURRENT, Game, Release, hash};
use ring::{
    rand,
    signature::{Ed25519KeyPair, KeyPair},
};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs::{self, File},
    io::{Cursor, Read, Write},
    path::PathBuf,
};

#[derive(Clone, Default, Deserialize, JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Options {
    pub slug: Option<String>,
    pub title: Option<String>,
    pub version: Option<u32>,
    pub creator: Option<String>,
    pub description: String,
    pub camera: Option<Id>,
    pub folder: bool,
}

pub fn slug(title: &str) -> String {
    let words: String =
        title.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).take(64).collect();
    words.split('-').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-")
}

fn key() -> Result<Ed25519KeyPair> {
    let dir = if let Some(custom) = std::env::var_os("RUBRIX_SIGNING_DIR") {
        PathBuf::from(custom)
    } else {
        PathBuf::from(
            std::env::var_os("LOCALAPPDATA").or_else(|| std::env::var_os("HOME")).ok_or("No creator profile")?,
        )
        .join("Rubrix/Creator")
    };
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create creator profile: {e}"))?;
    let path = dir.join("signing.pk8");
    if !path.exists() {
        let new =
            Ed25519KeyPair::generate_pkcs8(&rand::SystemRandom::new()).map_err(|_| "Could not create a signing key")?;
        let mut open = File::options();
        open.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            open.mode(0o600);
        }
        open.open(&path)
            .and_then(|mut f| {
                f.write_all(new.as_ref())?;
                f.sync_all()
            })
            .map_err(|e| format!("Saving creator key: {e}"))?;
    }
    let mut der = vec![];
    File::open(path)
        .and_then(|f| f.take(512).read_to_end(&mut der))
        .map_err(|e| format!("Reading creator key: {e}"))?;
    Ed25519KeyPair::from_pkcs8(&der).map_err(|_| "Signing key damaged. Restore your private backup.".into())
}
fn cover(png: Vec<u8>) -> Result<Vec<u8>> {
    let mut decoder = png::Decoder::new(Cursor::new(png)).read_info().map_err(|e| e.to_string())?;
    let mut bytes = vec![0; 960 * 540 * 4];
    let info = decoder.next_frame(&mut bytes).map_err(|e| e.to_string())?;
    if (info.width, info.height) != (960, 540) || info.bit_depth != png::BitDepth::Eight {
        return Err("Invalid cover dimensions".into());
    }
    match info.color_type {
        png::ColorType::Rgb => Ok(bytes[..info.buffer_size()].to_vec()),
        png::ColorType::Rgba => Ok(bytes.as_chunks::<4>().0.iter().flat_map(|p| p[..3].iter().copied()).collect()),
        _ => Err("Expected RGB artwork".into()),
    }
}
pub fn make(editor: &Editor, scene: Id, opts: Options) -> Result<Value> {
    let build = editor.build(scene)?;
    let argument = runtime::argument(&build);
    let mut module = Vec::new();
    File::open(runtime::module(editor.root(), &build)?)
        .and_then(|f| f.take((32 << 20) + 1).read_to_end(&mut module))
        .map_err(|e| format!("Reading portable game: {e}"))?;
    Game::check_kind(0, &module)?;
    if module.len() > 32 << 20 {
        return Err("Game module exceeds 32 MiB.".into());
    }
    if [br"\Users\".as_slice(), b"/Users/", b"/home/", b".pdb\0", b".debug_info"]
        .iter()
        .any(|needle| module.windows(needle.len()).any(|part| part.eq_ignore_ascii_case(needle)))
    {
        return Err("The module includes personal paths or debug data. Rebuild for release with --remap-path-prefix, or run dev kit for the default game.".into());
    }
    let bytes = storage::read(editor.root(), &format!(".studio-cache/{}.level", build.hash), 256 << 20)?;
    if hash(&bytes) != build.hash {
        return Err("Scene changed while exporting. Try again.".into());
    }
    // Cook once. Exercise the exact module being signed, even if an external
    // build replaces the project module while the preview helper is starting.
    let snapshot = format!(".studio-cache/{}.wasm", hash(&module));
    storage::write(editor.root(), &snapshot, &module)?;
    let snapshot = storage::path(editor.root(), &snapshot)?;
    let shot = if opts.camera.is_none() && build.module.is_some() {
        Some((60, Vec::new(), snapshot))
    } else {
        runtime::simulate_build(&build, &snapshot, 1, Vec::new())?;
        None
    };
    let image = runtime::draw(editor.root(), &build, opts.camera, [960, 540], 4, "dx12", shot)?;
    let rgb = cover(image.image.ok_or("Missing cover")?)?;
    let level = level_format::Level::read(&bytes)?;
    let mut end = bytes.len();
    let mut parts = Vec::new();
    for asset in level.assets.iter().rev() {
        let record = postcard::to_allocvec(asset).map_err(|e| e.to_string())?;
        let begin = end.checked_sub(record.len()).ok_or("Invalid cooked asset")?;
        if bytes[begin..end] != record {
            return Err("Unexpected cooked layout".into());
        }
        parts.push(&bytes[begin..end]);
        end = begin;
    }
    parts.push(&bytes[..end]);
    parts.push(&module);
    parts.reverse();
    parts.push(&rgb);
    let title = opts.title.unwrap_or_else(|| editor.project().name.clone());
    let game = Game {
        slug: opts.slug.unwrap_or_else(|| slug(&title)),
        version: opts.version.unwrap_or(1),
        title,
        creator: opts.creator.unwrap_or_else(|| "Independent creator".into()),
        description: opts.description,
        engine: CURRENT.0,
        interface: CURRENT.1,
        wire: CURRENT.2,
        seed: 1,
        argument,
        files: parts.iter().map(|p| Blob::of(p)).collect(),
    };
    let pair = key()?;
    let msg = game.message(pair.public_key().as_ref())?;
    let raw = [&msg[..44], pair.sign(&msg).as_ref(), &msg[44..]].concat();
    let release = Release::parse(&raw)?;
    let stem = format!(".studio-cache/exports/{}-v{}-{}", game.slug, game.version, &hash(&raw)[..12]);
    let dir = if opts.folder { stem.as_str() } else { ".studio-cache/exports" };
    fs::create_dir_all(storage::path(editor.root(), dir)?).map_err(|e| format!("Creating exports folder: {e}"))?;
    let file = if opts.folder {
        for (blob, data) in game.files.iter().zip(parts) {
            storage::write(editor.root(), &format!("{stem}/{}", blob.0), data)?;
        }
        storage::write(editor.root(), &format!("{stem}/manifest.rbix"), &raw)?;
        stem
    } else {
        let file = format!("{stem}.rbix");
        let mut packed = raw;
        for data in parts {
            packed.extend_from_slice(data);
        }
        storage::write(editor.root(), &file, &packed)?;
        file
    };
    Ok(
        json!({"file":file,"id":release.id,"version":game.version,"signer":release.signer,"bytes":release.total(),"scene_hash":build.hash,"module":game.files[0].0,"files":game.files.len()}),
    )
}
