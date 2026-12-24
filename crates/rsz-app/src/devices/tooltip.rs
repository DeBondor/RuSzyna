// SPDX-License-Identifier: MPL-2.0
//! The control of the cab under the pointer: a mark around it, and beside the pointer its name, what it is at, its keys and what the
//! mouse does with it.

use rsz_core::glam::Vec2;
use rsz_input::{
    Action, CabState, Command, DragDirection, InputConfig, KeyMap, Language, Response, steps_of,
};

use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::{SMALL, TEXT, Ui, palette};
use crate::world::scene::Looked;

/// A control narrower than this has its mark a little away from it, points.
const LEAST_MARK: f32 = 16.0;

/// What is said of a control.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tip {
    /// The keys with what each does. No key: the player gave it none.
    pub keys: Vec<(Option<String>, &'static str)>,
    /// What the mouse does, as the key of a text.
    pub mouse: Option<&'static str>,
    /// What the right button does.
    pub right: Option<&'static str>,
}

/// What there is to say of a control by its label, for who sits at the desk.
pub fn tip_of(label: &str, config: &InputConfig, keys: &KeyMap, cab: &CabState, language: Language) -> Tip {
    let Some([left, right]) = config.cab_control(label) else {
        return Tip::default();
    };
    let named = |command: Command| {
        let key = keys.chords(command).first().map(|chord| chord.label(language));
        (key, Action::from(command).text(language).name)
    };
    let steps = left.and_then(steps_of);
    let commands = match steps {
        Some(steps) => steps.to_vec(),
        None => left.into_iter().chain(right).collect(),
    };
    let universal = left
        .and_then(Command::universal_index)
        .and_then(|index| cab.universals.get(usize::from(index)));
    let drags = steps.is_some() || universal.is_some_and(|control| control.drag != DragDirection::None);
    let mouse = left.map(|left| match left.info().response {
        _ if drags => "tip.drag",
        Response::Hold => "tip.hold",
        _ => "tip.click",
    });
    Tip {
        keys: commands.into_iter().map(named).collect(),
        mouse,
        right: right.map(|right| named(right).1),
    }
}

/// Draws the mark around a control. `rect` is where it is in the picture, pixels.
pub fn mark(ui: &mut Ui, rect: Rect) {
    let least = ui.px(LEAST_MARK);
    let pad = ui.px(4.0);
    let grown = rect.middle(
        rect.width().max(least) + pad * 2.0,
        rect.height().max(least) + pad * 2.0,
    );
    let (radius, line) = (ui.px(6.0), ui.px(2.0).max(1.5));
    ui.canvas
        .outline(grown.shrunk(-line), radius, line, colour(palette::PAPER, 0.55));
    ui.canvas
        .outline(grown, radius, line, colour(palette::ACCENT, 0.95));
}

/// Draws the words beside a place of the picture, wherever there is room.
pub fn show(ui: &mut Ui, at: Vec2, looked: &Looked, tip: &Tip) {
    let whole = ui.canvas.whole();
    let (size, small) = (ui.px(TEXT), ui.px(SMALL));
    let (pad, gap) = (ui.px(12.0), ui.px(10.0));
    let widest = ui.px(340.0).min(whole.width() * 0.5);
    // letters are put on whole pixels, so a text which just fits would be cut off
    let slack = ui.px(3.0);
    let name = ui.say(&looked.name).to_owned();
    let names = ui.canvas.fonts.wrap(&name, size, Weight::Bold, widest);
    let facts: Vec<String> = looked.facts.iter().map(|fact| ui.say(fact).to_owned()).collect();
    let no_key = ui.tr("tip.no_key");
    let mut mouse: Vec<String> = tip.mouse.map(|key| ui.tr(key)).into_iter().collect();
    if let Some(right) = tip.right {
        let text = crate::text::say_with("tip.right", &[("action", right)]);
        mouse.push(ui.say(&text).to_owned());
    }

    let fonts = &ui.canvas.fonts;
    let caps: Vec<f32> = tip
        .keys
        .iter()
        .map(|(key, _)| {
            let key = key.as_deref().unwrap_or(&no_key);
            fonts.width(key, small, Weight::Bold) + ui.px(14.0)
        })
        .collect();
    let cap = caps.iter().copied().fold(0.0, f32::max);
    let rows: Vec<Vec<String>> = tip
        .keys
        .iter()
        .map(|(_, does)| {
            fonts.wrap(
                does,
                small,
                Weight::Regular,
                (widest - cap - gap).max(widest * 0.4),
            )
        })
        .collect();
    let plain = |rows: &[String], size, weight| {
        let widths = rows.iter().map(|row| fonts.width(row, size, weight));
        widths.fold(0.0, f32::max)
    };
    let mouse: Vec<String> = mouse
        .iter()
        .flat_map(|text| fonts.wrap(text, small, Weight::Regular, widest))
        .collect();
    let width = rows
        .iter()
        .map(|rows| cap + gap + plain(rows, small, Weight::Regular))
        .fold(0.0, f32::max)
        .max(plain(&names, size, Weight::Bold))
        .max(plain(&facts, small, Weight::Regular))
        .max(plain(&mouse, small, Weight::Regular));
    let (step, row) = (size * 1.3, small * 1.5);
    let keys: f32 = rows.iter().map(|rows| row * rows.len() as f32 + ui.px(5.0)).sum();
    let height = step * names.len() as f32 + row * (facts.len() + mouse.len()) as f32 + keys;
    let outer = Vec2::new(width + slack, height) + Vec2::splat(pad * 2.0);

    // below and to the right of the pointer, or on its other side
    let away = ui.px(24.0);
    let place = |at: f32, long: f32, end: f32| {
        let after = at + away;
        if after + long <= end {
            after
        } else {
            (at - away - long).max(0.0)
        }
    };
    let corner = Vec2::new(
        place(at.x, outer.x, whole.max.x),
        place(at.y, outer.y, whole.max.y),
    );
    let ground = Rect::new(corner.x, corner.y, outer.x, outer.y);
    ui.canvas.rect(ground, ui.px(8.0), colour(palette::PAPER, 0.86));
    ui.canvas.outline(
        ground,
        ui.px(8.0),
        ui.px(1.0).max(1.0),
        colour(palette::RULE, 0.9),
    );
    let mut room = ground.shrunk(pad);
    let mut write = |ui: &mut Ui, high: f32, size: f32, weight, code, text: &str| {
        let line = room.cut_top(high);
        ui.canvas
            .text_in(line, size, weight, colour(code, 1.0), Align::Left, text);
    };
    for text in &names {
        write(ui, step, size, Weight::Bold, palette::INK, text);
    }
    for text in &facts {
        write(ui, row, small, Weight::Regular, palette::ACCENT, text);
    }
    for ((key, _), rows) in tip.keys.iter().zip(&rows) {
        let mut line = room.cut_top(row * rows.len() as f32);
        room.cut_top(ui.px(5.0));
        let mut own = line.cut_left(cap);
        own = own.cut_top(row);
        line.cut_left(gap);
        let (text, code) = match key {
            Some(key) => (key.as_str(), palette::ACCENT),
            None => (no_key.as_str(), palette::FAINT),
        };
        ui.canvas
            .outline(own, ui.px(4.0), ui.px(1.0).max(1.0), colour(palette::EDGE, 1.0));
        ui.canvas
            .text_in(own, small, Weight::Bold, colour(code, 1.0), Align::Centre, text);
        for text in rows {
            let part = line.cut_top(row);
            ui.canvas.text_in(
                part,
                small,
                Weight::Regular,
                colour(palette::INK, 1.0),
                Align::Left,
                text,
            );
        }
    }
    for text in &mouse {
        let line = room.cut_top(row);
        ui.canvas.text_in(
            line,
            small,
            Weight::Regular,
            colour(palette::FAINT, 1.0),
            Align::Left,
            text,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::plain;
    use crate::ui::UiInput;
    use crate::world::Thing;
    use rsz_core::VehicleId;
    use rsz_input::{Context, cab_control_names};

    fn tip(label: &str, language: Language) -> Tip {
        let config = InputConfig::default();
        let keys = config.keys(Context::Driving);
        tip_of(label, &config, keys, &CabState::default(), language)
    }

    #[test]
    fn each_kind_of_control_is_explained() {
        let lever = tip("mainctrl", Language::English);
        assert_eq!(lever.mouse, Some("tip.drag"));
        assert_eq!(lever.keys.len(), 2);
        assert!(lever.keys.iter().all(|(key, _)| key.is_some()));
        assert_eq!(tip("horn_bt", Language::Polish).mouse, Some("tip.hold"));
        assert_eq!(
            tip("battery_sw", Language::Polish).keys[0].0.as_deref(),
            Some("J")
        );
        let reverser = tip("dirkey", Language::English);
        assert!(reverser.right.is_some() && reverser.keys.len() == 2);
        assert_eq!(tip("ashtray", Language::English), Tip::default());
        for label in cab_control_names() {
            assert!(!tip(label, Language::Polish).keys.is_empty(), "{label}");
        }
    }

    #[test]
    fn it_stays_in_the_picture_wherever_the_pointer_is() {
        let looked = Looked {
            thing: Thing::Control(VehicleId(0), "x".into()),
            name: plain("Przycisk odblokowania przekaźnika nadmiarowego silników trakcyjnych"),
            facts: vec![plain("niewciśnięty")],
        };
        let size = Vec2::new(1280.0, 720.0);
        for at in [Vec2::ZERO, size, Vec2::new(640.0, 700.0), Vec2::new(1270.0, 10.0)] {
            let mut ui = Ui::default();
            ui.begin(size, UiInput::default(), 0.016);
            show(&mut ui, at, &looked, &tip("relayreset1_bt", Language::Polish));
            for [left, top, right, bottom] in ui.canvas.quads.iter().map(|quad| quad.rect) {
                let is_inside = left.min(top) >= -2.0 && right <= 1282.0 && bottom <= 722.0;
                assert!(is_inside, "{at}: {left} {top} {right} {bottom}");
            }
            ui.end();
        }
    }
}
