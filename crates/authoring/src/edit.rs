//! Transaction journal. Capture the old value once, even if a batch writes
//! the same object many times. Tentative writes are visible to later edits.
use super::*;
use graph::{Children, Frame, moved, node, owner, world};
use std::collections::{BTreeSet, VecDeque};

pub(super) fn transact(
    p: &mut Project,
    root: &Path,
    batch: Batch,
    imports: Imports<'_>,
    index: &mut Children,
) -> Result<Change> {
    if batch.version != VERSION {
        return Err(format!("unsupported operation version {}", batch.version));
    }
    graph::name(&batch.label)?;
    if batch.edits.is_empty() || batch.edits.len() > MAX_RECORDS {
        return Err("a batch needs 1..250000 edits".into());
    }
    let next = p.next;
    let mut tx = Transaction { p, root, old: BTreeMap::new(), index, imports };
    let attempt = batch
        .edits
        .into_iter()
        .enumerate()
        .try_for_each(|(i, op)| tx.apply(op).map_err(|why| format!("edit {}: {why}", i + 1)))
        .and_then(|_| graph::check_change(tx.p, tx.index, &tx.old));
    let after = tx.p.next;
    let (p, index) = (tx.p, tx.index);
    let mut changes = BTreeMap::new();
    for (id, before) in tx.old {
        let current = p.records.get(&id);
        if before.as_ref() == current {
            continue;
        }
        changes.insert(id, [before, current.cloned()]);
    }
    let change = Change::new(batch.label, [next, after], changes);
    if attempt.is_err() || batch.preview {
        for (&id, [before, _]) in &change.records {
            put(p, id, before.clone());
        }
        relink(index, p, &change, 1);
        p.next = next;
    }
    attempt.map(|_| change)
}
pub(super) fn put(p: &mut Project, id: Id, record: Option<Record>) {
    if let Some(record) = record {
        p.records.insert(id, record);
    } else {
        p.records.remove(&id);
    }
}
/// Brings the index from one side of a change to the other one. The project is there already.
pub(super) fn relink(index: &mut Children, p: &Project, change: &Change, from: usize) {
    // Thousands of steps in long lists take longer than a new index.
    if change.records.len() > 1000 {
        *index = graph::children(p);
        return;
    }
    for (&id, pair) in &change.records {
        graph::relink(index, id, owner(pair[from].as_ref()), owner(pair[1 - from].as_ref()));
    }
}

struct Transaction<'a> {
    p: &'a mut Project,
    root: &'a Path,
    old: BTreeMap<Id, Option<Record>>,
    /// Always as it is after the last edit.
    index: &'a mut Children,
    imports: Imports<'a>,
}
impl Transaction<'_> {
    fn touch(&mut self, id: Id) {
        self.old.entry(id).or_insert_with(|| self.p.records.get(&id).cloned());
    }
    fn record(&mut self, id: Id) -> Result<&mut Record> {
        self.touch(id);
        self.p.records.get_mut(&id).ok_or_else(|| format!("missing record {id}"))
    }
    /// Its owner stays the same, see [`Transaction::hang`].
    fn object(&mut self, id: Id) -> Result<&mut Node> {
        match self.record(id)? {
            Record::Object(n) => Ok(n),
            _ => Err(format!("{id} is not an object")),
        }
    }
    /// Gives an object another parent.
    fn hang(&mut self, id: Id, parent: Option<Id>) -> Result<()> {
        let n = self.object(id)?;
        let from = n.parent.unwrap_or(n.scene);
        n.parent = parent;
        let to = parent.unwrap_or(n.scene);
        graph::relink(self.index, id, Some(from), Some(to));
        Ok(())
    }
    fn add(&mut self, id: Option<Id>, r: Record) -> Result<Id> {
        let id = id.unwrap_or(self.p.next);
        if id.0 == 0 || self.p.records.contains_key(&id) || self.old.get(&id).is_some_and(Option::is_some) {
            return Err(format!("duplicate or reserved id {id}"));
        }
        if self.p.records.len() >= MAX_RECORDS {
            return Err("more than 250000 records".into());
        }
        self.p.next = self.p.next.max(Id(id.0.checked_add(1).ok_or("no ids left")?));
        self.touch(id);
        graph::relink(self.index, id, None, owner(Some(&r)));
        self.p.records.insert(id, r);
        Ok(id)
    }
    fn subtree(&self, id: Id) -> Result<Vec<Id>> {
        if !self.p.records.contains_key(&id) {
            return Err(format!("missing record {id}"));
        }
        let mut todo = VecDeque::from([id]);
        let mut out = Vec::new();
        while let Some(key) = todo.pop_front() {
            if out.len() >= self.p.records.len() {
                return Err("cycle in subtree".into());
            }
            out.push(key);
            if let Some(list) = self.index.get(&key) {
                todo.extend(list);
            }
        }
        Ok(out)
    }
    fn copy(
        &mut self,
        source: Id,
        wanted: Option<Id>,
        name: String,
        offset: Point,
        template: Option<Id>,
    ) -> Result<()> {
        let mut remap = BTreeMap::new();
        for old in self.subtree(source)? {
            let mut n = node(self.p, old)?.clone();
            if let Some(id) = template {
                n.scene = id;
            }
            if old == source {
                n.name = name.clone();
                if template.is_some() {
                    n.parent = None;
                    n.transform.position = [0.; 3];
                }
                for (p, d) in n.transform.position.iter_mut().zip(offset) {
                    *p += d;
                }
            } else if let Some(parent) = n.parent {
                n.parent = Some(*remap.get(&parent).ok_or("missing copied parent")?);
            }
            let new = self.add(if old == source { wanted } else { None }, Record::Object(Box::new(n)))?;
            remap.insert(old, new);
        }
        for &new in remap.values() {
            for value in self.object(new)?.properties.values_mut() {
                if let Property::Link { link } = value
                    && let Some(&id) = remap.get(link)
                {
                    *link = id;
                }
            }
        }
        Ok(())
    }
    fn read(&self, source: &str) -> Result<Asset> {
        match self.imports {
            Imports::Refused => Err("import permission required".into()),
            Imports::Allowed => storage::model_asset(self.root, source),
            Imports::Ready(all) => all.get(source).cloned().ok_or_else(|| format!("{source} was not read yet")),
        }
    }
    fn local(&self, absolute: Frame, parent: Option<Id>) -> Result<Transform> {
        Ok(if let Some(p) = parent { absolute.relative(world(self.p, p)?) } else { absolute }.transform())
    }
    fn apply(&mut self, op: Edit) -> Result<()> {
        use Edit::*;
        match op {
            Scene { id, name } => {
                self.add(
                    id,
                    Record::Scene {
                        name,
                        environment: Default::default(),
                        spawn: [0.; 3],
                        module: None,
                        argument: None,
                    },
                )?;
            }
            Prefab { id, name } => {
                self.add(id, Record::Prefab { name })?;
            }
            Capture { id, name, source } => {
                let prefab = self.add(id, Record::Prefab { name: name.clone() })?;
                self.copy(source, None, name, [0.; 3], Some(prefab))?;
            }
            Create { id, name, scene, parent, transform, parts, prefab } => {
                self.add(
                    id,
                    Record::Object(Box::new(Node {
                        name,
                        scene,
                        parent,
                        transform,
                        parts,
                        prefab,
                        overrides: BTreeMap::new(),
                        properties: BTreeMap::new(),
                    })),
                )?;
            }
            Grid { name, scene, parent, transform, parts, prefab, counts, step } => {
                let count =
                    counts.iter().try_fold(1usize, |n, &v| n.checked_mul(v as usize)).ok_or("grid overflows")?;
                if count == 0 || count > MAX_RECORDS - self.p.records.len() {
                    return Err("grid exceeds the project limit or has a zero axis".into());
                }
                let [nx, ny, nz] = counts;
                for z in 0..nz {
                    for y in 0..ny {
                        for x in 0..nx {
                            let mut t = transform;
                            for (axis, u) in [x, y, z].into_iter().enumerate() {
                                t.position[axis] += step[axis] * u as f32;
                            }
                            self.apply(Create {
                                id: None,
                                name: format!("{name} {x}.{y}.{z}"),
                                scene,
                                parent,
                                transform: t,
                                parts: parts.clone(),
                                prefab,
                            })?;
                        }
                    }
                }
            }
            Instantiate { id, name, scene, parent, prefab, transform } => self.apply(Create {
                id,
                name,
                scene,
                parent,
                prefab: Some(prefab),
                transform,
                parts: Parts::default(),
            })?,
            Override { id, child, values } => {
                let n = self.object(id)?;
                if let Some(values) = values {
                    n.overrides.insert(child, values);
                } else {
                    n.overrides.remove(&child);
                }
            }
            Duplicate { source, id, name, offset } => self.copy(source, id, name, offset.unwrap_or_default(), None)?,
            Group { id, name, ids } => {
                let first = node(self.p, *ids.first().ok_or("select siblings to group")?)?;
                let (scene, parent) = (first.scene, first.parent);
                let group = self.add(
                    id,
                    Record::Object(Box::new(Node {
                        name,
                        scene,
                        parent,
                        transform: Default::default(),
                        parts: Default::default(),
                        prefab: None,
                        overrides: BTreeMap::new(),
                        properties: BTreeMap::new(),
                    })),
                )?;
                for id in ids {
                    let n = self.object(id)?;
                    if (scene, parent) != (n.scene, n.parent) {
                        return Err("group requires distinct siblings".into());
                    }
                    self.hang(id, Some(group))?;
                }
            }
            Delete { id } => {
                let from = owner(self.p.records.get(&id));
                for key in self.subtree(id)? {
                    self.touch(key);
                    self.p.records.remove(&key);
                    self.index.remove(&key);
                }
                graph::relink(self.index, id, from, None);
            }
            Rename { id, name } => match self.record(id)? {
                Record::Scene { name: dst, .. }
                | Record::Prefab { name: dst }
                | Record::Material { name: dst, .. }
                | Record::Asset { name: dst, .. } => *dst = name,
                Record::Object(n) => n.name = name,
            },
            Parent { id, parent, keep_world } => {
                let transform = if keep_world { Some(self.local(world(self.p, id)?, parent)?) } else { None };
                self.hang(id, parent)?;
                if let Some(t) = transform {
                    self.object(id)?.transform = t;
                }
            }
            Transform { id, mut values, world: global } => {
                if global {
                    let mut t = world(self.p, id)?.transform();
                    moved(&mut t, values);
                    let t = self.local(Frame::from_transform(t), node(self.p, id)?.parent)?;
                    // Whoever moves something does not want other last digits in its rotation.
                    values.position = values.position.map(|_| t.position);
                    values.rotation = values.rotation.map(|_| t.rotation);
                    values.scale = values.scale.map(|_| t.scale);
                }
                moved(&mut self.object(id)?.transform, values);
            }
            Translate { ids, offset } => {
                let mut unique = BTreeSet::new();
                for id in ids {
                    if !unique.insert(id) {
                        return Err(format!("duplicate selection {id}"));
                    }
                    for (v, d) in self.object(id)?.transform.position.iter_mut().zip(offset) {
                        *v += d;
                    }
                }
            }
            Set { id, parts } => {
                let p = &mut self.object(id)?.parts;
                if parts.visual.is_some() {
                    p.visual = parts.visual
                }
                if parts.body.is_some() {
                    p.body = parts.body
                }
                if parts.lamp.is_some() {
                    p.lamp = parts.lamp
                }
                if parts.camera.is_some() {
                    p.camera = parts.camera
                }
            }
            Remove { id, part } => {
                let p = &mut self.object(id)?.parts;
                match part {
                    Part::Visual => p.visual = None,
                    Part::Body => p.body = None,
                    Part::Lamp => p.lamp = None,
                    Part::Camera => p.camera = None,
                }
            }
            Property { id, key, value } => {
                let n = self.object(id)?;
                if let Some(v) = value {
                    n.properties.insert(key, v);
                } else {
                    n.properties.remove(&key);
                }
            }
            Material { id, name, paint } => {
                self.add(id, Record::Material { name, paint })?;
            }
            Paint { id, paint } => {
                let Record::Material { paint: dst, .. } = self.record(id)? else {
                    return Err(format!("expected material {id}"));
                };
                *dst = paint;
            }
            Environment { scene, values } => {
                let Record::Scene { environment, .. } = self.record(scene)? else {
                    return Err(format!("expected scene {scene}"));
                };
                *environment = values;
            }
            Spawn { scene, position } => {
                let Record::Scene { spawn, .. } = self.record(scene)? else {
                    return Err(format!("expected scene {scene}"));
                };
                *spawn = position;
            }
            Game { scene, module, argument } => {
                if let Some(file) = &module {
                    storage::check_game(self.root, file)?;
                }
                let Record::Scene { module: dst, argument: args, .. } = self.record(scene)? else {
                    return Err(format!("expected scene {scene}"));
                };
                *dst = module;
                *args = argument;
            }
            Import { id, name, source } => {
                let asset = self.read(&source)?;
                self.add(id, Record::Asset { name, asset })?;
            }
            Reimport { id } => {
                let Some(Record::Asset { asset, .. }) = self.p.records.get(&id) else {
                    return Err(format!("expected asset {id}"));
                };
                let new = self.read(&asset.source)?;
                if let Record::Asset { asset, .. } = self.record(id)? {
                    *asset = new;
                }
            }
        }
        Ok(())
    }
}
