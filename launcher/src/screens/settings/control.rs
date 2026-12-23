// SPDX-License-Identifier: MPL-2.0
//! How each kind of setting is changed, and its row.

use super::*;

impl SettingsScreen {
    /// The control of a setting.
    pub(super) fn control(&mut self, setting: &Setting, cx: &mut Context<Self>) -> AnyElement {
        let look = look(cx);
        let language = look.language;
        let id = setting.id.clone();
        let name = SharedString::from(setting.name.text(language).to_owned());
        let this = cx.entity();
        let change = move |value: Json, cx: &mut gpui_kit::App| {
            this.update(cx, |settings, cx| settings.change(&id, value, cx));
        };
        let element = gpui_kit::ElementId::from(SharedString::from(setting.id.clone()));
        if setting.id == "interface.scale" {
            let now = number(setting);
            let near = SCALES.iter().position(|scale| (scale - now).abs() < 0.03);
            let options = SCALES.iter().enumerate();
            let options: Vec<_> = options
                .map(|(place, scale)| (place, crate::format::percent(*scale, language).into()))
                .collect();
            return any(segments(
                "scale",
                name,
                options,
                near,
                move |place, _, cx| {
                    if let Some(scale) = SCALES.get(place) {
                        change((*scale).into(), cx);
                    }
                },
                cx,
            ));
        }
        match &setting.kind {
            SettingKind::Switch if setting.by_quality => {
                let options = [
                    (None, tr(cx, "settings.by_quality")),
                    (Some(true), tr(cx, "settings.on")),
                    (Some(false), tr(cx, "settings.off")),
                ];
                any(div().id(element).child(segments(
                    "three",
                    name,
                    options,
                    Some(setting.value.as_bool()),
                    move |on, _, cx| change(on.map_or(Json::Null, Json::Bool), cx),
                    cx,
                )))
            }
            SettingKind::Switch => {
                let on = setting.value.as_bool().unwrap_or_default();
                any(
                    switch(element, "".into(), on, move |on, _, cx| change(on.into(), cx), cx)
                        .accessibility_label(name),
                )
            }
            SettingKind::Choice { choices } => {
                let mut options: Vec<(Json, SharedString)> = Vec::new();
                if setting.by_quality {
                    options.push((Json::Null, tr(cx, "settings.by_quality")));
                }
                options.extend(choices.iter().map(|choice| {
                    (
                        choice.value.clone().into(),
                        choice.name.text(language).to_owned().into(),
                    )
                }));
                any(div().id(element).w(u(230.0)).child(select(
                    "choice",
                    name,
                    options,
                    &setting.value,
                    move |value, _, cx| change(value.clone(), cx),
                    cx,
                )))
            }
            SettingKind::Number { least, most, .. } => {
                let value = number(setting);
                let auto = setting.by_quality && setting.value.is_null();
                let focus = self
                    .amounts
                    .entry(setting.id.clone())
                    .or_insert_with(|| cx.focus_handle())
                    .clone();
                let (of_step, of_change, of_auto) = (setting.clone(), setting.clone(), setting.clone());
                let shown = if auto {
                    tr(cx, "settings.auto")
                } else {
                    shown_number(setting, value, language).into()
                };
                let (change, to_auto) = (change.clone(), change);
                any(div()
                    .id(element)
                    .flex()
                    .flex_col()
                    .w(u(270.0))
                    .gap(u(4.0))
                    .child(
                        Amount {
                            id: "amount".into(),
                            label: name,
                            value,
                            range: (*least, *most),
                            shown,
                        }
                        .show(
                            &focus,
                            move |value, up| stepped(&of_step, value, up),
                            move |value, _, cx| change(as_json(&of_change, value), cx),
                            cx,
                        ),
                    )
                    .when(setting.by_quality, |this| {
                        this.child(switch(
                            "auto",
                            tr(cx, "settings.by_quality"),
                            auto,
                            move |on, _, cx| {
                                let value = if on {
                                    Json::Null
                                } else {
                                    as_json(&of_auto, number(&of_auto))
                                };
                                to_auto(value, cx);
                            },
                            cx,
                        ))
                    }))
            }
        }
    }

    pub(super) fn row(&mut self, setting: &Setting, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let language = look(cx).language;
        let control = self.control(setting, cx);
        let id = setting.id.clone();
        let name = setting.name.text(language).to_owned();
        let reset = is_changed(setting).then(|| {
            let words = trf(cx, "settings.reset", &[("name", &name)]);
            icon_button(SharedString::from(format!("reset-{id}")), Icon::Undo, words, cx).on_click(
                cx.listener(move |settings, _, _, cx| {
                    let id = Some(id.clone());
                    settings.send(Request::ResetSetting { id }, cx);
                }),
            )
        });
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(u(18.0))
            .gap_y(u(6.0))
            .py(u(11.0))
            .border_b_1()
            .border_color(ink(p.rule))
            .child(
                div()
                    .id(SharedString::from(format!("about-{}", setting.id)))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w(u(250.0))
                    .child(
                        div()
                            .text_size(u(15.5))
                            .line_height(u(21.0))
                            .font_weight(FontWeight::BOLD)
                            .child(text(name)),
                    )
                    .child(faint(setting.help.text(language).to_owned(), cx)),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(u(14.0))
                    .child(control)
                    // the place of the button is kept, so that nothing jumps when a value changes
                    .child(div().flex_none().size(u(34.0)).children(reset)),
            )
    }
}

/// The sizes of the interface which are offered.
pub(super) const SCALES: [f64; 6] = [0.8, 1.0, 1.25, 1.5, 1.75, 2.0];
