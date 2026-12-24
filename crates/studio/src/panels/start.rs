//! The first page: projects that somebody has worked on, and the way to a new one.

use crate::brand;
use crate::commands::Command as C;
use crate::look::widgets::{ROUND, Weight, button, sized_button, tip, write};
use crate::look::{Icon, Look, font, heavy, places, strong};
use crate::prefs::Recent;
use crate::work::Host;
use egui::{Align2, Color32, Id as Name, Rect, ScrollArea, Sense, Stroke, StrokeKind, TextureHandle, Ui, pos2, vec2};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// The picture that Studio leaves in a project when somebody closes it.
pub const COVER: &str = ".studio-cache/cover.png";
/// Its size in pixels, 16 by 9.
pub const COVER_SIZE: (u32, u32) = (480, 270);

#[derive(Default)]
pub struct State {
    covers: HashMap<PathBuf, Option<TextureHandle>>,
}

impl State {
    /// Covers may be different now.
    pub fn forget(&mut self) {
        self.covers.clear();
    }

    fn cover(&mut self, ui: &Ui, project: &Path, loaded: &mut bool) -> Option<&TextureHandle> {
        if !self.covers.contains_key(project) {
            // One in each frame, so that the page is there at once.
            if std::mem::replace(loaded, true) {
                ui.ctx().request_repaint();
                return None;
            }
            let cover =
                scenes::Picture::load(&project.join(COVER)).ok().filter(|p| p.width <= 1024 && p.height <= 1024);
            let cover = cover.map(|p| {
                let image = egui::ColorImage::from_rgba_unmultiplied([p.width as usize, p.height as usize], &p.pixels);
                ui.ctx().load_texture("cover", image, egui::TextureOptions::LINEAR)
            });
            self.covers.insert(project.to_owned(), cover);
        }
        self.covers.get(project)?.as_ref()
    }

    /// Returns the project that somebody wants to open.
    pub fn show(&mut self, ui: &mut Ui, host: &mut Host) -> Option<PathBuf> {
        let look = Look::of(ui);
        let whole = ui.max_rect();
        ui.painter().rect_filled(whole, 0.0, look.panel);
        let left = whole.with_max_x(whole.left() + (whole.width() * 0.32).clamp(270.0, 380.0));
        ui.painter().rect_filled(left, 0.0, look.bar);
        ui.painter().vline(left.right() - 0.5, left.y_range(), look.hair());
        let mut side = ui.new_child(egui::UiBuilder::new().max_rect(left.shrink2(vec2(36.0, 0.0))).id_salt("side"));
        self.side(&mut side, host, &look);

        let right = whole.with_min_x(left.right()).shrink2(vec2(40.0, 0.0));
        let mut main = ui.new_child(egui::UiBuilder::new().max_rect(right).id_salt("projects"));
        let mut open = None;
        if host.prefs.recent.is_empty() {
            self.nothing(&mut main, host, &look);
        } else {
            ScrollArea::vertical().id_salt("projects").auto_shrink(false).show(&mut main, |ui| {
                ui.add_space(44.0);
                let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
                write(ui, head, "Your projects", strong(15.0), look.rubric);
                open = self.projects(ui, host, &look);
                ui.add_space(30.0);
            });
        }
        open
    }

    fn side(&mut self, ui: &mut Ui, host: &mut Host, look: &Look) {
        let whole = ui.max_rect();
        ui.add_space(46.0);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 60.0), Sense::hover());
        brand::lockup(ui.painter(), rect.min, 52.0, look);
        ui.add_space(26.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        let wide = ui.available_width().min(230.0);
        for (command, weight, words) in
            [(C::NewProject, Weight::First, "New project"), (C::OpenProject, Weight::Plain, "Open a project")]
        {
            let response = sized_button(ui, command.spec().icon, words, weight, vec2(wide, 32.0));
            places::note(words, response.rect);
            if tip(response, command.spec().name, &command.keys(), command.spec().more).clicked() {
                host.command(command);
            }
        }
        let foot = Rect::from_min_max(pos2(whole.left() - 7.0, whole.bottom() - 100.0), whole.max);
        let mut foot = ui.new_child(egui::UiBuilder::new().max_rect(foot).id_salt("foot"));
        foot.spacing_mut().item_spacing.y = 1.0;
        for command in [C::Keys, C::Settings, C::About] {
            if button(&mut foot, None, command.spec().name, Weight::Quiet).clicked() {
                host.command(command);
            }
        }
    }

    /// The very first time.
    fn nothing(&mut self, ui: &mut Ui, host: &mut Host, look: &Look) {
        let middle = ui.max_rect().center();
        let sign = Rect::from_center_size(middle - vec2(0.0, 74.0), vec2(120.0, 120.0));
        brand::first_block(ui.painter(), sign, look.text);
        let text = |y: f32, text: &str, id, ink| {
            ui.painter().text(middle + vec2(0.0, y), Align2::CENTER_CENTER, text, id, ink);
        };
        text(14.0, "Every world begins with a block", heavy(22.0), look.text);
        text(
            42.0,
            "A new project has a ground, a sun and a place to stand. Press Play at any time.",
            font(13.5),
            look.soft,
        );
        let place = Rect::from_center_size(middle + vec2(0.0, 86.0), vec2(180.0, 32.0));
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(place).id_salt("first"));
        let first = sized_button(&mut child, Some(Icon::Plus), "Make the first one", Weight::First, vec2(180.0, 32.0));
        places::note("Make the first one", first.rect);
        if first.clicked() {
            host.command(C::NewProject);
        }
    }

    fn projects(&mut self, ui: &mut Ui, host: &mut Host, look: &Look) -> Option<PathBuf> {
        const GAP: f32 = 18.0;
        let room = ui.available_width();
        let across = ((room + GAP) / (236.0 + GAP)).floor().max(1.0);
        let wide = ((room + GAP) / across - GAP).floor().min(320.0);
        let picture = (wide * 9.0 / 16.0).round();
        let high = picture + 58.0;
        let recent = host.prefs.recent.clone();
        let rows = (recent.len() as f32 / across).ceil();
        let (area, _) = ui.allocate_exact_size(vec2(room, rows * high), Sense::hover());
        let (mut open, mut forget, mut loaded) = (None, None, false);
        for (n, project) in recent.iter().enumerate() {
            let (x, y) = (n as f32 % across, (n as f32 / across).floor());
            let corner = area.min + vec2(x * (wide + GAP), y * high);
            let rect = Rect::from_min_size(corner, vec2(wide, high - 14.0));
            if !ui.is_rect_visible(rect) {
                continue;
            }
            let response = ui.interact(rect, Name::unique("project").with(&project.path), Sense::click());
            places::note(&format!("Project {}", project.name), rect);
            let there = project.path.join("project.json").is_file();
            let frame = Rect::from_min_size(corner, vec2(wide, picture));
            ui.painter().rect_filled(frame, ROUND, look.ground);
            if let Some(cover) = self.cover(ui, &project.path, &mut loaded).filter(|_| there) {
                let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                ui.painter().image(cover.id(), frame, uv, Color32::WHITE);
            } else {
                let sign = Rect::from_center_size(frame.center(), vec2(54.0, 54.0));
                brand::first_block(ui.painter(), sign, look.faint);
            }
            let hovered = response.hovered() || response.has_focus();
            let line = if hovered { Stroke::new(2.0, look.rubric) } else { Stroke::new(1.0, look.line) };
            ui.painter().rect_stroke(frame, ROUND, line, StrokeKind::Outside);
            let words = Rect::from_min_size(pos2(corner.x + 1.0, frame.bottom() + 6.0), vec2(wide - 2.0, 19.0));
            write(ui, words, &project.name, strong(13.5), if there { look.text } else { look.faint });
            let when = if there { ago(project.seen) } else { "The folder is not there any more".into() };
            write(ui, words.translate(vec2(0.0, 18.0)), &when, font(12.0), look.faint);
            let path = project.path.display().to_string();
            let response = tip(response, &project.name, "", path.trim_start_matches(r"\\?\"));
            if response.clicked() && there {
                open = Some(project.path.clone());
            }
            crate::look::widgets::context_menu(&response, 210.0, |ui| {
                use crate::look::widgets::{Item, item};
                if item(
                    ui,
                    Item {
                        icon: Some(Icon::Folder),
                        text: "Open",
                        wants: if there { "" } else { "The folder is gone" },
                        ..Item::default()
                    },
                ) {
                    open = Some(project.path.clone());
                }
                if item(ui, Item { icon: Some(Icon::Close), text: "Take off this list", ..Item::default() }) {
                    forget = Some(n);
                }
            });
        }
        if let Some(n) = forget {
            host.prefs.recent.remove(n);
        }
        open
    }
}

/// How long ago that was, as people say it.
fn ago(seen: u64) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let seconds = now.saturating_sub(seen);
    let many = |n: u64, one: &str, more: &str| if n == 1 { one.to_owned() } else { format!("{n} {more} ago") };
    match seconds {
        0..=119 => "Just now".into(),
        120..=7199 => many(seconds / 60, "A minute ago", "minutes"),
        7200..=86_399 => many(seconds / 3600, "An hour ago", "hours"),
        86_400..=2_591_999 => many(seconds / 86_400, "Yesterday", "days"),
        2_592_000..=31_535_999 => many(seconds / 2_592_000, "A month ago", "months"),
        _ => many(seconds / 31_536_000, "A year ago", "years"),
    }
}

/// A name for the list, if the file of the project cannot say one.
pub fn remembered(path: &Path, recent: &[Recent]) -> String {
    let known = recent.iter().find(|r| r.path == path).map(|r| r.name.clone());
    known.unwrap_or_else(|| path.file_name().map_or(String::new(), |name| name.to_string_lossy().into_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_sound_like_people() {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let said = [10, 60 * 40, 3600 * 5, 86_400, 86_400 * 9, 86_400 * 70].map(|s| ago(now - s));
        assert_eq!(said, ["Just now", "40 minutes ago", "5 hours ago", "Yesterday", "9 days ago", "2 months ago"]);
    }
}
