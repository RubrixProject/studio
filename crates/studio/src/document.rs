//! The project that somebody works on: what is in it, what is chosen, and how it gets onto the disk.
//!
//! Every change goes through [`Document::apply`], as operations of the authoring core, which the command line and
//! agents use as well. A drag is shown with [`Document::preview`] and becomes one step when it ends.

use crate::camera::Eye;
use crate::stage::{Target, Touched};
use authoring::{
    Asset, Batch, Build, Change, Edit, Editor, Id, Imports, Keeper, News, Node, Past, Project, Record, Result, Step,
    VERSION, storage,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::File;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// How somebody has left the desk. It belongs to this computer and not to the project.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Desk {
    pub scene: Option<Id>,
    pub eyes: BTreeMap<Id, Eye>,
    /// Objects that nobody sees, and objects that a click does not reach.
    pub hidden: BTreeSet<Id>,
    pub locked: BTreeSet<Id>,
    /// Rows of the explorer that show what is below them.
    pub open: BTreeSet<Id>,
}

const DESK: &str = ".studio-cache/desk.json";

impl Desk {
    /// Leaves it in the project for the next time.
    pub fn keep(&self, root: &Path) -> Result<()> {
        storage::write(root, DESK, &serde_json::to_vec(self).map_err(|e| e.to_string())?)
    }
}

/// What is chosen: objects, or one thing of the library.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Choice {
    pub objects: Vec<Target>,
    pub item: Option<Id>,
}

impl Choice {
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty() && self.item.is_none()
    }
    /// The one that was chosen last. Tools look at it first.
    pub fn last(&self) -> Option<Target> {
        self.objects.last().copied()
    }
    pub fn has(&self, target: Target) -> bool {
        self.objects.contains(&target)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Saving {
    Saved,
    Waiting,
    Trouble(String),
}

/// What a person has to hear about.
pub enum Note {
    /// Somebody else has changed the project. `steps` are the places in the history where theirs are. If something of
    /// theirs was `replaced`, the last of them is the step that did so.
    Outside {
        change: Arc<Change>,
        steps: Range<usize>,
        replaced: bool,
    },
    Trouble(String),
    Built(Id, Result<Build>),
}

pub struct Document {
    editor: Editor,
    keeper: Keeper,
    /// As long as this is open, no other Studio opens the project.
    _claim: File,
    pub desk: Desk,
    kept: Desk,
    choice: Choice,
    /// Counts how often something else was chosen.
    chosen: u64,
    /// What was chosen before and after a step.
    choices: HashMap<usize, [Choice; 2]>,
    touched: Touched,
    /// Counts everything that happens to the project, also what is only tried out.
    version: u64,
    tried: Option<Arc<Change>>,
    /// Somebody else has saved, and nothing may happen until both copies of the project know that.
    waiting: bool,
    pub saving: Saving,
    pub save_time: Duration,
}

fn batch(label: &str, edits: Vec<Edit>) -> Batch {
    // A label with a name in it can be too long for the history.
    let label: String = label.chars().filter(|c| !c.is_control()).take(60).collect();
    Batch { version: VERSION, label, edits, preview: false, expected: None }
}

/// The core says which edit of a batch was wrong. People have not seen a batch.
fn plain(why: String) -> String {
    match why.strip_prefix("edit ").and_then(|rest| rest.split_once(": ")) {
        Some((number, rest)) if number.parse::<usize>().is_ok() => rest.into(),
        _ => why,
    }
}

impl Document {
    /// Opens a project. `tell` is called whenever [`Document::notes`] may have something new.
    pub fn open(root: &Path, tell: impl Fn() + Send + 'static) -> Result<Document> {
        let whole = root.canonicalize().map_err(|_| "this folder does not exist".to_owned())?;
        if !whole.join("project.json").is_file() {
            return Err("there is no project.json in this folder".into());
        }
        let claim = storage::claim(&whole)?;
        // Both read the same file, and nobody else of us can write it in between.
        let (editor, copy) = std::thread::scope(|scope| {
            let copy = scope.spawn(|| Editor::open(&whole));
            (Editor::open(&whole), copy.join().unwrap_or_else(|_| Err("reading the project has failed".into())))
        });
        let (editor, copy) = (editor?, copy?);
        if editor.revision() != copy.revision() {
            return Err("somebody else is changing this project right now. Try again".into());
        }
        let desk: Desk = storage::read(&whole, DESK, 16 << 20)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default();
        let saving = if editor.unsaved() == 0 { Saving::Saved } else { Saving::Waiting };
        let keeper = Keeper::new(copy, tell)?;
        if editor.unsaved() > 0 {
            keeper.save();
        }
        Ok(Document {
            editor,
            keeper,
            _claim: claim,
            kept: desk.clone(),
            desk,
            choice: Choice::default(),
            chosen: 1,
            choices: HashMap::new(),
            touched: Touched::default(),
            version: 1,
            tried: None,
            waiting: false,
            saving,
            save_time: Duration::ZERO,
        })
    }

    pub fn editor(&self) -> &Editor {
        &self.editor
    }
    /// Another number whenever anything in the project may be different.
    pub fn version(&self) -> u64 {
        self.version
    }
    fn touch(&mut self, change: &Change) {
        self.touched.note(change);
        self.version += 1;
    }
    pub fn project(&self) -> &Project {
        self.editor.project()
    }
    pub fn record(&self, id: Id) -> Option<&Record> {
        self.project().records.get(&id)
    }
    pub fn node(&self, id: Id) -> Option<&Node> {
        match self.record(id) {
            Some(Record::Object(node)) => Some(node),
            _ => None,
        }
    }
    pub fn name(&self, id: Id) -> &str {
        self.record(id).map_or("", Record::name)
    }
    /// Records of one kind, in the order of their numbers.
    pub fn all<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = (Id, &'a Record)> + 'a {
        self.project().records.iter().filter(move |(_, r)| r.kind() == kind).map(|(id, r)| (*id, r))
    }

    /// Does it, and makes one step of it. Whatever was only shown before is gone.
    pub fn apply(&mut self, label: &str, edits: Vec<Edit>) -> Result<Arc<Change>> {
        self.apply_with(label, edits, &BTreeMap::new())
    }
    /// `sources` are the files that the edits import.
    pub fn apply_with(
        &mut self,
        label: &str,
        edits: Vec<Edit>,
        sources: &BTreeMap<String, Asset>,
    ) -> Result<Arc<Change>> {
        self.cancel();
        if self.waiting {
            return Err("Somebody else has just changed the project. Try again in a moment".into());
        }
        let change = self.editor.apply_with(batch(label, edits), Imports::Ready(sources)).map_err(plain)?;
        if !change.is_nothing() {
            self.touch(&change);
            self.took_step(Step::Did(change.clone()));
        }
        Ok(change)
    }
    fn took_step(&mut self, step: Step) {
        self.keeper.step(step);
        self.saving = Saving::Waiting;
    }
    /// Shows what these edits would do. The next preview or the end of the gesture takes it back.
    pub fn preview(&mut self, edits: Vec<Edit>) -> Result<Arc<Change>> {
        self.cancel();
        let tried = self.editor.try_out(batch("Preview", edits)).map_err(plain)?;
        self.touch(&tried);
        self.tried = Some(tried.clone());
        Ok(tried)
    }
    /// What was imported is in the cache again. The project is the same, but its pictures are not.
    pub fn renewed(&mut self, ids: impl IntoIterator<Item = Id>) {
        self.touched.assets.extend(ids);
        self.version += 1;
    }
    pub fn cancel(&mut self) {
        if let Some(tried) = self.tried.take() {
            self.touch(&tried);
            self.editor.take_back(&tried);
        }
    }
    pub fn is_trying(&self) -> bool {
        self.tried.is_some()
    }

    /// Goes back or forward one step, and chooses again what was chosen then. `seen` is the scene or template that
    /// somebody looks at.
    pub fn travel(&mut self, forward: bool, seen: Option<Id>) -> Result<Arc<Change>> {
        self.cancel();
        if self.waiting {
            return Err("Somebody else has just changed the project. Try again in a moment".into());
        }
        let change = if forward { self.editor.redo() } else { self.editor.undo() }?;
        self.touch(&change);
        self.took_step(if forward { Step::Redid(change.clone()) } else { Step::Undid(change.clone()) });
        match self.choices.get(&(Arc::as_ptr(&change) as usize)) {
            Some(pair) => self.choose(pair[usize::from(forward)].clone()),
            None => {
                let there = |id: &&Id| self.node(**id).is_some_and(|n| Some(n.scene) == seen);
                let found: Vec<Target> =
                    change.records.keys().filter(there).take(1000).map(|id| Target::object(*id)).collect();
                if !found.is_empty() {
                    self.choose(Choice { objects: found, item: None });
                }
            }
        }
        self.forget_lost();
        Ok(change)
    }
    pub fn choice(&self) -> &Choice {
        &self.choice
    }
    /// Another number whenever something else may be chosen.
    pub fn chosen(&self) -> u64 {
        self.chosen
    }
    pub fn choose(&mut self, choice: Choice) {
        if choice != self.choice {
            self.choice = choice;
            self.chosen += 1;
        }
    }
    /// Remembers what was chosen around a step, so that going back restores it.
    pub fn remember(&mut self, change: &Arc<Change>, before: Choice) {
        if self.choices.len() > 1000 {
            self.choices.clear();
        }
        self.choices.insert(Arc::as_ptr(change) as usize, [before, self.choice.clone()]);
    }
    /// Nothing is chosen that does not exist any more.
    pub fn forget_lost(&mut self) {
        let records = &self.editor.project().records;
        let before = (self.choice.objects.len(), self.choice.item);
        self.choice.objects.retain(|t| {
            let Some(Record::Object(node)) = records.get(&t.object) else { return false };
            match t.part {
                None => true,
                Some(part) => {
                    matches!(records.get(&part), Some(Record::Object(n)) if Some(n.scene) == node.prefab)
                }
            }
        });
        if self.choice.item.is_some_and(|id| !records.contains_key(&id)) {
            self.choice.item = None;
        }
        if before != (self.choice.objects.len(), self.choice.item) {
            self.chosen += 1;
        }
    }

    /// What is different since the last time that somebody asked.
    pub fn take_touched(&mut self) -> Touched {
        std::mem::take(&mut self.touched)
    }

    pub fn save(&self) {
        self.keeper.save();
    }
    /// Saves and makes a level for the engine. The answer is a [`Note::Built`].
    pub fn build(&mut self, scene: Id) {
        self.cancel();
        self.keeper.build(scene);
    }

    /// Hears what the background has done.
    pub fn notes(&mut self) -> Vec<Note> {
        let mut notes = Vec::new();
        while let Some(news) = self.keeper.news() {
            match news {
                News::Saved { revision, steps, took } => {
                    self.editor.was_saved(revision, steps);
                    self.save_time = took;
                    self.saving = if self.editor.unsaved() == 0 { Saving::Saved } else { Saving::Waiting };
                }
                News::Changed => {
                    self.cancel();
                    self.waiting = true;
                    self.keeper.catch_up();
                }
                News::Outside { change, history, revision, unsaved, replaced } => {
                    self.cancel();
                    self.waiting = false;
                    let steps = new_steps(&self.editor.history().undo, &history.undo);
                    if let Err(why) = self.editor.take_over(&change, history, revision, unsaved) {
                        // The two copies went different ways. The one on the disk counts.
                        match Editor::open(self.editor.root()) {
                            Ok(editor) => self.editor = editor,
                            Err(_) => notes.push(Note::Trouble(why)),
                        }
                        self.touched.lists = true;
                    }
                    self.touch(&change);
                    self.forget_lost();
                    self.saving = if self.editor.unsaved() == 0 { Saving::Saved } else { Saving::Waiting };
                    if !change.is_nothing() || replaced {
                        notes.push(Note::Outside { change, steps, replaced });
                    }
                }
                News::Trouble(why) => {
                    self.waiting = false;
                    self.saving = Saving::Trouble(why.clone());
                    notes.push(Note::Trouble(why));
                }
                News::Built(scene, build) => notes.push(Note::Built(scene, build)),
            }
        }
        notes
    }

    /// Keeps the desk for the next time, if it is different.
    pub fn keep_desk(&mut self) {
        if self.desk != self.kept && self.desk.keep(self.editor.root()).is_ok() {
            self.kept = self.desk.clone();
        }
    }

    /// Saves everything and ends. An error says what is not in the project file.
    pub fn close(mut self) -> Result<()> {
        self.cancel();
        self.keep_desk();
        self.keeper.finish()
    }

    /// Names that no neighbour has, for things that will lie in these places: `Post`, `Post 2`, `Post 3`.
    pub fn free_names(&self, wanted: &[(&str, Id)]) -> Vec<String> {
        free_names(wanted, |above| self.editor.children(above).iter().map(|id| self.name(*id)))
    }
    pub fn free_name(&self, name: &str, above: Id) -> String {
        self.free_names(&[(name, above)]).pop().unwrap_or_default()
    }
}

/// `Post 12` is number 12 of `Post`, and `Post` is number 1.
fn numbered(name: &str) -> (&str, u64) {
    let stem = name.trim_end_matches(|c: char| c.is_ascii_digit());
    match name[stem.len()..].parse() {
        Ok(number) if stem.ends_with(' ') && !stem.trim_end().is_empty() => (stem.trim_end(), number),
        _ => (name, 1),
    }
}

/// Asks every neighbour only once, however many names are wanted, because there may be a hundred thousand of them.
fn free_names<'a, I: Iterator<Item = &'a str>>(wanted: &[(&'a str, Id)], neighbours: impl Fn(Id) -> I) -> Vec<String> {
    #[derive(Default)]
    struct Family {
        highest: u64,
        /// The wanted numbers, and whether somebody has them.
        taken: BTreeMap<u64, bool>,
    }
    let mut families: HashMap<(Id, &str), Family> = HashMap::new();
    for &(name, above) in wanted {
        let (stem, number) = numbered(name);
        families.entry((above, stem)).or_default().taken.insert(number, false);
    }
    for above in wanted.iter().map(|w| w.1).collect::<BTreeSet<Id>>() {
        for name in neighbours(above) {
            let (stem, number) = numbered(name);
            if let Some(family) = families.get_mut(&(above, stem)) {
                family.highest = family.highest.max(number);
                family.taken.entry(number).and_modify(|taken| *taken = true);
            }
        }
    }
    let mut choose = |&(name, above): &(&'a str, Id)| {
        let (stem, number) = numbered(name);
        let family = families.entry((above, stem)).or_default();
        if !family.taken.insert(number, true).unwrap_or_default() {
            family.highest = family.highest.max(number);
            return name.to_owned();
        }
        family.highest = family.highest.saturating_add(1);
        // Names have an upper length.
        let short = stem.char_indices().map(|(at, _)| at).take_while(|at| *at <= 110).last().unwrap_or(0);
        let stem = if stem.len() > 110 { &stem[..short] } else { stem };
        format!("{stem} {}", family.highest)
    };
    wanted.iter().map(&mut choose).collect()
}

/// The objects that are new in a change and lie in nothing else that is new.
pub fn new_roots(change: &Change) -> Vec<Id> {
    let is_new = |id: Id| matches!(change.records.get(&id), Some([None, Some(_)]));
    change
        .records
        .iter()
        .filter(|(id, pair)| match &pair[1] {
            Some(Record::Object(node)) => is_new(**id) && !node.parent.is_some_and(is_new) && !is_new(node.scene),
            _ => false,
        })
        .map(|(id, _)| *id)
        .collect()
}

/// Where the steps are that only the newer history has. Steps that both know can be before and behind them.
fn new_steps(old: &[Past], new: &[Past]) -> Range<usize> {
    let same = |(a, b): &(&Past, &Past)| a.key().is_some() && a.key() == b.key();
    let before = old.iter().zip(new).take_while(same).count();
    let behind = old[before..].iter().rev().zip(new[before..].iter().rev()).take_while(same).count();
    before..new.len() - behind
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_get_the_next_number() {
        let here = ["Post", "Post 2", "Post 7", "Lamp", "Route 66", "12"];
        let neighbours = |above: Id| here.iter().copied().take(if above == Id(1) { here.len() } else { 0 });
        let names = |wanted: &[&'static str], above: u64| {
            free_names(&wanted.iter().map(|name| (*name, Id(above))).collect::<Vec<_>>(), neighbours)
        };
        assert_eq!(names(&["Post", "Post 2", "Post 3", "Post 7"], 1), ["Post 8", "Post 9", "Post 3", "Post 10"]);
        assert_eq!(names(&["Lamp", "Lamp", "Rope", "Rope"], 1), ["Lamp 2", "Lamp 3", "Rope", "Rope 2"]);
        assert_eq!(names(&["Route 66", "12", ""], 1), ["Route 67", "12 2", ""]);
        assert_eq!(names(&["Post", "Post"], 2), ["Post", "Post 2"]);
        let long = "\u{e9}".repeat(60);
        let copies = free_names(&[(&long, Id(2)), (&long, Id(2))], neighbours);
        assert_eq!(copies, [long.clone(), format!("{} 2", "\u{e9}".repeat(55))]);
    }
}
