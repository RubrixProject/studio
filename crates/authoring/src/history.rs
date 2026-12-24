//! What was changed, so that it can be taken back: in memory at first, then as files with their fingerprint as name.
use super::*;
use std::sync::OnceLock;

/// So many steps can be taken back.
pub(super) const DEPTH: usize = 4096;
/// So many records of old steps stay in memory. Older steps are read from the disk again when somebody wants them.
const IN_MEMORY: usize = 100_000;

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub version: u32,
    pub label: String,
    pub next: [Id; 2],
    pub records: BTreeMap<Id, [Option<Record>; 2]>,
    /// Its name on the disk, as soon as it is there.
    #[serde(skip)]
    pub(super) kept: OnceLock<String>,
}

// Use the same short float spelling as the source, without widening f32s
// to their exact f64 expansion in the JSON reply.
pub(super) fn present(v: &impl Serialize) -> Value {
    serde_json::to_vec(v).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

impl Change {
    pub(super) fn new(label: String, next: [Id; 2], records: BTreeMap<Id, [Option<Record>; 2]>) -> Change {
        Change { version: VERSION, label, next, records, kept: OnceLock::new() }
    }
    /// Does it say that nothing is different?
    pub fn is_nothing(&self) -> bool {
        self.records.is_empty() && self.next[0] == self.next[1]
    }
    /// What leads from one state of a project to another one.
    pub fn between(label: &str, old: &Project, new: &Project) -> Change {
        let mut records = BTreeMap::new();
        let (mut a, mut b) = (old.records.iter().peekable(), new.records.iter().peekable());
        loop {
            let first = match (a.peek(), b.peek()) {
                (Some((x, _)), Some((y, _))) => **x.min(y),
                (Some((x, _)), None) => **x,
                (None, Some((y, _))) => **y,
                (None, None) => break,
            };
            let before = a.next_if(|(id, _)| **id == first).map(|(_, r)| r);
            let after = b.next_if(|(id, _)| **id == first).map(|(_, r)| r);
            if before != after {
                records.insert(first, [before.cloned(), after.cloned()]);
            }
        }
        Change::new(label.into(), [old.next, new.next], records)
    }
    pub fn summary(&self, offset: usize, limit: usize, reverse: bool) -> Value {
        let side = usize::from(reverse);
        let entries = self
            .records
            .iter()
            .skip(offset)
            .take(limit.min(100))
            .map(|(id, pair)| {
                let (before, after) = (&pair[side], &pair[1 - side]);
                let state = if before.is_none() {
                    "added"
                } else if after.is_none() {
                    "removed"
                } else {
                    "edited"
                };
                let mut item =
                    json!({"id":id,"change":state,"name":after.as_ref().or(before.as_ref()).map(Record::name)});
                if let (Some(a), Some(b)) = (before, after) {
                    let a = present(a);
                    let b = present(b);
                    let mut fields = BTreeMap::new();
                    for key in a.as_object().into_iter().chain(b.as_object()).flat_map(|m| m.keys()) {
                        if a[key] != b[key] {
                            let pair = json!([a[key], b[key]]);
                            fields.insert(key, if pair.to_string().len() > 1024 { json!("changed") } else { pair });
                        }
                    }
                    item["fields"] = json!(fields);
                }
                item
            })
            .collect::<Vec<_>>();
        let count = self.records.len();
        json!({"label":self.label,"changed":count,"entries":entries,"next_offset":(offset.saturating_add(entries.len())<count).then_some(offset.saturating_add(entries.len()))})
    }
    /// Writes it down, once.
    pub(super) fn keep(&self, root: &Path) -> Result<&str> {
        if let Some(key) = self.kept.get() {
            return Ok(key);
        }
        let bytes = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > storage::MAX_DOCUMENT {
            return Err("transaction exceeds 256 MiB".into());
        }
        let key = storage::digest(&bytes);
        storage::write(root, &file(&key), &bytes)?;
        Ok(self.kept.get_or_init(|| key))
    }
    /// Reads what was written down.
    pub(super) fn read(root: &Path, key: &str) -> Result<Arc<Change>> {
        let bytes = storage::read(root, &file(key), storage::MAX_DOCUMENT)?;
        if storage::digest(&bytes) != key {
            return Err("history content does not match its id".into());
        }
        let change: Change = serde_json::from_slice(&bytes).map_err(|e| format!("bad history: {e}"))?;
        if change.version != VERSION {
            return Err("unsupported history version".into());
        }
        let _ = change.kept.set(key.into());
        Ok(Arc::new(change))
    }
}

fn file(key: &str) -> String {
    format!("{}/{key}.change", storage::CACHE)
}

/// One step of the past. It is in memory, on the disk, or both.
#[derive(Clone, Debug)]
pub struct Past {
    change: Option<Arc<Change>>,
    key: Option<String>,
}
impl Past {
    pub(super) fn new(change: Arc<Change>) -> Past {
        Past { change: Some(change), key: None }
    }
    pub(super) fn named(key: String) -> Past {
        Past { change: None, key: Some(key) }
    }
    /// Its name on the disk, if it is there.
    pub fn key(&self) -> Option<&str> {
        self.key.as_deref().or_else(|| self.change.as_ref()?.kept.get().map(String::as_str))
    }
    /// Is it this change?
    pub(super) fn is(&self, change: &Change) -> bool {
        self.key().is_some() && self.key() == change.kept.get().map(String::as_str)
    }
    /// The change, if nobody has to read it first.
    pub fn at_hand(&self) -> Option<&Arc<Change>> {
        self.change.as_ref()
    }
    /// What it is called. Reads only the beginning of a step that is on the disk, because the rest can be long.
    pub fn label(&self, root: &Path) -> Result<String> {
        const NAME: &str = "\"label\":";
        if let Some(change) = &self.change {
            return Ok(change.label.clone());
        }
        let bytes = storage::beginning(root, &file(self.key().ok_or("this step is lost")?), 4096)?;
        let text = String::from_utf8_lossy(&bytes);
        let after = text.split_once(NAME).map(|(_, after)| after).ok_or("a step without a name")?;
        let mut words = serde_json::Deserializer::from_str(after).into_iter::<String>();
        words.next().and_then(|label| label.ok()).ok_or("a step without a name".into())
    }
    pub fn read(&self, root: &Path) -> Result<Arc<Change>> {
        match (&self.change, self.key()) {
            (Some(change), _) => Ok(change.clone()),
            (None, Some(key)) => Change::read(root, key),
            (None, None) => Err("this step is lost".into()),
        }
    }
}

/// Steps that can be taken back, and steps that can be made again. The last one comes first.
#[derive(Clone, Debug, Default)]
pub struct History {
    pub undo: Vec<Past>,
    pub redo: Vec<Past>,
}
impl History {
    /// Something new was done, so what was taken back before cannot be made again.
    pub(super) fn did(&mut self, change: Arc<Change>) {
        self.redo.clear();
        self.undo.push(Past::new(change));
        if self.undo.len() > DEPTH {
            self.undo.remove(0);
        }
        let mut records = 0;
        for past in self.undo.iter_mut().rev() {
            records += past.change.as_ref().map_or(0, |c| c.records.len());
            if records > IN_MEMORY && past.key().is_some() {
                past.key = past.key().map(str::to_owned);
                past.change = None;
            }
        }
    }
    /// The file that belongs to a revision.
    pub(super) fn file(revision: &str) -> String {
        format!("{}/{revision}.history", storage::CACHE)
    }
    pub(super) fn write(&self, root: &Path, revision: &str, after: Option<(String, usize)>) -> Result<()> {
        let keys = |all: &[Past]| -> Result<Vec<String>> {
            all.iter().map(|p| p.key().map(str::to_owned).ok_or("a step was not kept".into())).collect()
        };
        let stored = Stored { version: VERSION, undo: keys(&self.undo)?, redo: keys(&self.redo)?, after };
        let bytes = serde_json::to_vec(&stored).map_err(|e| e.to_string())?;
        storage::write(root, &History::file(revision), &bytes)
    }
    pub(super) fn read(root: &Path, revision: &str) -> Result<(History, Option<(String, usize)>)> {
        let file = History::file(revision);
        if !storage::path(root, &file)?.exists() {
            return Ok(Default::default());
        }
        let bytes = storage::read(root, &file, 2 << 20)?;
        let h: Stored = serde_json::from_slice(&bytes).map_err(|e| format!("invalid history index: {e}"))?;
        if h.version != VERSION || h.undo.iter().chain(&h.redo).any(|s| !storage::hash_key(s)) {
            return Err("bad history version or key".into());
        }
        let named = |all: Vec<String>| all.into_iter().map(Past::named).collect();
        Ok((History { undo: named(h.undo), redo: named(h.redo) }, h.after))
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Stored {
    version: u32,
    undo: Vec<String>,
    redo: Vec<String>,
    /// The revision that this one was made from, and how many steps of its journal are part of it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    after: Option<(String, usize)>,
}

/// Something that happened to a project, for whoever keeps another copy of it.
#[derive(Clone, Debug)]
pub enum Step {
    Did(Arc<Change>),
    Undid(Arc<Change>),
    Redid(Arc<Change>),
}
impl Step {
    pub fn change(&self) -> &Arc<Change> {
        let (Step::Did(change) | Step::Undid(change) | Step::Redid(change)) = self;
        change
    }
}

/// Steps since the last save, one in each line. A program that ends in the middle of its work loses none of them.
pub(super) struct Journal;
impl Journal {
    pub fn file(revision: &str) -> String {
        format!("{}/{revision}.journal", storage::CACHE)
    }
    pub fn add(root: &Path, revision: &str, step: &Step) -> Result<()> {
        let line = match step {
            Step::Did(change) => format!("did {}\n", change.keep(root)?),
            Step::Undid(_) => "undid\n".into(),
            Step::Redid(_) => "redid\n".into(),
        };
        storage::append(root, &Journal::file(revision), line.as_bytes())
    }
    /// Every line that was written completely.
    pub fn read(root: &Path, revision: &str) -> Result<Vec<String>> {
        let file = Journal::file(revision);
        if !storage::path(root, &file)?.exists() {
            return Ok(Vec::new());
        }
        let bytes = storage::read(root, &file, 64 << 20)?;
        let text = String::from_utf8_lossy(&bytes);
        let whole = text.rfind('\n').map_or("", |end| &text[..end]);
        Ok(whole.lines().map(str::to_owned).collect())
    }
}
