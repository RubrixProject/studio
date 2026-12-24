//! A running game: its pictures in place of the world, and a bar that says how it is doing.

use crate::brand;
use crate::commands::Command as C;
use crate::look::widgets::{Weight, button, icon_button, icon_toggle, tip, wide_button, write};
use crate::look::{Icon, Look, font, places, strong};
use crate::panels::count;
use crate::play::{Kind, Play, State};
use crate::viewport::bubble;
use crate::work::{Host, Left, Outside, Work, sentence};
use egui::{
    Align, Align2, Color32, CursorIcon, Id as Name, Layout, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2,
};

/// Whatever is about a running game has this height.
pub const BAR: f32 = 30.0;

/// Says that a game runs, how fast it is, and what can be done with it.
pub fn bar(ui: &mut Ui, work: &Work, host: &mut Host, play: &Play) {
    let look = Look::of(ui);
    let rect = ui.max_rect();
    let failed = matches!(play.state, State::Failed(_));
    ui.painter().rect_filled(rect, 0.0, if failed { look.bad_ground } else { look.live_ground });
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, look.hair());
    let layout = Layout::right_to_left(Align::Center);
    let mut right = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(6.0, 0.0))).layout(layout).id_salt("do"));
    right.spacing_mut().item_spacing.x = 3.0;
    let again = button(&mut right, Some(Icon::Again), "Start again", Weight::Quiet);
    places::note("Start again", again.rect);
    if again.clicked() {
        host.command(C::Restart);
    }
    if play.is_here() && play.state == State::Running {
        let paused = play.is_paused();
        if paused && icon_button(&mut right, Icon::Right, C::Step.spec().name, &C::Step.keys()).clicked() {
            host.command(C::Step);
        }
        let response = icon_toggle(&mut right, Icon::Pause, paused, C::Pause.spec().name, &C::Pause.keys());
        places::note("Pause", response.rect);
        if response.clicked() {
            host.command(C::Pause);
        }
    }
    let end = right.min_rect().left() - 10.0;
    let mut left = ui.new_child(
        UiBuilder::new()
            .max_rect(rect.with_max_x(end).with_min_x(rect.left() + 10.0))
            .layout(Layout::left_to_right(Align::Center))
            .id_salt("say"),
    );
    left.spacing_mut().item_spacing.x = 8.0;
    let (dot, _) = left.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
    let live = if failed { look.bad } else { look.live };
    if play.is_paused() {
        left.painter().circle_stroke(dot.center(), 3.5, Stroke::new(1.5, live));
    } else {
        left.painter().circle_filled(dot.center(), 4.0, live);
    }
    let name = work.doc.name(play.scene);
    let words = match (&play.state, play.kind) {
        (State::Building, _) => format!("Getting {name} ready"),
        (State::Starting, _) => format!("Starting {name}"),
        (State::Failed(_), _) => format!("{name} did not work"),
        (State::Running, _) if play.is_paused() => format!("{name} is paused"),
        (State::Running, Kind::Here) => format!("Playing {name}"),
        (State::Running, Kind::Window) => format!("Playing {name} in its own window"),
        (State::Running, Kind::Together) => format!("Playing {name} together"),
    };
    left.label(egui::RichText::new(words).font(strong(12.5)).color(look.text));
    let quiet = |ui: &mut Ui, text: String| {
        let words = ui.painter().layout_no_wrap(text, font(12.0), look.soft);
        if ui.available_width() > words.size().x {
            let (rect, _) = ui.allocate_exact_size(words.size(), Sense::hover());
            ui.painter().galley(rect.min, words, look.soft);
        }
    };
    match (&play.state, play.kind) {
        (State::Failed(why), kind) if kind != Kind::Here => quiet(&mut left, sentence(why)),
        (State::Running, _) => {
            // Whoever works on while the game runs should know what they see.
            if play.version != work.doc.version() {
                quiet(&mut left, "Your changes are safe in the project. Start again to play with them".into());
            } else if play.is_here() && play.pulse.hz > 0 {
                let pulse = play.pulse;
                quiet(&mut left, format!("{} ticks a second", pulse.hz));
                quiet(&mut left, format!("{:.2} ms each", pulse.tick_ms[0]));
                quiet(&mut left, format!("{:.0} pictures", pulse.pictures));
                quiet(&mut left, format!("{} MB", pulse.memory / 1_000_000));
            } else if !play.is_here() {
                quiet(&mut left, "It is a copy. Nothing in it changes the project".into());
            }
        }
        _ => {}
    }
}

/// The game itself, in place of the world.
pub fn show(ui: &mut Ui, host: &mut Host, play: &mut Play) {
    let look = Look::of(ui);
    let rect = ui.max_rect();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, look.ground);
    if play.seen {
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        painter.image(host.pictures.game, rect, uv, Color32::WHITE);
    }
    let response = ui.interact(rect, Name::unique("game"), Sense::click());
    match play.state.clone() {
        State::Running if play.seen => {
            if response.clicked() {
                play.hold(true);
            }
            if !play.holds && !play.is_paused() {
                let words = "Click to play";
                let size = ui.painter().layout_no_wrap(words.into(), strong(12.0), look.text).size();
                bubble(&painter, pos2(rect.center().x - size.x / 2.0 - 6.0, rect.bottom() - 42.0), words, &look);
                if response.hovered() {
                    ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                }
            } else if play.holds {
                ui.ctx().set_cursor_icon(CursorIcon::None);
                let since = play.held_since.elapsed().as_secs_f32();
                if since < 3.0 {
                    let words = "Esc gives you the mouse back";
                    let size = ui.painter().layout_no_wrap(words.into(), strong(12.0), look.text).size();
                    bubble(&painter, pos2(rect.center().x - size.x / 2.0 - 6.0, rect.top() + 14.0), words, &look);
                    ui.ctx().request_repaint_after_secs(3.0 - since);
                }
            }
        }
        State::Failed(why) => failed(ui, rect, host, &why, &look),
        state => {
            let sheet = if play.seen { Color32::from_black_alpha(120) } else { Color32::TRANSPARENT };
            painter.rect_filled(rect, 0.0, sheet);
            let words = if state == State::Building { "Getting the scene ready" } else { "Starting the game" };
            waiting(ui, rect, words);
        }
    }
    let line = if matches!(play.state, State::Failed(_)) { look.bad } else { look.live };
    painter.rect_stroke(rect, 0.0, Stroke::new(if play.holds { 3.0 } else { 2.0 }, line), StrokeKind::Inside);
}

/// A block that walks, and what everybody waits for.
pub fn waiting(ui: &Ui, rect: Rect, words: &str) {
    let look = Look::of(ui);
    let time = ui.input(|i| i.time);
    let sign = Rect::from_center_size(rect.center() - vec2(0.0, 24.0), vec2(72.0, 72.0));
    brand::walk(ui.painter(), sign, look.text, time);
    ui.painter().text(rect.center() + vec2(0.0, 34.0), Align2::CENTER_CENTER, words, font(13.5), look.soft);
    ui.ctx().request_repaint();
}

fn failed(ui: &mut Ui, rect: Rect, host: &mut Host, why: &str, look: &Look) {
    let wide = 440f32.min(rect.width() - 24.0);
    let text = ui.painter().layout(sentence(why), font(13.0), look.text, wide - 40.0);
    let high = 168.0 + text.size().y.min(150.0);
    let sheet = Rect::from_center_size(rect.center(), vec2(wide, high));
    ui.painter().add(ui.style().visuals.window_shadow.as_shape(sheet, 4.0));
    ui.painter().rect_filled(sheet, 4.0, look.sheet);
    ui.painter().rect_stroke(sheet, 4.0, Stroke::new(1.0, look.edge), StrokeKind::Inside);
    let sign = Rect::from_center_size(pos2(sheet.center().x, sheet.top() + 48.0), vec2(62.0, 62.0));
    brand::fallen(ui.painter(), sign, look.text);
    let title = Rect::from_center_size(pos2(sheet.center().x, sheet.top() + 98.0), vec2(wide - 40.0, 20.0));
    ui.painter().text(title.center(), Align2::CENTER_CENTER, "The game did not work", strong(14.5), look.text);
    let place = Rect::from_min_max(
        pos2(sheet.left() + 20.0, title.bottom() + 6.0),
        pos2(sheet.right() - 20.0, sheet.bottom() - 44.0),
    );
    ui.painter_at(place).galley(place.min, text, look.text);
    let row = Rect::from_min_max(pos2(sheet.left() + 14.0, sheet.bottom() - 38.0), sheet.max - vec2(14.0, 10.0));
    let layout = Layout::right_to_left(Align::Center);
    let mut child = ui.new_child(UiBuilder::new().max_rect(row).layout(layout).id_salt("failed"));
    let back = wide_button(&mut child, None, "Back to the project", Weight::First, 0.0);
    places::note("Back to the project", back.rect);
    if back.clicked() {
        host.command(C::Stop);
    }
    if button(&mut child, Some(Icon::Output), "Show the output", Weight::Quiet).clicked() {
        host.command(C::Output);
    }
    if button(&mut child, Some(Icon::Again), "Start again", Weight::Quiet).clicked() {
        host.command(C::Restart);
    }
}

/// Something that somebody else has done to the project, for people to look at. Returns what they want.
pub fn outside(ui: &mut Ui, news: &Outside, left: Left) -> Option<Outcome> {
    let look = Look::of(ui);
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, look.sheet);
    ui.painter().rect_filled(rect.with_max_x(rect.left() + 3.0), 0.0, look.rubric);
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, look.hair());
    let layout = Layout::right_to_left(Align::Center);
    let mut right = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(6.0, 0.0))).layout(layout).id_salt("do"));
    right.spacing_mut().item_spacing.x = 3.0;
    let mut wish = None;
    let mut one = |ui: &mut Ui, icon, words: &str, outcome| {
        let response = button(ui, icon, words, Weight::Quiet);
        places::note(words, response.rect);
        if response.clicked() {
            wish = Some(outcome);
        }
    };
    one(&mut right, None, if news.replaced { "Keep mine" } else { "Keep it" }, Outcome::Keep);
    if left.theirs > 0 {
        // The history is one line, so newer steps go together with theirs. Nobody shall find that out afterwards.
        let yours = count(left.mine, "step", "steps");
        let undo = match (news.replaced, left.mine) {
            (false, 0) => "Undo it".to_owned(),
            (false, _) => format!("Undo it and {yours} of yours"),
            (true, 0) => "Take theirs".to_owned(),
            (true, _) => format!("Take theirs and undo {yours} of yours"),
        };
        one(&mut right, Some(Icon::Undo), &undo, Outcome::Undo);
    }
    one(&mut right, Some(Icon::History), "Look at it", Outcome::Look);
    let end = right.min_rect().left() - 10.0;
    let sign = Rect::from_min_size(rect.min + vec2(12.0, 0.0), vec2(16.0, rect.height()));
    Icon::Agent.paint(ui.painter(), sign, look.rubric);
    let things = count(news.things.len(), "thing", "things");
    let words = match left.theirs {
        _ if news.replaced => "Another program had changed the same things. Your version was kept".to_owned(),
        1 if news.steps.len() == 1 => format!("Another program: {}. {things} changed", news.label),
        0 => format!("Another program changed {things}"),
        n if n == news.steps.len() => {
            format!("Another program made {n} steps, and the last was: {}. {things} changed", news.label)
        }
        // Somebody has taken the others back.
        n => format!("{} of another program", count(n, "step", "steps")),
    };
    let place = Rect::from_min_max(pos2(sign.right() + 8.0, rect.top()), pos2(end, rect.bottom()));
    write(ui, place, &words, font(12.5), look.text);
    // In a narrow window there is no room for all of it.
    if ui.painter().layout_no_wrap(words.clone(), font(12.5), look.text).size().x > place.width() {
        tip(ui.interact(place, ui.scope_id().with("words"), Sense::hover()), &words, "", "");
    }
    wish
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Keep,
    Undo,
    Look,
}
