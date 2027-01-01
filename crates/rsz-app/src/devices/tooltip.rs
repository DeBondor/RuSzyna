// SPDX-License-Identifier: MPL-2.0
//! The control of the cab under the pointer: a mark around it, and beside the pointer its name, what it is at, its keys and what the
//! mouse does with it.

use rsz_core::glam::Vec2;
use rsz_input::{
    Action, CabState, Command, DragDirection, InputConfig, KeyMap, Language, Response, UniversalControl,
    steps_of,
};

use crate::ui::canvas::{Rect, colour};
use crate::ui::{Role, Ui, palette};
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
    let of_wiper = left
        .and_then(|left| cab.of_wiper(left))
        .map(|(control, _)| control);
    let is_dragged = |control: UniversalControl| control.drag != DragDirection::None;
    let drags = steps.is_some() || universal.copied().or(of_wiper).is_some_and(is_dragged);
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
        .outline(grown.shrunk(-line), radius, line, colour(palette::GROUND, 0.55));
    ui.canvas.outline(grown, radius, line, colour(palette::INK, 0.95));
}

/// Draws the words beside a place of the picture, wherever there is room: the name, how it is, its keys, and what the mouse does.
pub fn show(ui: &mut Ui, at: Vec2, looked: &Looked, tip: &Tip) {
    let whole = ui.canvas.whole();
    let (pad, gap) = (ui.px(14.0), ui.px(10.0));
    let widest = ui.px(320.0).min(whole.width() * 0.5);
    let name = ui.say(&looked.name).to_owned();
    let facts: Vec<String> = looked.facts.iter().map(|fact| ui.say(fact).to_owned()).collect();
    let mut mouse: Vec<String> = tip.mouse.map(|key| ui.tr(key)).into_iter().collect();
    if let Some(right) = tip.right {
        let text = crate::text::say_with("tip.right", &[("action", right)]);
        mouse.push(ui.say(&text).to_owned());
    }
    // without any key one sentence is enough, however many things the control does
    if !tip.keys.is_empty() && tip.keys.iter().all(|(key, _)| key.is_none()) {
        mouse.push(ui.tr("tip.no_key"));
    }
    let keys: Vec<(&str, &str)> = tip
        .keys
        .iter()
        .filter_map(|(key, does)| Some((key.as_deref()?, *does)))
        .collect();
    let caps = keys.iter().map(|(key, _)| ui.key_width(key));
    let cap = caps.fold(0.0, f32::max);
    let beside = (widest - cap - gap).max(widest * 0.4);

    // as wide as its longest row, and no wider than it may be
    let row = |ui: &Ui, role: Role, text: &str, most: f32| ui.width(role, text).ceil().min(most) + 1.0;
    let mut width = row(ui, Role::HEADING, &name, widest);
    let mut high = ui.words_height(Role::HEADING, &name, widest);
    for text in &facts {
        width = width.max(row(ui, Role::TEXT, text, widest));
        high += ui.words_height(Role::TEXT, text, widest);
    }
    let of_key = |ui: &Ui, does: &str| {
        let words = ui.words_height(Role::CONTROL, does, beside) + ui.px(4.0);
        words.max(ui.px(24.0)) + ui.px(6.0)
    };
    if !keys.is_empty() {
        high += ui.px(8.0);
    }
    for (_, does) in &keys {
        width = width.max(cap + gap + row(ui, Role::CONTROL, does, beside));
        high += of_key(ui, does);
    }
    if !mouse.is_empty() {
        high += ui.px(4.0);
    }
    for text in &mouse {
        width = width.max(row(ui, Role::NOTE, text, widest));
        high += ui.words_height(Role::NOTE, text, widest);
    }
    let outer = Vec2::new(width, high) + Vec2::splat(pad * 2.0);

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
    let round = ui.px(10.0);
    ui.canvas.rect(ground, round, colour(palette::RAISED, 0.96));
    let mut room = ground.shrunk(pad);
    // what was measured for the widest row is wrapped the same way
    room.max.x = room.min.x + widest;
    ui.words(&mut room, Role::HEADING, palette::INK, &name);
    for text in &facts {
        ui.words(&mut room, Role::TEXT, palette::SOFT, text);
    }
    if !keys.is_empty() {
        room.cut_top(ui.px(8.0));
    }
    for (key, does) in &keys {
        let mut line = room.cut_top(of_key(ui, does));
        ui.key(line.min, key);
        line.cut_left(cap + gap);
        line.cut_top(ui.px(2.0));
        line.max.x = line.min.x + beside;
        ui.words(&mut line, Role::CONTROL, palette::INK, does);
    }
    if !mouse.is_empty() {
        room.cut_top(ui.px(4.0));
    }
    for text in &mouse {
        ui.words(&mut room, Role::NOTE, palette::SOFT, text);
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
