//! Fields for numbers, words, colours and choices.

use super::widgets::{ROUND, clipped, focus_ring, item, sheet, write};
use super::{Icon, Look, font, places, size, strong};
use egui::text::CCursorRange;
use egui::{
    Color32, CursorIcon, Frame, Id, Key, Margin, Mesh, Popup, Pos2, Rect, Response, Sense, Stroke, StrokeKind,
    TextEdit, Ui, pos2, vec2,
};

/// What somebody does with a value at this moment.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Touch<T> {
    Nothing,
    /// They are still dragging, or trying something out.
    Trying(T),
    /// They have decided.
    Done(T),
    /// They have changed their mind.
    Back,
}

impl<T> Touch<T> {
    pub fn map<U>(self, to: impl FnOnce(T) -> U) -> Touch<U> {
        match self {
            Touch::Nothing => Touch::Nothing,
            Touch::Trying(value) => Touch::Trying(to(value)),
            Touch::Done(value) => Touch::Done(to(value)),
            Touch::Back => Touch::Back,
        }
    }
    pub fn is_something(&self) -> bool {
        !matches!(self, Touch::Nothing)
    }
    /// The one of two that says something.
    pub fn or(self, other: Touch<T>) -> Touch<T> {
        if self.is_something() { self } else { other }
    }
}

/// What a number shall become. If several things are chosen, each of them may have another one.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Entry {
    To(f64),
    By(f64),
    Times(f64),
}

impl Entry {
    pub fn on(self, old: f32) -> f32 {
        let old = f64::from(old);
        (match self {
            Entry::To(value) => value,
            Entry::By(value) => old + value,
            Entry::Times(value) => old * value,
        }) as f32
    }
}

/// Reads what somebody has written: a number, a small calculation such as `(3 + 1.5) * 2`, or with `+`, `*` or `/` in
/// front what happens to the number that is there. A minus belongs to the number, so taking away is `-=`. Units after it
/// do no harm.
pub fn read(text: &str) -> Option<Entry> {
    let text = text.trim().replace(',', ".");
    let after = |sign: &str| text.strip_prefix(sign).map(|rest| calculate(rest.strip_prefix('=').unwrap_or(rest)));
    if let Some(rest) = text.strip_prefix("-=") {
        calculate(rest).map(|v| Entry::By(-v))
    } else if let Some(value) = after("+") {
        value.map(Entry::By)
    } else if let Some(value) = after("*") {
        value.map(Entry::Times)
    } else if let Some(value) = after("/") {
        value.filter(|v| *v != 0.0).map(|v| Entry::Times(1.0 / v))
    } else {
        calculate(&text).map(Entry::To)
    }
}

fn calculate(text: &str) -> Option<f64> {
    struct Reader<'a>(&'a [u8]);
    impl Reader<'_> {
        fn next(&mut self) -> Option<u8> {
            while let [b' ', rest @ ..] = self.0 {
                self.0 = rest;
            }
            self.0.first().copied()
        }
        fn take(&mut self, wanted: u8) -> bool {
            let found = self.next() == Some(wanted);
            if found {
                self.0 = &self.0[1..];
            }
            found
        }
        fn sum(&mut self, depth: u32) -> Option<f64> {
            let mut value = self.product(depth)?;
            loop {
                if self.take(b'+') {
                    value += self.product(depth)?;
                } else if self.take(b'-') {
                    value -= self.product(depth)?;
                } else {
                    return Some(value);
                }
            }
        }
        fn product(&mut self, depth: u32) -> Option<f64> {
            let mut value = self.one(depth)?;
            loop {
                if self.take(b'*') {
                    value *= self.one(depth)?;
                } else if self.take(b'/') {
                    value /= self.one(depth)?;
                } else {
                    return Some(value);
                }
            }
        }
        fn one(&mut self, depth: u32) -> Option<f64> {
            if depth > 20 {
                return None;
            }
            if self.take(b'-') {
                return self.one(depth + 1).map(|v| -v);
            }
            if self.take(b'+') {
                return self.one(depth + 1);
            }
            if self.take(b'(') {
                let value = self.sum(depth + 1)?;
                return self.take(b')').then_some(value);
            }
            self.next()?;
            let end = self.0.iter().position(|b| !b.is_ascii_digit() && *b != b'.').unwrap_or(self.0.len());
            let value = std::str::from_utf8(&self.0[..end]).ok()?.parse().ok()?;
            self.0 = &self.0[end..];
            Some(value)
        }
    }
    // Whatever stands behind the number, such as `m` or a degree sign.
    let text = text.trim_end_matches(|c: char| c.is_alphabetic() || c == '\u{b0}' || c == '%' || c == ' ');
    let mut reader = Reader(text.as_bytes());
    let value = reader.sum(0)?;
    (reader.next().is_none() && value.is_finite()).then_some(value)
}

/// How a number looks and how far a drag moves it.
#[derive(Clone, Copy, Debug)]
pub struct Number<'a> {
    /// For each point that the pointer moves.
    pub speed: f64,
    pub digits: usize,
    pub unit: &'a str,
    pub range: (f64, f64),
    /// A letter before it, and its colour.
    pub label: Option<(&'a str, Color32)>,
    /// Shows how much of the range is reached.
    pub bar: bool,
}

impl Default for Number<'_> {
    fn default() -> Self {
        Number { speed: 0.02, digits: 3, unit: "", range: (f64::MIN, f64::MAX), label: None, bar: false }
    }
}

/// As short as possible: `2.5` and not `2.500`.
pub fn short(value: f64, digits: usize) -> String {
    let text = format!("{value:.digits$}");
    let text = if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.') } else { &text };
    if text == "-0" { "0".into() } else { text.into() }
}

/// What is written in a field that somebody edits right now.
#[derive(Clone, Default)]
struct Draft {
    text: String,
    /// What was there when they began.
    was: String,
    /// The field was opened in this frame, so everything in it is selected.
    fresh: bool,
}

impl Draft {
    fn new(text: &str) -> Draft {
        Draft { text: text.into(), was: text.into(), fresh: true }
    }
    /// As long as nobody has written anything, the field shows what is there now.
    fn follow(&mut self, now: &str) {
        if !self.is_touched() && self.was != now {
            *self = Draft::new(now);
        }
    }
    /// Whoever only looks into a field changes nothing, also if somebody else has changed the value meanwhile.
    fn is_touched(&self) -> bool {
        self.text != self.was
    }
}

/// Moving a number with the pointer.
#[derive(Clone, Copy)]
struct Scrub {
    from: Option<f64>,
    moved: f64,
}

pub fn field_ground(ui: &Ui, rect: Rect, response: &Response) {
    let look = Look::of(ui);
    let lit = ui.is_enabled() && response.hovered();
    ui.painter().rect_filled(rect, ROUND, if lit { look.field_hover } else { look.field });
    // White on paper needs a line around it, or nobody sees where it ends.
    if lit || !look.dark {
        let line = if lit { look.edge } else { look.line };
        ui.painter().rect_stroke(rect, ROUND, Stroke::new(1.0, line), StrokeKind::Inside);
    }
    focus_ring(ui, response, rect.shrink(1.0));
}

/// Text that is being edited in a field. Says when it is over, and whether it counts. `known` says whether a text means
/// something here.
fn write_in(ui: &mut Ui, id: Id, rect: Rect, draft: &mut Draft, known: impl Fn(&str) -> bool) -> Option<bool> {
    let look = Look::of(ui);
    let ink = if known(&draft.text) { look.text } else { look.bad };
    ui.painter().rect_filled(rect, ROUND, look.field);
    ui.painter().rect_stroke(rect, ROUND, Stroke::new(1.0, look.rubric), StrokeKind::Inside);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).id_salt(id));
    let edit = TextEdit::singleline(&mut draft.text)
        .id(id)
        .frame(Frame::NONE.inner_margin(Margin::symmetric(6, 3)))
        .font(font(12.5))
        .text_color(ink)
        .desired_width(rect.width() - 12.0)
        .clip_text(true);
    let mut output = edit.show(&mut child);
    if std::mem::take(&mut draft.fresh) {
        output.response.request_focus();
        output.state.cursor.set_char_range(Some(CCursorRange::select_all_str(&draft.text)));
        output.state.store(ui.ctx(), id);
        ui.ctx().request_repaint();
        return None;
    }
    if output.response.lost_focus() || !output.response.has_focus() {
        let (enter, escape) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        if enter && !known(&draft.text) {
            // It stays, so that they can correct it.
            output.response.request_focus();
            return None;
        }
        return Some(!escape);
    }
    None
}

/// A number. Drag it to change it, click it to write, with Shift ten times finer. `None` if several things are chosen
/// and each has another one.
pub fn number(ui: &mut Ui, id: Id, width: f32, value: Option<f32>, how: Number<'_>) -> Touch<Entry> {
    let look = Look::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(width, size::FIELD), Sense::hover());
    if !ui.is_rect_visible(rect) && ui.data(|d| d.get_temp::<Draft>(id)).is_none() {
        // Its place in the order of the keyboard stays.
        ui.interact(rect, id, Sense::click_and_drag());
        return Touch::Nothing;
    }
    let known = value.map(f64::from);
    if let Some(mut draft) = ui.data(|d| d.get_temp::<Draft>(id)) {
        draft.follow(&known.map_or_else(String::new, |v| short(v, how.digits)));
        let over =
            write_in(ui, id.with("text"), rect, &mut draft, |text| text.trim().is_empty() || read(text).is_some());
        let Some(counts) = over else {
            ui.data_mut(|d| d.insert_temp(id, draft));
            return Touch::Nothing;
        };
        ui.data_mut(|d| d.remove::<Draft>(id));
        let entry = read(&draft.text).filter(|_| counts && draft.is_touched());
        return match entry {
            Some(Entry::To(v)) if known.is_some_and(|old| short(old, how.digits) == short(v, how.digits)) => {
                Touch::Nothing
            }
            Some(Entry::To(v)) => Touch::Done(Entry::To(v.clamp(how.range.0, how.range.1))),
            Some(entry) => Touch::Done(entry),
            None => Touch::Nothing,
        };
    }
    let response = ui.interact(rect, id, Sense::click_and_drag());
    field_ground(ui, rect, &response);
    if how.bar
        && let Some(value) = known
    {
        let part = ((value - how.range.0) / (how.range.1 - how.range.0)).clamp(0.0, 1.0) as f32;
        let bar = Rect::from_min_size(rect.min, vec2(rect.width() * part, rect.height()));
        ui.painter().rect_filled(bar, ROUND, look.press);
    }
    let mut inside = rect.shrink2(vec2(6.0, 0.0));
    if let Some((letter, colour)) = how.label {
        let wide = write(ui, inside, letter, strong(11.0), colour);
        inside.min.x += wide + 5.0;
    }
    let ink = if ui.is_enabled() { look.text } else { look.off };
    match known {
        Some(value) => {
            let wide = write(ui, inside, &short(value, how.digits), font(12.5), ink);
            if !how.unit.is_empty() && inside.width() > wide + 14.0 {
                inside.min.x += wide + 2.0;
                write(ui, inside, how.unit, font(11.5), look.faint);
            }
        }
        None => drop(write(ui, inside, "\u{2014}", font(12.5), look.soft)),
    }
    if !ui.is_enabled() {
        return Touch::Nothing;
    }
    if response.hovered() || response.dragged() {
        ui.ctx().set_cursor_icon(CursorIcon::ResizeHorizontal);
    }
    let by_keyboard = response.gained_focus() && !ui.input(|i| i.pointer.any_down());
    if response.clicked() || by_keyboard {
        start_writing(ui.ctx(), id, &known.map_or_else(String::new, |v| short(v, how.digits)));
        return Touch::Nothing;
    }
    if response.drag_started() {
        ui.data_mut(|d| d.insert_temp(id, Scrub { from: known, moved: 0.0 }));
    }
    let Some(mut scrub) = ui.data(|d| d.get_temp::<Scrub>(id)) else { return Touch::Nothing };
    if ui.input(|i| i.key_pressed(Key::Escape)) {
        ui.data_mut(|d| d.remove::<Scrub>(id));
        ui.ctx().stop_dragging();
        return Touch::Back;
    }
    let fine = if ui.input(|i| i.modifiers.shift) { 0.1 } else { 1.0 };
    scrub.moved += f64::from(response.drag_delta().x) * how.speed * fine;
    ui.data_mut(|d| d.insert_temp(id, scrub));
    let step = 10f64.powi(-(how.digits.min(3) as i32));
    let round = |v: f64| (v / step).round() * step;
    let entry = match scrub.from {
        Some(from) => Entry::To(round(from + scrub.moved).clamp(how.range.0, how.range.1)),
        None => Entry::By(round(scrub.moved)),
    };
    if response.drag_stopped() {
        ui.data_mut(|d| d.remove::<Scrub>(id));
        return if scrub.moved == 0.0 { Touch::Back } else { Touch::Done(entry) };
    }
    if response.dragged() && scrub.moved != 0.0 { Touch::Trying(entry) } else { Touch::Nothing }
}

/// Three numbers for x, y and z. Says which one was touched.
pub fn point(ui: &mut Ui, id: Id, values: [Option<f32>; 3], how: Number<'_>) -> Touch<(usize, Entry)> {
    let look = Look::of(ui);
    let gap = 3.0;
    let width = ((ui.available_width() - gap * 2.0) / 3.0).floor();
    let mut touch = Touch::Nothing;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (n, letter) in ["X", "Y", "Z"].into_iter().enumerate() {
            let how = Number { label: Some((letter, look.axes[n])), ..how };
            let one = number(ui, id.with(n), width, values[n], how).map(|entry| (n, entry));
            touch = touch.or(one);
        }
    });
    touch
}

/// Words that can be changed. `None` if several things are chosen and each has other ones.
pub fn text(ui: &mut Ui, id: Id, width: f32, value: Option<&str>, hint: &str) -> Touch<String> {
    let look = Look::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(width, size::FIELD), Sense::hover());
    if let Some(mut draft) = ui.data(|d| d.get_temp::<Draft>(id)) {
        draft.follow(value.unwrap_or_default());
        return match write_in(ui, id.with("text"), rect, &mut draft, |_| true) {
            None => {
                ui.data_mut(|d| d.insert_temp(id, draft));
                Touch::Nothing
            }
            Some(counts) => {
                ui.data_mut(|d| d.remove::<Draft>(id));
                let changed = counts && draft.is_touched() && value != Some(draft.text.as_str());
                if changed { Touch::Done(draft.text) } else { Touch::Nothing }
            }
        };
    }
    let response = ui.interact(rect, id, Sense::click());
    field_ground(ui, rect, &response);
    let (shown, ink) = match value {
        Some("") => (hint, look.faint),
        Some(value) => (value, if ui.is_enabled() { look.text } else { look.off }),
        None => ("\u{2014}", look.soft),
    };
    write(ui, rect.shrink2(vec2(6.0, 0.0)), shown, font(12.5), ink);
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Text);
    }
    if response.clicked() || response.gained_focus() && !ui.input(|i| i.pointer.any_down()) {
        start_writing(ui.ctx(), id, value.unwrap_or_default());
    }
    Touch::Nothing
}

/// Opens a field of [`text`] or [`number`] as if somebody had clicked it.
pub fn start_writing(ctx: &egui::Context, id: Id, text: &str) {
    ctx.data_mut(|d| d.insert_temp(id, Draft::new(text)));
    ctx.request_repaint();
}

/// Is somebody writing in this field?
pub fn is_writing(ctx: &egui::Context, id: Id) -> bool {
    ctx.data(|d| d.get_temp::<Draft>(id)).is_some()
}

/// Yes or no, in one square. `None` if some are and others are not.
pub fn check(ui: &mut Ui, value: Option<bool>, label: &str) -> Option<bool> {
    let look = Look::of(ui);
    let words = ui.painter().layout_no_wrap(label.to_owned(), font(12.5), Color32::PLACEHOLDER);
    let gap = if label.is_empty() { 0.0 } else { 7.0 };
    let (rect, response) = ui.allocate_exact_size(vec2(15.0 + gap + words.size().x, size::FIELD), Sense::click());
    let square = Rect::from_center_size(pos2(rect.left() + 7.5, rect.center().y), vec2(15.0, 15.0));
    let on = value != Some(false);
    let ink = if ui.is_enabled() { look.text } else { look.off };
    ui.painter().rect_filled(square, ROUND, if on { look.press } else { look.field });
    let line = if response.hovered() { look.soft } else { look.edge };
    ui.painter().rect_stroke(square, ROUND, Stroke::new(1.0, line), StrokeKind::Inside);
    match value {
        Some(true) => Icon::Check.paint_sized(ui.painter(), square, 13.0, ink),
        None => Icon::Minus.paint_sized(ui.painter(), square, 11.0, ink),
        Some(false) => {}
    }
    ui.painter().galley(pos2(square.right() + gap, rect.center().y - words.size().y / 2.0), words, ink);
    focus_ring(ui, &response, square);
    response.clicked().then(|| value != Some(true))
}

/// One of several things. Returns the one that somebody has chosen.
pub fn choice(ui: &mut Ui, id: Id, width: f32, now: Option<usize>, all: &[(Option<Icon>, String)]) -> Option<usize> {
    let look = Look::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(width, size::FIELD), Sense::hover());
    let response = ui.interact(rect, id, Sense::click());
    field_ground(ui, rect, &response);
    let ink = if ui.is_enabled() { look.text } else { look.off };
    let mut inside = rect.shrink2(vec2(6.0, 0.0));
    let sign = Rect::from_min_max(pos2(rect.right() - 17.0, rect.top()), rect.max - vec2(4.0, 0.0));
    Icon::Down.paint_sized(ui.painter(), sign, 12.0, if response.hovered() { look.text } else { look.soft });
    inside.max.x -= 14.0;
    match now.and_then(|n| all.get(n)) {
        Some((icon, name)) => {
            if let Some(icon) = icon {
                let place = Rect::from_min_size(inside.min - vec2(1.0, 0.0), vec2(size::ICON, inside.height()));
                icon.paint(ui.painter(), place, look.soft);
                inside.min.x += size::ICON + 4.0;
            }
            write(ui, inside, name, font(12.5), ink);
        }
        None => drop(write(ui, inside, "\u{2014}", font(12.5), look.soft)),
    }
    let query_id = id.with("query");
    let many = all.len() > 12;
    if response.clicked() {
        ui.data_mut(|d| d.insert_temp(query_id, String::new()));
    }
    let mut chosen = None;
    let list = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let mut query = ui.data(|d| d.get_temp::<String>(query_id)).unwrap_or_default();
        if many {
            let edit = search(ui, query_id.with("text"), &mut query, "Find");
            edit.request_focus();
            ui.add_space(3.0);
            ui.data_mut(|d| d.insert_temp(query_id, query.clone()));
        }
        let wanted = query.to_lowercase();
        let found: Vec<usize> =
            (0..all.len()).filter(|&n| wanted.is_empty() || all[n].1.to_lowercase().contains(&wanted)).collect();
        if many && ui.input(|i| i.key_pressed(Key::Enter)) {
            chosen = found.first().copied();
        }
        egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show_rows(
            ui,
            24.0,
            found.len(),
            |ui, range| {
                for &n in &found[range] {
                    let (icon, text) = &all[n];
                    if item(
                        ui,
                        super::widgets::Item { icon: *icon, text, checked: now == Some(n), ..Default::default() },
                    ) {
                        chosen = Some(n);
                    }
                }
            },
        );
        if chosen.is_some() {
            ui.close();
        }
    };
    if many {
        sheet(&response, width.max(200.0), list);
    } else {
        super::widgets::menu(&response, width.max(140.0), list);
    }
    chosen
}

/// A field to look for something.
pub fn search(ui: &mut Ui, id: Id, text: &mut String, hint: &str) -> Response {
    let look = Look::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), size::FIELD + 1.0), Sense::hover());
    let focus = ui.memory(|m| m.has_focus(id));
    ui.painter().rect_filled(rect, ROUND, look.field);
    let line = if focus { look.rubric } else { look.line };
    ui.painter().rect_stroke(rect, ROUND, Stroke::new(1.0, line), StrokeKind::Inside);
    let sign = Rect::from_min_size(rect.min + vec2(5.0, 0.0), vec2(14.0, rect.height()));
    Icon::Search.paint_sized(ui.painter(), sign, 14.0, look.faint);
    let clear = Rect::from_min_max(pos2(rect.right() - 20.0, rect.top()), rect.max);
    let inside = Rect::from_min_max(pos2(sign.right() + 5.0, rect.top()), pos2(clear.left(), rect.bottom()));
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inside).id_salt(id));
    let output = TextEdit::singleline(text)
        .id(id)
        .frame(Frame::NONE.inner_margin(Margin::symmetric(0, 3)))
        .font(font(12.5))
        .text_color(look.text)
        .hint_text(egui::RichText::new(hint).font(font(12.5)))
        .desired_width(inside.width())
        .show(&mut child);
    if !text.is_empty() {
        let response = ui.interact(clear, id.with("clear"), Sense::click());
        Icon::Close.paint_sized(ui.painter(), clear, 11.0, if response.hovered() { look.text } else { look.soft });
        if response.clicked() {
            text.clear();
        }
    }
    let mut response = output.response.response;
    if response.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) && !text.is_empty() {
        text.clear();
        response.mark_changed();
    }
    response
}

pub fn colour_of([r, g, b]: [u8; 3]) -> Color32 {
    Color32::from_rgb(r, g, b)
}
pub fn hex([r, g, b]: [u8; 3]) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}
/// `#e2452b`, `e2452b` or `e42`.
pub fn read_hex(text: &str) -> Option<[u8; 3]> {
    let text = text.trim().trim_start_matches('#');
    if !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digits: Vec<u8> = text.bytes().filter_map(|b| (b as char).to_digit(16)).map(|d| d as u8).collect();
    match digits[..] {
        [r, g, b] => Some([r * 17, g * 17, b * 17]),
        [a, b, c, d, e, f] => Some([a * 16 + b, c * 16 + d, e * 16 + f]),
        _ => None,
    }
}

/// Hue, saturation and value, each from 0 to 1.
fn to_hsv([r, g, b]: [u8; 3]) -> [f32; 3] {
    let [r, g, b] = [r, g, b].map(|c| f32::from(c) / 255.0);
    let (most, least) = (r.max(g).max(b), r.min(g).min(b));
    let wide = most - least;
    let hue = if wide == 0.0 {
        0.0
    } else if most == r {
        ((g - b) / wide).rem_euclid(6.0)
    } else if most == g {
        (b - r) / wide + 2.0
    } else {
        (r - g) / wide + 4.0
    };
    [hue / 6.0, if most == 0.0 { 0.0 } else { wide / most }, most]
}
fn from_hsv([h, s, v]: [f32; 3]) -> [u8; 3] {
    let part = |n: f32| {
        let k = (n + h * 6.0).rem_euclid(6.0);
        v - v * s * k.min(4.0 - k).clamp(0.0, 1.0)
    };
    [part(5.0), part(3.0), part(1.0)].map(|c| (c * 255.0).round() as u8)
}

/// A colour. Click it to choose another one, or its digits to write some. `used` gives the colours that the project has
/// already.
pub fn colour(
    ui: &mut Ui,
    id: Id,
    width: f32,
    value: Option<[u8; 3]>,
    used: impl FnOnce() -> Vec<[u8; 3]>,
) -> Touch<[u8; 3]> {
    let look = Look::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(width, size::FIELD), Sense::hover());
    let response = ui.interact(rect, id, Sense::click());
    field_ground(ui, rect, &response);
    let patch = Rect::from_min_size(rect.min + vec2(3.0, 3.0), vec2(rect.height() + 6.0, rect.height() - 6.0));
    match value {
        Some(c) => drop(ui.painter().rect_filled(patch, 1.0, colour_of(c))),
        None => drop(ui.painter().line_segment([patch.left_bottom(), patch.right_top()], Stroke::new(1.0, look.soft))),
    }
    ui.painter().rect_stroke(patch, 1.0, Stroke::new(1.0, look.edge), StrokeKind::Inside);
    let inside = rect.with_min_x(patch.right() + 7.0);
    let words = value.map_or_else(|| "\u{2014}".into(), hex);
    write(ui, inside, &words, font(12.5), if ui.is_enabled() { look.text } else { look.off });

    // The hue of a grey is nowhere in its colour, so it is kept while the sheet is open.
    let state = id.with("hsv");
    let digits = state.with("hex");
    if response.clicked() {
        ui.data_mut(|d| {
            d.insert_temp(state, to_hsv(value.unwrap_or([255; 3])));
            d.insert_temp(state.with("used"), used());
            d.remove::<Draft>(digits);
        });
        // Whoever comes with the keyboard goes on with it.
        if response.interact_pointer_pos().is_none_or(|at| at.x > patch.right() + 3.0) {
            start_writing(ui.ctx(), digits, &value.map_or_else(String::new, hex));
        }
    }
    let was_open = ui.data(|d| d.get_temp::<bool>(state.with("open"))).unwrap_or(false);
    let trying = state.with("trying");
    let mut touch = Touch::Nothing;
    sheet(&response, 212.0, |ui| {
        let mut hsv = ui.data(|d| d.get_temp::<[f32; 3]>(state)).unwrap_or_default();
        if let Some(value) = value
            && from_hsv(hsv) != value
        {
            hsv = to_hsv(value);
        }
        let (area, square) = ui.allocate_exact_size(vec2(204.0, 132.0), Sense::click_and_drag());
        places::note("Shades", area);
        let mut mesh = Mesh::default();
        let steps = 12u32;
        for y in 0..=steps {
            for x in 0..=steps {
                let (s, v) = (x as f32 / steps as f32, 1.0 - y as f32 / steps as f32);
                let at = area.min + vec2(s * area.width(), (1.0 - v) * area.height());
                mesh.colored_vertex(at, colour_of(from_hsv([hsv[0], s, v])));
                if x < steps && y < steps {
                    let n = y * (steps + 1) + x;
                    mesh.add_triangle(n, n + 1, n + steps + 1);
                    mesh.add_triangle(n + 1, n + steps + 2, n + steps + 1);
                }
            }
        }
        ui.painter().add(mesh);
        let (strip, hue) = ui.allocate_exact_size(vec2(204.0, 14.0), Sense::click_and_drag());
        let mut mesh = Mesh::default();
        for n in 0..=24u32 {
            let x = strip.left() + strip.width() * n as f32 / 24.0;
            let c = colour_of(from_hsv([n as f32 / 24.0, 1.0, 1.0]));
            mesh.colored_vertex(pos2(x, strip.top()), c);
            mesh.colored_vertex(pos2(x, strip.bottom()), c);
            if n < 24 {
                mesh.add_triangle(n * 2, n * 2 + 1, n * 2 + 2);
                mesh.add_triangle(n * 2 + 1, n * 2 + 3, n * 2 + 2);
            }
        }
        ui.painter().add(mesh);
        let part = |p: Pos2, r: Rect| {
            [((p.x - r.left()) / r.width()).clamp(0.0, 1.0), ((p.y - r.top()) / r.height()).clamp(0.0, 1.0)]
        };
        let mut moved = false;
        if let Some(p) = square.interact_pointer_pos().filter(|_| square.is_pointer_button_down_on()) {
            let [x, y] = part(p, area);
            (hsv[1], hsv[2], moved) = (x, 1.0 - y, true);
        }
        if let Some(p) = hue.interact_pointer_pos().filter(|_| hue.is_pointer_button_down_on()) {
            // The two ends are the same red.
            (hsv[0], moved) = (part(p, strip)[0].min(0.999), true);
        }
        let ring = |at: Pos2, fill: Color32| {
            ui.painter().circle(at, 5.0, fill, Stroke::new(2.0, Color32::WHITE));
            ui.painter().circle_stroke(at, 6.0, Stroke::new(1.0, Color32::from_black_alpha(140)));
        };
        ring(area.min + vec2(hsv[1] * area.width(), (1.0 - hsv[2]) * area.height()), colour_of(from_hsv(hsv)));
        ring(pos2(strip.left() + hsv[0] * strip.width(), strip.center().y), colour_of(from_hsv([hsv[0], 1.0, 1.0])));
        ui.data_mut(|d| d.insert_temp(state, hsv));
        if moved {
            ui.data_mut(|d| {
                d.insert_temp(trying, true);
                // Whoever goes on here has left the digits.
                d.remove::<Draft>(digits);
            });
            touch = Touch::Trying(from_hsv(hsv));
        } else if ui.data_mut(|d| d.remove_temp::<bool>(trying)).is_some() {
            touch = Touch::Done(from_hsv(hsv));
        }
        ui.add_space(2.0);
        let writing = is_writing(ui.ctx(), digits);
        if let Touch::Done(words) = text(ui, digits, 204.0, Some(&hex(from_hsv(hsv))), "")
            && let Some(c) = read_hex(&words)
        {
            ui.data_mut(|d| d.insert_temp(state, to_hsv(c)));
            touch = Touch::Done(c);
        }
        // Whoever has written it is done, and wants to see what is below.
        if writing && !is_writing(ui.ctx(), digits) && ui.input(|i| i.key_pressed(Key::Enter)) {
            ui.close();
        }
        let used = ui.data(|d| d.get_temp::<Vec<[u8; 3]>>(state.with("used"))).unwrap_or_default();
        if !used.is_empty() {
            ui.add_space(3.0);
            ui.label(egui::RichText::new("In this project").font(font(11.5)).color(look.soft));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                for c in used.into_iter().take(24) {
                    let (rect, one) = ui.allocate_exact_size(vec2(14.3, 14.3), Sense::click());
                    ui.painter().rect_filled(rect, 1.0, colour_of(c));
                    let line = if one.hovered() { look.text } else { look.edge };
                    ui.painter().rect_stroke(rect, 1.0, Stroke::new(1.0, line), StrokeKind::Inside);
                    if one.clicked() {
                        ui.data_mut(|d| d.insert_temp(state, to_hsv(c)));
                        touch = Touch::Done(c);
                    }
                }
            });
        }
    });
    let open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&response));
    ui.data_mut(|d| d.insert_temp(state.with("open"), open));
    if was_open && !open {
        if ui.data_mut(|d| d.remove_temp::<bool>(trying)).is_some() {
            return Touch::Back;
        }
        // A click somewhere else ends the writing as well, and what they wrote counts as in every other field.
        let draft = ui.data_mut(|d| d.remove_temp::<Draft>(digits)).filter(Draft::is_touched);
        if let Some(c) = draft.and_then(|draft| read_hex(&draft.text)) {
            return Touch::Done(c);
        }
    }
    touch
}

/// A label before a field. `mark` says that the value differs from a template, and a click on it takes that back.
pub fn label(ui: &mut Ui, width: f32, text: &str, mark: bool) -> bool {
    let look = Look::of(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(width, size::FIELD), Sense::click());
    let mut inside = rect;
    if mark {
        let dot = Rect::from_center_size(pos2(rect.left() + 3.0, rect.center().y), vec2(5.0, 5.0));
        ui.painter().rect_filled(dot, 0.0, look.rubric);
        inside.min.x += 11.0;
    }
    let words = clipped(ui, text, font(12.5), look.soft, inside.width());
    let cut = words.elided;
    ui.painter().galley(pos2(inside.left(), inside.center().y - words.size().y / 2.0), words, look.soft);
    if mark && response.hovered() {
        let place = Rect::from_min_max(pos2(rect.right() - 18.0, rect.top()), rect.max);
        Icon::Reset.paint_sized(ui.painter(), place, 13.0, look.text);
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if mark {
        super::widgets::tip(
            response.clone(),
            text,
            "",
            "Differs from the template. Click to take the value of the template.",
        );
    } else if cut {
        super::widgets::tip(response.clone(), text, "", "");
    }
    mark && response.clicked()
}

/// A short remark below a field.
pub fn remark(ui: &mut Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(font(11.5)).color(Look::of(ui).faint));
}
/// Something that cannot be changed here.
pub fn figure(ui: &mut Ui, width: f32, text: &str) {
    let look = Look::of(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(width, size::FIELD), Sense::hover());
    write(ui, rect, text, font(12.5), look.text);
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn fields_can_calculate() {
        let to = |text: &str| match read(text) {
            Some(Entry::To(v)) => v,
            other => panic!("{text} is {other:?}"),
        };
        assert_eq!(to("2.5"), 2.5);
        assert_eq!(to(" -1,25 m "), -1.25);
        assert_eq!(to("(3 + 1.5) * -2"), -9.0);
        assert_eq!(to("1 - 2 - 3"), -4.0);
        assert_eq!(to("90\u{b0}"), 90.0);
        assert_eq!([read("+0.5").unwrap().on(1.0), read("+=0.5").unwrap().on(1.0)], [1.5, 1.5]);
        assert_eq!(read("-= 1/4").unwrap().on(1.0), 0.75);
        assert_eq!([read("*3").unwrap().on(1.5), read("*=3").unwrap().on(1.5)], [4.5, 4.5]);
        assert_eq!([read("/ 4").unwrap().on(1.0), read("/=4").unwrap().on(1.0)], [0.25, 0.25]);
        let deep = format!("{}1", "(".repeat(1000));
        for wrong in ["", "x", "1 2", "1/0", "/=0", "/0", "+", "*", "(1", "1)", "--", "1e999", "nan", &deep] {
            assert_eq!(read(wrong), None, "{wrong:.10}");
        }
        assert_eq!([short(2.5, 3), short(-0.0001, 3), short(1200.0, 2)], ["2.5", "0", "1200"]);
    }

    #[test]
    fn colours_come_back_as_they_were() {
        for code in (0..0x100_0000u32).step_by(997) {
            let c = [(code >> 16) as u8, (code >> 8) as u8, code as u8];
            assert_eq!(from_hsv(to_hsv(c)), c);
            assert_eq!(read_hex(&hex(c)), Some(c));
        }
        assert_eq!(read_hex("e42"), Some([0xEE, 0x44, 0x22]));
        assert_eq!([read_hex("12345"), read_hex("green"), read_hex("")], [None; 3]);
    }
}
