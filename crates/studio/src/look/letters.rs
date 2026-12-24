pub use panels::letters::install;

#[cfg(all(test, windows))]
mod tests {
    use crate::look;

    #[test]
    fn names_can_be_written_in_many_languages() {
        let ctx = egui::Context::default();
        ctx.set_fonts(look::fonts());
        let can = |text: &str| {
            [look::font(13.0), look::strong(13.0)].iter().all(|id| ctx.fonts_mut(|f| f.has_glyphs(id, text)))
        };
        let names =
            ["Маяк", "Φάρος", "מגדלור", "منارة", "灯台", "とうだい", "등대", "प्रकाश", "ประภาคาร", "\u{2192}\u{1f30a}"];
        assert!(can("Phare \u{c9}t\u{e9} Le\u{17e} Ng\u{1ecd}n"));
        assert!(names.iter().all(|name| !can(name)));
        super::install(&ctx);
        for name in names {
            assert!(can(name), "{name}");
        }
    }
}
