// SPDX-License-Identifier: MPL-2.0
//! What can be set for one vehicle of the train, in the place of the shelves.

use rsz_launcher_core::train::{BrakeSetting, BrakeState, CarSettings, Cargo, Crew, LoadSetting};

use super::*;
use crate::logic::train::CREWS;
use crate::ui::choice::{Amount, segments, select, switch};
use crate::ui::states::notices;
use crate::ui::{heading, scroll};

/// The width of a column of settings.
const COLUMN: f32 = 300.0;

/// Something to be set, under its name.
fn setting(name: SharedString, control: impl IntoElement, cx: &App) -> Div {
    div()
        .flex()
        .flex_col()
        .w_full()
        .items_start()
        .gap(u(6.0))
        .child(faint(name, cx))
        .child(div().w_full().child(control))
}

fn column() -> Div {
    div().flex().flex_col().w(u(COLUMN)).gap(u(16.0))
}

impl Train {
    pub(super) fn about(&mut self, place: usize, window: &Window, cx: &mut Context<Self>) -> Div {
        let Some(car) = self.view.cars.get(place).cloned() else {
            return div();
        };
        let language = look(cx).language;
        let report = self.view.report.cars.get(place).cloned().unwrap_or_default();
        let mut facts = vec![
            format!("{}/{}", car.folder.trim_end_matches('/'), car.model),
            format::tonnes(report.mass, language),
            format::metres(report.length, language),
        ];
        if report.load > 0.0 {
            let load = format::tonnes(report.load, language);
            facts.push(trf(cx, "car.loaded", &[("load", &load)]).to_string());
        }
        let head = div()
            .flex()
            .flex_wrap()
            .items_center()
            .justify_between()
            .gap_x(u(24.0))
            .gap_y(u(8.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(heading(self.title_of(&car)))
                    .child(faint(facts.join(" · "), cx)),
            )
            .child(self.car_deeds(place, &car, cx));
        let settings = div()
            .flex()
            .flex_wrap()
            .items_start()
            .gap_x(u(56.0))
            .gap_y(u(24.0))
            .child(
                column()
                    .child(self.crew(place, &car, cx))
                    .child(setting(
                        tr(cx, "car.destination"),
                        field("destination", None, &self.destination, window, cx),
                        cx,
                    ))
                    .children(self.cargo(place, &car, &report.loads, report.max_load, cx)),
            )
            .child(self.brake(place, &car, report.brake_settings, cx));
        let content = div()
            .flex()
            .flex_col()
            .gap(u(20.0))
            .pb(u(24.0))
            .child(head)
            .children(notices("car-notices", &report.notices, cx))
            .child(settings);
        div()
            .flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .px(u(35.0))
            .pt(u(12.0))
            .child(scroll("about", &self.side, content))
    }

    fn car_deeds(&self, place: usize, car: &Car, cx: &mut Context<Self>) -> Div {
        let unit = unit_at(&self.view.cars, place);
        // one more like it is a whole unit
        let mut parts = unit
            .clone()
            .filter_map(|place| self.view.cars.get(place))
            .map(|car| UnitPart {
                id: vehicle_id(&car.folder, &car.model),
                folder: car.folder.clone(),
                model: car.model.clone(),
                skin: car.skin.clone().unwrap_or_default(),
            });
        let first = parts.next().unwrap_or_else(|| UnitPart {
            id: vehicle_id(&car.folder, &car.model),
            ..UnitPart::default()
        });
        let another = Fetched {
            id: first.id,
            skin: first.skin,
            rest: parts.collect(),
        };
        let deed = |id: &'static str, sign, key: &'static str, cx: &App| {
            button(id, Kind::Quiet, Some(sign), tr(cx, key), cx)
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(4.0))
            .child(
                deed("turn", Icon::Turn, "car.turn", cx)
                    .on_click(cx.listener(move |train, _, _, cx| train.turn_around(place, cx))),
            )
            .child(
                deed("another", Icon::Plus, "car.another", cx).on_click(
                    cx.listener(move |train, _, _, cx| train.add(another.clone(), Some(unit.end), cx)),
                ),
            )
            .child(
                deed("remove", Icon::Bin, "car.remove", cx)
                    .on_click(cx.listener(move |train, _, _, cx| train.remove(place, cx))),
            )
            .child(
                icon_button("shelves", Icon::Close, tr(cx, "car.done"), cx)
                    .on_click(cx.listener(|train, _, window, cx| train.choose(None, window, cx))),
            )
    }

    fn crew(&self, place: usize, car: &Car, cx: &mut Context<Self>) -> Div {
        let this = cx.entity();
        let mut options: Vec<_> = CREWS
            .iter()
            .map(|crew| (crew.clone(), tr(cx, crew_name(crew))))
            .collect();
        if let other @ Crew::Other(_) = &car.crew {
            options.push((other.clone(), tr(cx, "crew.other")));
        }
        let pick = move |crew: &Crew, _: &mut Window, cx: &mut App| {
            let crew = crew.clone();
            this.update(cx, |train, cx| train.edit(place, |car| car.crew = crew, cx));
        };
        setting(
            tr(cx, "car.crew"),
            select("crew", tr(cx, "car.crew"), options, &car.crew, pick, cx),
            cx,
        )
    }

    fn cargo(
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
        let there = car.load.as_ref().filter(|load| load.count > 0);
        let kind = there.map(|load| load.kind.to_lowercase());
        let amount = there.map(|load| {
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
                    let count = value.clamp(0.0, f64::from(most)) as i32;
                    let change = |car: &mut Car| {
                        if let Some(load) = &mut car.load {
                            load.count = count;
                        }
                    };
                    of_amount.update(cx, |train, cx| train.edit(place, change, cx));
                },
                cx,
            )
        });
        let pick = move |kind: &Option<String>, _: &mut Window, cx: &mut App| {
            let load = kind.clone().map(|kind| Cargo { kind, count: most });
            this.update(cx, |train, cx| train.edit(place, |car| car.load = load, cx));
        };
        let list = select("load", tr(cx, "car.load"), options, &kind, pick, cx);
        Some(setting(
            tr(cx, "car.load"),
            div().flex().flex_col().gap(u(4.0)).child(list).children(amount),
            cx,
        ))
    }

    fn set(&mut self, place: usize, change: impl FnOnce(&mut CarSettings), cx: &mut Context<Self>) {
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

    fn brake(&self, place: usize, car: &Car, there: u8, cx: &mut Context<Self>) -> Div {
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
                .map(|setting| (Some(setting), SharedString::from(brake_name(setting)))),
        );
        let states = [
            BrakeState::Working,
            BrakeState::CutOff,
            BrakeState::CutOffFilled,
            BrakeState::Empty,
            BrakeState::NoAir,
        ];
        let states = states.map(|state| (state, tr(cx, state_name(state))));
        let loads = [
            None,
            Some(LoadSetting::Empty),
            Some(LoadSetting::PartlyLoaded),
            Some(LoadSetting::Loaded),
        ];
        let loads = loads.map(|load| (load, tr(cx, load_setting_name(load))));
        let (of_setting, of_state, of_load, of_hauled) = (cx.entity(), cx.entity(), cx.entity(), cx.entity());
        let position = (options.len() > 1).then(|| {
            let pick = move |setting, _: &mut Window, cx: &mut App| {
                of_setting.update(cx, |train, cx| train.set(place, |all| all.brake = setting, cx));
            };
            let label = tr(cx, "car.brake");
            setting(
                label.clone(),
                segments("brake", label, options, Some(settings.brake), pick, cx).across(),
                cx,
            )
        });
        let pick_state = move |state: &BrakeState, _: &mut Window, cx: &mut App| {
            let state = *state;
            of_state.update(cx, |train, cx| train.set(place, |all| all.state = state, cx));
        };
        let pick_load = move |load: &Option<LoadSetting>, _: &mut Window, cx: &mut App| {
            let load = *load;
            of_load.update(cx, |train, cx| train.set(place, |all| all.load = load, cx));
        };
        let (state, load) = (tr(cx, "brake.state"), tr(cx, "brake.load"));
        let state = setting(
            state.clone(),
            select(
                "brake-state",
                state,
                states.into(),
                &settings.state,
                pick_state,
                cx,
            ),
            cx,
        );
        let load = setting(
            load.clone(),
            select("brake-load", load, loads.into(), &settings.load, pick_load, cx),
            cx,
        );
        column().children(position).child(state).child(load).child(switch(
            "hauled",
            tr(cx, "car.hauled"),
            settings.hauled,
            move |on, _, cx| {
                of_hauled.update(cx, |train, cx| train.set(place, |all| all.hauled = on, cx));
            },
            cx,
        ))
    }
}

fn crew_name(crew: &Crew) -> &'static str {
    match crew {
        Crew::Nobody => "crew.nobody",
        Crew::Front => "crew.front",
        Crew::Rear => "crew.rear",
        Crew::Passenger => "crew.passenger",
        Crew::Other(_) => "crew.other",
    }
}

/// As it is written on the wagon.
fn brake_name(setting: BrakeSetting) -> &'static str {
    match setting {
        BrakeSetting::G => "G",
        BrakeSetting::P => "P",
        BrakeSetting::R => "R",
        BrakeSetting::Mg => "R+Mg",
    }
}

fn state_name(state: BrakeState) -> &'static str {
    match state {
        BrakeState::Working => "brake.working",
        BrakeState::CutOff => "brake.cut_off",
        BrakeState::CutOffFilled => "brake.cut_off_filled",
        BrakeState::Empty => "brake.empty",
        BrakeState::NoAir => "brake.no_air",
    }
}

fn load_setting_name(setting: Option<LoadSetting>) -> &'static str {
    match setting {
        None => "brake.by_load",
        Some(LoadSetting::Empty) => "brake.for_empty",
        Some(LoadSetting::PartlyLoaded) => "brake.for_partly",
        Some(LoadSetting::Loaded) => "brake.for_loaded",
    }
}
