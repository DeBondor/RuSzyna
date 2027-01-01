// SPDX-License-Identifier: MPL-2.0
//! How each kind of setting is changed, and its row.

use gpui_kit::base::Popover;
use rsz_launcher_core::settings::{Choice, SettingKind};

use super::*;
use crate::logic::settings::{
    SIZES, Sentence, as_json, costs, is_changed, number, offered, sentence, shown_number, stepped, stops,
    with_unit,
};
use crate::ui::choice::{Amount, segments, select_or_follow, switch};
use crate::ui::icon_button;
use crate::ui::page::row;

/// How wide a list or a bar is: they stand below each other.
const CONTROL: f32 = 264.0;
/// So many letters of a few words fit beside each other.
const BESIDE: usize = 32;

impl SettingsScreen {
    /// The row of a setting.
    pub(super) fn row(
        &mut self,
        setting: &Setting,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        if setting.id == "graphics.width" {
            return self.size_row(cx);
        }
        let language = look(cx).language;
        let name = SharedString::from(setting.name.text(language).to_owned());
        let sentence = match sentence(&setting.id) {
            Sentence::None => None,
            Sentence::Core => Some(setting.help.text(language).to_owned()),
            Sentence::Own(key) => Some(tr(cx, key).to_string()),
        };
        let costs = costs(&setting.id).map(|key| tr(cx, key).to_string());
        let about: Vec<_> = sentence.into_iter().chain(costs).collect();
        let about = (!about.is_empty()).then(|| SharedString::from(about.join(" ")));
        let undo = is_changed(setting).then(|| vec![setting.id.clone()]);
        let control = self.control(setting, name.clone(), window, cx);
        self.whole_row(&setting.id, name, about, undo, control, cx)
    }

    /// A row with the sign to put it back left of its control. The place of the sign is kept, so that nothing jumps when a value changes.
    fn whole_row(
        &self,
        id: &str,
        name: SharedString,
        about: Option<SharedString>,
        undo: Option<Vec<String>>,
        control: AnyElement,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let undo = undo.map(|ids| {
            let words = trf(cx, "settings.reset", &[("name", &name)]);
            let id = SharedString::from(format!("reset-{id}"));
            icon_button(id, Icon::Undo, words, cx)
                .on_click(cx.listener(move |settings, _, _, cx| settings.put_back(ids.clone(), cx)))
        });
        let id = SharedString::from(format!("row-{id}"));
        let control = div()
            .flex()
            .items_center()
            .gap(u(8.0))
            .child(div().flex_none().size(u(36.0)).children(undo))
            .child(control);
        row(id, name, about, control, cx)
    }

    /// The width and the height of the picture, which are one thing to choose.
    pub(super) fn size_row(&mut self, cx: &mut Context<Self>) -> Stateful<Div> {
        const IDS: [&str; 2] = ["graphics.width", "graphics.height"];
        let of = |id: &str| {
            let view = self.desk.read(cx).settings.ready()?;
            let mut all = view.sections.iter().flat_map(|section| &section.settings);
            Some(number(all.find(|setting| setting.id == id)?) as u32)
        };
        let now = (of(IDS[0]).unwrap_or(0), of(IDS[1]).unwrap_or(0));
        let mut sizes = SIZES.to_vec();
        if !sizes.contains(&now) {
            sizes.push(now);
            sizes.sort_unstable();
        }
        let side = |pixels: u32| match pixels {
            0 => "–".to_owned(),
            pixels => pixels.to_string(),
        };
        let name = tr(cx, "settings.size");
        let options = sizes.into_iter().map(|size| {
            let words = match size {
                (0, 0) => tr(cx, "settings.size.screen"),
                (width, height) => format!("{} × {}", side(width), side(height)).into(),
            };
            (size, words)
        });
        let this = cx.entity();
        let control = select(
            "choice",
            name.clone(),
            options.collect(),
            &now,
            move |(width, height), _, cx| {
                this.update(cx, |settings, cx| {
                    settings.change(IDS[0], (*width).into(), cx);
                    settings.change(IDS[1], (*height).into(), cx);
                });
            },
            cx,
        );
        let undo = (now != (0, 0)).then(|| IDS.map(str::to_owned).to_vec());
        let control = any(div().id("size").w(u(CONTROL)).child(control));
        self.whole_row(IDS[0], name, None, undo, control, cx)
    }

    /// The control of a setting.
    fn control(
        &mut self,
        setting: &Setting,
        name: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let language = look(cx).language;
        let id = setting.id.clone();
        let element = ElementId::from(SharedString::from(setting.id.clone()));
        let this = cx.entity();
        let change = move |value: Json, cx: &mut App| {
            this.update(cx, |settings, cx| settings.change(&id, value, cx));
        };
        let quality = setting
            .by_quality
            .then(|| (Json::Null, tr(cx, "settings.by_quality")));
        let own = !setting.by_quality || !setting.value.is_null();
        let list = |options: Vec<(Json, SharedString)>, chosen: &Json| -> Popover {
            let pick = move |value: &Json, _: &mut Window, cx: &mut App| change(value.clone(), cx);
            select_or_follow("choice", name.clone(), options, chosen, own, pick, cx)
        };
        let wide = |list| any(div().id(element.clone()).w(u(CONTROL)).child(list));
        match &setting.kind {
            SettingKind::Switch if setting.by_quality => {
                let answers = [
                    (true.into(), tr(cx, "settings.on")),
                    (false.into(), tr(cx, "settings.off")),
                ];
                wide(list(quality.into_iter().chain(answers).collect(), &setting.value))
            }
            SettingKind::Switch => {
                let on = setting.value.as_bool().unwrap_or_default();
                let id = setting.id.clone();
                let this = cx.entity();
                let change = move |on: bool, _: &mut Window, cx: &mut App| {
                    this.update(cx, |settings, cx| settings.change(&id, on.into(), cx));
                };
                any(switch(element, "".into(), on, change, cx).accessibility_label(name))
            }
            SettingKind::Choice { choices } => {
                let word = |choice: &Choice| SharedString::from(choice.name.text(language).to_owned());
                let letters: usize = choices.iter().map(|choice| word(choice).chars().count()).sum();
                if own && !setting.by_quality && choices.len() <= 4 && letters <= BESIDE {
                    let options = choices.iter().map(word).enumerate();
                    let values: Vec<_> = choices.iter().map(|choice| choice.value.clone()).collect();
                    let chosen = values.iter().position(|value| setting.value == value.as_str());
                    let id = setting.id.clone();
                    let this = cx.entity();
                    let change = move |place: usize, _: &mut Window, cx: &mut App| {
                        if let Some(value) = values.get(place).cloned() {
                            this.update(cx, |settings, cx| settings.change(&id, value.into(), cx));
                        }
                    };
                    return any(segments(element, name, options, chosen, change, cx));
                }
                let choices = choices
                    .iter()
                    .map(|choice| (Json::from(choice.value.clone()), word(choice)));
                wide(list(quality.into_iter().chain(choices).collect(), &setting.value))
            }
            SettingKind::Number { least, most, .. } => {
                let value = number(setting);
                if let Some(stops) = stops(&setting.id) {
                    let now = setting.value.as_f64();
                    let mut chosen = Json::Null;
                    let mut options: Vec<_> = quality.into_iter().collect();
                    for stop in offered(&stops, now) {
                        let words = match stops.none {
                            Some(key) if stop == 0.0 => tr(cx, key),
                            _ => with_unit(stop, stops.unit, language).into(),
                        };
                        let stop_as_json = as_json(setting, stop);
                        if now.is_some_and(|now| (now - stop).abs() < 0.004) {
                            chosen = stop_as_json.clone();
                        }
                        options.push((stop_as_json, words));
                    }
                    return wide(list(options, &chosen));
                }
                let focus = self
                    .amounts
                    .entry(setting.id.clone())
                    .or_insert_with(|| cx.focus_handle())
                    .clone();
                let (of_step, of_change) = (setting.clone(), setting.clone());
                let amount = Amount {
                    id: "amount".into(),
                    label: name.clone(),
                    value,
                    range: (*least, *most),
                    shown: shown_number(setting, value, language).into(),
                };
                let id = setting.id.clone();
                let this = cx.entity();
                let take = move |value, _: &mut Window, cx: &mut App| {
                    let value = as_json(&of_change, value);
                    this.update(cx, |settings, cx| settings.change(&id, value, cx));
                };
                let bar = amount.show(&focus, move |value, up| stepped(&of_step, value, up), take, cx);
                any(div().id(element).w(u(CONTROL)).child(bar))
            }
            SettingKind::Text { .. } => {
                let state = self.text_field(setting, name, window, cx);
                any(div()
                    .id(element)
                    .w(u(CONTROL))
                    .child(field("text", None, &state, window, cx)))
            }
        }
    }

    /// The field of a setting which is a text. What is typed counts when the player leaves it or presses Enter.
    fn text_field(
        &mut self,
        setting: &Setting,
        label: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<InputState> {
        let value = setting.value.as_str().unwrap_or_default();
        if let Some(own) = self.fields.get_mut(&setting.id) {
            if own.value != value {
                // put back, or brought into shape by the core
                own.value = value.to_owned();
                let value = value.to_owned();
                own.state.update(cx, |state, cx| {
                    state.set_value(value, window, cx);
                });
            }
            return own.state.clone();
        }
        let state = field_state(label, value, window, cx);
        let id = setting.id.clone();
        let watching = cx.subscribe(&state, move |settings, state, event: &InputEvent, cx| {
            if !matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                return;
            }
            let typed = state.read(cx).value().to_string();
            let Some(own) = settings.fields.get_mut(&id) else {
                return;
            };
            if own.value != typed {
                own.value.clone_from(&typed);
                settings.change(&id, typed.into(), cx);
            }
        });
        let own = TextField {
            state: state.clone(),
            value: value.to_owned(),
            _watching: watching,
        };
        self.fields.insert(setting.id.clone(), own);
        state
    }
}
