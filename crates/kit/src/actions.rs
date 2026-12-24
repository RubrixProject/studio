//! The command router is shared by the terminal and stdio MCP. Every mutation
//! is an Edit, even a one-line terminal command.
use authoring::{Editor, Filter, Result};
use project_format::{Batch, Edit, Id, VERSION};
use schemars::{JsonSchema, schema_for};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::time::Instant;

#[derive(Clone, Copy, Default)]
pub struct Rights {
    pub export: bool,
    pub edit: bool,
    pub import: bool,
    pub render: bool,
    pub run: bool,
    pub loopback: bool,
    pub interactive: bool,
}
impl Rights {
    pub fn parse(list: &str) -> Result<Self> {
        let mut r = Self::default();
        for word in list.split(',') {
            match word {
                "read" | "" => {}
                "export" => r.export = true,
                "edit" => r.edit = true,
                "import" => r.import = true,
                "render" => r.render = true,
                "run" => r.run = true,
                "loopback" => r.loopback = true,
                _ => return Err(format!("unknown permission {word}")),
            }
        }
        Ok(r)
    }
    pub fn terminal() -> Self {
        Self { export: true, edit: true, import: true, render: true, run: true, loopback: true, interactive: true }
    }
    fn require(self, permission: &str) -> Result<()> {
        let allowed = match permission {
            "read" => true,
            "export" => self.export,
            "edit" => self.edit,
            "import" => self.import,
            "render" => self.render,
            "run" => self.run,
            "loopback" => self.loopback,
            "interactive" => self.interactive,
            _ => false,
        };
        if allowed { Ok(()) } else { Err(format!("{permission} permission required")) }
    }
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub tick: u32,
    #[serde(default)]
    pub buttons: u32,
    /// Right, forward, yaw and pitch in radians.
    pub axes: [f32; 4],
}
#[derive(Deserialize, JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    /// Start a new project in the selected directory.
    Init { name: String },
    /// Count records by type and read the revision and history depth.
    Summary,
    /// Reopen the current source after external edits.
    Reload,
    /// Filter by name, type, owner hierarchy or component. Pass after to continue a page.
    Find {
        #[serde(default)]
        filter: Filter,
    },
    /// Read one record, including its world transform.
    Inspect { id: Id },
    /// Reimport all registered sources in one transaction, including missing caches.
    Refresh,
    /// Check the document and every source dependency.
    Validate,
    /// Publish canonical source, independent of the edit history.
    Save,
    /// Read the last committed object-level difference.
    Changes { offset: Option<usize>, limit: Option<usize> },
    /// Reverse one transaction including object identities and references.
    Undo,
    /// Reapply the last undone transaction.
    Redo,
    /// Cook a scene, its collisions and referenced resources.
    Build { scene: Id },
    /// Sign a playable version. Use folder for a static website. Camera chooses the cover.
    Export {
        scene: Id,
        #[serde(flatten)]
        options: crate::export::Options,
    },
    /// Draw a static level without a window. Supply a camera id or use the first camera.
    Render { scene: Id, camera: Option<Id>, size: Option<[u32; 2]>, frames: Option<u32>, backend: Option<String> },
    /// Draw a sandboxed game after recorded input, using the player camera.
    Screenshot {
        scene: Id,
        ticks: Option<u32>,
        inputs: Option<Vec<Input>>,
        size: Option<[u32; 2]>,
        backend: Option<String>,
    },
    /// Execute a game without a window. Read logs, table counts and timings.
    Simulate { scene: Id, ticks: Option<u32>, inputs: Option<Vec<Input>> },
    /// Exercise a loopback room with simulated clients. Lag is round trip ms.
    Multiplayer {
        scene: Id,
        players: u32,
        ticks: Option<u32>,
        lag: Option<u32>,
        jitter: Option<u32>,
        loss: Option<u32>,
    },
    /// Open an interactive window for a person. Terminal only.
    Play { scene: Id, players: Option<u32> },
}
pub struct Answer {
    pub info: Value,
    pub image: Option<Vec<u8>>,
}
impl From<Value> for Answer {
    fn from(info: Value) -> Self {
        Self { info, image: None }
    }
}
pub struct App {
    pub root: PathBuf,
    pub rights: Rights,
    editor: Option<Editor>,
}
impl App {
    pub fn new(root: PathBuf, rights: Rights) -> Self {
        Self { root, rights, editor: None }
    }
    /// Every edit is saved at once, so nothing is lost by reading what somebody else has done since the last request,
    /// for example a person in Studio. That includes steps that Studio has noted and not saved yet.
    fn open(&mut self) -> Result<&mut Editor> {
        if self.editor.as_ref().is_none_or(|e| !e.has_secrets() && !e.has_heard_all()) {
            self.editor = Some(Editor::open(&self.root)?);
        }
        self.editor.as_mut().ok_or("could not load project".into())
    }
    fn save(&mut self) -> Result<()> {
        if let Err(why) = self.open()?.save() {
            self.editor = None;
            return Err(why);
        }
        Ok(())
    }
    pub fn execute(&mut self, input: Value) -> Result<Answer> {
        let start = Instant::now();
        let mut result = self.dispatch(input)?;
        result.info["elapsed_ms"] = json!(start.elapsed().as_secs_f64() * 1000.);
        if let Ok(m) = sandbox::Memory::of_this_program() {
            result.info["private_bytes"] = json!(m.private);
            result.info["resident_bytes"] = json!(m.resident);
        }
        Ok(result)
    }
    fn dispatch(&mut self, input: Value) -> Result<Answer> {
        let op = if input.get("edits").is_some() {
            "batch"
        } else {
            input["op"].as_str().ok_or("expected an operation name or a batch of edits")?
        };
        let spec = catalogue().get(op).ok_or_else(|| format!("unknown operation {op:?}. Use search or describe"))?;
        for permission in spec.rights.split(',') {
            self.rights.require(permission)?;
        }
        if op == "batch" || spec.edit {
            let batch = if input.get("edits").is_some() {
                serde_json::from_value::<Batch>(input).map_err(|e| format!("batch: {e}"))?
            } else {
                let edit: Edit = serde_json::from_value(input).map_err(|e| format!("edit: {e}"))?;
                Batch { version: VERSION, label: "One edit".into(), edits: vec![edit], preview: false, expected: None }
            };
            let preview = batch.preview;
            let allow_import = self.rights.import;
            let change = self.open()?.apply(batch, allow_import)?;
            if !preview {
                self.save()?;
            }
            let mut answer = change.summary(0, 12, false);
            answer["preview"] = json!(preview);
            answer["revision"] = json!(self.open()?.revision());
            answer["next_id"] = json!(self.open()?.project().next);
            return Ok(answer.into());
        }
        let request: Request =
            serde_json::from_value(input).map_err(|e| format!("operation: {e}. Use search or describe"))?;
        use Request::*;
        let value = match request {
            Init { name } => {
                self.editor = Some(Editor::create(&self.root, &name)?);
                self.open()?.summary()
            }
            Summary => self.open()?.summary(),
            Refresh => {
                let edits: Vec<_> = self
                    .open()?
                    .project()
                    .records
                    .iter()
                    .filter_map(|(&id, r)| {
                        matches!(r, project_format::Record::Asset { .. }).then_some(Edit::Reimport { id })
                    })
                    .collect();
                if edits.is_empty() {
                    return Ok(json!({"assets":0}).into());
                }
                let delta = self.open()?.apply(
                    Batch { version: VERSION, label: "Reimport assets".into(), edits, preview: false, expected: None },
                    true,
                )?;
                self.save()?;
                delta.summary(0, 12, false)
            }
            Reload => {
                self.editor = None;
                self.open()?.summary()
            }
            Find { filter } => self.open()?.find(&filter)?,
            Inspect { id } => self.open()?.inspect(id)?,
            Validate => {
                self.open()?.validate_sources()?;
                json!({"valid":true,"project":self.open()?.summary()})
            }
            Save => {
                self.save()?;
                self.open()?.summary()
            }
            Changes { offset, limit } => {
                self.open()?.last()?.summary(offset.unwrap_or(0), limit.unwrap_or(20).clamp(1, 100), false)
            }
            Undo | Redo => {
                let undo = matches!(request, Undo);
                let delta = if undo { self.open()?.undo()? } else { self.open()?.redo()? };
                self.save()?;
                let mut result = delta.summary(0, 12, undo);
                result["revision"] = json!(self.open()?.revision());
                result
            }
            Export { scene, options } => crate::export::make(self.open()?, scene, options)?,
            Build { scene } => {
                let b = self.open()?.build(scene)?;
                let mut info = b.report();
                info["argument"] = json!(crate::runtime::argument(&b));
                info["custom_game"] = json!(b.module.is_some());
                info
            }
            Render { scene, camera, size, frames, backend } => {
                return crate::runtime::render(self.open()?, scene, camera, size, frames, backend, None);
            }
            Screenshot { scene, ticks, inputs, size, backend } => {
                return crate::runtime::render(
                    self.open()?,
                    scene,
                    None,
                    size,
                    Some(2),
                    backend,
                    Some((ticks.unwrap_or(60), inputs.unwrap_or_default())),
                );
            }
            Simulate { scene, ticks, inputs } => {
                crate::runtime::simulate(self.open()?, scene, ticks.unwrap_or(120), inputs.unwrap_or_default())?
            }
            Multiplayer { scene, players, ticks, lag, jitter, loss } => crate::runtime::multiplayer(
                self.open()?,
                scene,
                players,
                ticks.unwrap_or(240),
                [lag.unwrap_or(0), jitter.unwrap_or(0), loss.unwrap_or(0)],
            )?,
            Play { scene, players } => crate::runtime::play(self.open()?, scene, players.unwrap_or(0))?,
        };
        Ok(value.into())
    }
}

struct Description {
    schema: Value,
    edit: bool,
    rights: &'static str,
}
fn include_refs(v: &Value, all: &Value, used: &mut BTreeSet<String>) {
    if let Some(key) = v["$ref"].as_str().and_then(|s| s.strip_prefix("#/$defs/"))
        && used.insert(key.to_owned())
    {
        include_refs(&all[key], all, used);
    }
    if let Some(obj) = v.as_object() {
        for value in obj.values() {
            include_refs(value, all, used);
        }
    }
    if let Some(list) = v.as_array() {
        for value in list {
            include_refs(value, all, used);
        }
    }
}
fn catalogue() -> &'static BTreeMap<String, Description> {
    static ALL: std::sync::OnceLock<BTreeMap<String, Description>> = std::sync::OnceLock::new();
    ALL.get_or_init(descriptions)
}

// Discovery and execution consult the same permission list. For a batch,
// Editor::apply additionally checks every import and reimport.
fn descriptions() -> BTreeMap<String, Description> {
    let mut ops = BTreeMap::new();
    for (root, edit) in [(json!(schema_for!(Edit)), true), (json!(schema_for!(Request)), false)] {
        for variant in root["oneOf"].as_array().into_iter().flatten() {
            let Some(op) = variant["properties"]["op"]["const"].as_str() else { continue };
            let mut schema = variant.clone();
            let mut used = BTreeSet::new();
            include_refs(&schema, &root["$defs"], &mut used);
            for key in used {
                schema["$defs"][&key] = root["$defs"][&key].clone();
            }
            let rights = match op {
                "import" | "reimport" | "refresh" => "edit,import",
                "build" | "render" => "render",
                "screenshot" => "render,run",
                "export" => "export,render,run",
                "simulate" => "run",
                "multiplayer" => "run,loopback",
                "play" => "interactive",
                "init" | "undo" | "redo" | "save" => "edit",
                "find" | "summary" | "reload" | "inspect" | "validate" | "changes" => "read",
                _ if edit => "edit",
                _ => "unavailable",
            };
            ops.insert(op.into(), Description { schema, edit, rights });
        }
    }
    let schema = json!({
        "description":"Submit one or more edits in order, as one undo step. Use describe for each edit schema. Omit op.",
        "type":"object",
        "required":["version","label","edits"],
        "additionalProperties":false,
        "properties":{
            "version":{"const":0},
            "label":{"type":"string","minLength":1,"maxLength":128},
            "preview":{"type":"boolean"},
            "expected":{"type":"string","description":"Optional revision from summary"},
            "edits":{"type":"array","minItems":1,"maxItems":250000,"items":{"type":"object","required":["op"]}}
        }
    });
    ops.insert("batch".into(), Description { schema, edit: false, rights: "edit" });
    ops
}
pub fn search(query: &str, rights: Rights) -> Value {
    let q = query.to_lowercase();
    let mut list = Vec::new();
    for (n, item) in catalogue() {
        if item.rights == "interactive" && !rights.interactive {
            continue;
        }
        let doc = item.schema["description"].as_str().unwrap_or("");
        if n.contains(&q) || doc.to_lowercase().contains(&q) {
            list.push(json!({"op":n,"purpose":doc,"permission":item.rights,"allowed":item.rights.split(',').all(|r|rights.require(r).is_ok())}));
        }
    }
    json!({"operations":list})
}
pub fn describe(name: &str) -> Result<Value> {
    let d = catalogue().get(name).ok_or_else(|| format!("unknown operation {name}"))?;
    Ok(json!({"op":name,"permission":d.rights,"edit":d.edit,"schema":d.schema}))
}
