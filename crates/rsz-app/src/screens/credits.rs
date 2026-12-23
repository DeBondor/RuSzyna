// SPDX-License-Identifier: MPL-2.0
//! Who made it and what of others is in it, with the notices these ask for.

use crate::screens::{Ask, board};
use crate::ui::{Id, SMALL, TEXT, TITLE, Ui, font, palette};

/// The screen.
pub fn show(ui: &mut Ui) -> Option<Ask> {
    ui.dim(0.35);
    let title = ui.tr("credits.title");
    let (room, leaves) = board(ui, 860.0, 640.0, &title);
    ui.scroll(Id::of("credits"), room, |ui, room| {
        let name = format!("RuSzyna {}", env!("CARGO_PKG_VERSION"));
        ui.paragraph(room, &name, TITLE * 0.8, palette::ACCENT);
        for key in [
            "credits.what",
            "credits.engine",
            "credits.content",
            "credits.own_world",
        ] {
            room.cut_top(ui.px(10.0));
            let text = ui.tr(key);
            ui.paragraph(room, &text, TEXT, palette::INK);
        }
        for (head, text) in [
            ("credits.climate", rsz_weather::climate::CREDIT.to_owned()),
            ("credits.live", rsz_weather::live::CREDIT.to_owned()),
            ("credits.stars", ui.tr("credits.stars_text")),
            ("credits.font", ui.tr("credits.font_text")),
            ("credits.libraries", ui.tr("credits.libraries_text")),
        ] {
            room.cut_top(ui.px(18.0));
            let head = ui.tr(head);
            ui.label(room, &head, palette::ACCENT);
            ui.paragraph(room, &text, TEXT, palette::INK);
        }
        room.cut_top(ui.px(18.0));
        ui.paragraph(room, font::LICENCE, SMALL, palette::FAINT);
        room.cut_top(ui.px(20.0));
    });
    leaves.then_some(Ask::Back)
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
        show(&mut ui);
        ui.end();
        let before = ui.canvas.quads.len();
        assert!(before > credit.chars().filter(|letter| !letter.is_whitespace()).count());
    }
}
