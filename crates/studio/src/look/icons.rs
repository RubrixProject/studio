//! Our own signs. Each one is drawn by hand on a square of 16 with lines of the same width, so that they look like one
//! family at every display scale.
//!
//! The drawings are short texts in the manner of SVG paths: `M` start, `L` `H` `V` lines, `C` curve, `Z` close. Added
//! are `O x y r` for a circle, `E x y rx ry` for an ellipse, `A x y r from to` for a part of a circle in degrees, and
//! `F`, after which shapes are filled instead of outlined.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2};
use std::sync::LazyLock;

macro_rules! icons {
    ($($name:ident = $path:literal,)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        pub enum Icon { $($name),* }
        const PATHS: &[&str] = &[$($path),*];
        impl Icon {
            pub const ALL: &[Icon] = &[$(Icon::$name),*];
        }
    };
}

icons! {
    // Tools.
    Select = "M4.2 2.2 V12.4 L6.9 9.9 L8.7 13.8 L10.5 13 L8.7 9.2 H12.3 Z",
    Move = "M8 2 V14 M2 8 H14 M6.2 3.8 L8 2 L9.8 3.8 M6.2 12.2 L8 14 L9.8 12.2 M3.8 6.2 L2 8 L3.8 9.8 M12.2 6.2 L14 8 L12.2 9.8",
    Rotate = "A 8 8.4 5 -30 230 M12.6 2.6 L12.4 6 L9 5.6",
    Resize = "M2.5 9 V13.5 H7 M9 2.5 H13.5 V7 M2.8 13.2 L13.2 2.8",
    Local = "M6 10 V2.5 M6 10 L13.4 12.4 M6 10 L2.4 13.6 M4.4 4.1 L6 2.5 L7.6 4.1 M11.4 13.5 L13.4 12.4 L12.3 10.4",
    World = "O 8 8 5.7 M2.3 8 H13.7 M8 2.3 C11 5.2 11 10.8 8 13.7 M8 2.3 C5 5.2 5 10.8 8 13.7",
    Snap = "M3 2.5 V8 C3 14.8 13 14.8 13 8 V2.5 H10 V8 C10 10.8 6 10.8 6 8 V2.5 Z M3 5.4 H6 M10 5.4 H13",
    Grid = "M2.5 2.5 H13.5 V13.5 H2.5 Z M6.2 2.5 V13.5 M9.8 2.5 V13.5 M2.5 6.2 H13.5 M2.5 9.8 H13.5",
    Focus = "M2.5 5.2 V2.5 H5.2 M10.8 2.5 H13.5 V5.2 M13.5 10.8 V13.5 H10.8 M5.2 13.5 H2.5 V10.8 O 8 8 2.1",
    Drop = "M8 2 V9.4 M5 6.6 L8 9.6 L11 6.6 M2.5 13 H13.5",
    // What there is in a scene.
    Scene = "M2 3 H14 V13 H2 Z M2.2 11.2 L6 7.4 L8.8 10.2 L10.8 8.4 L13.8 11.2 O 10.9 5.9 0.9",
    Group = "M2.5 5 V2.5 H5 M11 2.5 H13.5 V5 M13.5 11 V13.5 H11 M5 13.5 H2.5 V11 M5.5 5.5 H10.5 V10.5 H5.5 Z",
    Block = "M8 1.8 L13.6 4.9 V11.1 L8 14.2 L2.4 11.1 V4.9 Z M2.4 4.9 L8 8 L13.6 4.9 M8 8 V14.2",
    Wedge = "M1.8 12.4 H9.8 V4.6 Z M9.8 4.6 L14.2 2.8 V10.4 L9.8 12.4",
    Ball = "O 8 8 5.8 M2.4 8.8 C4.6 11.4 11.4 11.4 13.6 8.8",
    Cylinder = "E 8 4 4.8 1.9 M3.2 4 V12 C3.2 14.5 12.8 14.5 12.8 12 V4",
    Capsule = "M4.4 6 C4.4 1.2 11.6 1.2 11.6 6 V10 C11.6 14.8 4.4 14.8 4.4 10 Z M4.4 6.2 C4.4 8 11.6 8 11.6 6.2",
    Cone = "M8 1.8 L3 11.8 C3 14.6 13 14.6 13 11.8 Z",
    Plane = "M5 4.5 H15 L11 11.5 H1 Z",
    Model = "M8 1.8 L14 6.4 L11.6 13.6 H4.4 L2 6.4 Z M2 6.4 L8 8.6 L14 6.4 M8 8.6 L11.6 13.6 M8 8.6 L4.4 13.6",
    Template = "M2.5 9.8 V13.5 H13.5 V9.8 M4.6 11.2 H11.4 F M5 2.5 H11 V8.2 H5 Z",
    Instance = "M2.6 2.6 H13.4 V13.4 H2.6 Z F M5.2 5.2 H10.8 V10.8 H5.2 Z",
    Lamp = "M5.8 10.6 C5.8 9 3.7 8.5 3.7 5.9 C3.7 0.7 12.3 0.7 12.3 5.9 C12.3 8.5 10.2 9 10.2 10.6 Z M6.1 12.6 H9.9 M6.9 14.3 H9.1",
    Camera = "M1.8 4.6 H10 V11.8 H1.8 Z M10 7.4 L14.2 5 V11.4 L10 9",
    Solid = "M2.8 2.8 H13.2 V13.2 H2.8 Z M2.8 8 L8 2.8 M2.8 13.2 L13.2 2.8 M8 13.2 L13.2 8",
    Flag = "M4 14.2 V2 M4 2.8 H12.6 L10.2 5.9 L12.6 9 H4",
    Material = "O 8 8 5.7 A 8 8 3.4 185 265",
    Image = "M2 3 H14 V13 H2 Z O 5.4 6.3 1.1 M2.3 12 L6.4 8.6 L8.8 10.6 L11 8.8 L13.8 11.4",
    Sun = "O 8 8 2.9 M8 1.4 V3 M8 13 V14.6 M1.4 8 H3 M13 8 H14.6 M3.3 3.3 L4.5 4.5 M11.5 11.5 L12.7 12.7 M12.7 3.3 L11.5 4.5 M4.5 11.5 L3.3 12.7",
    // Running a game.
    Play = "F M4.6 2.6 L13.2 8 L4.6 13.4 Z",
    Stop = "F M3.8 3.8 H12.2 V12.2 H3.8 Z",
    Pause = "F M4 3 H6.8 V13 H4 Z M9.2 3 H12 V13 H9.2 Z",
    Again = "A 8 8 5.2 -60 215 M10.4 0.8 L10.8 3.7 L7.8 4.2",
    Window = "M2 3 H14 V13 H2 Z M2 5.8 H14",
    People = "O 6 5.3 2.4 M1.6 13.2 C1.6 8.9 10.4 8.9 10.4 13.2 A 10.6 5.3 2.4 -90 80 M12 9.7 C13.7 10.2 14.5 11.5 14.5 13.2",
    // Things to do.
    Right = "M6.2 4 L10.2 8 L6.2 12",
    Down = "M4 6.2 L8 10.2 L12 6.2",
    Left = "M9.8 4 L5.8 8 L9.8 12",
    Plus = "M8 3 V13 M3 8 H13",
    Minus = "M3 8 H13",
    Close = "M4 4 L12 12 M12 4 L4 12",
    Check = "M3.2 8.4 L6.4 11.6 L12.8 4.6",
    Search = "O 7 7 4.2 M10.1 10.1 L13.6 13.6",
    Eye = "M1.5 8 C4 3.4 12 3.4 14.5 8 C12 12.6 4 12.6 1.5 8 Z O 8 8 2",
    EyeOff = "M1.5 8 C4 3.4 12 3.4 14.5 8 C12 12.6 4 12.6 1.5 8 Z M3 13.4 L13 2.6",
    Lock = "M3.8 7.4 H12.2 V13.6 H3.8 Z M5.4 7.4 V5.4 C5.4 1.9 10.6 1.9 10.6 5.4 V7.4",
    Unlock = "M3.8 7.4 H12.2 V13.6 H3.8 Z M5.4 7.4 V4.4 C5.4 1.2 10.2 1.2 10.6 4",
    More = "F O 3.4 8 1.2 O 8 8 1.2 O 12.6 8 1.2",
    Reset = "M2.8 3 V6.8 H6.6 M3 6.6 C4.6 2.4 13.2 2.8 13.2 8.6 C13.2 13.6 6.4 14.6 4.2 11.2",
    Undo = "M5.8 3.4 L2.4 6.8 L5.8 10.2 M2.4 6.8 H9.8 C14.8 6.8 14.8 13 9.8 13 H7",
    Redo = "M10.2 3.4 L13.6 6.8 L10.2 10.2 M13.6 6.8 H6.2 C1.2 6.8 1.2 13 6.2 13 H9",
    Link = "M6.4 9.6 L9.6 6.4 M7 4.6 L8.6 3 C11.2 0.8 15.2 4.8 13 7.4 L11.4 9 M9 11.4 L7.4 13 C4.8 15.2 0.8 11.2 3 8.6 L4.6 7",
    Folder = "M2 3.6 H6.4 L8 5.4 H14 V12.8 H2 Z",
    File = "M4 2 H9.4 L12.4 5 V14 H4 Z M9.4 2 V5 H12.4",
    Trash = "M2.8 4.4 H13.2 M6 4.4 V2.6 H10 V4.4 M4.2 4.4 L4.9 13.6 H11.1 L11.8 4.4 M6.8 6.9 V11.2 M9.2 6.9 V11.2",
    Copy = "M5.6 5.6 H13.6 V13.6 H5.6 Z M10.4 5.6 V2.4 H2.4 V10.4 H5.6",
    Pencil = "M2.8 13.2 L3.6 10 L10.9 2.7 L13.3 5.1 L6 12.4 Z M9.2 4.4 L11.6 6.8",
    Import = "M8 1.8 V9.6 M5 6.8 L8 9.8 L11 6.8 M2.5 10.4 V13.6 H13.5 V10.4",
    Outside = "M6.4 3 H2.8 V13.2 H13 V9.6 M9.4 2.6 H13.4 V6.6 M13.2 2.8 L7.6 8.4",
    // Knowing what happens.
    Warning = "M8 2 L14.6 13.4 H1.4 Z M8 6.4 V9.6 F O 8 11.5 0.8",
    Problem = "M5.4 1.9 H10.6 L14.1 5.4 V10.6 L10.6 14.1 H5.4 L1.9 10.6 V5.4 Z M8 4.8 V8.8 F O 8 11 0.8",
    Info = "O 8 8 6 M8 7.4 V11.2 F O 8 5.1 0.8",
    History = "O 8 8 5.7 M8 4.6 V8 L10.6 9.6",
    Output = "M2 3 H14 V13 H2 Z M4.6 6.2 L6.6 8 L4.6 9.8 M8 10 H11.2",
    Table = "M2 3 H14 V13 H2 Z M2 6.3 H14 M6.4 6.3 V13 M2 9.6 H14",
    Agent = "M8 1.6 C8.5 6 10 7.5 14.4 8 C10 8.5 8.5 10 8 14.4 C7.5 10 6 8.5 1.6 8 C6 7.5 7.5 6 8 1.6 Z",
    Settings = "M2.4 4.6 H8 M11.6 4.6 H13.6 O 9.8 4.6 1.8 M2.4 11.4 H4.4 M8 11.4 H13.6 O 6.2 11.4 1.8",
    LeftSide = "M2 3 H14 V13 H2 Z F M2 3 H6.4 V13 H2 Z",
    RightSide = "M2 3 H14 V13 H2 Z F M9.6 3 H14 V13 H9.6 Z",
    BelowSide = "M2 3 H14 V13 H2 Z F M2 9 H14 V13 H2 Z",
}

struct Line {
    points: Vec<Pos2>,
    closed: bool,
    filled: bool,
}

fn ring(centre: Pos2, x: f32, y: f32, from: f32, to: f32) -> Vec<Pos2> {
    let steps = ((to - from).abs() / 9.0).ceil().max(6.0) as usize;
    let angle = |n: usize| (from + (to - from) * n as f32 / steps as f32).to_radians();
    (0..=steps).map(|n| centre + egui::vec2(angle(n).cos() * x, angle(n).sin() * y)).collect()
}

/// Turns a drawing into lines. A curve becomes as many of them as nobody can see at the sizes that we use.
fn parse(path: &str) -> Vec<Line> {
    let letter = |c: char| c.is_ascii_uppercase();
    let mut lines: Vec<Line> = Vec::new();
    let mut filled = false;
    let mut at = Pos2::ZERO;
    // Each command is a letter and the numbers up to the next letter.
    for (start, command) in path.match_indices(letter) {
        let rest = &path[start + 1..];
        let mut numbers =
            rest[..rest.find(letter).unwrap_or(rest.len())].split_ascii_whitespace().map_while(|n| n.parse().ok());
        let mut number = || numbers.next().unwrap_or(f32::NAN);
        match command {
            "F" => filled = true,
            "M" => {
                at = pos2(number(), number());
                lines.push(Line { points: vec![at], closed: false, filled });
            }
            "O" | "E" => {
                let (centre, x) = (pos2(number(), number()), number());
                let mut points = ring(centre, x, if command == "E" { number() } else { x }, 0.0, 360.0);
                points.pop();
                lines.push(Line { points, closed: true, filled });
            }
            "A" => {
                let (centre, r) = (pos2(number(), number()), number());
                lines.push(Line { points: ring(centre, r, r, number(), number()), closed: false, filled });
            }
            _ => {
                let Some(line) = lines.last_mut() else { continue };
                match command {
                    "L" => at = pos2(number(), number()),
                    "H" => at.x = number(),
                    "V" => at.y = number(),
                    "C" => {
                        let mut point = || pos2(number(), number()).to_vec2();
                        let (from, a, b, to) = (at.to_vec2(), point(), point(), point());
                        for n in 1..10 {
                            let t = n as f32 / 10.0;
                            let u = 1.0 - t;
                            let way = from * (u * u * u) + a * (3.0 * u * u * t) + b * (3.0 * u * t * t);
                            line.points.push((way + to * (t * t * t)).to_pos2());
                        }
                        at = to.to_pos2();
                    }
                    _ => {
                        line.closed = command == "Z";
                        continue;
                    }
                }
                line.points.push(at);
            }
        }
    }
    lines
}

static ICONS: LazyLock<Vec<Vec<Line>>> = LazyLock::new(|| PATHS.iter().map(|path| parse(path)).collect());

impl Icon {
    /// Draws it in the middle of a place, 16 points wide unless the place is smaller.
    pub fn paint(self, painter: &Painter, place: Rect, colour: Color32) {
        self.paint_sized(painter, place, place.width().min(place.height()).min(16.0), colour);
    }
    pub fn paint_sized(self, painter: &Painter, place: Rect, size: f32, colour: Color32) {
        let factor = size / 16.0;
        let corner = place.center() - egui::Vec2::splat(size / 2.0);
        // Whole pixels, or straight lines get blurred.
        let per_point = painter.pixels_per_point();
        let corner = pos2((corner.x * per_point).round() / per_point, (corner.y * per_point).round() / per_point);
        let stroke = Stroke::new(1.25 * factor.max(0.75), colour);
        for line in &ICONS[self as usize] {
            let points: Vec<Pos2> = line.points.iter().map(|p| corner + p.to_vec2() * factor).collect();
            painter.add(match (line.filled, line.closed) {
                (true, _) => Shape::convex_polygon(points, colour, Stroke::NONE),
                (false, true) => Shape::closed_line(points, stroke),
                (false, false) => Shape::line(points, stroke),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A slip in one of the drawings is easy to miss.
    #[test]
    fn every_icon_fills_its_square_and_stays_inside() {
        for (icon, path) in Icon::ALL.iter().zip(PATHS) {
            let lines = parse(path);
            let points = || lines.iter().flat_map(|l| &l.points);
            let all = Rect::from_points(&points().copied().collect::<Vec<_>>());
            assert!(Rect::from_min_max(pos2(0.6, 0.6), pos2(15.4, 15.4)).contains_rect(all), "{icon:?} is at {all:?}");
            assert!(all.width().max(all.height()) > 7.5, "{icon:?} is only {:?}", all.size());
            assert!(points().all(|p| p.is_finite()), "{icon:?}");
            assert!(!path.contains(','), "{icon:?}");
        }
    }
}
