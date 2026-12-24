//! Local and world transforms, reference validation and prefab resolution.
use super::*;
use glam::{EulerRot, Quat, Vec3};

pub fn node(project: &Project, id: Id) -> Result<&Node> {
    match project.records.get(&id) {
        Some(Record::Object(n)) => Ok(n),
        Some(other) => Err(format!("{id} is a {}, expected object", other.kind())),
        None => Err(format!("missing object {id}")),
    }
}
pub fn name(s: &str) -> Result<()> {
    if s.trim().is_empty() || s.len() > 128 || s.chars().any(char::is_control) {
        return Err("names must contain 1 to 128 printable bytes".into());
    }
    Ok(())
}
pub fn colour(s: &str) -> Result<u32> {
    if s.len() == 7
        && let Some(code) = s.strip_prefix('#')
        && code.bytes().all(|n| n.is_ascii_hexdigit())
        && let Ok(v) = u32::from_str_radix(code, 16)
    {
        return Ok(v);
    }
    Err(format!("invalid colour {s:?}, use #rrggbb"))
}

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub position: Vec3,
    pub rotation: Quat,
    pub scale: Vec3,
}
impl Frame {
    pub fn from_transform(t: Transform) -> Self {
        let [x, y, z] = t.rotation.map(f32::to_radians);
        Self { position: t.position.into(), rotation: Quat::from_euler(EulerRot::XYZ, x, y, z), scale: t.scale.into() }
    }
    pub fn child(self, local: Self) -> Self {
        Self {
            position: self.position + self.rotation * (self.scale * local.position),
            rotation: (self.rotation * local.rotation).normalize(),
            scale: self.scale * local.scale,
        }
    }
    pub fn relative(self, parent: Self) -> Self {
        let back = parent.rotation.conjugate();
        Self {
            position: (back * (self.position - parent.position)) / parent.scale,
            rotation: (back * self.rotation).normalize(),
            scale: self.scale / parent.scale,
        }
    }
    pub fn transform(self) -> Transform {
        let (x, y, z) = self.rotation.to_euler(EulerRot::XYZ);
        Transform { position: self.position.into(), rotation: [x, y, z].map(f32::to_degrees), scale: self.scale.into() }
    }
    /// Where the solid form of an object here is.
    pub fn body(self, b: &Body) -> Self {
        self.child(Self::from_transform(Transform { position: b.offset, scale: b.size, ..Default::default() }))
    }
    pub fn pose(self) -> level_format::Pose {
        level_format::Pose { at: self.position.into(), rotation: self.rotation.to_array(), scale: self.scale.into() }
    }
}
pub fn moved(t: &mut Transform, v: Move) {
    if let Some(p) = v.position {
        t.position = p
    }
    if let Some(r) = v.rotation {
        t.rotation = r
    }
    if let Some(s) = v.scale {
        t.scale = s
    }
}
pub fn world(project: &Project, id: Id) -> Result<Frame> {
    let mut ancestors = [None; 128];
    let mut length = 0;
    let mut next = Some(id);
    while let Some(at) = next {
        if length == ancestors.len() || ancestors[..length].contains(&Some(at)) {
            return Err(format!("cycle or depth above 128 at object {at}"));
        }
        ancestors[length] = Some(at);
        length += 1;
        next = node(project, at)?.parent;
    }
    let mut frame = Frame::from_transform(Transform::default());
    for key in ancestors[..length].iter().rev().flatten() {
        frame = frame.child(Frame::from_transform(node(project, *key)?.transform));
    }
    Ok(frame)
}
fn paint_ref(project: &Project, id: Id, image: bool) -> Result<()> {
    match project.records.get(&id) {
        Some(Record::Asset { asset, .. }) if (asset.width > 0) == image => Ok(()),
        _ => Err(format!("missing or wrong {} asset {id}", if image { "image" } else { "mesh" })),
    }
}
fn range(n: f32, low: f32, high: f32) -> Result<()> {
    if !(low..=high).contains(&n) {
        return Err(format!("{n} outside {low}..{high}"));
    }
    Ok(())
}
fn light(v: Point) -> Result<()> {
    for f in v {
        range(f, 0., 100000.)?;
    }
    Ok(())
}
fn point(v: Point) -> Result<()> {
    for n in v {
        range(n, -1_000_000., 1_000_000.)?;
    }
    Ok(())
}
fn transform(t: &Transform) -> Result<()> {
    point(t.position)?;
    point(t.rotation)?;
    for v in t.scale {
        range(v, 0.0001, 100000.)?;
    }
    Ok(())
}
fn parts(p: &Project, items: &Parts) -> Result<()> {
    if let Some(v) = &items.visual {
        colour(&v.colour)?;
        if let Some(id) = v.mesh {
            paint_ref(p, id, false)?;
        }
        if let Some(id) = v.material
            && !matches!(p.records.get(&id), Some(Record::Material { .. }))
        {
            return Err(format!("missing material {id}"));
        }
    }
    if let Some(b) = items.body {
        if b.shape == Shape::Plane {
            return Err("use a thin block for a plane collider".into());
        }
        range(b.friction, 0., 1.)?;
        range(b.bounce, 0., 1.)?;
        point(b.offset)?;
        for n in b.size {
            range(n, 0.0001, 100000.)?;
        }
    }
    if let Some(l) = items.lamp {
        light(l.light)?;
        range(l.reach, 0.001, 100000.)?;
    }
    if let Some(c) = items.camera {
        point(c.target)?;
        range(c.fov, 5., 150.)?;
    }
    Ok(())
}
pub fn override_node(n: &mut Node, changes: &Override) {
    if let Some(v) = changes.transform {
        moved(&mut n.transform, v)
    }
    if let Some(v) = &changes.visual {
        n.parts.visual = Some(v.clone());
    }
    if changes.lamp.is_some() {
        n.parts.lamp = changes.lamp;
    }
    if changes.body.is_some() {
        n.parts.body = changes.body;
    }
}
fn check_node(p: &Project, id: Id, n: &Node) -> Result<()> {
    let template = match p.records.get(&n.scene) {
        Some(Record::Scene { .. }) => false,
        Some(Record::Prefab { .. }) => true,
        _ => return Err(format!("missing scene or prefab {}", n.scene)),
    };
    if let Some(parent) = n.parent
        && node(p, parent)?.scene != n.scene
    {
        return Err(format!("parent {parent} belongs to another hierarchy"));
    }
    if template && (n.prefab.is_some() || n.parts.camera.is_some()) {
        return Err("nested instances and cameras inside templates are not supported".into());
    }
    if let Some(prefab) = n.prefab
        && !matches!(p.records.get(&prefab), Some(Record::Prefab { .. }))
    {
        return Err(format!("missing prefab {prefab}"));
    }
    transform(&n.transform)?;
    parts(p, &n.parts)?;
    for (&child, ov) in &n.overrides {
        let mut original = node(p, child)?.clone();
        if Some(original.scene) != n.prefab {
            return Err(format!("override {child} is not in this prefab"));
        }
        override_node(&mut original, ov);
        transform(&original.transform)?;
        parts(p, &original.parts)?;
    }
    if n.properties.len() > 128 {
        return Err("more than 128 properties".into());
    }
    for (key, value) in &n.properties {
        name(key)?;
        match value {
            Property::Link { link } if node(p, *link)?.scene != n.scene => {
                return Err(format!("link {key} crosses scenes"));
            }
            Property::Text(t) if t.len() > 4096 => return Err(format!("property {key} exceeds 4096 bytes")),
            Property::Number(x) if !x.is_finite() => return Err(format!("property {key} is not finite")),
            Property::Point(v) => point(*v)?,
            _ => {}
        }
    }
    let absolute = world(p, id)?;
    if let Some(b) = n.parts.body {
        let body = absolute.body(&b).pose();
        if !body.valid() || body.at.iter().any(|n| n.abs() > 16000.) {
            return Err("collider is outside the physics world or has invalid size".into());
        }
    }
    if !absolute.pose().valid() {
        return Err("invalid world transform".into());
    }
    if let Some(c) = n.parts.camera
        && c.target == absolute.position.to_array()
    {
        return Err("camera cannot look at itself".into());
    }
    Ok(())
}
pub(super) fn check(p: &Project, id: Id, r: &Record) -> Result<()> {
    name(r.name())?;
    match r {
        Record::Scene { environment: e, spawn, module, argument, .. } => {
            if let Some(args) = argument
                && (module.is_none() || args.len() > 4096 || args.chars().any(char::is_control) || args.trim() != args)
            {
                return Err("a custom game argument requires a module and one trimmed line up to 4096 bytes".into());
            }
            if let Some(file) = module {
                storage::relative(file)?;
                if storage::extension(file) != "wasm" {
                    return Err("game must be a Wasm module".into());
                }
            }
            point(*spawn)?;
            point(e.direction)?;
            if Vec3::from(e.direction).length_squared() < 0.0001 {
                return Err("sun direction is zero".into());
            }
            for rgb in [e.sun, e.zenith, e.horizon, e.ground] {
                light(rgb)?;
            }
            range(e.fog, 0., 10.)?;
            range(e.exposure, 0.001, 1000.)?;
        }
        Record::Prefab { .. } => {}
        Record::Object(n) => check_node(p, id, n)?,
        Record::Material { paint, .. } => {
            colour(&paint.colour)?;
            light(paint.glow)?;
            range(paint.roughness, 0., 1.)?;
            range(paint.metal, 0., 1.)?;
            if let Some(id) = paint.texture {
                paint_ref(p, id, true)?;
            }
        }
        Record::Asset { asset: a, .. } => {
            storage::relative(&a.source)?;
            if !storage::hash_key(&a.hash) || !a.dependencies.contains_key(&a.source) {
                return Err("bad asset fingerprint or missing source record".into());
            }
            for (file, hash) in &a.dependencies {
                storage::relative(file)?;
                if !storage::hash_key(hash) {
                    return Err(format!("bad fingerprint for {file}"));
                }
            }
        }
    }
    Ok(())
}
pub fn validate(p: &Project) -> Result<()> {
    if p.version != VERSION {
        return Err(format!("unsupported project version {}, expected {VERSION}", p.version));
    }
    name(&p.name)?;
    if p.records.len() > MAX_RECORDS {
        return Err("too many records".into());
    }
    if p.next.0 == 0 || p.records.last_key_value().is_some_and(|(id, _)| *id >= p.next) {
        return Err("next must be greater than every record id".into());
    }
    for (&id, r) in &p.records {
        if id.0 == 0 {
            return Err("record id zero is reserved".into());
        }
        check(p, id, r).map_err(|why| format!("{} {id} ({:?}): {why}", r.kind(), r.name()))?;
    }
    Ok(())
}

/// Sorted ids make the explorer independent of table storage or display order.
pub(super) type Children = BTreeMap<Id, Vec<Id>>;
/// The object, scene or template that something lies directly below.
pub(super) fn owner(record: Option<&Record>) -> Option<Id> {
    match record {
        Some(Record::Object(n)) => Some(n.parent.unwrap_or(n.scene)),
        _ => None,
    }
}
pub(super) fn children(p: &Project) -> Children {
    let mut list = Children::new();
    for (&id, record) in &p.records {
        if let Some(owner) = owner(Some(record)) {
            list.entry(owner).or_default().push(id);
        }
    }
    list
}
/// Moves one object from an owner to another one in the index.
pub(super) fn relink(index: &mut Children, id: Id, from: Option<Id>, to: Option<Id>) {
    if from == to {
        return;
    }
    if let Some(owner) = from
        && let Some(list) = index.get_mut(&owner)
    {
        if let Ok(place) = list.binary_search(&id) {
            list.remove(place);
        }
        if list.is_empty() {
            index.remove(&owner);
        }
    }
    if let Some(owner) = to {
        let list = index.entry(owner).or_default();
        if let Err(place) = list.binary_search(&id) {
            list.insert(place, id);
        }
    }
}

/// Everything that a record refers to, except what lies in the tables of assets on the disk.
fn references(r: &Record, mut to: impl FnMut(Id)) {
    let mut look = |v: &Option<Visual>| {
        v.iter().flat_map(|v| [v.mesh, v.material]).flatten().for_each(&mut to);
    };
    match r {
        Record::Object(n) => {
            look(&n.parts.visual);
            n.overrides.values().for_each(|o| look(&o.visual));
            n.overrides.keys().copied().for_each(&mut to);
            to(n.scene);
            n.parent.into_iter().chain(n.prefab).for_each(&mut to);
            for value in n.properties.values() {
                if let Property::Link { link } = value {
                    to(*link);
                }
            }
        }
        Record::Material { paint, .. } => paint.texture.into_iter().for_each(to),
        Record::Scene { .. } | Record::Prefab { .. } | Record::Asset { .. } => {}
    }
}
/// Can somebody who refers to it still do that in the same way?
fn is_the_same_thing(a: &Record, b: Option<&Record>) -> bool {
    match (a, b) {
        (Record::Object(a), Some(Record::Object(b))) => a.scene == b.scene,
        (Record::Asset { asset: a, .. }, Some(Record::Asset { asset: b, .. })) => (a.width > 0) == (b.width > 0),
        (a, Some(b)) => a.kind() == b.kind(),
        (_, None) => false,
    }
}
/// Checks everything that a change can have made wrong, in a project that was right before. `old` holds the former
/// records. Gives the same answer as [`validate`], in a time that depends on the change and not on the project.
pub(super) fn check_change(p: &Project, index: &Children, old: &BTreeMap<Id, Option<Record>>) -> Result<()> {
    if p.records.len() > MAX_RECORDS {
        return Err("too many records".into());
    }
    if p.next.0 == 0 || p.records.last_key_value().is_some_and(|(id, _)| *id >= p.next) {
        return Err("next must be greater than every record id".into());
    }
    let whole =
        |id: Id, r: &Record| check(p, id, r).map_err(|why| format!("{} {id} ({:?}): {why}", r.kind(), r.name()));
    let mut gone = std::collections::BTreeSet::new();
    let mut moved = Vec::new();
    for (&id, before) in old {
        let after = p.records.get(&id);
        if before.as_ref().is_some_and(|before| !is_the_same_thing(before, after)) {
            gone.insert(id);
        }
        let Some(after) = after else { continue };
        whole(id, after)?;
        // Whatever lies below an object goes with it. The colour of the sky moves nobody.
        if let Record::Object(n) = after
            && !matches!(before, Some(Record::Object(o)) if o.transform == n.transform && o.parent == n.parent)
        {
            moved.extend(index.get(&id).into_iter().flatten());
        }
    }
    let mut checked = std::collections::BTreeSet::new();
    while let Some(id) = moved.pop() {
        if checked.insert(id) {
            whole(id, p.records.get(&id).ok_or_else(|| format!("missing id {id}"))?)?;
            moved.extend(index.get(&id).into_iter().flatten());
        }
    }
    if !gone.is_empty() {
        for (&id, r) in &p.records {
            let mut lost = false;
            references(r, |to| lost |= gone.contains(&to));
            if lost {
                whole(id, r)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    struct Dice(u64);
    impl Dice {
        fn roll(&mut self, sides: usize) -> usize {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) as usize % sides
        }
    }

    fn asset(width: u32) -> Record {
        let hash = "0".repeat(64);
        let asset = json!({"kind":"asset","name":"A","asset":{"source":"a.glb","hash":hash,"dependencies":{"a.glb":hash},
            "bytes":1,"triangles":1,"textures":0,"width":width,"height":width,"notes":[]}});
        serde_json::from_value(asset).unwrap()
    }

    /// A scene, a template with an instance, materials, models, links and cameras.
    fn island() -> Project {
        let object = |name: &str, scene: u64, parent: Option<u64>, more: Value| {
            let mut object = json!({"kind":"object","name":name,"scene":scene.to_string()});
            if let Some(parent) = parent {
                object["parent"] = json!(parent.to_string());
            }
            object.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            serde_json::from_value(object).unwrap()
        };
        let painted = json!({"parts":{"visual":{"mesh":"4","material":"6"},"body":{}}});
        let records = [
            (1, serde_json::from_value(json!({"kind":"scene","name":"Bay"})).unwrap()),
            (2, serde_json::from_value(json!({"kind":"prefab","name":"Hut"})).unwrap()),
            (3, serde_json::from_value(json!({"kind":"scene","name":"Hill"})).unwrap()),
            (4, asset(0)),
            (5, asset(16)),
            (6, serde_json::from_value(json!({"kind":"material","name":"Red","paint":{"texture":"5"}})).unwrap()),
            (7, serde_json::from_value(json!({"kind":"material","name":"Blue","paint":{}})).unwrap()),
            (10, object("Quay", 1, None, json!({"properties":{"lamp":{"link":"13"}}}))),
            (11, object("Plank", 1, Some(10), painted.clone())),
            (12, object("Post", 1, Some(11), json!({"transform":{"position":[1,2,3]}}))),
            (13, object("Lamp", 1, Some(12), json!({"parts":{"lamp":{"light":[1,1,1],"reach":3}}}))),
            (14, object("Eye", 1, Some(10), json!({"parts":{"camera":{"target":[1,2,3],"fov":50}}}))),
            (15, object("Wall", 2, None, painted)),
            (16, object("Roof", 2, Some(15), json!({"parts":{"visual":{"material":"7"}}}))),
            (17, object("Home", 1, None, json!({"prefab":"2","overrides":{"16":{"visual":{"material":"6"}}}}))),
            (18, object("Tree", 3, None, json!({}))),
        ];
        let records = records.into_iter().map(|(id, r)| (Id(id), r)).collect();
        Project { version: VERSION, name: "Test".into(), next: Id(30), records }
    }

    /// Whatever somebody does to a project that was right, looking at the change alone finds the same as looking at
    /// everything.
    #[test]
    fn a_change_is_wrong_exactly_when_the_whole_is() {
        let mut dice = Dice(7);
        let mut p = island();
        validate(&p).unwrap();
        let (mut good, mut bad) = (0, 0);
        for round in 0..30_000 {
            let before = serde_json::to_value(&p).unwrap();
            let mut index = children(&p);
            let mut old = BTreeMap::new();
            for _ in 0..=dice.roll(3) {
                let ids: Vec<Id> = p.records.keys().copied().collect();
                let id = ids[dice.roll(ids.len())];
                let other = ids[dice.roll(ids.len())];
                let some = (dice.roll(3) > 0).then_some(other);
                old.entry(id).or_insert_with(|| p.records.get(&id).cloned());
                let from = owner(p.records.get(&id));
                match (dice.roll(12), p.records.get_mut(&id).unwrap()) {
                    (0, _) => drop(p.records.remove(&id)),
                    (1 | 2, Record::Object(n)) => n.parent = some,
                    (3, Record::Object(n)) => n.scene = other,
                    (4, Record::Object(n)) => n.prefab = some,
                    (5, Record::Object(n)) => n.parts.visual = Some(Visual { mesh: some, ..Default::default() }),
                    (6, Record::Object(n)) => n.parts.visual = Some(Visual { material: some, ..Default::default() }),
                    (7, Record::Object(n)) => drop(n.properties.insert("to".into(), Property::Link { link: other })),
                    (8, Record::Object(n)) => n.transform.scale = [[1., 0.01, 1000.][dice.roll(3)]; 3],
                    (9, Record::Object(n)) => {
                        n.transform.position = [[0., 1., 900_000., 17_000.][dice.roll(4)], 2., 3.]
                    }
                    (10, Record::Object(n)) => drop(n.overrides.insert(other, Override::default())),
                    (_, Record::Material { paint, .. }) => paint.texture = some,
                    (_, r @ Record::Asset { .. }) => *r = asset([0, 16][dice.roll(2)]),
                    // The same number for something else.
                    (11, r) => *r = Record::Material { name: "New".into(), paint: Paint::default() },
                    (_, r) => *r = Record::Prefab { name: "New".into() },
                }
                relink(&mut index, id, from, owner(p.records.get(&id)));
            }
            assert_eq!(index, children(&p), "round {round}");
            let (part, whole) = (check_change(&p, &index, &old), validate(&p));
            assert_eq!(part.is_ok(), whole.is_ok(), "round {round}: {part:?}, but {whole:?}");
            if part.is_ok() {
                good += 1;
            }
            // Go on from here only now and then, or nothing is left soon.
            if part.is_err() || dice.roll(4) > 0 || p.records.len() < 8 {
                bad += 1;
                p = if p.records.len() < 8 { island() } else { serde_json::from_value(before).unwrap() };
            }
        }
        println!("{good} good changes, {bad} taken back");
        assert!(good > 3000 && bad > 3000);
    }
}
