// SPDX-License-Identifier: MPL-2.0
//! The page of the devices, and the question about the keyboard at the first start.

use std::collections::BTreeMap;

use rsz_input::{Context, InputConfig, Key, KeyLayout, Language as Own};
use rsz_launcher_core::settings::SettingKind;
use rsz_launcher_core::text::Language;

use crate::devices::page;
use crate::screens::{Ask, board, settings::row};
use crate::text::say_with;
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::widgets::Look;
use crate::ui::{Id, ROW, SMALL, TEXT, Ui, palette};

/// What the page shows beside the settings.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// The serial ports there are.
    pub ports: Vec<String>,
    /// The gamepads and joysticks connected.
    pub pads: Vec<String>,
    /// The desk answers.
    pub desk: bool,
    /// The PoKeys55 card answers.
    pub card: bool,
    /// The head is being tracked.
    pub head: bool,
    /// The file with the word for other programs, while the door is open.
    pub word_file: Option<String>,
    /// The group of settings in front.
    pub group: usize,
    /// What is being typed for an address or a port, until it is set.
    pub(crate) typed: BTreeMap<String, String>,
}

/// The page.
pub fn show(ui: &mut Ui, state: &mut State, config: &InputConfig) -> Option<Ask> {
    ui.dim(0.35);
    let title = ui.tr("devices.title");
    let (mut room, leaves) = board(ui, 940.0, 660.0, &title);
    let groups = page::groups(config, &state.ports);
    let mut asked = None;

    let mut side = room.cut_left(ui.px(210.0));
    room.cut_left(ui.px(18.0));
    for (number, (name, _)) in groups.iter().enumerate() {
        let rect = side.cut_top(ui.px(ROW));
        side.cut_top(ui.px(6.0));
        let look = if number == state.group {
            Look::Chosen
        } else {
            Look::Plain
        };
        let text = ui.tr(name);
        if ui.button(Id::of(name), rect, &text, look) {
            state.group = number;
            ui.scroll_to_top(Id::of("devices"));
        }
    }

    let Some((name, settings)) = groups.get(state.group).or(groups.first()) else {
        return leaves.then_some(Ask::Back);
    };
    let (name, address) = (*name, config.motion.address.clone());
    let mut typed = std::mem::take(&mut state.typed);
    let lines = lines(ui, name, state);
    ui.scroll(Id::of("devices"), room, |ui, room| {
        for setting in settings {
            // nobody hits one of sixty thousand ports on a slide
            if setting.id.ends_with(".port") && matches!(setting.kind, SettingKind::Number { .. }) {
                let name = ui.say(&setting.name).to_owned();
                let set = field(
                    ui,
                    room,
                    &mut typed,
                    &setting.id,
                    &name,
                    &setting.value.to_string(),
                );
                if let Some(port) = set.and_then(|port| port.trim().parse::<u16>().ok()) {
                    asked = Some(Ask::Set(setting.id.clone(), port.into()));
                }
                continue;
            }
            row(ui, room, setting, "", &mut asked);
            if setting.id == "devices.motion.enabled" {
                let name = ui.tr("devices.motion_address");
                let set = field(ui, room, &mut typed, "devices.motion.address", &name, &address);
                if let Some(address) = set {
                    asked = Some(Ask::Set("devices.motion.address".into(), address.trim().into()));
                }
            }
        }
        for line in &lines {
            let mut text = *room;
            text.cut_left(ui.px(10.0));
            let height = ui.paragraph(&mut text, line, SMALL, palette::INK);
            room.cut_top(height + ui.px(6.0));
        }
    });
    state.typed = typed;
    asked.or(leaves.then_some(Ask::Back))
}

/// Something to be typed, which counts once the button beside it is pressed: half an address is another one.
fn field(
    ui: &mut Ui,
    room: &mut Rect,
    typed: &mut BTreeMap<String, String>,
    id: &str,
    name: &str,
    now: &str,
) -> Option<String> {
    let mut line = room.cut_top(ui.px(ROW));
    room.cut_top(ui.px(14.0));
    let mut label = line.cut_left(line.width() * 0.42);
    label.cut_left(ui.px(10.0));
    let size = ui.px(TEXT);
    let ink = colour(palette::INK, 1.0);
    ui.canvas
        .text_in(label, size, Weight::Regular, ink, Align::Left, name);
    let set = line.cut_right(ui.px(100.0));
    line.cut_right(ui.px(10.0));
    let mut text = typed.get(id).cloned().unwrap_or_else(|| now.to_owned());
    if ui.text_field(Id::of(id), line, "", &mut text, 253) {
        typed.insert(id.to_owned(), text.clone());
    }
    if text == now {
        return None;
    }
    let word = ui.tr("devices.set");
    ui.button(Id::of(("set", id)), set, &word, Look::Main).then(|| {
        typed.remove(id);
        text
    })
}

/// What there is to say of a group: what is connected, and where the word is.
fn lines(ui: &Ui, group: &str, state: &State) -> Vec<String> {
    let there = |ui: &Ui, there: bool, yes: &str, no: &str| ui.tr(if there { yes } else { no });
    match group {
        "devices.desk" => {
            let mut lines = vec![
                there(ui, state.desk, "devices.desk_answers", "devices.desk_silent"),
                there(ui, state.card, "devices.card_answers", "devices.card_silent"),
            ];
            if state.pads.is_empty() {
                lines.push(ui.tr("devices.no_pads"));
            } else {
                let pads = say_with("devices.pads", &[("names", &state.pads.join(", "))]);
                lines.push(ui.say(&pads).to_owned());
            }
            lines
        }
        "devices.head" => vec![there(ui, state.head, "devices.head_there", "devices.head_silent")],
        "devices.programs" => {
            let file = state.word_file.as_deref();
            let word = file.map(|file| say_with("devices.word", &[("file", file)]));
            word.map(|word| ui.say(&word).to_owned()).into_iter().collect()
        }
        _ => Vec::new(),
    }
}

fn is_wheel(key: Key) -> bool {
    matches!(key, Key::WheelUp | Key::WheelDown)
}

/// Which keys to begin with, asked once.
pub fn layout(ui: &mut Ui) -> Option<Ask> {
    ui.dim(0.5);
    let whole = ui.canvas.whole();
    let rect = whole.middle(
        ui.px(860.0).min(whole.width() - ui.px(24.0)),
        ui.px(560.0).min(whole.height() - ui.px(24.0)),
    );
    let mut room = ui.panel(rect);
    let title = ui.tr("layout.title");
    ui.title(&mut room, &title);
    let text = ui.tr("layout.text");
    ui.paragraph(&mut room, &text, TEXT, palette::FAINT);
    room.cut_top(ui.px(12.0));
    let own = match ui.language() {
        Language::Polish => Own::Polish,
        Language::English => Own::English,
    };
    let gap = ui.px(16.0);
    let count = KeyLayout::ALL.len() as f32;
    let width = (room.width() - gap * (count - 1.0)) / count;
    let mut asked = None;
    for layout in KeyLayout::ALL {
        let mut card = room.cut_left(width);
        room.cut_left(gap);
        let foot = card.cut_bottom(ui.px(ROW));
        card.cut_bottom(ui.px(10.0));
        let key = if layout.needs_number_pad() {
            "layout.with_pad"
        } else {
            "layout.without_pad"
        };
        let text = ui.tr(key);
        if ui.button(Id::of(("layout", layout.name())), foot, &text, Look::Main) {
            asked = Some(Ask::Layout(layout));
        }
        ui.paragraph(&mut card, layout.text(own).description, SMALL, palette::INK);
        card.cut_top(ui.px(8.0));
        let size = ui.px(SMALL);
        let map = layout.keys(Context::Driving);
        for (action, _) in layout.main_keys(own).into_iter().skip(6) {
            // the wheel is the same with both
            let chord = map.chords(action).iter().find(|chord| !is_wheel(chord.key));
            let keys = chord.map(|chord| chord.label(own)).unwrap_or_default();
            if card.height() < size * 1.5 {
                break;
            }
            let mut line = card.cut_top(size * 1.5);
            let cap = line.cut_right(ui.px(96.0));
            for (rect, text, code, weight, align) in [
                (
                    line,
                    action.text(own).name,
                    palette::FAINT,
                    Weight::Regular,
                    Align::Left,
                ),
                (cap, keys.as_str(), palette::ACCENT, Weight::Bold, Align::Right),
            ] {
                ui.canvas
                    .text_in(rect, size, weight, colour(code, 1.0), align, text);
            }
        }
    }
    if !ui.has_focus() {
        ui.focus(Id::of(("layout", KeyLayout::default().name())));
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{NavKey, UiInput};
    use rsz_core::glam::Vec2;

    #[test]
    fn an_address_counts_when_it_is_set() {
        let (mut ui, config) = (Ui::default(), InputConfig::default());
        let mut state = State {
            group: 3,
            ..State::default()
        };
        let mut frame = |ui: &mut Ui, input: UiInput| {
            ui.begin(Vec2::new(1280.0, 720.0), input, 0.016);
            let asked = show(ui, &mut state, &config);
            ui.end();
            asked
        };
        frame(&mut ui, UiInput::default());
        ui.focus(Id::of("devices.motion.address"));
        let typed = UiInput {
            typed: "seat.local".into(),
            ..UiInput::default()
        };
        assert_eq!(frame(&mut ui, typed), None, "half an address is another one");
        ui.focus(Id::of(("set", "devices.motion.address")));
        let enter = UiInput {
            keys: vec![NavKey::Enter],
            ..UiInput::default()
        };
        let asked = frame(&mut ui, enter);
        let wanted = Ask::Set("devices.motion.address".into(), "seat.local".into());
        assert_eq!(asked, Some(wanted));
        assert_eq!(frame(&mut ui, UiInput::default()), None);
    }
}
