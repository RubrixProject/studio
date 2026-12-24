//! Flatten one hierarchy, keeping template identities and a single copy of each resource.
use super::*;
use graph::Frame;
use level_format::{self as level, Level};
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
pub struct Build {
    pub hash: String,
    pub file: PathBuf,
    pub objects: usize,
    pub solids: usize,
    pub cameras: usize,
    pub lamps: usize,
    pub assets: usize,
    pub bytes: usize,
    pub spawn: Point,
    pub module: Option<String>,
    pub argument: Option<String>,
}
impl Build {
    pub fn report(&self) -> Value {
        json!({"file":format!(".studio-cache/{}.level",self.hash),"hash":self.hash,"objects":self.objects,"solids":self.solids,"lamps":self.lamps,"cameras":self.cameras,"assets":self.assets,"bytes":self.bytes})
    }
}
struct Builder<'a> {
    editor: &'a Editor,
    assets: BTreeSet<Id>,
    paints: BTreeSet<Id>,
    level: Level,
    visits: usize,
}
impl Builder<'_> {
    fn walk(&mut self, parent: Id, frame: Frame) -> Result<()> {
        let editor = self.editor;
        for &id in editor.children(parent) {
            let frame = frame.child(Frame::from_transform(graph::node(&editor.project, id)?.transform));
            editor.placed(id, frame, &mut |placed| self.add(&placed))?;
            self.walk(id, frame)?;
        }
        Ok(())
    }
    fn add(&mut self, placed: &Placed<'_>) -> Result<()> {
        self.visits += 1;
        if self.visits > level::MAX_ITEMS {
            return Err("more than one million expanded nodes".into());
        }
        if !placed.frame.pose().valid() {
            return Err(format!("invalid expanded transform for object {}", placed.object));
        }
        if let Some(v) = &placed.node.parts.visual {
            self.assets.extend(v.mesh);
            self.paints.extend(v.material);
        }
        self.level.objects.extend(placed.draw()?);
        self.level.solids.extend(placed.solid());
        self.level.lamps.extend(placed.lamp());
        self.level.cameras.extend(placed.camera());
        Ok(())
    }
}
impl Editor {
    pub fn build(&self, scene: Id) -> Result<Build> {
        self.validate_sources()?;
        let level = self.surroundings(scene)?;
        let Some(Record::Scene { spawn, module, argument, .. }) = self.project.records.get(&scene) else {
            return Err(format!("expected a scene at {scene}"));
        };
        let mut b = Builder { level, visits: 0, editor: self, assets: BTreeSet::new(), paints: BTreeSet::new() };
        b.walk(scene, Frame::from_transform(Transform::default()))?;
        for id in b.paints {
            let paint = self.paint(id)?;
            b.assets.extend(Some(Id(paint.texture)).filter(|id| id.0 != 0));
            b.level.materials.push(paint);
        }
        let mut total = 0;
        for id in b.assets {
            let data = self.asset(id)?;
            total += data.len();
            if total > level::MAX_BYTES {
                return Err("asset set exceeds 256 MiB".into());
            }
            b.level.assets.push(level::Asset { id: id.0, data });
        }
        let level = b.level;
        let bytes = level.bytes()?;
        let hash = storage::digest(&bytes);
        let file = format!(".studio-cache/{hash}.level");
        storage::cache_dir(&self.root)?;
        storage::write(&self.root, &file, &bytes)?;
        Ok(Build {
            hash,
            file: self.root.join(file),
            objects: level.objects.len(),
            solids: level.solids.len(),
            lamps: level.lamps.len(),
            cameras: level.cameras.len(),
            assets: level.assets.len(),
            bytes: bytes.len(),
            spawn: *spawn,
            module: module.clone(),
            argument: argument.clone(),
        })
    }
}
