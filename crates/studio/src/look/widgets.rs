//! Buttons, menus, tabs and heads of sections. Everything is drawn by us, so that it looks and behaves the same
//! wherever it appears.

use super::{Icon, Look, RED, font, size, strong};
use egui::{
    Align2, Color32, CornerRadius, CursorIcon, Popup, PopupCloseBehavior, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, Ui, Vec2, pos2, vec2,
};

/// A small rounding that every control shares.
pub const ROUND: CornerRadius = CornerRadius::same(2);

/// Who has the keyboard, and where the pointer is.
fn state(ui: &Ui, response: &Response, active: bool, look: &Look) -> Color32 {
    if !ui.is_enabled() {
        Color32::TRANSPARENT
    } else if response.is_pointer_button_down_on() && response.contains_pointer() {
        look.press
    } else if active {
        look.chosen
    } else if response.hovered() {
        look.hover
    } else {
        Color32::TRANSPARENT
    }
}

/// People who use the keyboard have to see where they are.
pub fn focus_ring(ui: &Ui, response: &Response, rect: Rect) {
    if response.has_focus() {
        let look = Look::of(ui);
        ui.painter().rect_stroke(rect.expand(1.0), ROUND, Stroke::new(1.0, look.rubric), StrokeKind::Outside);
    }
}

/// Explains something after a moment: its name, the keys for it, and a sentence if that is not enough.
pub fn tip(response: Response, name: &str, keys: &str, more: &str) -> Response {
    if name.is_empty() {
        return response;
    }
    response.on_hover_ui(|ui| {
        let look = Look::of(ui);
        ui.spacing_mut().item_spacing = vec2(10.0, 3.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(name).font(strong(12.5)).color(look.text));
            if !keys.is_empty() {
                ui.label(egui::RichText::new(keys).font(font(12.0)).color(look.soft));
            }
        });
        if !more.is_empty() {
            ui.label(egui::RichText::new(more).font(font(12.0)).color(look.soft));
        }
    })
}

/// A sign that does something when it is clicked.
pub fn icon_button(ui: &mut Ui, icon: Icon, name: &str, keys: &str) -> Response {
    icon_toggle(ui, icon, false, name, keys)
}

/// The same for something that can be on. A red line below says so, like the ribbon of a book.
pub fn icon_toggle(ui: &mut Ui, icon: Icon, on: bool, name: &str, keys: &str) -> Response {
    let look = Look::of(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 22.0), Sense::click());
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, ROUND, state(ui, &response, on, &look));
        let colour = match (ui.is_enabled(), on || response.hovered()) {
            (false, _) => look.off,
            (true, true) => look.text,
            (true, false) => look.soft,
        };
        icon.paint(ui.painter(), rect, colour);
        if on {
            let line = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 2.0), rect.max);
            ui.painter().rect_filled(line, 0.0, look.rubric);
        }
        focus_ring(ui, &response, rect);
    }
    tip(response, name, keys, "")
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    /// Only letters, until the pointer is there.
    Quiet,
    /// With a line around it.
    Plain,
    /// The one thing that most people want here.
    First,
}

/// A button with words, and perhaps a sign before them.
pub fn button(ui: &mut Ui, icon: Option<Icon>, text: &str, weight: Weight) -> Response {
    sized_button(ui, icon, text, weight, vec2(0.0, 24.0))
}
/// The same with a width that it has at least, so that buttons next to each other look alike.
pub fn wide_button(ui: &mut Ui, icon: Option<Icon>, text: &str, weight: Weight, least: f32) -> Response {
    sized_button(ui, icon, text, weight, vec2(least, 24.0))
}

pub fn sized_button(ui: &mut Ui, icon: Option<Icon>, text: &str, weight: Weight, least: egui::Vec2) -> Response {
    let look = Look::of(ui);
    let id = if weight == Weight::First { strong(13.0) } else { font(13.0) };
    let words = ui.painter().layout_no_wrap(text.to_owned(), id, Color32::PLACEHOLDER);
    let edge = if weight == Weight::Quiet { 7.0 } else { 10.0 };
    // How far the words are behind the sign, and how much less room a sign needs at its side than words do.
    let (sign, less) = match icon {
        Some(_) if text.is_empty() => (size::ICON, 1.0),
        Some(_) => (size::ICON + 5.0, 3.0),
        None => (0.0, 0.0),
    };
    let wanted = vec2((words.size().x + sign + edge * 2.0 - less).max(least.x), least.y);
    let (rect, response) = ui.allocate_exact_size(wanted, Sense::click());
    if ui.is_rect_visible(rect) {
        let mut ground = state(ui, &response, false, &look);
        let mut ink = if ui.is_enabled() { look.text } else { look.off };
        match weight {
            Weight::Quiet => {
                if ui.is_enabled() && !response.hovered() {
                    ink = look.soft;
                }
            }
            Weight::Plain => {
                let line = if ui.is_enabled() { look.edge } else { look.line };
                ui.painter().rect_stroke(rect, ROUND, Stroke::new(1.0, line), StrokeKind::Inside);
            }
            Weight::First if ui.is_enabled() => {
                let towards = if look.dark { Color32::WHITE } else { Color32::BLACK };
                let more = if response.is_pointer_button_down_on() { 0.0 } else { 0.35 };
                ground = if response.hovered() { super::mix(look.inverse, towards, more) } else { look.inverse };
                ink = look.inverse_text;
            }
            Weight::First => ground = look.press,
        }
        ui.painter().rect_filled(rect.shrink(if weight == Weight::Plain { 1.0 } else { 0.0 }), ROUND, ground);
        let mut x = rect.center().x - (words.size().x + sign) / 2.0;
        if let Some(icon) = icon {
            let left = if text.is_empty() { x } else { x - 1.0 };
            let place = Rect::from_min_size(pos2(left, rect.top()), vec2(size::ICON, rect.height()));
            icon.paint(ui.painter(), place, if weight == Weight::First && ui.is_enabled() { RED } else { ink });
            x += sign;
        }
        ui.painter().galley(pos2(x, rect.center().y - words.size().y / 2.0), words, ink);
        focus_ring(ui, &response, rect);
    }
    response
}

/// Text in one line that ends with dots if there is no room.
pub fn clipped(ui: &Ui, text: &str, id: egui::FontId, colour: Color32, width: f32) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple_singleline(text.to_owned(), id, colour);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(1.0));
    ui.painter().layout_job(job)
}

/// One line of text at a place, in the middle of its height. Returns how wide it is.
pub fn write(ui: &Ui, place: Rect, text: &str, id: egui::FontId, colour: Color32) -> f32 {
    let words = clipped(ui, text, id, colour, place.width());
    let wide = words.size().x;
    ui.painter().galley(pos2(place.left(), place.center().y - words.size().y / 2.0), words, colour);
    wide
}

/// The same at the right end.
pub fn write_right(ui: &Ui, place: Rect, text: &str, id: egui::FontId, colour: Color32) -> f32 {
    let words = clipped(ui, text, id, colour, place.width());
    let wide = words.size().x;
    ui.painter().galley(pos2(place.right() - wide, place.center().y - words.size().y / 2.0), words, colour);
    wide
}

/// An entry of a menu.
#[derive(Clone, Copy, Default)]
pub struct Item<'a> {
    pub icon: Option<Icon>,
    pub text: &'a str,
    pub keys: &'a str,
    /// What has to be there before somebody can choose this. The entry is grey then, and a tip says it.
    pub wants: &'a str,
    pub checked: bool,
}

/// Returns whether somebody has chosen it. The menu closes by itself then.
pub fn item(ui: &mut Ui, item: Item<'_>) -> bool {
    let look = Look::of(ui);
    let words = ui.painter().layout_no_wrap(item.text.to_owned(), font(13.0), Color32::PLACEHOLDER);
    let keys = ui.painter().layout_no_wrap(item.keys.to_owned(), font(12.0), Color32::PLACEHOLDER);
    let gap = if item.keys.is_empty() { 0.0 } else { 28.0 };
    let wanted = vec2((30.0 + words.size().x + gap + keys.size().x + 10.0).max(ui.available_width()), 24.0);
    let off = !item.wants.is_empty();
    let (rect, response) = ui.allocate_exact_size(wanted, if off { Sense::hover() } else { Sense::click() });
    if ui.is_rect_visible(rect) {
        let lit = !off && (response.hovered() || response.has_focus());
        if lit {
            ui.painter().rect_filled(rect, ROUND, look.press);
        }
        let ink = if off { look.off } else { look.text };
        let place = Rect::from_min_size(rect.min + vec2(5.0, 0.0), vec2(size::ICON, rect.height()));
        if item.checked {
            Icon::Check.paint(ui.painter(), place, look.rubric);
        } else if let Some(icon) = item.icon {
            icon.paint(ui.painter(), place, if off { look.off } else { look.soft });
        }
        let middle = rect.center().y;
        ui.painter().galley(pos2(rect.left() + 28.0, middle - words.size().y / 2.0), words, ink);
        let at = pos2(rect.right() - 9.0 - keys.size().x, middle - keys.size().y / 2.0);
        ui.painter().galley(at, keys, look.faint);
    }
    tip(response, item.wants, "", "").clicked()
}

/// A thin line between groups of entries.
pub fn divide(ui: &mut Ui) {
    let look = Look::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 7.0), Sense::hover());
    ui.painter().hline(rect.x_range(), rect.center().y.round() + 0.5, look.hair());
}

/// What a group of entries is about.
pub fn caption(ui: &mut Ui, text: &str) {
    let look = Look::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width().max(60.0), 20.0), Sense::hover());
    write(ui, rect.shrink2(vec2(8.0, 0.0)), text, strong(11.5), look.rubric);
}

/// Opens a list below something that was clicked.
pub fn menu<R>(response: &Response, width: f32, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let shown = Popup::menu(response).gap(3.0).width(width).show(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        content(ui)
    });
    shown.map(|inner| inner.inner)
}

/// The same for the second mouse button, at the pointer.
pub fn context_menu<R>(response: &Response, width: f32, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let shown = Popup::context_menu(response).width(width).show(|ui| {
        ui.spacing_mut().item_spacing = Vec2::ZERO;
        content(ui)
    });
    shown.map(|inner| inner.inner)
}

/// A sheet that stays open while somebody works in it.
pub fn sheet<R>(response: &Response, width: f32, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let shown = Popup::menu(response)
        .gap(3.0)
        .width(width)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(content);
    shown.map(|inner| inner.inner)
}

/// The head of a part of a panel. A red sign says where it begins. Returns whether the part is open.
pub fn section(ui: &mut Ui, title: &str, extra: impl FnOnce(&mut Ui)) -> bool {
    let look = Look::of(ui);
    let id = ui.make_persistent_id(("section", title));
    let mut open = ui.data(|d| d.get_temp(id)).unwrap_or(true);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), size::HEAD), Sense::hover());
    let response = ui.interact(rect, id.with("head"), Sense::click());
    ui.painter().hline(rect.x_range(), rect.top() + 0.5, look.hair());
    if response.hovered() {
        ui.painter().rect_filled(rect.with_min_y(rect.top() + 1.0), 0.0, look.hover);
    }
    let sign = Rect::from_min_size(rect.min + vec2(5.0, 0.0), vec2(12.0, rect.height()));
    let icon = if open { Icon::Down } else { Icon::Right };
    icon.paint(ui.painter(), sign, look.rubric);
    write(ui, rect.with_min_x(rect.left() + 21.0), title, strong(12.5), look.text);
    if response.clicked() {
        open = !open;
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    focus_ring(ui, &response, rect.shrink(2.0));
    let right = rect.with_min_x(rect.center().x).shrink2(vec2(5.0, 0.0));
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(layout));
    child.spacing_mut().item_spacing.x = 1.0;
    extra(&mut child);
    open
}

/// Words to choose between, where only one is right. Returns the one that was clicked.
pub fn tabs(ui: &mut Ui, all: &[(&str, usize)], now: usize) -> Option<usize> {
    let look = Look::of(ui);
    let mut chosen = None;
    for (n, (name, count)) in all.iter().enumerate() {
        let on = n == now;
        let id = if on { strong(12.5) } else { font(12.5) };
        let words = ui.painter().layout_no_wrap((*name).to_owned(), id, Color32::PLACEHOLDER);
        let number = if *count > 0 { count.to_string() } else { String::new() };
        let number = ui.painter().layout_no_wrap(number, font(11.0), Color32::PLACEHOLDER);
        let more = if *count > 0 { number.size().x + 4.0 } else { 0.0 };
        let (rect, response) = ui.allocate_exact_size(vec2(words.size().x + more + 16.0, size::HEAD), Sense::click());
        let ink = if on || response.hovered() { look.text } else { look.soft };
        let at = pos2(rect.left() + 8.0, rect.center().y - words.size().y / 2.0);
        let end = at.x + words.size().x + 4.0;
        ui.painter().galley(at, words, ink);
        ui.painter().galley(pos2(end, rect.center().y - number.size().y / 2.0 + 0.5), number, look.faint);
        if on {
            let line = Rect::from_min_max(pos2(rect.left() + 8.0, rect.bottom() - 2.0), rect.max - vec2(8.0, 0.0));
            ui.painter().rect_filled(line, 0.0, look.rubric);
        }
        focus_ring(ui, &response, rect.shrink(3.0));
        if response.clicked() {
            chosen = Some(n);
        }
    }
    chosen
}

/// An edge between two panels that can be moved. Returns how far.
pub fn edge(ui: &Ui, id: &str, rect: Rect, upright: bool) -> f32 {
    let look = Look::of(ui);
    let response = ui.interact(
        rect.expand2(if upright { vec2(3.0, 0.0) } else { vec2(0.0, 3.0) }),
        egui::Id::unique(id),
        Sense::drag(),
    );
    let active = response.hovered() || response.dragged();
    let lit = ui.ctx().animate_bool(response.id, active);
    ui.painter().rect_filled(
        rect,
        0.0,
        super::mix(look.line, look.rubric, if response.dragged() { 1.0 } else { lit * 0.7 }),
    );
    if active {
        ui.ctx().set_cursor_icon(if upright { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical });
    }
    let by = response.drag_delta();
    if upright { by.x } else { by.y }
}

/// What a panel says while there is nothing in it: what belongs here, and how it gets here.
pub fn empty(ui: &mut Ui, icon: Icon, title: &str, more: &str) {
    let look = Look::of(ui);
    ui.add_space((ui.available_height() * 0.28).min(60.0));
    ui.vertical_centered(|ui| {
        ui.set_max_width(ui.available_width().min(260.0));
        let (rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
        icon.paint_sized(ui.painter(), rect, 22.0, look.faint);
        ui.add_space(2.0);
        ui.label(egui::RichText::new(title).font(strong(13.0)).color(look.soft));
        ui.label(egui::RichText::new(more).font(font(12.0)).color(look.faint));
    });
}

/// A name of a key, printed like one.
pub fn key(ui: &Ui, at: Pos2, text: &str, look: &Look) -> f32 {
    let words = ui.painter().layout_no_wrap(text.to_owned(), font(11.0), look.soft);
    let rect = Rect::from_min_size(at, words.size() + vec2(8.0, 2.0));
    ui.painter().rect_stroke(rect, ROUND, Stroke::new(1.0, look.edge), StrokeKind::Inside);
    ui.painter().galley(rect.min + vec2(4.0, 1.0), words, look.soft);
    rect.width()
}

/// A word on coloured ground, for example how many problems there are.
pub fn badge(ui: &Ui, right: Pos2, text: &str, ground: Color32, ink: Color32) -> f32 {
    let rect =
        ui.painter().text(right - vec2(5.0, 0.0), Align2::RIGHT_CENTER, text, strong(11.0), Color32::TRANSPARENT);
    let rect = rect.expand2(vec2(5.0, 1.0));
    ui.painter().rect_filled(rect, ROUND, ground);
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, text, strong(11.0), ink);
    rect.width()
}
