//! What the objects of a scene look like to the engine. Cooking a level and showing one while somebody edits it use the
//! same functions, so an editor never shows anything else than the game gets.
use super::*;
use graph::{Frame, colour, override_node};
use level_format::{self as level, Form, Level};
use std::borrow::Cow;

/// One object at its place in the world, with the changes of its instance.
pub struct Placed<'a> {
    pub object: Id,
    /// If the object belongs to a template: the instance that brought it here.
    pub instance: Option<Id>,
    pub frame: Frame,
    pub node: Cow<'a, Node>,
}

pub(super) fn form(shape: Shape) -> Form {
    match shape {
        Shape::Block => Form::Block,
        Shape::Wedge => Form::Wedge,
        Shape::Cylinder => Form::Cylinder,
        Shape::Ball => Form::Ball,
        Shape::Plane => Form::Plane,
        Shape::Cone => Form::Cone,
        Shape::Capsule => Form::Capsule,
    }
}

impl Placed<'_> {
    pub fn draw(&self) -> Result<Option<level::Draw>> {
        let Some(v) = &self.node.parts.visual else { return Ok(None) };
        Ok(Some(level::Draw {
            object: self.object.0,
            instance: self.instance.map_or(0, |i| i.0),
            pose: self.frame.pose(),
            form: form(v.shape),
            mesh: v.mesh.map_or(0, |i| i.0),
            material: v.material.map_or(0, |i| i.0),
            colour: colour(&v.colour)?,
        }))
    }
    pub fn solid(&self) -> Option<level::Solid> {
        let b = self.node.parts.body?;
        let form = form(b.shape);
        Some(level::Solid { pose: self.frame.body(&b).pose(), form, friction: b.friction, bounce: b.bounce })
    }
    pub fn lamp(&self) -> Option<level::Lamp> {
        let l = self.node.parts.lamp?;
        Some(level::Lamp { at: self.frame.position.into(), light: l.light, reach: l.reach })
    }
    pub fn camera(&self) -> Option<level::Camera> {
        let c = self.node.parts.camera?;
        Some(level::Camera { id: self.object.0, eye: self.frame.position.into(), target: c.target, fov: c.fov })
    }
}

impl Editor {
    /// Everything that one object of a scene or a template puts there: itself, and for an instance the objects of its
    /// template. What lies below it in the scene has a place of its own and is not part of it.
    pub fn placed(&self, id: Id, frame: Frame, with: &mut impl FnMut(Placed<'_>) -> Result<()>) -> Result<()> {
        let node = graph::node(&self.project, id)?;
        with(Placed { object: id, instance: None, frame, node: Cow::Borrowed(node) })?;
        match node.prefab {
            Some(prefab) => self.placed_below(prefab, frame, (id, node), with),
            None => Ok(()),
        }
    }
    fn placed_below(
        &self,
        owner: Id,
        frame: Frame,
        instance: (Id, &Node),
        with: &mut impl FnMut(Placed<'_>) -> Result<()>,
    ) -> Result<()> {
        for &id in self.children(owner) {
            let mut node = Cow::Borrowed(graph::node(&self.project, id)?);
            if let Some(changes) = instance.1.overrides.get(&id) {
                if changes.hidden {
                    continue;
                }
                override_node(node.to_mut(), changes);
            }
            let frame = frame.child(Frame::from_transform(node.transform));
            with(Placed { object: id, instance: Some(instance.0), frame, node })?;
            self.placed_below(id, frame, instance, with)?;
        }
        Ok(())
    }

    /// Sun, sky and fog of a scene, as a level with nothing in it.
    pub fn surroundings(&self, scene: Id) -> Result<Level> {
        let Some(Record::Scene { environment, .. }) = self.project.records.get(&scene) else {
            return Err(format!("expected a scene at {scene}"));
        };
        Ok(surroundings(environment))
    }
    pub fn paint(&self, id: Id) -> Result<level::Paint> {
        let Some(Record::Material { paint: p, .. }) = self.project.records.get(&id) else {
            return Err(format!("missing material {id}"));
        };
        Ok(level::Paint {
            id: id.0,
            colour: colour(&p.colour)?,
            roughness: p.roughness,
            metal: p.metal,
            glow: p.glow,
            texture: p.texture.map_or(0, |i| i.0),
        })
    }
    /// What the engine gets for a model or an image.
    pub fn asset(&self, id: Id) -> Result<Vec<u8>> {
        match self.project.records.get(&id) {
            Some(Record::Asset { asset, .. }) => storage::cached(&self.root, asset),
            _ => Err(format!("missing asset {id}")),
        }
    }
}

/// The same for a sky that belongs to no scene, for example around a template.
pub fn surroundings(e: &Environment) -> Level {
    Level {
        direction: e.direction,
        sun: e.sun,
        zenith: e.zenith,
        horizon: e.horizon,
        ground: e.ground,
        fog: e.fog,
        exposure: e.exposure,
        cameras: Vec::new(),
        lamps: Vec::new(),
        objects: Vec::new(),
        materials: Vec::new(),
        assets: Vec::new(),
        solids: Vec::new(),
    }
}
