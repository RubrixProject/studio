//! Everything that the graphics card draws for Studio besides the panels: the world, what a chosen camera sees, the
//! pictures of a running game, and small pictures of the things in the library.

use crate::actions;
use crate::document::Document;
use crate::pick::Bounds;
use crate::work::Work;
use asset_cache::Model;
use assets::Mesh;
use authoring::{Environment, Frame, Id, Record, surroundings};
use egui::{Rect, TextureId};
use glam::{Quat, Vec3};
use gpu::{Format, Frames, Gpu, Texture, TextureSpec};
use level_format as level;
use panels::Painter;
use renderer::{Camera, Detail, Error, Position, Renderer, Settings, Shot};
use scenes::authored::Authored;
use std::collections::HashMap;

/// Side of a small picture in pixels.
const SMALL: u32 = 160;
/// So many of them are kept.
const MOST: usize = 600;

/// What panels know about pictures: how to call them, and which ones they would like to have.
#[derive(Default)]
pub struct Pictured {
    pub world: TextureId,
    pub inset: TextureId,
    pub game: TextureId,
    /// The panels are light, so the small pictures are too.
    paper: bool,
    small: HashMap<Id, Small>,
    wanted: Vec<Id>,
    /// Nobody needs these any more.
    gone: Vec<TextureId>,
    /// Counts frames, to forget what nobody has looked at for the longest time.
    frame: u64,
}

struct Small {
    picture: Option<TextureId>,
    texture: Option<Texture>,
    fresh: bool,
    seen: u64,
}

impl Pictured {
    /// The small picture of something in the library, if there is one already. Otherwise it will be there soon.
    pub fn small(&mut self, id: Id) -> Option<TextureId> {
        let frame = self.frame;
        let small = self.small.entry(id).or_insert(Small { picture: None, texture: None, fresh: false, seen: frame });
        small.seen = frame;
        if !small.fresh && !self.wanted.contains(&id) {
            self.wanted.push(id);
        }
        small.picture
    }
    /// These look different now.
    pub fn outdate(&mut self, ids: impl IntoIterator<Item = Id>) {
        for id in ids {
            if let Some(small) = self.small.get_mut(&id) {
                small.fresh = false;
            }
        }
    }
    /// What the panels are printed on.
    pub fn print_on(&mut self, paper: bool) {
        if self.paper != paper {
            self.paper = paper;
            self.small.values_mut().for_each(|small| small.fresh = false);
        }
    }
    /// Another project has other things under the same numbers.
    pub fn start_over(&mut self) {
        self.gone.extend(self.small.drain().filter_map(|(_, small)| small.picture));
        self.wanted.clear();
    }
    pub fn is_waiting(&self) -> bool {
        !self.wanted.is_empty()
    }
}

/// A texture of ours that panels show.
struct Canvas {
    texture: Texture,
    size: (u32, u32),
    id: TextureId,
}

/// What the last picture of the world depended on.
type Seen = (u64, Option<Id>, [f32; 7], (u32, u32), Option<[f32; 8]>);

pub struct Pictures {
    renderer: Renderer,
    /// Brings pixels to the card that somebody else has made.
    frames: Frames,
    world: Canvas,
    inset: Canvas,
    game: Canvas,
    seen: Option<Seen>,
    loaded: Option<Option<Id>>,
}

fn camera_numbers(camera: &Camera) -> [f32; 8] {
    let (at, q) = (camera.position.metres(), camera.rotation);
    [at.x as f32, at.y as f32, at.z as f32, q.x, q.y, q.z, q.w, camera.field_of_view]
}

impl Pictures {
    pub fn new(gpu: &Gpu, painter: &mut Painter) -> Result<(Pictures, Pictured), Error> {
        let renderer = Renderer::new(gpu, &Settings { guides: true, ..Settings::default() })?;
        let mut canvas = |plain: bool| -> Result<Canvas, Error> {
            let texture = if plain { plain_texture(gpu, (1, 1))? } else { Renderer::picture(gpu, 1, 1)? };
            let id = painter.add_picture(gpu, &texture)?;
            Ok(Canvas { texture, size: (1, 1), id })
        };
        let (world, inset, game) = (canvas(false)?, canvas(false)?, canvas(true)?);
        let names = Pictured { world: world.id, inset: inset.id, game: game.id, ..Pictured::default() };
        let frames = Frames::new(gpu)?;
        Ok((Pictures { renderer, frames, world, inset, game, seen: None, loaded: None }, names))
    }

    /// Lets the card catch up, so that the next picture knows the newest input.
    pub fn wait(&mut self, gpu: &Gpu) -> Result<(), Error> {
        self.renderer.wait(gpu)
    }

    /// Draws the world if it is different from the last time. Returns whether it will be different again soon.
    pub fn draw(&mut self, gpu: &Gpu, painter: &mut Painter, work: &mut Work, points: f32) -> Result<bool, Error> {
        let pixels = |rect: Rect| {
            let side = |v: f32| ((v * points).round() as u32).clamp(1, gpu.max_texture_side());
            (side(rect.width()), side(rect.height()))
        };
        let size = pixels(work.view.rect);
        let Some(camera) = work.view.eye.camera() else { return Ok(false) };
        let inset = work.view.inset;
        let eye = work.view.eye;
        let stage = work.stage_mut();
        let of = stage.of();
        if self.loaded != Some(of) {
            // Everything at once, instead of piece by piece while somebody watches.
            self.renderer.load(gpu, stage.scene())?;
            self.loaded = Some(of);
        }
        let seen = (stage.version(), of, <[f32; 7]>::from(eye), size, inset.map(|(c, _)| camera_numbers(&c)));
        if self.seen == Some(seen) && !stage.scene().is_loading() {
            return Ok(false);
        }
        resize(gpu, painter, &mut self.world, size)?;
        let detail = Detail::default();
        let world = Shot { camera, detail, overlay: true, picture: &self.world.texture };
        if let Some((camera, rect)) = inset {
            resize(gpu, painter, &mut self.inset, pixels(rect))?;
            let small = Shot { camera, detail, overlay: false, picture: &self.inset.texture };
            self.renderer.draw(gpu, stage.scene(), &[world, small])?;
        } else {
            self.renderer.draw(gpu, stage.scene(), &[world])?;
        }
        self.seen = Some(seen);
        Ok(stage.scene().is_loading())
    }

    /// The scene is another one, even if it has the same number.
    pub fn forget(&mut self) {
        (self.seen, self.loaded) = (None, None);
    }

    /// Shows a picture that somebody else has made: four bytes for each pixel, line by line.
    pub fn show(&mut self, gpu: &Gpu, painter: &mut Painter, size: (u32, u32), pixels: &[u8]) -> Result<(), Error> {
        if self.game.size != size {
            self.game.texture = plain_texture(gpu, size)?;
            self.game.size = size;
            painter.replace_picture(gpu, self.game.id, &self.game.texture)?;
        }
        let mut frame = self.frames.begin(gpu)?;
        frame.upload_rows(&self.game.texture, 0, 0..size.1, pixels)?;
        Ok(frame.submit()?)
    }

    /// A picture of the scene for the list of projects, without the grid and all the other help.
    pub fn cover(&mut self, gpu: &Gpu, work: &mut Work, (width, height): (u32, u32)) -> Option<scenes::Picture> {
        work.leave();
        let camera = work.view.eye.camera()?;
        let stage = work.stage_mut();
        if stage.is_empty() {
            return None;
        }
        let picture = Renderer::picture(gpu, width, height).ok()?;
        self.forget();
        self.renderer.load(gpu, stage.scene()).ok()?;
        let shot = Shot { camera, detail: Detail::default(), overlay: false, picture: &picture };
        self.renderer.draw(gpu, stage.scene(), &[shot]).ok()?;
        scenes::Picture::read(gpu, &picture).ok()
    }

    /// Draws one of the small pictures that panels would like to have. Returns whether there are more of them.
    pub fn draw_small(
        &mut self,
        gpu: &Gpu,
        painter: &mut Painter,
        doc: &Document,
        names: &mut Pictured,
    ) -> Result<bool, Error> {
        names.frame += 1;
        names.gone.drain(..).for_each(|picture| painter.remove_picture(picture));
        let Some(id) = names.wanted.pop() else { return Ok(false) };
        if let Some((mut set, camera)) = portrait(doc, id, names.paper) {
            self.renderer.load(gpu, &mut set.scene)?;
            let texture = Renderer::picture(gpu, SMALL, SMALL)?;
            let shot = Shot { camera, detail: Detail::default(), overlay: false, picture: &texture };
            self.renderer.draw(gpu, &mut set.scene, &[shot])?;
            let small = names.small.entry(id).or_insert(Small { picture: None, texture: None, fresh: true, seen: 0 });
            match small.picture {
                Some(picture) => painter.replace_picture(gpu, picture, &texture)?,
                None => small.picture = Some(painter.add_picture(gpu, &texture)?),
            }
            small.texture = Some(texture);
        }
        if let Some(small) = names.small.get_mut(&id) {
            small.fresh = true;
        }
        if names.small.len() > MOST {
            let oldest = names.small.iter().min_by_key(|(_, s)| s.seen).map(|(id, _)| *id);
            if let Some(picture) = oldest.and_then(|id| names.small.remove(&id)).and_then(|s| s.picture) {
                painter.remove_picture(picture);
            }
        }
        Ok(!names.wanted.is_empty())
    }
}

fn plain_texture(gpu: &Gpu, (width, height): (u32, u32)) -> Result<Texture, Error> {
    Ok(gpu.texture(&TextureSpec::new("game", Format::Plain, width, height))?)
}

fn resize(gpu: &Gpu, painter: &mut Painter, canvas: &mut Canvas, size: (u32, u32)) -> Result<(), Error> {
    if canvas.size != size {
        canvas.texture = Renderer::picture(gpu, size.0, size.1)?;
        canvas.size = size;
        painter.replace_picture(gpu, canvas.id, &canvas.texture)?;
    }
    Ok(())
}

/// A little scene with only this one thing, and a camera in front of it.
fn portrait(doc: &Document, id: Id, paper: bool) -> Option<(Authored, Camera)> {
    let mut set = Authored::default();
    let editor = doc.editor();
    let here = Frame::from_transform(Default::default());
    let mut around = Bounds::NOTHING;
    let mut sun = Vec3::new(0.45, 0.8, 0.62);
    let mut from = Vec3::new(0.62, 0.42, 1.0);
    let draw = |pose: level::Pose, form, mesh: u64, material: u64, colour| level::Draw {
        object: 1,
        instance: 0,
        pose,
        form,
        mesh,
        material,
        colour,
    };
    let bring = |set: &mut Authored, id: u64| -> Option<Bounds> {
        let model = Model::read(&editor.asset(Id(id)).ok()?).ok()?;
        let meshes: Vec<&Mesh> = model.meshes.iter().map(|(mesh, _)| mesh).collect();
        let around = crate::pick::Form::of(&meshes).bounds();
        set.asset(id, model).ok()?;
        Some(around)
    };
    let paint = |set: &mut Authored, id: Id| -> Option<()> {
        let mut paint = editor.paint(id).ok()?;
        if paint.texture != 0 && !set.has_asset(paint.texture) {
            bring(set, paint.texture);
        }
        if !set.has_asset(paint.texture) {
            paint.texture = 0;
        }
        set.paint(&paint).ok()
    };
    let mut ids = Vec::new();
    match doc.record(id)? {
        Record::Material { .. } => {
            paint(&mut set, id)?;
            set.put(&draw(here.pose(), level::Form::Ball, 0, id.0, 0xFF_FF_FF), false, &mut ids).ok()?;
            around = Bounds { low: Vec3::splat(-0.5), high: Vec3::splat(0.5) };
        }
        record @ Record::Asset { asset, .. } if actions::is_image(record) => {
            // An image on a board that looks at us, in light that comes from us as well.
            bring(&mut set, id.0)?;
            let board = level::Paint {
                id: id.0,
                colour: 0xFF_FF_FF,
                roughness: 1.0,
                metal: 0.0,
                glow: [0.0; 3],
                texture: id.0,
            };
            set.paint(&board).ok()?;
            let shape = f32::from(u16::try_from(asset.width).unwrap_or(1)) / asset.height.max(1) as f32;
            let size = if shape > 1.0 { Vec3::new(1.0, 1.0, 1.0 / shape) } else { Vec3::new(shape, 1.0, 1.0) };
            let pose = level::Pose {
                at: [0.0; 3],
                rotation: Quat::from_rotation_x(std::f32::consts::FRAC_PI_2).to_array(),
                scale: size.into(),
            };
            set.put(&draw(pose, level::Form::Plane, 0, id.0, 0xFF_FF_FF), false, &mut ids).ok()?;
            around = Bounds { low: Vec3::new(-0.3, -0.3, 0.0), high: Vec3::new(0.3, 0.3, 0.0) };
            (sun, from) = (Vec3::Z, Vec3::Z);
        }
        Record::Asset { .. } => {
            around = bring(&mut set, id.0)?;
            set.put(&draw(here.pose(), level::Form::Block, id.0, 0, 0xFF_FF_FF), false, &mut ids).ok()?;
        }
        Record::Prefab { .. } => {
            let mut forms: HashMap<u64, Bounds> = HashMap::new();
            let mut count = 0;
            let mut next: Vec<(Id, Frame)> = editor.children(id).iter().map(|c| (*c, here)).collect();
            while let Some((child, above)) = next.pop() {
                let node = doc.node(child)?;
                let frame = above.child(Frame::from_transform(node.transform));
                next.extend(editor.children(child).iter().map(|c| (*c, frame)));
                let _ = editor.placed(child, frame, &mut |placed| {
                    count += 1;
                    let Some(mut draw) = placed.draw()?.filter(|_| count < 3000) else { return Ok(()) };
                    if draw.mesh != 0 && !set.has_asset(draw.mesh) {
                        let form = bring(&mut set, draw.mesh).unwrap_or(Bounds::NOTHING);
                        forms.insert(draw.mesh, form);
                    }
                    if !set.has_asset(draw.mesh) {
                        draw.mesh = 0;
                    }
                    if draw.material != 0 {
                        let _ = paint(&mut set, Id(draw.material));
                    }
                    let form = match forms.get(&draw.mesh) {
                        Some(form) => *form,
                        None => bounds_of(draw.form),
                    };
                    let level::Pose { at, rotation, scale } = draw.pose;
                    let pose =
                        crate::pick::Pose { at: at.into(), rotation: Quat::from_array(rotation), scale: scale.into() };
                    around = around.with(pose.bounds(&form));
                    let mut own = Vec::new();
                    set.put(&draw, false, &mut own).map_err(|e| e.to_string())
                });
            }
        }
        _ => return None,
    }
    if around.is_empty() {
        around = Bounds { low: Vec3::splat(-0.5), high: Vec3::splat(0.5) };
    }
    let sun = sun.to_array();
    let warm = Environment {
        direction: sun,
        sun: [2.1, 2.0, 1.85],
        zenith: [0.34, 0.33, 0.32],
        fog: 0.0,
        exposure: 1.0,
        ..Default::default()
    };
    let warm = if paper {
        Environment { sun: [1.5, 1.42, 1.3], horizon: [0.62, 0.57, 0.49], ground: [0.55, 0.5, 0.43], ..warm }
    } else {
        Environment { horizon: [0.045, 0.041, 0.037], ground: [0.028, 0.025, 0.022], ..warm }
    };
    set.surroundings(&surroundings(&warm)).ok()?;
    // Close enough that it fills the picture, from a little above.
    let radius = (around.size().length() / 2.0).max(1e-3);
    let fov = 26f32.to_radians();
    let far = radius * 1.02 / (fov / 2.0).sin();
    let eye = around.centre() + from.normalize() * far;
    let camera = Camera::new(Position::near(eye)?).looking_at(Position::near(around.centre())?);
    Some((set, Camera { field_of_view: fov, near: (far - radius * 1.5).max(0.01), ..camera }))
}

fn bounds_of(form: level::Form) -> Bounds {
    let half = match form {
        level::Form::Plane => Vec3::new(0.5, 0.0, 0.5),
        level::Form::Capsule => Vec3::new(0.5, 1.0, 0.5),
        _ => Vec3::splat(0.5),
    };
    Bounds { low: -half, high: half }
}
