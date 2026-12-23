// SPDX-License-Identifier: MPL-2.0
//! What can be set for one vehicle of a train.

use super::*;

impl Train {
    pub(super) fn about_car(&mut self, place: usize, window: &Window, cx: &mut Context<Self>) -> Div {
        let Some(car) = self.view.cars.get(place).cloned() else {
            return div();
        };
        let language = look(cx).language;
        let report = self.view.report.cars.get(place).cloned().unwrap_or_default();
        let name = car_title(&car, self.type_of(&car));
        let unit = unit_at(&self.view.cars, place);
        let count = self.view.cars.len();
        let fetched = Fetched {
            id: vehicle_id(&car.folder, &car.model),
            skin: car.skin.clone().unwrap_or_default(),
            title: name.clone(),
        };
        let deed = |id: &'static str, sign, key: &'static str, cx: &App| {
            button(id, Kind::Plain, Some(sign), tr(cx, key), cx)
        };
        let mut mass = vec![fact(
            tr(cx, "car.mass"),
            format::tonnes(report.mass, language),
            cx,
        )];
        if report.load > 0.0 {
            mass.push(fact(
                tr(cx, "car.load"),
                format::tonnes(report.load, language),
                cx,
            ));
        }
        mass.push(fact(
            tr(cx, "car.length"),
            format::metres(report.length, language),
            cx,
        ));
        div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .child(title(name, cx))
            .child(faint(format!("{} · {}", car.model, car.folder), cx))
            .children(crate::ui::states::notices("car-notices", &report.notices, cx))
            .child(wrap(24.0).children(mass))
            .child(
                wrap(8.0)
                    .child(
                        deed("to-front", Icon::Left, "car.to_front", cx)
                            .disabled(unit.start == 0)
                            .on_click(cx.listener(move |train, _, _, cx| train.shift(place, false, cx))),
                    )
                    .child(
                        deed("to-rear", Icon::Right, "car.to_rear", cx)
                            .disabled(unit.end >= count)
                            .on_click(cx.listener(move |train, _, _, cx| train.shift(place, true, cx))),
                    )
                    .child(
                        deed("turn", Icon::Turn, "car.turn", cx)
                            .on_click(cx.listener(move |train, _, _, cx| train.turn_around(place, cx))),
                    )
                    .child(deed("another", Icon::Plus, "car.another", cx).on_click(
                        cx.listener(move |train, _, _, cx| train.add(&fetched, Some(unit.end), cx)),
                    ))
                    .child(
                        button("remove", Kind::Grave, Some(Icon::Bin), tr(cx, "car.remove"), cx)
                            .on_click(cx.listener(move |train, _, _, cx| train.remove(place, cx))),
                    ),
            )
            .child(self.crew(place, &car, cx))
            .children(self.cargo(place, &car, &report.loads, report.max_load, cx))
            .children(self.brake(place, &car, report.brake_settings, cx))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(u(4.0))
                    .child(faint(tr(cx, "car.destination"), cx))
                    .child(field("destination", None, &self.destination, window, cx)),
            )
            .child(self.back_to_train(cx))
    }

    pub(super) fn crew(&self, place: usize, car: &Car, cx: &mut Context<Self>) -> Div {
        let this = cx.entity();
        // a number stands for each, as a word of the scenery isn't `Copy`
        let options: Vec<_> = CREWS
            .iter()
            .enumerate()
            .map(|(place, crew)| (place, tr(cx, crew_name(crew))))
            .collect();
        let chosen = CREWS.iter().position(|crew| *crew == car.crew);
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(u(4.0))
            .child(faint(tr(cx, "car.crew"), cx))
            .child(segments(
                "crew",
                tr(cx, "car.crew"),
                options,
                chosen,
                move |which, _, cx| {
                    this.update(cx, |train, cx| {
                        if let Some(crew) = CREWS.get(which) {
                            train.edit(place, |car| car.crew = crew.clone(), cx);
                        }
                    });
                },
                cx,
            ))
            .when(chosen.is_none(), |this| {
                this.child(faint(tr(cx, "crew.other"), cx))
            })
    }

    pub(super) fn cargo(
        &self,
        place: usize,
        car: &Car,
        loads: &[String],
        most: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        if loads.is_empty() || most <= 0.0 {
            return None;
        }
        let most = most.min(1_000_000.0) as i32;
        let (this, of_amount) = (cx.entity(), cx.entity());
        let mut options: Vec<(Option<String>, SharedString)> = vec![(None, tr(cx, "car.no_load"))];
        options.extend(loads.iter().map(|load| (Some(load.clone()), load.clone().into())));
        let kind = car
            .load
            .as_ref()
            .filter(|load| load.count > 0)
            .map(|load| load.kind.to_lowercase());
        let amount = car.load.as_ref().filter(|load| load.count > 0).map(|load| {
            Amount {
                id: "load-amount".into(),
                label: tr(cx, "car.load"),
                value: f64::from(load.count),
                range: (0.0, f64::from(most)),
                shown: load.count.to_string().into(),
            }
            .show(
                &self.load_amount,
                |value, up| {
                    if up {
                        value.floor() + 1.0
                    } else {
                        value.ceil() - 1.0
                    }
                },
                move |value, _, cx| {
                    of_amount.update(cx, |train, cx| {
                        let count = value.clamp(0.0, f64::from(most)) as i32;
                        train.edit(
                            place,
                            |car| {
                                if let Some(load) = &mut car.load {
                                    load.count = count;
                                }
                            },
                            cx,
                        );
                    });
                },
                cx,
            )
        });
        Some(
            div()
                .flex()
                .flex_col()
                .gap(u(4.0))
                .child(faint(tr(cx, "car.load"), cx))
                .child(select(
                    "load",
                    tr(cx, "car.load"),
                    options,
                    &kind,
                    move |kind, _, cx| {
                        this.update(cx, |train, cx| {
                            let load = kind.clone().map(|kind| Cargo { kind, count: most });
                            train.edit(place, |car| car.load = load, cx);
                        });
                    },
                    cx,
                ))
                .children(amount),
        )
    }

    pub(super) fn set(
        &mut self,
        place: usize,
        change: impl FnOnce(&mut CarSettings),
        cx: &mut Context<Self>,
    ) {
        self.edit(
            place,
            |car| {
                let mut settings = car.settings();
                change(&mut settings);
                car.set_settings(&settings);
            },
            cx,
        );
    }

    pub(super) fn brake(&self, place: usize, car: &Car, there: u8, cx: &mut Context<Self>) -> Option<Div> {
        let settings = car.settings();
        let known = [
            BrakeSetting::G,
            BrakeSetting::P,
            BrakeSetting::R,
            BrakeSetting::Mg,
        ];
        let mut options = vec![(None, tr(cx, "brake.own"))];
        options.extend(
            known
                .into_iter()
                .filter(|setting| setting.bits() & there != 0)
                .map(|setting| (Some(setting), tr(cx, brake_name(setting)))),
        );
        let states = [
            BrakeState::Working,
            BrakeState::CutOff,
            BrakeState::CutOffFilled,
            BrakeState::Empty,
            BrakeState::NoAir,
        ];
        let loads = [
            None,
            Some(LoadSetting::Empty),
            Some(LoadSetting::PartlyLoaded),
            Some(LoadSetting::Loaded),
        ];
        let (of_setting, of_state, of_load, of_hauled) = (cx.entity(), cx.entity(), cx.entity(), cx.entity());
        Some(
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(u(8.0))
                .child(faint(tr(cx, "car.brake"), cx))
                .when(options.len() > 1, |this| {
                    this.child(segments(
                        "brake",
                        tr(cx, "car.brake"),
                        options,
                        Some(settings.brake),
                        move |setting, _, cx| {
                            of_setting
                                .update(cx, |train, cx| train.set(place, |all| all.brake = setting, cx));
                        },
                        cx,
                    ))
                })
                .child(
                    div().w_full().child(select(
                        "brake-state",
                        tr(cx, "brake.state"),
                        states
                            .into_iter()
                            .map(|state| (state, tr(cx, state_name(state))))
                            .collect(),
                        &settings.state,
                        move |state, _, cx| {
                            let state = *state;
                            of_state.update(cx, |train, cx| train.set(place, |all| all.state = state, cx));
                        },
                        cx,
                    )),
                )
                .child(
                    div().w_full().child(select(
                        "brake-load",
                        tr(cx, "brake.load"),
                        loads
                            .into_iter()
                            .map(|load| (load, tr(cx, load_setting_name(load))))
                            .collect(),
                        &settings.load,
                        move |load, _, cx| {
                            let load = *load;
                            of_load.update(cx, |train, cx| train.set(place, |all| all.load = load, cx));
                        },
                        cx,
                    )),
                )
                .child(switch(
                    "hauled",
                    tr(cx, "car.hauled"),
                    settings.hauled,
                    move |on, _, cx| {
                        of_hauled.update(cx, |train, cx| train.set(place, |all| all.hauled = on, cx))
                    },
                    cx,
                )),
        )
    }
}

pub(super) fn crew_name(crew: &Crew) -> &'static str {
    match crew {
        Crew::Nobody => "crew.nobody",
        Crew::Front => "crew.front",
        Crew::Rear => "crew.rear",
        Crew::Passenger => "crew.passenger",
        Crew::Other(_) => "crew.other",
    }
}

pub(super) fn brake_name(setting: BrakeSetting) -> &'static str {
    match setting {
        BrakeSetting::G => "brake.g",
        BrakeSetting::P => "brake.p",
        BrakeSetting::R => "brake.r",
        BrakeSetting::Mg => "brake.mg",
    }
}

pub(super) fn state_name(state: BrakeState) -> &'static str {
    match state {
        BrakeState::Working => "brake.working",
        BrakeState::CutOff => "brake.cut_off",
        BrakeState::CutOffFilled => "brake.cut_off_filled",
        BrakeState::Empty => "brake.empty",
        BrakeState::NoAir => "brake.no_air",
    }
}

pub(super) fn load_setting_name(setting: Option<LoadSetting>) -> &'static str {
    match setting {
        None => "brake.by_load",
        Some(LoadSetting::Empty) => "brake.for_empty",
        Some(LoadSetting::PartlyLoaded) => "brake.for_partly",
        Some(LoadSetting::Loaded) => "brake.for_loaded",
    }
}
