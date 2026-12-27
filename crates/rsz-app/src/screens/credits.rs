// SPDX-License-Identifier: MPL-2.0
//! Who made it and what of others is in it, with the notices these ask for.

use crate::screens::page::group;
use crate::ui::canvas::Rect;
use crate::ui::{Id, Role, Ui, font, palette};

/// The part of the settings.
pub fn show(ui: &mut Ui, room: Rect) {
    ui.scroll(Id::of("credits"), room, |ui, room| {
        let name = format!("RuSzyna {}", env!("CARGO_PKG_VERSION"));
        ui.words(room, Role::LEAD, palette::INK, &name);
        for key in [
            "credits.what",
            "credits.engine",
            "credits.content",
            "credits.own_world",
        ] {
            room.cut_top(ui.px(8.0));
            let text = ui.tr(key);
            ui.words(room, Role::TEXT, palette::INK, &text);
        }
        for (head, text) in [
            ("credits.climate", rsz_weather::climate::CREDIT.to_owned()),
            ("credits.live", rsz_weather::live::CREDIT.to_owned()),
            ("credits.stars", ui.tr("credits.stars_text")),
            ("credits.font", ui.tr("credits.font_text")),
            ("credits.libraries", ui.tr("credits.libraries_text")),
        ] {
            let head = ui.tr(head);
            group(ui, room, &head);
            ui.words(room, Role::TEXT, palette::INK, &text);
        }
        for licence in font::LICENCES {
            room.cut_top(ui.px(22.0));
            ui.words(room, Role::NOTE, palette::SOFT, licence);
        }
        room.cut_top(ui.px(20.0));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::UiInput;
    use rsz_core::glam::Vec2;

    #[test]
    fn the_notices_the_data_asks_for_are_there_word_for_word() {
        // the terms of IMGW-PIB want both sentences on the work
        let credit = rsz_weather::climate::CREDIT;
        assert!(credit.contains("Źródłem pochodzenia danych jest Instytut Meteorologii i Gospodarki Wodnej"));
        assert!(credit.contains("zostały przetworzone"));
        let mut ui = Ui::default();
        // a picture so high that nothing has to be scrolled
        ui.begin(Vec2::new(1280.0, 8000.0), UiInput::default(), 0.0);
        ui.motion.arrive();
        show(&mut ui, Rect::new(28.0, 28.0, 484.0, 7900.0));
        ui.end();
        let before = ui.canvas.quads.len();
        assert!(before > credit.chars().filter(|letter| !letter.is_whitespace()).count());
    }
}
