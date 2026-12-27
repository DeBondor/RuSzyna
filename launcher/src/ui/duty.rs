// SPDX-License-Identifier: MPL-2.0
//! A duty in words: a line on a board of departures, and what its train is.

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, div};
use rsz_launcher_core::train::Car;

use crate::format;
use crate::logic::board::Entry;
use crate::text::{trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::silent;

/// What pulls and what is pulled: `TEM2U i 29 wagonów`, or only the series of a multiple unit.
pub fn vehicles(entry: &Entry, cx: &App) -> String {
    let duty = &entry.duty;
    if entry.is_unit() {
        return duty.series.clone();
    }
    of_cars(&duty.series, &duty.cars, cx)
}

/// The same of any train.
pub fn of_cars(series: &str, cars: &[Car], cx: &App) -> String {
    let wagons = cars.len().saturating_sub(1);
    match (series.is_empty(), wagons) {
        (true, _) => trn(cx, "count.cars", cars.len()).to_string(),
        (false, 0) => series.to_owned(),
        (false, _) => {
            let wagons = trn(cx, "count.wagons", wagons);
            trf(cx, "duty.with_wagons", &[("series", series), ("wagons", &wagons)]).to_string()
        }
    }
}

/// The number, the train, how heavy and how far, with what is known of it.
pub fn facts(entry: &Entry, cx: &App) -> String {
    let language = look(cx).language;
    let duty = &entry.duty;
    let mut facts: Vec<String> = entry.number.iter().cloned().collect();
    if !duty.name.is_empty() {
        facts.push(duty.name.clone());
    }
    facts.push(vehicles(entry, cx));
    if duty.mass > 0.0 {
        facts.push(format::tonnes(duty.mass, language));
    }
    if let Some(distance) = duty.distance.filter(|distance| *distance >= 1.0) {
        facts.push(format::kilometres(distance.into(), language));
    }
    facts.join(" · ")
}

/// A line on a board of departures: when, from where to where, and below it the number and the train.
pub fn departure(entry: &Entry, chosen: bool, cx: &App) -> Div {
    let p = palette(cx);
    let below = [entry.number.clone(), Some(vehicles(entry, cx))];
    let below: Vec<String> = below
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    line(entry.time(), &entry.title, &below.join(" · "), chosen, p.ink, cx)
}

/// A line of a board with anything in it.
pub fn line(time: Option<String>, title: &str, below: &str, chosen: bool, colour: u32, cx: &App) -> Div {
    let p = palette(cx);
    div()
        .flex()
        .items_center()
        .gap(u(12.0))
        .h(u(52.0))
        .px(u(12.0))
        .child(
            div()
                .flex_none()
                .w(u(42.0))
                .data()
                .strong()
                .text_color(ink(p.ink))
                .child(silent(time.unwrap_or_default())),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .control()
                        .when(chosen, |this| this.strong())
                        .text_color(ink(colour))
                        .truncate()
                        .child(silent(title.to_owned())),
                )
                .when(!below.is_empty(), |this| {
                    this.child(
                        div()
                            .data()
                            .text_color(ink(p.soft))
                            .truncate()
                            .child(silent(below.to_owned())),
                    )
                }),
        )
}
