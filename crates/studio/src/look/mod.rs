//! What Studio looks like. Old books were printed with two inks: black for the text, and red for the words that say
//! where something begins, the rubrics. Studio does the same. Everything is a warm grey, so that the world in the
//! middle has the colours to itself. Red marks what somebody is working on: the chosen row, the tool in use, the
//! beginning of a section. Nothing else is red, not even a mistake.

pub mod fields;
pub mod icons;
pub mod letters;
pub mod widgets;

use egui::style::{HandleShape, ScrollStyle, Selection, WidgetVisuals, Widgets};
use egui::{
    Color32, Context, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, FontTweak, Id, Margin, Shadow,
    Stroke, Style, TextStyle, Ui, Vec2, Visuals, vec2,
};
use std::sync::Arc;

pub use icons::Icon;

/// Sizes that several panels share, in points.
pub mod size {
    pub const BAR: f32 = 38.0;
    pub const HEAD: f32 = 28.0;
    pub const ROW: f32 = 22.0;
    pub const FIELD: f32 = 22.0;
    pub const FOOT: f32 = 23.0;
    pub const ICON: f32 = 16.0;
    /// Between the edge of a panel and what is in it.
    pub const EDGE: f32 = 10.0;
}

const fn grey(code: u32) -> Color32 {
    Color32::from_rgb((code >> 16) as u8, (code >> 8) as u8, code as u8)
}

/// The red block of the Rubrix family.
pub const RED: Color32 = grey(0xE2_45_2B);

/// All colours. There are two sets, and every widget takes them from here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub dark: bool,
    /// Between the panels, and behind the world while there is none.
    pub ground: Color32,
    pub panel: Color32,
    /// Bars at the edges, and heads of panels.
    pub bar: Color32,
    /// Menus and everything else that lies on top.
    pub sheet: Color32,
    /// Where somebody can write or choose.
    pub field: Color32,
    pub field_hover: Color32,
    /// Hairlines between parts.
    pub line: Color32,
    /// Lines around things that can be used.
    pub edge: Color32,
    pub text: Color32,
    pub soft: Color32,
    /// The least that people can still read without effort.
    pub faint: Color32,
    /// Something that cannot be used right now.
    pub off: Color32,
    /// Red for letters and marks.
    pub rubric: Color32,
    /// Behind what is chosen, and behind what the pointer is on.
    pub chosen: Color32,
    pub hover: Color32,
    pub press: Color32,
    /// A game is running.
    pub live: Color32,
    pub live_ground: Color32,
    pub warn: Color32,
    pub bad: Color32,
    pub bad_ground: Color32,
    /// The most important button is printed the other way round.
    pub inverse: Color32,
    pub inverse_text: Color32,
    pub axes: [Color32; 3],
    /// Around what is chosen in the world. It has to stand out from any picture.
    pub mark: Color32,
}

impl Look {
    pub const INK: Look = Look {
        dark: true,
        ground: grey(0x14_12_10),
        panel: grey(0x1F_1C_1A),
        bar: grey(0x25_22_1F),
        sheet: grey(0x2B_27_24),
        field: grey(0x16_14_12),
        field_hover: grey(0x1A_18_17),
        line: grey(0x34_30_2C),
        edge: grey(0x44_3F_3A),
        text: grey(0xE8_E2_D9),
        soft: grey(0xB8_AF_A4),
        faint: grey(0x90_87_7C),
        off: grey(0x66_5F_57),
        rubric: grey(0xF2_6D_53),
        chosen: grey(0x43_28_20),
        hover: grey(0x2D_29_26),
        press: grey(0x3A_35_31),
        live: grey(0x4F_C0_A0),
        live_ground: grey(0x16_2F_28),
        warn: grey(0xE6_B1_4C),
        bad: grey(0xF0_8E_A2),
        bad_ground: grey(0x3A_20_27),
        inverse: grey(0xF1_EA_DD),
        inverse_text: grey(0x1D_1A_18),
        axes: [grey(0xE8_5D_4A), grey(0x7F_B8_4B), grey(0x4F_8F_E6)],
        mark: grey(0xFF_7A_5E),
    };
    pub const PAPER: Look = Look {
        dark: false,
        ground: grey(0xDD_D5_C7),
        panel: grey(0xF5_F0_E6),
        bar: grey(0xEC_E5_D8),
        sheet: grey(0xFD_FA_F4),
        field: grey(0xFE_FC_F8),
        field_hover: grey(0xFF_FF_FF),
        line: grey(0xD9_D0_C1),
        edge: grey(0xBF_B4_A3),
        text: grey(0x22_1E_1B),
        soft: grey(0x59_50_48),
        faint: grey(0x75_6B_61),
        off: grey(0xA8_9E_92),
        rubric: grey(0xC7_36_1D),
        chosen: grey(0xF5_D9_CD),
        hover: grey(0xEB_E3_D5),
        press: grey(0xDF_D5_C5),
        live: grey(0x17_75_5B),
        live_ground: grey(0xD5_EC_E2),
        warn: grey(0x90_5D_00),
        bad: grey(0xB0_24_49),
        bad_ground: grey(0xF7_DC_E2),
        inverse: grey(0x2A_25_21),
        inverse_text: grey(0xFB_F7_EF),
        axes: [grey(0xC9_38_26), grey(0x42_78_1A), grey(0x22_63_C2)],
        mark: grey(0xE2_45_2B),
    };

    /// The one that this context uses.
    pub fn of(ui: &Ui) -> Look {
        Look::in_context(ui.ctx())
    }
    pub fn in_context(ctx: &Context) -> Look {
        ctx.data(|d| d.get_temp(Id::NULL)).unwrap_or(Look::INK)
    }

    /// Takes over these colours for everything, also for the few widgets that egui draws itself.
    pub fn install(self, ctx: &Context) {
        ctx.data_mut(|d| d.insert_temp(Id::NULL, self));
        let text_styles = [
            (TextStyle::Body, font(13.0)),
            (TextStyle::Button, font(13.0)),
            (TextStyle::Small, font(11.5)),
            (TextStyle::Heading, strong(15.0)),
            (TextStyle::Monospace, font(12.5)),
        ];
        let mut style = Style {
            text_styles: text_styles.into(),
            visuals: self.visuals(),
            animation_time: 0.09,
            ..Style::default()
        };
        let spacing = &mut style.spacing;
        spacing.item_spacing = vec2(6.0, 4.0);
        spacing.button_padding = vec2(8.0, 3.0);
        spacing.interact_size = vec2(20.0, size::FIELD);
        spacing.menu_margin = Margin::same(4);
        spacing.menu_spacing = 3.0;
        spacing.window_margin = Margin::same(12);
        spacing.tooltip_width = 280.0;
        spacing.scroll = ScrollStyle {
            floating: true,
            bar_width: 8.0,
            floating_width: 4.0,
            floating_allocated_width: 0.0,
            bar_inner_margin: 2.0,
            bar_outer_margin: 2.0,
            handle_min_length: 28.0,
            foreground_color: true,
            dormant_background_opacity: 0.0,
            active_background_opacity: 0.0,
            interact_background_opacity: 0.0,
            dormant_handle_opacity: 0.28,
            active_handle_opacity: 0.45,
            interact_handle_opacity: 0.8,
            ..ScrollStyle::floating()
        };
        style.interaction.tooltip_delay = 0.45;
        style.interaction.tooltip_grace_time = 0.15;
        style.interaction.selectable_labels = false;
        style.interaction.resize_grab_radius_side = 4.0;
        ctx.set_theme(if self.dark { egui::Theme::Dark } else { egui::Theme::Light });
        ctx.set_style_of(egui::Theme::Dark, style.clone());
        ctx.set_style_of(egui::Theme::Light, style);
    }

    fn visuals(self) -> Visuals {
        let small = CornerRadius::same(2);
        let one = |fill, line: Color32, text| WidgetVisuals {
            bg_fill: fill,
            weak_bg_fill: fill,
            bg_stroke: Stroke::new(1.0, line),
            corner_radius: small,
            fg_stroke: Stroke::new(1.0, text),
            expansion: 0.0,
        };
        let mut v = if self.dark { Visuals::dark() } else { Visuals::light() };
        v.widgets = Widgets {
            noninteractive: one(self.panel, self.line, self.text),
            inactive: one(self.field, self.edge, self.text),
            hovered: one(self.hover, self.edge, self.text),
            active: one(self.press, self.edge, self.text),
            open: one(self.press, self.edge, self.text),
        };
        v.selection = Selection { bg_fill: self.rubric.gamma_multiply(0.38), stroke: Stroke::new(1.0, self.text) };
        v.hyperlink_color = self.rubric;
        v.faint_bg_color = self.hover;
        v.extreme_bg_color = self.field;
        v.text_edit_bg_color = Some(self.field);
        v.warn_fg_color = self.warn;
        v.error_fg_color = self.bad;
        v.window_corner_radius = CornerRadius::same(4);
        v.menu_corner_radius = CornerRadius::same(4);
        v.window_fill = self.sheet;
        v.window_stroke = Stroke::new(1.0, self.edge);
        v.panel_fill = self.panel;
        let depth = if self.dark { 130 } else { 46 };
        v.popup_shadow =
            Shadow { offset: [0, 5], blur: 16, spread: 0, color: Color32::from_rgba_unmultiplied(0, 0, 0, depth) };
        v.window_shadow = v.popup_shadow;
        v.text_cursor.stroke = Stroke::new(1.5, self.rubric);
        v.handle_shape = HandleShape::Rect { aspect_ratio: 0.5 };
        v.weak_text_color = Some(self.faint);
        v
    }

    /// The bar of the window: behind it, its letters, and its edge.
    pub fn title_bar(self) -> [[u8; 3]; 3] {
        [self.bar, self.soft, self.line].map(|c| [c.r(), c.g(), c.b()])
    }

    pub fn hair(self) -> Stroke {
        Stroke::new(1.0, self.line)
    }
}

const REGULAR: &str = "regular";
const STRONG: &str = "strong";
const HEAVY: &str = "heavy";

pub fn font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}
pub fn strong(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(STRONG.into()))
}
/// Only for the largest words.
pub fn heavy(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(HEAVY.into()))
}

/// One typeface in three weights: Hanken Grotesk, which also draws the name of Rubrix.
pub fn fonts() -> FontDefinitions {
    let file: &'static [u8] = include_bytes!("../../art/HankenGrotesk.ttf");
    let mut all = FontDefinitions::empty();
    for (name, weight) in [(REGULAR, 430.0), (STRONG, 620.0), (HEAVY, 800.0)] {
        let mut tweak = FontTweak::default();
        tweak.coords.push(b"wght", weight);
        // Its letters stand a little high in their line.
        tweak.y_offset_factor = 0.02;
        all.font_data.insert(name.into(), Arc::new(FontData::from_static(file).tweak(tweak)));
        all.families.insert(FontFamily::Name(name.into()), vec![name.into()]);
    }
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        all.families.insert(family, vec![REGULAR.into()]);
    }
    all
}

/// Mixes two colours, `t` from 0 to 1.
pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

/// Puts something of this size in the middle of a place.
pub fn centred(place: egui::Rect, size: Vec2) -> egui::Rect {
    egui::Rect::from_center_size(place.center(), size)
}

/// Where things are in the window. Only tests and recordings ask for that, to find them by their name.
pub mod places {
    use egui::Rect;
    use std::cell::RefCell;
    use std::collections::HashMap;

    thread_local! {
        static ALL: RefCell<Option<HashMap<String, Rect>>> = const { RefCell::new(None) };
    }

    /// From now on, this thread remembers places. Forgets those of the last frame.
    pub fn watch() {
        ALL.with(|all| *all.borrow_mut() = Some(HashMap::new()));
    }
    pub fn are_watched() -> bool {
        ALL.with(|all| all.borrow().is_some())
    }
    /// As if nobody had ever asked. Remembering costs a little.
    pub fn stop() {
        ALL.with(|all| *all.borrow_mut() = None);
    }
    pub fn note(name: &str, rect: Rect) {
        ALL.with(|all| {
            if let Some(all) = all.borrow_mut().as_mut() {
                // The first one with a name counts.
                all.entry(name.to_owned()).or_insert(rect);
            }
        });
    }
    pub fn find(name: &str) -> Option<Rect> {
        ALL.with(|all| all.borrow().as_ref().and_then(|all| all.get(name).copied()))
    }
    pub fn names() -> Vec<String> {
        ALL.with(|all| all.borrow().as_ref().map_or_else(Vec::new, |all| all.keys().cloned().collect()))
    }
}
