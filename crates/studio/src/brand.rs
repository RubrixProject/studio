//! The signs of Rubrix. They are drawn and not loaded, so they are sharp at every size. Where they come from and what
//! they mean is written in `workspace/brand/README.md`.

use crate::look::{Look, RED};
use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, Vec2, pos2, vec2};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mark {
    /// A block that walks: the whole project.
    Project,
    /// A block that is a pencil.
    Studio,
    /// Two banks of an engine.
    Engine,
}

/// The icon of Studio for the bar of the window and for the task bar: side in pixels, and four bytes for each pixel. The
/// smallest ones were drawn for their few pixels, so they are read from the file and not made smaller here.
pub fn icons() -> Vec<(u32, Vec<u8>)> {
    let file = include_bytes!("../art/rubrix-studio.ico");
    let number =
        |at: usize| file.get(at..at + 4).and_then(|b| b.try_into().ok()).map_or(0, u32::from_le_bytes) as usize;
    let count = usize::from(file[4]);
    let pictures = (0..count).filter_map(|n| {
        let (size, start) = (number(6 + 16 * n + 8), number(6 + 16 * n + 12));
        let image = import::image(file.get(start..start + size)?).ok()?;
        Some((image.width(), image.pixels().iter().flatten().copied().collect()))
    });
    pictures.collect()
}

/// The side of the square on which the signs were drawn.
const SIDE: f32 = 240.0;
const BLOCK: [f32; 4] = [62.0, 16.0, 178.0, 132.0];

struct Sheet<'a> {
    painter: &'a Painter,
    corner: Pos2,
    scale: f32,
}

impl Sheet<'_> {
    fn new(painter: &Painter, place: Rect) -> Sheet<'_> {
        let side = place.width().min(place.height());
        Sheet { painter, corner: place.center() - Vec2::splat(side / 2.0), scale: side / SIDE }
    }
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.corner + vec2(x, y) * self.scale
    }
    fn form(&self, corners: &[(f32, f32)], colour: Color32) {
        let corners = corners.iter().map(|&(x, y)| self.at(x, y)).collect();
        self.painter.add(Shape::convex_polygon(corners, colour, Stroke::NONE));
    }
    fn block(&self, up: f32, colour: Color32) {
        let [a, b, c, d] = BLOCK;
        self.form(&[(a, b - up), (c, b - up), (c, d - up), (a, d - up)], colour);
    }
}

/// Draws a sign into the middle of a place.
pub fn paint(painter: &Painter, mark: Mark, place: Rect, ink: Color32) {
    let sheet = Sheet::new(painter, place);
    sheet.block(0.0, RED);
    match mark {
        Mark::Project => {
            sheet.form(&[(62.0, 144.0), (106.0, 144.0), (106.0, 224.0), (62.0, 224.0)], ink);
            sheet.form(&[(120.0, 144.0), (169.0, 144.0), (213.0, 224.0), (160.0, 224.0)], ink);
        }
        Mark::Studio => {
            sheet.form(&[(62.0, 144.0), (178.0, 144.0), (136.0, 202.0), (104.0, 202.0)], ink);
            sheet.form(&[(109.5, 210.0), (130.5, 210.0), (120.0, 224.0)], RED);
        }
        Mark::Engine => {
            sheet.form(&[(36., 144.), (90., 144.), (120., 192.), (120., 224.), (89., 224.)], ink);
            sheet.form(&[(120., 192.), (150., 144.), (204., 144.), (151., 224.), (120., 224.)], ink);
        }
    }
}

/// The block walks on the spot while something is loading. `time` is in seconds.
pub fn walk(painter: &Painter, place: Rect, ink: Color32, time: f64) {
    let sheet = Sheet::new(painter, place);
    let phase = (time * 1.25).fract() as f32 * std::f32::consts::TAU;
    let leg = |hip: f32, phase: f32| {
        // A foot goes back along the ground, and comes forward above it.
        let (away, up) = (phase.cos() * 34.0, (-phase.sin()).max(0.0) * 20.0);
        let foot = hip + away;
        sheet.form(
            &[(hip - 22.0, 144.0), (hip + 22.0, 144.0), (foot + 24.0, 224.0 - up), (foot - 24.0, 224.0 - up)],
            ink,
        );
    };
    leg(90.0, phase);
    leg(150.0, phase + std::f32::consts::PI);
    sheet.block((phase * 2.0).cos() * 4.0 + 2.0, RED);
}

/// The block has fallen over. A game did not work.
pub fn fallen(painter: &Painter, place: Rect, ink: Color32) {
    let sheet = Sheet::new(painter, place);
    let (sin, cos) = 24f32.to_radians().sin_cos();
    let turn = |x: f32, y: f32| (x * cos - y * sin, x * sin + y * cos);
    // It stands on one corner, and its legs are in the air.
    let foot = (112.0, 210.0);
    let form = |corners: &[(f32, f32)], colour| {
        let corners: Vec<_> = corners.iter().map(|&(x, y)| turn(x, y)).map(|(x, y)| (foot.0 + x, foot.1 + y)).collect();
        sheet.form(&corners, colour);
    };
    form(&[(0.0, -112.0), (112.0, -112.0), (112.0, 0.0), (0.0, 0.0)], RED);
    form(&[(-12.0, -112.0), (-12.0, -72.0), (-84.0, -72.0), (-84.0, -112.0)], ink);
    form(&[(-12.0, -46.0), (-12.0, 0.0), (-78.0, 38.0), (-78.0, -10.0)], ink);
    sheet.form(&[(10.0, 212.0), (230.0, 212.0), (230.0, 220.0), (10.0, 220.0)], ink);
}

/// A block on the ground, for places where nothing is yet.
pub fn first_block(painter: &Painter, place: Rect, ink: Color32) {
    let sheet = Sheet::new(painter, place);
    sheet.block(-80.0, RED);
    sheet.form(&[(10.0, 212.0), (230.0, 212.0), (230.0, 220.0), (10.0, 220.0)], ink);
}

/// The sign with the name beside it. Returns how wide both are.
pub fn lockup(painter: &Painter, at: Pos2, height: f32, look: &Look) -> f32 {
    let place = Rect::from_min_size(at, Vec2::splat(height));
    // The drawing has air around it, and letters do not.
    let place = place.translate(vec2(-height * 0.25, 0.0));
    paint(painter, Mark::Studio, place, look.text);
    let words = |text: &str, colour: Color32, size: f32| {
        painter.layout_no_wrap(text.to_owned(), crate::look::heavy(size), colour)
    };
    let left = at.x + height * 0.66;
    let name = words("Rubrix", look.text, height * 0.5);
    let kind = words("Studio", look.soft, height * 0.5);
    let y = at.y + height * 0.52 - name.size().y / 2.0;
    let after = left + name.size().x + height * 0.13;
    let end = after + kind.size().x;
    painter.galley(pos2(left, y), name, look.text);
    painter.galley(pos2(after, y), kind, look.soft);
    end - at.x
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_icon_is_there_in_every_size() {
        let sizes: Vec<u32> = super::icons()
            .iter()
            .map(|(side, pixels)| {
                assert_eq!(pixels.len(), (side * side * 4) as usize);
                *side
            })
            .collect();
        assert_eq!(sizes, [16, 20, 24, 32, 40, 48, 64, 128, 256]);
    }
}
