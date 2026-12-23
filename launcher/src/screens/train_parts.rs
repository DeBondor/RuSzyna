// SPDX-License-Identifier: MPL-2.0
//! The train from the side, and all about what is chosen in it.

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, DragMoveEvent, FontWeight, KeyDownEvent, Pixels, SharedString, Window,
    canvas, div,
};
use rsz_launcher_core::launcher::Request;
use rsz_launcher_core::library::{VehicleHit, VehicleType, vehicle_id};
use rsz_launcher_core::text::Level;
use rsz_launcher_core::train::{
    BrakeSetting, BrakeState, Car, CarSettings, Cargo, Crew, LoadSetting, couplings,
};

use crate::assets::Icon;
use crate::format;
use crate::logic::train::{
    About, CREWS, lengths, notices, place_at, scale, toggle_coupling, unit_at, worst_of_car, worst_of_joint,
};
use crate::screens::train::Train;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{Amount, segments, select, switch};
use crate::ui::input::field;
use crate::ui::states::{level, notice};
use crate::ui::vehicle::{HEIGHT, Shape, side_view};
use crate::ui::{Kind, any, button, card, fact, faint, icon, ring, scroll, silent, text, title, wrap};

/// The height of the train on the screen when there is room, in metres of the scale: the vehicles and what is under them.
const MARKS: f32 = 34.0;

/// A vehicle on its way from the list to the train.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetched {
    /// The id of its type.
    pub id: String,
    /// Its skin.
    pub skin: String,
    /// What it is called.
    pub title: String,
}

impl Fetched {
    /// The vehicle of a row of the list.
    pub fn of(hit: &VehicleHit) -> Self {
        let known = hit
            .skin
            .info
            .as_ref()
            .map(|info| info.name.trim())
            .filter(|name| !name.is_empty());
        let title = known.unwrap_or(if hit.skin.name.is_empty() {
            &hit.model
        } else {
            &hit.skin.name
        });
        Self {
            id: hit.id.clone(),
            skin: hit.skin.name.clone(),
            title: title.to_owned(),
        }
    }
}

/// A car which is being moved within the train.
#[derive(Clone, Debug)]
struct Carried(usize, SharedString);

impl Render for Carried {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = palette(cx);
        div()
            .px(u(10.0))
            .py(u(5.0))
            .rounded(u(3.0))
            .bg(ink(p.sign))
            .text_color(ink(p.on_sign))
            .text_size(u(14.0))
            .child(silent(self.1.clone()))
    }
}

/// What a car is called: what its skin says, or its skin, or its type.
pub fn car_title(car: &Car, vehicle: Option<&VehicleType>) -> String {
    let skin = car.skin.as_deref().unwrap_or_default();
    let known = vehicle.and_then(|vehicle| {
        vehicle
            .skins
            .iter()
            .find(|entry| entry.name.eq_ignore_ascii_case(skin))
    });
    let name = known
        .and_then(|entry| entry.info.as_ref())
        .map(|info| info.name.trim())
        .unwrap_or_default();
    if !name.is_empty() {
        name.to_owned()
    } else if skin.is_empty() {
        car.model.clone()
    } else {
        skin.to_owned()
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

fn brake_name(setting: BrakeSetting) -> &'static str {
    match setting {
        BrakeSetting::G => "brake.g",
        BrakeSetting::P => "brake.p",
        BrakeSetting::R => "brake.r",
        BrakeSetting::Mg => "brake.mg",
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

impl Train {
    fn type_of(&self, car: &Car) -> Option<&VehicleType> {
        self.types.get(&vehicle_id(&car.folder, &car.model))?.as_ref()
    }

    /// The gap the pointer is over.
    fn gap_at(&self, x: Pixels, metre: f32, cx: &App) -> usize {
        let metres = f32::from(x - self.drawn.get().origin.x) / (metre * look(cx).scale);
        place_at(&lengths(&self.view), f64::from(metres))
    }

    /// The train on its track, with the figures under it.
    pub(super) fn track(&mut self, window: &Window, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let lengths = lengths(&self.view);
        let width = crate::ui::room(window, cx)
            - if crate::ui::room(window, cx) < crate::ui::NARROW {
                130.0
            } else {
                260.0
            };
        let metre = scale(&lengths, width - 60.0);
        let cars = self.view.cars.clone();
        let count = cars.len();
        let height = HEIGHT * 8.0 + MARKS + 10.0;
        let gap = self.gap;
        let nothing = cars.is_empty().then(|| {
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .gap(u(12.0))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(
                            div()
                                .text_size(u(17.0))
                                .line_height(u(23.0))
                                .font_weight(FontWeight::BOLD)
                                .child(text(tr(cx, "train.empty"))),
                        )
                        .child(faint(tr(cx, "train.empty.about"), cx)),
                )
        });
        let mut front = 0.0;
        let row: Vec<_> = cars
            .iter()
            .zip(&lengths)
            .enumerate()
            .map(|(place, (car, length))| {
                let at = front;
                front += *length as f32 * metre;
                self.car(place, car, *length as f32, metre, at, cx)
            })
            .collect();
        let marker = gap.map(|gap| {
            let at: f64 = lengths.iter().take(gap).sum();
            div()
                .absolute()
                .left(u(at as f32 * metre - 2.0))
                .bottom(u(MARKS - 6.0))
                .w(u(4.0))
                .h(u(HEIGHT * metre + 12.0))
                .rounded(u(2.0))
                .bg(ink(p.accent))
        });
        let drawn = self.drawn.clone();
        let strip = div()
            .relative()
            .flex_none()
            .flex()
            .items_end()
            .h_full()
            .w(u(front.max(40.0)))
            .child(
                canvas(move |bounds, _, _| drawn.set(bounds), |_, (), _, _| ())
                    .absolute()
                    .size_full(),
            )
            // the rail
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .bottom(u(MARKS - 3.0))
                    .h(u(3.0))
                    .bg(ink(p.edge)),
            )
            .children(row)
            .children(marker);
        let track = div()
            .id("track")
            .role(gpui_kit::Role::Group)
            .aria_label(trn(cx, "count.cars", count))
            .relative()
            .h(u(height))
            .overflow_x_scroll()
            .track_scroll(&self.strip)
            .flex()
            .items_end()
            .px(u(18.0))
            .on_drag_move(cx.listener(move |train, event: &DragMoveEvent<Carried>, _, cx| {
                let over = event.bounds.contains(&event.event.position);
                train.over(over.then(|| train.gap_at(event.event.position.x, metre, cx)), cx);
            }))
            .on_drag_move(cx.listener(move |train, event: &DragMoveEvent<Fetched>, _, cx| {
                let over = event.bounds.contains(&event.event.position);
                train.over(over.then(|| train.gap_at(event.event.position.x, metre, cx)), cx);
            }))
            .on_drop(cx.listener(|train, carried: &Carried, _, cx| {
                if let Some(gap) = train.gap.take() {
                    train.carry(carried.0, gap, cx);
                }
                cx.notify();
            }))
            .on_drop(cx.listener(|train, fetched: &Fetched, _, cx| {
                let gap = train.gap.take();
                train.add(fetched, gap, cx);
                cx.notify();
            }))
            .child(strip);
        card(cx)
            .relative()
            .flex_none()
            .child(track)
            .children(nothing)
            .when(!cars.is_empty(), |this| this.child(self.figures(cx)))
    }

    fn over(&mut self, gap: Option<usize>, cx: &mut Context<Self>) {
        if self.gap != gap {
            self.gap = gap;
            cx.notify();
        }
    }

    /// A car with its number under it, and the joint behind it.
    fn car(&self, place: usize, car: &Car, length: f32, metre: f32, at: f32, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let vehicle = self.type_of(car);
        let skin = car.skin.as_deref().unwrap_or_default();
        let entry = vehicle.and_then(|vehicle| {
            vehicle
                .skins
                .iter()
                .find(|entry| entry.name.eq_ignore_ascii_case(skin))
        });
        let path = entry.and_then(|entry| entry.picture.clone());
        let kind = vehicle.map(|vehicle| vehicle.kind).unwrap_or_default();
        let loads = vehicle
            .and_then(|vehicle| vehicle.facts.as_ref())
            .map(|facts| facts.loads.clone())
            .unwrap_or_default();
        let name = car_title(car, vehicle);
        let shape = Shape::of(kind, &loads);
        let picture = self.picture(path.as_deref(), cx);
        let on = self.chosen == About::Car(place);
        let worst = worst_of_car(&self.view, place).filter(|worst| *worst != Level::Note);
        let sign = worst.map(|worst| level(worst, cx));
        let last = place + 1 == self.view.cars.len();
        let of = trf(
            cx,
            "train.car",
            &[("place", &(place + 1).to_string()), ("name", &name)],
        );
        let said = match &sign {
            Some((_, _, word)) => format!("{of}, {word}"),
            None => of.to_string(),
        };
        let carried = Carried(place, name.clone().into());
        let body = Button::new(("car", place))
            .accessibility_label(said)
            .selected(on)
            .flex()
            .flex_col()
            .justify_end()
            .w_full()
            .cursor_pointer()
            .rounded(u(2.0))
            .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
            .on_click(cx.listener(move |train, _, window, cx| train.choose(About::Car(place), window, cx)))
            .child(side_view(picture, shape, length, metre, car.turned, cx))
            .child(
                div()
                    .h(u(MARKS))
                    .w_full()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt(u(4.0))
                    .child(div().w_full().h(u(3.0)).when(on, |this| this.bg(ink(p.accent))))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(u(3.0))
                            .max_w_full()
                            .px(u(12.0))
                            .text_size(u(12.0))
                            .line_height(u(17.0))
                            .text_color(ink(if on { p.ink } else { p.faint }))
                            .children(sign.map(|(sign, colour, _)| icon(sign, 13.0).text_color(ink(colour))))
                            .when(length * metre > 48.0, |this| {
                                this.child(div().truncate().child(silent(name)))
                            }),
                    ),
            );
        div()
            .absolute()
            .left(u(at))
            .bottom_0()
            .w(u(length * metre))
            .child(
                div()
                    .id(("carry", place))
                    .on_drag(carried, |carried, _, _, cx| cx.new(|_| carried.clone()))
                    .on_key_down(cx.listener(move |train, event: &KeyDownEvent, window, cx| {
                        train.car_keys(place, event, window, cx);
                    }))
                    .child(body),
            )
            .when(!last, |this| this.child(self.joint(place, cx)))
    }

    /// The keys of a car: the arrows go along the train, with Alt they move the car.
    fn car_keys(&mut self, place: usize, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        match stroke.key.as_str() {
            "left" | "right" if stroke.modifiers.alt => self.shift(place, stroke.key == "right", cx),
            "left" => {
                if let Some(before) = place.checked_sub(1) {
                    self.choose(About::Car(before), window, cx);
                    window.focus_prev(cx);
                }
            }
            "right" if place + 1 < self.view.cars.len() => {
                self.choose(About::Car(place + 1), window, cx);
                window.focus_next(cx);
            }
            "delete" | "backspace" => self.remove(place, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The mark of the joint behind a car.
    fn joint(&self, place: usize, cx: &mut Context<Self>) -> Div {
        let p = palette(cx);
        let on = self.chosen == About::Joint(place);
        let worst = worst_of_joint(&self.view, place).filter(|worst| *worst != Level::Note);
        let apart = self.view.cars.get(place).is_some_and(|car| car.coupling == 0);
        let (sign, colour, word) = match worst {
            Some(worst) => level(worst, cx),
            None if apart => (Icon::Minus, p.faint, tr(cx, "joint.apart")),
            None => (Icon::Coupling, p.faint, tr(cx, "joint.fine")),
        };
        let name = trf(
            cx,
            "train.joint",
            &[
                ("one", &(place + 1).to_string()),
                ("other", &(place + 2).to_string()),
            ],
        );
        div().absolute().right(u(-10.0)).bottom(u(MARKS - 30.0)).child(
            Button::new(("joint", place))
                .accessibility_label(format!("{name}, {word}"))
                .tab_stop(false)
                .selected(on)
                .size(u(20.0))
                .rounded(u(10.0))
                .border_1()
                .border_color(ink(if on { p.accent } else { p.rule }))
                .bg(ink(p.card))
                .cursor_pointer()
                .hover(move |style| style.bg(ink(p.raised)))
                .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
                .on_click(
                    cx.listener(move |train, _, window, cx| train.choose(About::Joint(place), window, cx)),
                )
                .child(icon(sign, 13.0).text_color(ink(colour))),
        )
    }

    /// The figures of the whole train.
    fn figures(&self, cx: &App) -> Div {
        let language = look(cx).language;
        let report = &self.view.report;
        let speed = report.max_speed.map_or_else(
            || "–".to_owned(),
            |speed| format::with_unit(speed, 0, "km/h", language),
        );
        let mut facts = vec![
            fact(tr(cx, "train.cars"), self.view.cars.len().to_string(), cx),
            fact(
                tr(cx, "train.length"),
                format::metres(report.length, language),
                cx,
            ),
            fact(
                tr(cx, "train.mass"),
                format::tonnes(report.mass + report.load, language),
                cx,
            ),
        ];
        if report.load > 0.0 {
            facts.push(fact(
                tr(cx, "train.load"),
                format::tonnes(report.load, language),
                cx,
            ));
        }
        facts.push(fact(
            tr(cx, "train.pulled"),
            format::tonnes(report.pulled, language),
            cx,
        ));
        facts.push(fact(
            tr(cx, "train.power"),
            format::with_unit(report.power, 0, "kW", language),
            cx,
        ));
        facts.push(fact(tr(cx, "train.speed"), speed, cx));
        div()
            .flex()
            .flex_wrap()
            .gap_x(u(26.0))
            .gap_y(u(4.0))
            .px(u(18.0))
            .py(u(8.0))
            .border_t_1()
            .border_color(ink(palette(cx).rule))
            .children(facts)
    }

    /// All about what is chosen: a car, a joint, or the train.
    pub(super) fn about(&mut self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let content = match self.chosen {
            About::Car(place) if place < self.view.cars.len() => self.about_car(place, window, cx),
            About::Joint(place) if place + 1 < self.view.cars.len() => self.about_joint(place, cx),
            _ => self.about_train(cx),
        };
        any(div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .size_full()
            .child(scroll("about", &self.side.clone(), content.p(u(8.0)))))
    }

    fn about_train(&self, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let p = palette(cx);
        let all = notices(&self.view);
        let good = all.iter().all(|(level, ..)| *level == Level::Note);
        let rows: Vec<_> = all
            .into_iter()
            .take(40)
            .enumerate()
            .map(|(place, (of, about, message))| {
                let words = message.text(language).to_owned();
                let row = div().w_full().child(notice(of, words.clone(), cx));
                if about == About::Train {
                    return any(div().id(("about", place)).px(u(6.0)).py(u(5.0)).child(row));
                }
                any(Button::new(("about", place))
                    .accessibility_label(words)
                    .w_full()
                    .justify_start()
                    .px(u(6.0))
                    .py(u(5.0))
                    .rounded(u(2.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(ink(p.raised)))
                    .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
                    .on_click(cx.listener(move |train, _, window, cx| train.choose(about, window, cx)))
                    .child(row))
            })
            .collect();
        let empty = self.view.cars.is_empty();
        div()
            .flex()
            .flex_col()
            .gap(u(10.0))
            .child(title(tr(cx, "train.check"), cx))
            .when(empty, |this| this.child(faint(tr(cx, "train.how"), cx)))
            .when(!empty && good, |this| {
                this.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(u(8.0))
                        .child(icon(Icon::Check, 18.0).text_color(ink(p.clear)))
                        .child(text(tr(cx, "train.good"))),
                )
            })
            .children(rows)
            .when(!empty, |this| {
                this.child(
                    div().flex().pt(u(6.0)).child(
                        button(
                            "couple",
                            Kind::Plain,
                            Some(Icon::Coupling),
                            tr(cx, "train.couple"),
                            cx,
                        )
                        .on_click(cx.listener(|train, _, _, cx| {
                            let cars = train.view.cars.clone();
                            train.change(cars, |cars| Request::CoupleTrain { cars, keep: false }, cx);
                        })),
                    ),
                )
                .child(faint(tr(cx, "train.how"), cx))
            })
    }

    fn about_joint(&self, place: usize, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let name = trf(
            cx,
            "train.joint",
            &[
                ("one", &(place + 1).to_string()),
                ("other", &(place + 2).to_string()),
            ],
        );
        let joint = self.view.report.joints.get(place).cloned().unwrap_or_default();
        let coupling = self.view.cars.get(place).map_or(0, |car| car.coupling);
        let parts: Vec<_> = couplings()
            .into_iter()
            .filter(|(bit, _)| (joint.possible | coupling) & bit != 0)
            .map(|(bit, message)| {
                let this = cx.entity();
                let joint = joint.clone();
                switch(
                    ("part", u64::from(bit)),
                    message.text(language).to_owned().into(),
                    coupling & bit != 0,
                    move |_, _, cx| {
                        this.update(cx, |train, cx| {
                            let mut cars = train.view.cars.clone();
                            toggle_coupling(&mut cars, place, bit, &joint);
                            train.change(cars, |cars| Request::CheckTrain { cars }, cx);
                        });
                    },
                    cx,
                )
            })
            .collect();
        let suggested = joint.suggested;
        div()
            .flex()
            .flex_col()
            .gap(u(12.0))
            .child(title(name, cx))
            .children(crate::ui::states::notices("joint-notices", &joint.notices, cx))
            .when(parts.is_empty(), |this| {
                this.child(faint(tr(cx, "joint.nothing"), cx))
            })
            .children(parts)
            .child(
                div().flex().child(
                    button(
                        "as-usual",
                        Kind::Plain,
                        Some(Icon::Coupling),
                        tr(cx, "joint.usual"),
                        cx,
                    )
                    .disabled(coupling == suggested)
                    .on_click(cx.listener(move |train, _, _, cx| {
                        train.edit(place, |car| car.coupling = suggested, cx)
                    })),
                ),
            )
            .child(self.back_to_train(cx))
    }

    fn back_to_train(&self, cx: &mut Context<Self>) -> Div {
        div().flex().child(
            button("whole", Kind::Quiet, Some(Icon::Left), tr(cx, "train.whole"), cx).on_click(cx.listener(
                |train, _, _, cx| {
                    train.chosen = About::Train;
                    cx.notify();
                },
            )),
        )
    }

    fn about_car(&mut self, place: usize, window: &Window, cx: &mut Context<Self>) -> Div {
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

    fn crew(&self, place: usize, car: &Car, cx: &mut Context<Self>) -> Div {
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

    fn brake(&self, place: usize, car: &Car, there: u8, cx: &mut Context<Self>) -> Option<Div> {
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
