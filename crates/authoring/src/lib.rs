//! The shared, windowless project editor. Front ends send typed batches and
//! observe changes by stable id. A save is a separate optimistic transaction.
mod cook;
mod edit;
mod expand;
mod graph;
mod history;
mod keeper;
pub mod storage;

pub use cook::Build;
pub use expand::{Placed, surroundings};
pub use graph::{Frame, colour, node, override_node, validate, world};
pub use history::{Change, History, Past, Step};
pub use keeper::{Keeper, News};
pub use project_format::*;

use history::{Journal, present};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::Arc,
    time::SystemTime,
};
pub type Result<T> = std::result::Result<T, String>;

/// Which source files a batch may bring into the project.
#[derive(Clone, Copy)]
pub enum Imports<'a> {
    Refused,
    Allowed,
    /// Only these, which somebody has read already. For editors, because reading a large model takes a while.
    Ready(&'a BTreeMap<String, Asset>),
}

/// What [`Editor::save`] says if somebody else was faster. [`Editor::catch_up`] helps.
pub const CHANGED: &str = "project changed on disk, reopen before saving";
/// Old histories that one editor leaves behind. They only help somebody who goes back to an older source.
const OLD_HISTORIES: usize = 16;
const SOURCE: &str = "project.json";

pub struct Editor {
    root: PathBuf,
    project: Project,
    children: graph::Children,
    history: History,
    /// Fingerprint of the exact source on disk at open or last save.
    revision: Option<String>,
    /// Size and time of that file, to notice another one without reading it.
    stamp: Option<(u64, SystemTime)>,
    /// Steps since then.
    unsaved: Vec<Step>,
    /// So many of them are in the journal.
    noted: usize,
    /// Revisions that this editor has written itself.
    written: VecDeque<String>,
}
impl Editor {
    pub fn create(root: &Path, title: &str) -> Result<Self> {
        graph::name(title)?;
        std::fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let root = root.canonicalize().map_err(|e| e.to_string())?;
        if storage::path(&root, SOURCE)?.exists() {
            return Err("project.json already exists".into());
        }
        let project = Project { version: VERSION, name: title.into(), next: Id(1), records: BTreeMap::new() };
        let mut editor = Self {
            root,
            project,
            children: Default::default(),
            history: History::default(),
            revision: None,
            stamp: None,
            unsaved: Vec::new(),
            noted: 0,
            written: VecDeque::new(),
        };
        editor.save()?;
        Ok(editor)
    }
    /// Reads a project, and makes the steps again that somebody could not save any more.
    pub fn open(root: &Path) -> Result<Self> {
        let root = root.canonicalize().map_err(|e| format!("opening project: {e}"))?;
        let stamp = storage::stamp(&root, SOURCE);
        let bytes = storage::read(&root, SOURCE, storage::MAX_DOCUMENT)?;
        let revision = storage::digest(&bytes);
        let project = serde_json::from_slice(&bytes).map_err(|e| format!("project.json: {e}"))?;
        validate(&project)?;
        let (history, _) = History::read(&root, &revision)?;
        let children = graph::children(&project);
        let journal = Journal::read(&root, &revision)?;
        let (unsaved, noted, written) = Default::default();
        let revision = Some(revision);
        let mut editor = Self { root, project, children, history, revision, stamp, unsaved, noted, written };
        for line in journal {
            // A step that cannot be read ends the story. Whatever comes after it was made on top of it.
            let again = match line.split_once(' ') {
                Some(("did", key)) if storage::hash_key(key) => {
                    Change::read(&editor.root, key).and_then(|change| editor.follow(&Step::Did(change)))
                }
                _ if line == "undid" => editor.undo().map(|_| ()),
                _ if line == "redid" => editor.redo().map(|_| ()),
                _ => Err("not a step".into()),
            };
            if again.is_err() {
                break;
            }
            editor.noted += 1;
        }
        Ok(editor)
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    /// Direct children of a scene, prefab or object, ordered by permanent id.
    pub fn children(&self, parent: Id) -> &[Id] {
        self.children.get(&parent).map_or(&[], Vec::as_slice)
    }
    pub fn project(&self) -> &Project {
        &self.project
    }
    pub fn revision(&self) -> Option<&str> {
        self.revision.as_deref()
    }
    pub fn history(&self) -> &History {
        &self.history
    }
    /// How many steps are not in the source file yet.
    pub fn unsaved(&self) -> usize {
        self.unsaved.len()
    }
    pub fn bytes(&self) -> Result<Vec<u8>> {
        storage::canonical(&self.project)
    }
    /// Is the source file still the one that this editor has read or written? Looks only at its size and its time.
    pub fn is_current(&self) -> bool {
        self.stamp.is_some() && storage::stamp(&self.root, SOURCE) == self.stamp
    }
    /// Does it also know every step that somebody has noted since the source file was saved?
    pub fn has_heard_all(&self) -> bool {
        let journal = self.revision.as_deref().map(|revision| Journal::read(&self.root, revision));
        self.is_current() && matches!(journal, Some(Ok(steps)) if steps.len() == self.noted)
    }
    /// Are there steps that nobody else can know, because they are neither saved nor noted?
    pub fn has_secrets(&self) -> bool {
        self.unsaved.len() > self.noted
    }

    pub fn save(&mut self) -> Result<()> {
        let _lock = storage::lock(&self.root)?;
        let src = storage::path(&self.root, SOURCE)?;
        let current = if src.exists() {
            Some(storage::digest(&storage::read(&self.root, SOURCE, storage::MAX_DOCUMENT)?))
        } else {
            None
        };
        if current != self.revision {
            return Err(CHANGED.into());
        }
        let data = self.bytes()?;
        let revision = storage::digest(&data);
        storage::cache_dir(&self.root)?;
        for past in self.history.undo.iter().chain(&self.history.redo) {
            if let (None, Some(change)) = (past.key(), past.at_hand()) {
                change.keep(&self.root)?;
            }
        }
        let after = self.revision.clone().map(|old| (old, self.noted)).filter(|(old, _)| *old != revision);
        self.history.write(&self.root, &revision, after)?;
        // The project was the same before, and somebody went on from there. That was another story.
        if self.revision.as_ref() != Some(&revision) {
            storage::remove(&self.root, &Journal::file(&revision));
        }
        // Publish the only source of truth last. Interrupted writes leave at
        // most orphan cache entries, which the previous revision never reads.
        storage::write(&self.root, SOURCE, &data)?;
        self.stamp = storage::stamp(&self.root, SOURCE);
        (self.unsaved, self.noted) = (Vec::new(), 0);
        let old = self.revision.replace(revision.clone());
        if let Some(old) = old {
            storage::remove(&self.root, &Journal::file(&old));
            if old != revision && self.written.contains(&old) && self.written.len() > OLD_HISTORIES {
                let oldest = self.written.pop_front().unwrap_or_default();
                storage::remove(&self.root, &History::file(&oldest));
            }
        }
        if !self.written.contains(&revision) {
            self.written.push_back(revision);
        }
        Ok(())
    }

    /// Writes down that something was done since the last save, so that it is not lost if this program ends now.
    pub fn note(&mut self, step: &Step) -> Result<()> {
        let revision = self.revision.as_deref().ok_or("the project was never saved")?;
        storage::cache_dir(&self.root)?;
        Journal::add(&self.root, revision, step)?;
        self.noted += 1;
        Ok(())
    }

    pub fn apply(&mut self, batch: Batch, allow_import: bool) -> Result<Arc<Change>> {
        self.apply_with(batch, if allow_import { Imports::Allowed } else { Imports::Refused })
    }
    pub fn apply_with(&mut self, batch: Batch, imports: Imports<'_>) -> Result<Arc<Change>> {
        if batch.expected.as_ref().is_some_and(|s| Some(s) != self.revision.as_ref()) {
            return Err("stale project revision".into());
        }
        let preview = batch.preview;
        let change = Arc::new(edit::transact(&mut self.project, &self.root, batch, imports, &mut self.children)?);
        if !preview && !change.is_nothing() {
            self.history.did(change.clone());
            self.unsaved.push(Step::Did(change.clone()));
        }
        Ok(change)
    }
    /// Shows what a batch does while somebody has not decided yet, for example in the middle of a drag. It is no step
    /// and nobody saves it: take it [`back`](Self::take_back) before anything else happens to the project.
    pub fn try_out(&mut self, batch: Batch) -> Result<Arc<Change>> {
        edit::transact(&mut self.project, &self.root, batch, Imports::Refused, &mut self.children).map(Arc::new)
    }
    pub fn take_back(&mut self, tried: &Change) {
        self.put(tried, 0);
    }
    pub fn last(&self) -> Result<Arc<Change>> {
        self.history.undo.last().ok_or("no previous edit")?.read(&self.root)
    }
    pub fn undo(&mut self) -> Result<Arc<Change>> {
        self.travel(false)
    }
    pub fn redo(&mut self) -> Result<Arc<Change>> {
        self.travel(true)
    }
    fn travel(&mut self, forward: bool) -> Result<Arc<Change>> {
        let past = if forward { self.history.redo.last() } else { self.history.undo.last() };
        let change = past.ok_or("no change in that direction")?.read(&self.root)?;
        self.bring(&change, forward)?;
        let (from, to) = if forward {
            (&mut self.history.redo, &mut self.history.undo)
        } else {
            (&mut self.history.undo, &mut self.history.redo)
        };
        to.extend(from.pop());
        self.unsaved.push(if forward { Step::Redid(change.clone()) } else { Step::Undid(change.clone()) });
        Ok(change)
    }
    /// The same step that another editor of this project has made already.
    pub fn follow(&mut self, step: &Step) -> Result<()> {
        let is_next = |past: Option<&Past>, change: &Arc<Change>| {
            past.is_some_and(|p| p.at_hand().is_some_and(|c| Arc::ptr_eq(c, change)) || p.is(change))
        };
        match step {
            Step::Did(change) => {
                self.bring(change, true)?;
                self.history.did(change.clone());
                self.unsaved.push(step.clone());
            }
            Step::Undid(change) if is_next(self.history.undo.last(), change) => drop(self.undo()?),
            Step::Redid(change) if is_next(self.history.redo.last(), change) => drop(self.redo()?),
            _ => return Err("something else was done in the meantime".into()),
        }
        Ok(())
    }
    /// Puts the records of a change into the project, if they are what the change expects there.
    fn bring(&mut self, change: &Change, forward: bool) -> Result<()> {
        let to = usize::from(forward);
        let from = 1 - to;
        if self.project.next != change.next[from]
            || change.records.iter().any(|(id, pair)| self.project.records.get(id) != pair[from].as_ref())
        {
            return Err("history conflicts with current project".into());
        }
        self.put(change, to);
        let old = change.records.iter().map(|(&id, pair)| (id, pair[from].clone())).collect();
        if let Err(why) = graph::check_change(&self.project, &self.children, &old) {
            self.put(change, from);
            return Err(why);
        }
        Ok(())
    }
    fn put(&mut self, change: &Change, side: usize) {
        for (&id, pair) in &change.records {
            edit::put(&mut self.project, id, pair[side].clone());
        }
        self.project.next = change.next[side];
        edit::relink(&mut self.children, &self.project, change, 1 - side);
    }

    /// Takes over what somebody else has saved in the meantime. Steps of this editor that they did not know come on top.
    /// If that is impossible, everything becomes as it was in this editor, in one step that can be taken back.
    ///
    /// Returns what is different now, and whether something of theirs was replaced.
    pub fn catch_up(&mut self) -> Result<(Arc<Change>, bool)> {
        let mut new = Editor::open(&self.root)?;
        let known = new.knows(self.revision.as_deref())?.min(self.unsaved.len());
        let missing = &self.unsaved[known..];
        let mut replaced = false;
        if missing.iter().any(|step| new.follow(step).is_err()) {
            new = Editor::open(&self.root)?;
            let mut mine = Change::between("Keep the version from Studio", &new.project, &self.project);
            // Ids are never used twice, not even those that only the other version had.
            mine.next[1] = mine.next[0].max(mine.next[1]);
            if !mine.is_nothing() {
                new.follow(&Step::Did(Arc::new(mine)))?;
                replaced = true;
            }
        }
        for step in new.unsaved.clone().iter().skip(new.noted) {
            new.note(step)?;
        }
        if let Some(old) = self.revision.as_ref().filter(|old| Some(*old) != new.revision.as_ref()) {
            storage::remove(&self.root, &Journal::file(old));
        }
        let change = Arc::new(Change::between("Changed outside of Studio", &self.project, &new.project));
        new.written = std::mem::take(&mut self.written);
        *self = new;
        Ok((change, replaced))
    }
    /// How many steps that were noted on top of this revision are part of the current one.
    fn knows(&self, base: Option<&str>) -> Result<usize> {
        let mut at = self.revision.clone();
        for _ in 0..64 {
            let Some(revision) = &at else { break };
            if Some(revision.as_str()) == base {
                return Ok(self.noted);
            }
            match History::read(&self.root, revision)?.1 {
                Some((before, steps)) if Some(before.as_str()) == base => return Ok(steps),
                Some((before, _)) => at = Some(before),
                None => break,
            }
        }
        Ok(0)
    }
    /// The result of [`Editor::catch_up`] in the other copy of this project. Nothing may have happened here since that
    /// copy heard of the last step.
    pub fn take_over(&mut self, change: &Change, history: History, revision: String, unsaved: usize) -> Result<()> {
        self.bring(change, true)?;
        self.history = history;
        // Only their number is of interest here. The other copy knows what they were.
        let last = self.history.undo.last().and_then(Past::at_hand).cloned();
        self.unsaved = last.map(|c| vec![Step::Did(c); unsaved]).unwrap_or_default();
        self.was_saved(revision, 0);
        Ok(())
    }
    /// The other copy of this project has saved so many of the steps that were not saved yet.
    pub fn was_saved(&mut self, revision: String, steps: usize) {
        self.revision = Some(revision);
        self.stamp = storage::stamp(&self.root, SOURCE);
        self.unsaved.drain(..steps.min(self.unsaved.len()));
    }

    pub fn validate_sources(&self) -> Result<()> {
        validate(&self.project)?;
        for (&id, r) in &self.project.records {
            match r {
                Record::Asset { asset, .. } => {
                    storage::sources(&self.root, asset).map_err(|e| format!("asset {id}: {e}"))?
                }
                Record::Scene { module: Some(file), .. } => {
                    storage::check_game(&self.root, file).map_err(|why| format!("scene {id}: {why}"))?;
                }
                _ => {}
            }
        }
        Ok(())
    }
    pub fn summary(&self) -> Value {
        let mut counts = BTreeMap::new();
        for r in self.project.records.values() {
            *counts.entry(r.kind()).or_insert(0usize) += 1;
        }
        json!({"name":self.project.name,"revision":self.revision,"records":self.project.records.len(),"next_id":self.project.next,"counts":counts,"undo":self.history.undo.len(),"redo":self.history.redo.len()})
    }
    pub fn inspect(&self, id: Id) -> Result<Value> {
        let r = self.project.records.get(&id).ok_or_else(|| format!("missing id {id}"))?;
        let mut result = json!({"id":id,"record":present(r)});
        if let Record::Object(_) = r {
            result["world"] = present(&world(&self.project, id)?.transform());
        }
        Ok(result)
    }
    pub fn find(&self, filter: &Filter) -> Result<Value> {
        let text = filter.text.as_deref().unwrap_or("").to_lowercase();
        let limit = filter.limit.unwrap_or(20).clamp(1, 100);
        let mut rows = Vec::new();
        let mut next = None;
        use std::ops::Bound::{Excluded, Unbounded};
        let lower = filter.after.map_or(Unbounded, Excluded);
        let owner = filter.parent.or(filter.scene.filter(|_| filter.roots));
        let range: Box<dyn Iterator<Item = (&Id, &Record)> + '_> = if let Some(parent) = owner {
            let ids = self.children(parent);
            let start = filter.after.map_or(0, |after| ids.partition_point(|id| *id <= after));
            Box::new(ids[start..].iter().filter_map(|id| self.project.records.get(id).map(|r| (id, r))))
        } else {
            Box::new(self.project.records.range((lower, Unbounded)))
        };
        for (&id, r) in range {
            if filter.kind.as_ref().is_some_and(|kind| r.kind() != kind)
                || !text.is_empty() && !r.name().to_lowercase().contains(&text)
            {
                continue;
            }
            let mut row = json!({"id":id,"name":r.name(),"kind":r.kind()});
            if let Record::Object(n) = r {
                if filter.scene.is_some_and(|s| n.scene != s)
                    || filter.parent.is_some_and(|p| n.parent != Some(p))
                    || filter.roots && n.parent.is_some()
                    || filter.prefab.is_some_and(|p| n.prefab != Some(p))
                    || filter.property.as_ref().is_some_and(|p| !n.properties.contains_key(p))
                {
                    continue;
                }
                let p = &n.parts;
                if let Some(c) = filter.component
                    && !match c {
                        Part::Visual => p.visual.is_some(),
                        Part::Body => p.body.is_some(),
                        Part::Lamp => p.lamp.is_some(),
                        Part::Camera => p.camera.is_some(),
                    }
                {
                    continue;
                }
                row["parent"] = json!(n.parent);
                row["scene"] = json!(n.scene);
            } else if filter.scene.is_some()
                || filter.parent.is_some()
                || filter.roots
                || filter.prefab.is_some()
                || filter.property.is_some()
                || filter.component.is_some()
            {
                continue;
            }
            if rows.len() == limit {
                next = rows.last().and_then(|v: &Value| v.get("id").cloned());
                break;
            }
            rows.push(row);
        }
        Ok(json!({"items":rows,"after":next}))
    }
}
#[derive(Default, Deserialize, schemars::JsonSchema)]
#[serde(default, deny_unknown_fields)]
pub struct Filter {
    pub kind: Option<String>,
    pub text: Option<String>,
    pub scene: Option<Id>,
    pub parent: Option<Id>,
    pub roots: bool,
    pub prefab: Option<Id>,
    pub component: Option<Part>,
    pub property: Option<String>,
    pub after: Option<Id>,
    pub limit: Option<usize>,
}
