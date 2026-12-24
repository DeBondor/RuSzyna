// SPDX-License-Identifier: MPL-2.0
//! While a scenery is read: what it is, and how far it has got.

use rsz_core::glam::{Vec2, Vec4};

use crate::content::Progress;
use crate::loader::Preview;
use crate::screens::Ask;
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, SMALL, TEXT, Ui, palette};

/// Seconds a word of advice stays.
const ADVICE_TIME: f64 = 9.0;
/// How many words of advice there are.
const ADVICE: usize = 6;

/// Which of the paragraphs of a description are in a language. The files don't say: Polish letters and words tell.
pub fn in_language(description: &[String], polish: bool) -> Vec<&str> {
    let is_polish = |text: &str| {
        const WORDS: [&str; 8] = [
            " się ", " na ", " do ", " jest ", " nie ", " po ", " przez ", " oraz ",
        ];
        text.contains(|letter| "ąćęłńśźżĄĆĘŁŃŚŹŻ".contains(letter))
            || WORDS.iter().any(|word| text.contains(word))
    };
    let own: Vec<&str> = description
        .iter()
        .map(String::as_str)
        .filter(|text| !text.trim().is_empty() && is_polish(text) == polish)
        .collect();
    if own.is_empty() {
        description.iter().map(String::as_str).collect()
    } else {
        own
    }
}

/// The screen. `aspect` is that of the picture of the scenery, if there is one.
pub fn show(ui: &mut Ui, preview: &Preview, progress: &Progress, aspect: Option<f32>) -> Option<Ask> {
    let whole = ui.canvas.whole();
    ui.canvas.rect(whole, 0.0, colour(palette::PAPER, 1.0));
    match aspect {
        Some(aspect) => ui.canvas.picture(whole, 0.0, aspect, Vec4::ONE),
        None => landscape(ui, whole),
    }
    // dark from below, for the letters
    let steps = 24;
    for step in 0..steps {
        let share = step as f32 / steps as f32;
        // whole pixels, or the edges of the bands are seen as lines
        let edge = |step: i32| (whole.max.y - whole.height() * 0.62 * step as f32 / steps as f32).round();
        let band = Rect {
            min: Vec2::new(0.0, edge(step + 1)),
            max: Vec2::new(whole.max.x, edge(step)),
        };
        ui.canvas.rect(
            band,
            0.0,
            Vec4::new(0.03, 0.045, 0.06, 0.93 * (1.0 - share).powf(0.75)),
        );
    }
    let side = ui.px(56.0).min(whole.width() * 0.06);
    let mut room = Rect {
        min: Vec2::new(side, whole.min.y),
        max: Vec2::new(whole.max.x - side, whole.max.y - ui.px(44.0)),
    };
    let mut foot = room.cut_bottom(ui.px(38.0));
    let button = foot.cut_right(ui.px(150.0));
    let advice = 1 + (ui.time() / ADVICE_TIME) as usize % ADVICE;
    let advice = ui.tr(&format!("loading.advice_{advice}"));
    let size = ui.px(SMALL);
    ui.canvas.text_in(
        foot,
        size,
        Weight::Regular,
        colour(palette::FAINT, 1.0),
        Align::Left,
        &advice,
    );
    room.cut_bottom(ui.px(18.0));
    let bar = room.cut_bottom(ui.px(8.0));
    ui.progress(bar, progress.share);
    room.cut_bottom(ui.px(10.0));
    let row = room.cut_bottom(ui.px(24.0));
    let stage = ui.tr(progress.stage.key());
    let size = ui.px(TEXT);
    ui.canvas.text_in(
        row,
        size,
        Weight::Regular,
        colour(palette::INK, 1.0),
        Align::Left,
        &stage,
    );
    let share = format!("{:.0} %", progress.share * 100.0);
    ui.canvas.text_in(
        row,
        size,
        Weight::Bold,
        colour(palette::ACCENT, 1.0),
        Align::Right,
        &share,
    );
    room.cut_bottom(ui.px(16.0));

    let polish = ui.language() == rsz_launcher_core::text::Language::Polish;
    let description = in_language(&preview.description, polish).join("\n");
    let wide = room.width().min(ui.px(820.0));
    let size = ui.px(TEXT);
    let mut rows = ui.canvas.fonts.wrap(&description, size, Weight::Regular, wide);
    rows.truncate(5);
    let line = ui.canvas.fonts.line(size) * 1.12;
    let mut foot = room.max.y - ui.px(4.0);
    for row in rows.iter().rev() {
        ui.canvas.text(
            Vec2::new(room.min.x, foot),
            size,
            Weight::Regular,
            colour(palette::INK, 0.92),
            Align::Left,
            row,
        );
        foot -= line;
    }
    let title = ui.px(46.0);
    let name = ui
        .canvas
        .fonts
        .fit(&preview.title, title, Weight::Bold, room.width());
    let at = Vec2::new(room.min.x, foot - ui.px(14.0));
    ui.canvas.text(
        at,
        title,
        Weight::Bold,
        colour(palette::INK, 1.0),
        Align::Left,
        &name,
    );

    let text = ui.tr("loading.cancel");
    let stopped =
        ui.button(Id::of("cancel loading"), button, &text, Look::Plain) || ui.take_key(NavKey::Escape);
    stopped.then_some(Ask::StopLoading)
}

/// Our own picture for a scenery without one: dusk over a line which goes to the horizon.
fn landscape(ui: &mut Ui, whole: Rect) {
    let (width, height) = (whole.width(), whole.height());
    let horizon = height * 0.46;
    let steps = 40;
    for step in 0..steps {
        let share = step as f32 / (steps - 1) as f32;
        let sky = colour(0x1a_2c48, 1.0).lerp(colour(0xe0_8a4a, 1.0), share.powf(2.2));
        let edge = |step: i32| (horizon * step as f32 / steps as f32).round();
        let band = Rect::new(0.0, edge(step), width, edge(step + 1) - edge(step));
        ui.canvas.rect(band, 0.0, sky);
    }
    let sun = Vec2::new(width * 0.68, horizon - height * 0.035);
    for (size, opacity) in [(0.30, 0.05), (0.19, 0.08), (0.11, 0.14), (0.045, 1.0)] {
        ui.canvas.disc(sun, height * size, colour(0xff_d9a0, opacity));
    }
    // hills, one row behind the other
    for (row, code) in [(0.0, 0x4a_3f4f), (1.0, 0x2c_2d3a)] {
        let mut x = 0.0;
        while x < width {
            let hill = |wave: f32, shift: f32| ((x / width * wave + shift).sin() * 0.5 + 0.5) * height;
            let top = horizon - hill(7.0 + row * 4.0, 1.7 * row) * 0.055 - hill(19.0, 0.4 + row) * 0.015
                + row * height * 0.03;
            ui.canvas.rect(
                Rect::new(x, top, 3.0, horizon + height * 0.05 - top),
                0.0,
                colour(code, 1.0),
            );
            x += 2.0;
        }
    }
    let ground = Rect::new(0.0, horizon + height * 0.03, width, height);
    ui.canvas.rect(ground, 0.0, colour(0x17_1c22, 1.0));
    // the line: sleepers and two rails, which meet far away
    let far = Vec2::new(width * 0.55, horizon + height * 0.03);
    let mut away = 1.0_f32;
    while away < 60.0 {
        let share = 1.0 / away;
        let y = far.y + (height * 1.1 - far.y) * share;
        let half = width * 0.21 * share;
        let x = far.x + (width * 0.36 - far.x) * share;
        let thick = (height * 0.022 * share).max(0.6);
        ui.canvas.rect(
            Rect::new(x - half * 1.35, y, half * 2.7, thick),
            thick * 0.2,
            colour(0x3a_332f, 0.95),
        );
        for side in [-half, half] {
            let next = 1.0 / (away + 0.5);
            let y_next = far.y + (height * 1.1 - far.y) * next;
            let rail = (width * 0.010 * share).max(0.8);
            ui.canvas.rect(
                Rect::new(x + side - rail * 0.5, y_next, rail, (y - y_next + thick).max(1.0)),
                0.0,
                colour(0xc8_a582, 0.85),
            );
        }
        away += 0.5;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_description_is_shown_in_the_language_of_the_player() {
        let description = ["Pociąg odjeżdża o 10:15.", "The train leaves at 10:15.", ""].map(str::to_owned);
        assert_eq!(in_language(&description, true), ["Pociąg odjeżdża o 10:15."]);
        assert_eq!(in_language(&description, false), ["The train leaves at 10:15."]);
        let only = ["Jazda po torach".to_owned()];
        assert_eq!(
            in_language(&only, false).len(),
            1,
            "better the other language than none"
        );
    }

    #[test]
    fn the_screen_shows_and_can_be_left() {
        let mut ui = Ui::default();
        let preview = Preview {
            title: "Testowo".into(),
            description: vec!["A".into()],
            picture: None,
        };
        let input = crate::ui::UiInput {
            keys: vec![NavKey::Escape],
            ..Default::default()
        };
        ui.begin(Vec2::new(1280.0, 720.0), input, 0.0);
        let ask = show(&mut ui, &preview, &Progress::default(), None);
        ui.end();
        assert_eq!(ask, Some(Ask::StopLoading));
        assert!(ui.canvas.quads.len() > 100);
    }
}
