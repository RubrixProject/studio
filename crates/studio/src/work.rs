//! What all panels share: the open project with the picture of its scene, and what belongs to the whole program.

use crate::actions::{self, New, Plan};
use crate::camera::Eye;
use crate::commands::Command;
use crate::document::{Choice, Document, Saving, new_roots};
use crate::panels::{drawer, explorer, library, properties};
use crate::prefs::Prefs;
use crate::stage::{Stage, Target};
use crate::viewport::Viewport;
use crate::{look::fields::Touch, pictures::Pictured};
use authoring::{Asset, Change, Edit, Environment, History, Id, Record, Result, storage};
use glam::Vec3;
use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

/// Something that only the window can do.
#[derive(Clone, Debug, PartialEq)]
pub enum Order {
    /// Asks the person. The answer comes back to [`App::answer`](crate::app::App::answer).
    Ask(Question),
    /// Shows a folder in the program that the system has for that.
    Show(PathBuf),
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Question {
    Open,
    New,
    Import,
}

/// What somebody drags out of the library.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dragged {
    New(New),
    Material(Id),
    Image(Id),
    /// Everything that is chosen, by the row of one of them.
    Objects,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Bad,
}

/// What somebody can do about a notice.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// Takes back the step that the notice speaks of. The project had this version after it.
    Undo(u64),
    /// Opens this template.
    Edit(Id),
    Output,
}

impl Act {
    /// Would it still do what the notice says? Somebody may have gone on since then.
    pub fn is_open(self, work: &Work) -> bool {
        match self {
            Act::Undo(version) => work.doc.version() == version,
            Act::Edit(id) => work.doc.record(id).is_some() && work.inner.as_ref().is_none_or(|inner| inner.id != id),
            Act::Output => true,
        }
    }
}

/// A few words at the edge of the world, for a moment.
#[derive(Clone, Debug)]
pub struct Notice {
    pub tone: Tone,
    pub text: String,
    pub more: String,
    pub acts: Vec<(&'static str, Act)>,
    pub until: f64,
}

/// What belongs to the program and not to a project.
pub struct Host {
    pub prefs: Prefs,
    pub notices: Vec<Notice>,
    /// Commands that somebody gave. They happen when all panels are drawn, so that no panel sees half of it.
    pub commands: Vec<Command>,
    pub orders: Vec<Order>,
    /// Models and images that somebody wants to read from their files again.
    pub reimport: Vec<Id>,
    pub pictures: Pictured,
    /// The pointer stays where it is, because somebody looks around.
    pub hold: bool,
    pub now: f64,
    /// Pixels for each point.
    pub points: f32,
    /// Wakes the window from any thread.
    pub wake: Arc<dyn Fn() + Send + Sync>,
}

impl Host {
    pub fn new(prefs: Prefs, pictures: Pictured, wake: Arc<dyn Fn() + Send + Sync>) -> Host {
        Host {
            prefs,
            notices: Vec::new(),
            commands: Vec::new(),
            orders: Vec::new(),
            reimport: Vec::new(),
            pictures,
            hold: false,
            now: 0.0,
            points: 1.0,
            wake,
        }
    }
    pub fn tell(&mut self, text: impl Into<String>) {
        self.notice(Tone::Plain, text, "", Vec::new());
    }
    pub fn complain(&mut self, why: impl Into<String>) {
        self.notice(Tone::Bad, sentence(&why.into()), "", Vec::new());
    }
    pub fn notice(&mut self, tone: Tone, text: impl Into<String>, more: &str, acts: Vec<(&'static str, Act)>) {
        let text = text.into();
        // The same words twice help nobody.
        self.notices.retain(|n| n.text != text);
        let reading = 3.5 + (text.len() + more.len()) as f64 * 0.045 + if acts.is_empty() { 0.0 } else { 4.0 };
        let until = self.now + if tone == Tone::Bad { reading * 1.6 } else { reading };
        self.notices.push(Notice { tone, text, more: more.into(), acts, until });
        if self.notices.len() > 4 {
            self.notices.remove(0);
        }
    }
    pub fn command(&mut self, command: Command) {
        self.commands.push(command);
    }
}

/// Errors of the core begin small and end without a dot. People get a sentence.
pub fn sentence(why: &str) -> String {
    let mut letters = why.trim().chars();
    letters.next().map_or_else(String::new, |first| first.to_uppercase().chain(letters).collect())
}

/// Names of everything that is not an object. Panels show them all the time, so nobody looks through the whole project
/// for them.
#[derive(Default)]
pub struct Lists {
    pub scenes: Vec<(Id, String)>,
    pub templates: Vec<(Id, String)>,
    pub materials: Vec<(Id, String)>,
    pub models: Vec<(Id, String)>,
    pub images: Vec<(Id, String)>,
    pub objects: usize,
}

impl Lists {
    fn of(doc: &Document) -> Lists {
        let mut lists = Lists::default();
        for (&id, record) in &doc.project().records {
            let list = match record {
                Record::Object(_) => {
                    lists.objects += 1;
                    continue;
                }
                Record::Scene { .. } => &mut lists.scenes,
                Record::Prefab { .. } => &mut lists.templates,
                Record::Material { .. } => &mut lists.materials,
                Record::Asset { .. } if actions::is_image(record) => &mut lists.images,
                Record::Asset { .. } => &mut lists.models,
            };
            list.push((id, record.name().to_owned()));
        }
        for list in [&mut lists.templates, &mut lists.materials, &mut lists.models, &mut lists.images] {
            list.sort_by_cached_key(|(_, name)| name.to_lowercase());
        }
        lists
    }
}

/// A template that somebody works on by itself.
pub struct Inner {
    pub stage: Stage,
    pub id: Id,
    /// To be there again afterwards.
    eye: Eye,
    choice: Choice,
}

/// Which panel the keyboard belongs to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    #[default]
    World,
    Explorer,
}

/// Something that somebody did not ask for: changes by another program.
pub struct Outside {
    pub things: BTreeSet<Id>,
    /// Their steps by their names on the disk, and what the last one is called. The first one is at this place in the
    /// history. There are none if a program has written the file without a history.
    pub steps: HashSet<String>,
    pub first: usize,
    pub label: String,
    /// The other program had changed the same as Studio. Its version is in the history, and the only step here is the
    /// one that put the version of Studio on top.
    pub replaced: bool,
}

/// What is left of an outside change in the project as it is now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Left {
    pub theirs: usize,
    /// So many steps of this person came after the first one of theirs.
    pub mine: usize,
    /// How long the history was right after the last one of theirs.
    pub last: usize,
}

impl Outside {
    /// Nothing if all of it was taken back.
    pub fn left(&self, history: &History) -> Option<Left> {
        let mut left = Left { last: history.undo.len(), ..Left::default() };
        for (past, n) in history.undo.get(self.first..).unwrap_or_default().iter().zip(self.first + 1..) {
            if past.key().is_some_and(|key| self.steps.contains(key)) {
                (left.theirs, left.last) = (left.theirs + 1, n);
            } else {
                left.mine += 1;
            }
        }
        (left.theirs > 0 || self.steps.is_empty()).then_some(left)
    }
}

/// A line that a game or Studio has written.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub from: Arc<str>,
    pub level: Level,
    pub text: String,
    pub tick: Option<u64>,
    /// So many times behind each other.
    pub times: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Debug,
    Plain,
    Good,
    Warning,
    Bad,
}

const MOST_LINES: usize = 5000;

pub struct Work {
    pub doc: Document,
    /// The scene, also while somebody works on a template.
    outer: Stage,
    pub inner: Option<Inner>,
    pub view: Viewport,
    pub lists: Lists,
    pub active: Place,
    /// How the game runs right now, if somebody plays.
    pub plays: Option<crate::play::Kind>,
    pub outside: Option<Outside>,
    /// Names of steps that other programs have made.
    pub foreign: HashSet<String>,
    pub lines: VecDeque<Line>,
    /// Counts all lines that ever came, so that a list notices new ones.
    pub written: usize,
    pub copied: Vec<Id>,
    unreachable: HashSet<Id>,
    settled: u64,
    /// Counts how often a list of things has become a different one.
    pub listed: u64,
    /// Things of the library that look different now.
    pub restyled: Vec<Id>,
    /// Answers of the thread that imports again what is missing in the cache.
    mended: Option<Receiver<(Id, Result<()>)>>,
    /// Why something could not be imported again.
    broken: BTreeMap<Id, String>,
    pub explorer: explorer::State,
    pub library: library::State,
    pub properties: properties::State,
    pub drawer: drawer::State,
}

impl Work {
    /// Opens a project. Takes a moment, so it belongs into the background.
    pub fn open(root: &Path, tell: impl Fn() + Send + 'static) -> Result<Work> {
        let mut doc = Document::open(root, tell)?;
        let lists = Lists::of(&doc);
        let known = |id: &Id| lists.scenes.iter().any(|(scene, _)| scene == id);
        let scene = doc.desk.scene.filter(known).or(lists.scenes.first().map(|(id, _)| *id));
        doc.desk.scene = scene;
        let outer = match scene {
            Some(scene) => Stage::new(doc.editor(), scene, doc.desk.hidden.clone(), Environment::default())?,
            None => Stage::default(),
        };
        let mut work = Work {
            doc,
            outer,
            inner: None,
            view: Viewport::default(),
            lists,
            active: Place::World,
            plays: None,
            outside: None,
            foreign: HashSet::new(),
            lines: VecDeque::new(),
            written: 0,
            copied: Vec::new(),
            unreachable: HashSet::new(),
            settled: 0,
            listed: 1,
            restyled: Vec::new(),
            mended: None,
            broken: BTreeMap::new(),
            explorer: explorer::State::default(),
            library: library::State::default(),
            properties: properties::State::default(),
            drawer: drawer::State::default(),
        };
        work.view.eye = work.first_eye();
        work.look_for_locks();
        Ok(work)
    }

    /// Where somebody was the last time, or what a camera of the scene shows, or everything.
    fn first_eye(&self) -> Eye {
        let kept = self.doc.desk.scene.and_then(|scene| self.doc.desk.eyes.get(&scene));
        if let Some(eye) = kept {
            return *eye;
        }
        if let Some(camera) = self.outer.cameras().values().next() {
            return Eye::towards(camera.eye.into(), camera.target.into(), camera.fov);
        }
        let whole = self.outer.whole();
        let eye = Eye::default();
        if whole.is_empty() { eye } else { eye.framing(whole.centre(), whole.size().length() / 2.0, 1.6) }
    }

    /// The scene or the template that can be seen.
    pub fn seen(&self) -> Option<Id> {
        self.stage().of()
    }
    pub fn scene(&self) -> Option<Id> {
        self.doc.desk.scene
    }
    pub fn stage(&self) -> &Stage {
        self.inner.as_ref().map_or(&self.outer, |inner| &inner.stage)
    }
    pub fn stage_mut(&mut self) -> &mut Stage {
        self.inner.as_mut().map_or(&mut self.outer, |inner| &mut inner.stage)
    }
    /// How often the scene uses a template.
    pub fn count_of(&self, template: Id) -> usize {
        self.outer.count_of(template)
    }
    /// The picture and the project behind it.
    pub fn both(&mut self) -> (&mut Stage, &Document) {
        (self.inner.as_mut().map_or(&mut self.outer, |inner| &mut inner.stage), &self.doc)
    }

    /// Takes over whatever happened to the project: into the pictures and into the lists.
    pub fn settle(&mut self) {
        if self.settled == self.doc.version() {
            return;
        }
        self.settled = self.doc.version();
        let touched = self.doc.take_touched();
        let stages = [Some(&mut self.outer), self.inner.as_mut().map(|inner| &mut inner.stage)];
        let mut troubles = Vec::new();
        for stage in stages.into_iter().flatten() {
            troubles.extend(stage.refresh(self.doc.editor(), &touched).err());
        }
        for why in troubles {
            self.write("Studio", Level::Bad, sentence(&why), None);
        }
        if touched.lists || !touched.heads.is_empty() || !touched.paints.is_empty() || !touched.assets.is_empty() {
            self.lists = Lists::of(&self.doc);
            self.listed += 1;
            self.look_for_locks();
        }
        self.restyled.extend(touched.paints.iter().chain(&touched.assets).chain(&touched.inside));
        let is_gone = |doc: &Document, id: Option<Id>| id.is_some_and(|id| doc.record(id).is_none());
        if is_gone(&self.doc, self.inner.as_ref().map(|inner| inner.id)) {
            self.leave();
        }
        if is_gone(&self.doc, self.scene()) || self.scene().is_none() && !self.lists.scenes.is_empty() {
            let next = self.lists.scenes.first().map(|(id, _)| *id);
            self.doc.desk.scene = None;
            match next {
                Some(scene) => drop(self.go_to(scene)),
                None => self.outer = Stage::default(),
            }
        }
    }

    /// Shows another scene.
    pub fn go_to(&mut self, scene: Id) -> Result<()> {
        self.leave();
        if self.scene() == Some(scene) {
            return Ok(());
        }
        self.keep_eye();
        self.outer = Stage::new(self.doc.editor(), scene, self.doc.desk.hidden.clone(), Environment::default())?;
        self.doc.desk.scene = Some(scene);
        self.doc.choose(Choice::default());
        self.view.jump(self.first_eye());
        Ok(())
    }
    pub fn keep_eye(&mut self) {
        let eye = self.inner.as_ref().map_or(self.view.eye, |inner| inner.eye);
        if let Some(scene) = self.scene() {
            self.doc.desk.eyes.insert(scene, eye);
        }
    }

    /// Shows a template by itself, under the sky of the scene.
    pub fn enter(&mut self, template: Id) -> Result<()> {
        if self.inner.as_ref().is_some_and(|inner| inner.id == template) {
            return Ok(());
        }
        self.leave();
        // Most of them have a single object with everything else below it, and nobody comes to see one closed row.
        let roots = self.doc.editor().children(template);
        if roots.len() <= 8 {
            self.doc.desk.open.extend(roots.to_vec());
        }
        let sky = match self.scene().and_then(|id| self.doc.record(id)) {
            Some(Record::Scene { environment, .. }) => environment.clone(),
            _ => Environment::default(),
        };
        let stage = Stage::new(self.doc.editor(), template, self.doc.desk.hidden.clone(), sky)?;
        let whole = stage.whole();
        let (eye, choice) = (self.view.eye, self.doc.choice().clone());
        self.inner = Some(Inner { stage, id: template, eye, choice });
        self.doc.choose(Choice::default());
        let start = Eye::towards(Vec3::new(5.0, 4.0, 8.0), Vec3::ZERO, 45.0);
        let whole =
            if whole.is_empty() { crate::pick::Bounds::of([Vec3::splat(-2.0), Vec3::splat(2.0)]) } else { whole };
        self.view.jump(start.framing(whole.centre(), whole.size().length() / 2.0, self.view.aspect()));
        Ok(())
    }
    pub fn leave(&mut self) {
        if let Some(inner) = self.inner.take() {
            self.view.jump(inner.eye);
            self.doc.choose(inner.choice);
            self.doc.forget_lost();
        }
    }

    /// Can a click in the world reach it?
    pub fn is_reachable(&self, id: Id) -> bool {
        !self.unreachable.contains(&id)
    }
    fn look_for_locks(&mut self) {
        fn below(doc: &Document, id: Id, all: &mut HashSet<Id>) {
            if all.insert(id) {
                doc.editor().children(id).iter().for_each(|id| below(doc, *id, all));
            }
        }
        let mut all = HashSet::new();
        self.doc.desk.locked.iter().for_each(|id| below(&self.doc, *id, &mut all));
        self.unreachable = all;
    }
    pub fn lock(&mut self, ids: &[Id], lock: bool) {
        for id in ids {
            if lock {
                self.doc.desk.locked.insert(*id);
            } else {
                self.doc.desk.locked.remove(id);
            }
        }
        self.look_for_locks();
    }
    pub fn hide(&mut self, ids: &[Id], hide: bool) {
        for &id in ids {
            if hide {
                self.doc.desk.hidden.insert(id);
            } else {
                self.doc.desk.hidden.remove(&id);
            }
            for stage in
                [Some(&mut self.outer), self.inner.as_mut().map(|inner| &mut inner.stage)].into_iter().flatten()
            {
                let _ = stage.hide(self.doc.editor(), id, hide);
            }
        }
    }

    pub fn choose(&mut self, objects: Vec<Target>) {
        self.doc.choose(Choice { objects, item: None });
    }
    pub fn choose_item(&mut self, id: Id) {
        self.doc.choose(Choice { objects: Vec::new(), item: Some(id) });
    }
    /// Adds it to what is chosen, or takes it away.
    pub fn toggle(&mut self, target: Target) {
        let mut objects = self.doc.choice().objects.clone();
        match objects.iter().position(|t| *t == target) {
            Some(n) => drop(objects.remove(n)),
            None => objects.push(target),
        }
        self.choose(objects);
    }

    /// Makes one step of a plan. What was chosen stays chosen, as far as it is still there.
    pub fn apply(&mut self, host: &mut Host, plan: Option<Plan>) -> Option<Arc<Change>> {
        self.apply_and(host, plan, false)
    }
    /// The same, and whatever is new is chosen afterwards.
    pub fn apply_new(&mut self, host: &mut Host, plan: Option<Plan>) -> Option<Arc<Change>> {
        self.apply_and(host, plan, true)
    }
    fn apply_and(&mut self, host: &mut Host, plan: Option<Plan>, choose_new: bool) -> Option<Arc<Change>> {
        self.finish(host);
        let (label, edits) = plan?;
        let before = self.doc.choice().clone();
        match self.doc.apply(&label, edits) {
            Ok(change) => {
                self.took(&change, before, choose_new);
                Some(change)
            }
            Err(why) => {
                host.complain(why);
                None
            }
        }
    }
    /// After a step: chooses what is there, and remembers it for the way back.
    pub fn took(&mut self, change: &Arc<Change>, before: Choice, choose_new: bool) {
        self.doc.forget_lost();
        if choose_new {
            let new: Vec<Target> = new_roots(change).into_iter().map(Target::object).collect();
            if !new.is_empty() {
                self.choose(new);
            }
        }
        self.doc.remember(change, before);
        self.settle();
    }

    /// One step back or forward.
    pub fn travel(&mut self, host: &mut Host, forward: bool) -> bool {
        self.finish(host);
        let seen = self.seen();
        let gone = self.doc.travel(forward, seen);
        self.settle();
        match gone {
            Ok(change) => {
                let words = if forward { "Again" } else { "Undone" };
                host.tell(format!("{words}: {}", change.label));
                true
            }
            Err(why) => {
                host.complain(why);
                false
            }
        }
    }
    /// Goes to the place in the history that has so many steps before it.
    pub fn travel_to(&mut self, host: &mut Host, steps: usize) {
        self.finish(host);
        loop {
            let now = self.doc.editor().history().undo.len();
            if now == steps {
                break;
            }
            let seen = self.seen();
            if let Err(why) = self.doc.travel(now < steps, seen) {
                host.complain(why);
                break;
            }
        }
        self.settle();
    }

    /// Follows what somebody does with a field: shows it while they try, and makes a step of it when they are done.
    pub fn touch<T>(
        &mut self,
        host: &mut Host,
        touch: Touch<T>,
        label: &str,
        edits: impl FnOnce(&Document, T) -> Vec<Edit>,
    ) {
        match touch {
            Touch::Nothing => {}
            Touch::Trying(value) => {
                // Relative values count from what was there before.
                self.doc.cancel();
                let edits = edits(&self.doc, value);
                let _ = self.doc.preview(edits);
            }
            Touch::Done(value) => {
                self.doc.cancel();
                let edits = edits(&self.doc, value);
                self.apply(host, Some((label.into(), edits)));
            }
            Touch::Back => self.doc.cancel(),
        }
    }

    /// Ends whatever is under way in the world, so that the next step does not mix with it.
    pub fn finish(&mut self, host: &mut Host) {
        let mut view = std::mem::take(&mut self.view);
        view.finish(self, host);
        self.view = view;
    }

    /// Adds something in the middle of what can be seen.
    pub fn add(&mut self, host: &mut Host, new: New) {
        self.finish(host);
        let Some(scene) = self.seen() else { return };
        let at = self.view.free_place(self, host, new);
        let transform = authoring::Transform { position: actions::tidy(at), ..Default::default() };
        let edit = new.edit(&self.doc, scene, None, transform);
        let label = format!("Add {}", new.name(&self.doc));
        self.apply_new(host, Some((label, vec![edit])));
        self.active = Place::World;
    }

    pub fn write(&mut self, from: &str, level: Level, text: String, tick: Option<u64>) {
        self.written += 1;
        if let Some(last) = self.lines.back_mut()
            && (&*last.from, last.level, &last.text) == (from, level, &text)
        {
            last.times += 1;
            return;
        }
        // Most lines come from the same few places.
        let from = self.lines.back().filter(|l| &*l.from == from).map_or_else(|| from.into(), |l| l.from.clone());
        self.lines.push_back(Line { from, level, text, tick, times: 1 });
        if self.lines.len() > MOST_LINES {
            self.lines.pop_front();
        }
    }

    /// Imports again whatever is not in the cache. That is normal in a project that comes from version control, because
    /// the cache does not travel with it. The project itself stays as it is.
    pub fn mend(&mut self, wake: Arc<dyn Fn() + Send + Sync>) {
        let root = self.doc.editor().root().to_owned();
        let assets = self.doc.all("asset").filter_map(|(id, record)| match record {
            Record::Asset { asset, .. } => Some((id, asset.clone())),
            _ => None,
        });
        let assets: Vec<(Id, Asset)> = assets.collect();
        if assets.is_empty() {
            return;
        }
        let (tell, mended) = channel();
        std::thread::spawn(move || {
            for (id, asset) in assets.into_iter().filter(|(_, asset)| !storage::is_cached(&root, asset)) {
                let again = storage::model_asset(&root, &asset.source).and_then(|new| {
                    let changed = || format!("{} has changed since it was imported", asset.source);
                    if new == asset { Ok(()) } else { Err(changed()) }
                });
                if tell.send((id, again)).is_err() {
                    return;
                }
                wake();
            }
        });
        self.mended = Some(mended);
    }
    /// Shows what the thread has brought back so far.
    pub fn hear_of_mended(&mut self) {
        let Some(mended) = &self.mended else { return };
        let heard: Vec<(Id, Result<()>)> = mended.try_iter().collect();
        let good = heard.iter().filter(|(_, result)| result.is_ok()).map(|(id, _)| *id);
        self.imported(good.collect());
        self.broken.extend(heard.into_iter().filter_map(|(id, result)| Some((id, result.err()?))));
    }
    /// These have their data again.
    pub fn imported(&mut self, ids: Vec<Id>) {
        if !ids.is_empty() {
            ids.iter().for_each(|id| drop(self.broken.remove(id)));
            self.doc.renewed(ids);
        }
    }

    /// Everything that is wrong at the moment: what, and which record it is about.
    pub fn problems(&self) -> Vec<(String, Option<Id>)> {
        let mut all: Vec<(String, Option<Id>)> = Vec::new();
        if let Saving::Trouble(why) = &self.doc.saving {
            all.push((format!("Not saved: {why}"), None));
        }
        let mut shown = BTreeMap::new();
        for stage in [Some(&self.outer), self.inner.as_ref().map(|inner| &inner.stage)].into_iter().flatten() {
            shown.extend(&stage.troubles);
        }
        // This is the better reason, and also there for things that nobody uses in this scene.
        shown.extend(self.broken.iter().filter(|(id, _)| self.doc.record(**id).is_some()));
        all.extend(
            shown.into_iter().map(|(&id, why)| (format!("{} cannot be shown: {why}", self.doc.name(id)), Some(id))),
        );
        all
    }

    /// For moments when nobody waits.
    pub fn tidy(&mut self) {
        self.outer.tidy();
        self.keep_eye();
        self.doc.keep_desk();
    }
}
