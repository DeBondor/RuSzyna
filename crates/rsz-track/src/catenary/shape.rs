// SPDX-License-Identifier: MPL-2.0
//! The shape of the wire a pantograph follows: how much lower or higher it is than the straight line between its supports, by the
//! temperature, the ice on it, and the pantograph which lifts it.
//!
//! The original has the contact wire straight between the supports at any time. What is here goes on from its formula for a line
//! with a part of its weights: the droppers hold the contact wires under the messenger, so what the line hangs lower is carried by
//! the tension of both. A line whose anchors have weights keeps its tension at any temperature; one between two fixed anchors gets
//! tighter in the cold and slacker in the heat.

use std::collections::HashMap;
use std::f64::consts::PI;

use rsz_core::glam::DVec3;
use rsz_scenery::Name;

use super::cable::GRAVITY;
use super::powerline::state_root;
use super::scene::{Catenary, Strung};
use super::span::plan;
use super::tension::{ALUMINIUM, COPPER, SET_AT};
use super::types::{LineType, WireData};
use crate::wire::Wire;

/// The least part of its tension a wire is left with, so that nothing hangs to the ground.
const LEAST: f64 = 0.1;

/// What acts on the wires.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Weather {
    /// Degrees.
    pub temperature: f64,
    /// The thickness of the ice around each wire, metres.
    pub ice: f64,
    /// The density of that ice, kg/m^3: 900 for glaze, 300 and less for rime.
    pub ice_density: f64,
}

impl Default for Weather {
    fn default() -> Self {
        Self {
            temperature: SET_AT,
            ice: 0.0,
            ice_density: 900.0,
        }
    }
}

impl Weather {
    /// The weight of the ice on a wire, newtons for a metre.
    fn weight(&self, diameter: f64) -> f64 {
        let ice = self.ice.clamp(0.0, 0.2);
        self.ice_density.clamp(0.0, 1000.0) * PI * ice * (diameter + ice) * GRAVITY
    }
}

/// What the wires of a span hang by.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Slack {
    length: f64,
    /// The tension of the messengers and of the contact wires, newtons.
    tension: [f64; 2],
    /// How much lower the middle of the span is than the straight line, metres.
    drop: f64,
    /// Without droppers only the contact wire itself carries what lifts it.
    free: bool,
}

/// The shape of all the wires in a weather.
#[derive(Clone, Debug, Default)]
pub struct WireShape {
    spans: Vec<Slack>,
    names: HashMap<Name, usize>,
}

/// The tension of a wire held fast at both ends, newtons: `then` at the temperature it was set at with a weight, now with another
/// weight, newtons for a metre, and `warmer` by so many degrees.
fn fixed_tension(
    wire: &WireData,
    count: usize,
    then: f64,
    weights: [f64; 2],
    span: f64,
    warmer: f64,
    alpha: f64,
) -> f64 {
    let stiffness = wire.area * wire.modulus * count as f64;
    if stiffness <= 0.0 || then <= 0.0 {
        return then;
    }
    let part = |weight: f64| stiffness * (weight * span) * (weight * span) / 24.0;
    let level = then - part(weights[0]) / (then * then) - stiffness * alpha * warmer;
    state_root(level, part(weights[1])).max(LEAST * then)
}

impl WireShape {
    /// Of the lines in a weather.
    pub fn new(line: &Catenary, weather: &Weather) -> Self {
        let mut shape = Self {
            spans: vec![Slack::default(); line.spans.len()],
            names: HashMap::new(),
        };
        for chain in &line.chains {
            let Some(kind) = line.line_type(&chain.entry) else {
                continue;
            };
            let tensions = line.tensions(chain, kind, weather);
            for index in chain.spans.iter().flatten() {
                let span = &line.spans[*index];
                shape.spans[*index] = slack(kind, tensions, &span.traction, weather);
                if let Some(name) = &span.traction.node.name {
                    shape.names.insert(name.clone(), *index);
                }
            }
        }
        shape
    }

    /// How much lower than the straight line a span is at a place along it, 0 to 1, metres.
    pub fn drop(&self, span: usize, along: f64) -> f64 {
        let along = along.clamp(0.0, 1.0);
        self.spans
            .get(span)
            .map_or(0.0, |slack| slack.drop * 4.0 * along * (1.0 - along))
    }

    /// How much a pantograph lifts the wire where it presses with so many newtons, metres. At the supports it doesn't.
    pub fn lift(&self, span: usize, along: f64, force: f64) -> f64 {
        let along = along.clamp(0.0, 1.0);
        let Some(slack) = self.spans.get(span) else {
            return 0.0;
        };
        let held = if slack.free {
            slack.tension[1]
        } else {
            slack.tension.iter().sum()
        };
        if held <= 0.0 {
            return 0.0;
        }
        force * slack.length * along * (1.0 - along) / held
    }

    /// Where the wire is against the straight one at a place along it, for `sway` of [`crate::Wires::touch`]: add the wind to it.
    pub fn offset(&self, wire: &Wire, along: f64) -> DVec3 {
        let span = wire.name.as_ref().and_then(|name| self.names.get(name));
        span.map_or(DVec3::ZERO, |span| DVec3::NEG_Y * self.drop(*span, along))
    }
}

/// How the wires of a span hang with these tensions.
fn slack(line: &LineType, tension: [f64; 2], span: &rsz_scenery::Traction, weather: &Weather) -> Slack {
    let length = plan(span.contact[0], span.contact[1]);
    let ice = |wire: &WireData, count: usize| weather.weight(wire.width()) * count as f64;
    let contact = line.contact.mass * line.contacts as f64 * GRAVITY + ice(&line.contact, line.contacts);
    let free = span.sections == 0;
    let square = length * length / 8.0;
    let drop = if free {
        if tension[1] > 0.0 {
            contact * square / tension[1]
        } else {
            0.0
        }
    } else {
        // the droppers were cut for the type with all its tension: what is over that both carry
        let own = line.weight();
        let load = own + ice(&line.contact, line.contacts) + ice(&line.messenger, line.messengers);
        (load - own * tension[0] / line.messenger_tension) * square / (tension[0] + tension[1]).max(1.0)
    };
    Slack {
        length,
        tension,
        drop: drop.clamp(-1.0, 3.0),
        free,
    }
}

impl Catenary {
    /// The tension of the messengers and of the contact wires of a chain.
    fn tensions(&self, chain: &Strung, line: &LineType, weather: &Weather) -> [f64; 2] {
        let full = [line.messenger_tension, line.contact_tension];
        let devices = [0, 1].map(|end: usize| self.anchor(chain.file, &chain.entry.anchors[end])?.device);
        let is_fixed = |end: usize| devices[end].is_some_and(|device| device.tension.fixed);
        if !is_fixed(0) || !is_fixed(1) {
            let share = devices.iter().flatten().filter(|device| !device.tension.fixed);
            let share = share.map(|device| {
                if device.tension.grounded {
                    1.0
                } else {
                    device.tension.share
                }
            });
            return full.map(|tension| tension * share.clone().fold(1.0, f64::min).max(LEAST));
        }
        let lengths = chain.spans.iter().flatten().map(|span| {
            let [a, b] = self.spans[*span].traction.contact;
            plan(a, b)
        });
        let (cubes, sum) = lengths.fold((0.0, 0.0), |(cubes, sum), a| (cubes + a * a * a, sum + a));
        let ruling = if sum > 0.0 { (cubes / sum).sqrt() } else { 50.0 };
        let alpha = if chain.entry.material == "al" {
            ALUMINIUM
        } else {
            COPPER
        };
        let warmer = weather.temperature - SET_AT;
        let own = line.weight();
        let ice = weather.weight(line.contact.width()) * line.contacts as f64
            + weather.weight(line.messenger.width()) * line.messengers as f64;
        [
            fixed_tension(
                &line.messenger,
                line.messengers,
                full[0],
                [own, own + ice],
                ruling,
                warmer,
                alpha,
            ),
            // level under its droppers, so only the temperature changes it
            fixed_tension(
                &line.contact,
                line.contacts,
                full[1],
                [0.0; 2],
                ruling,
                warmer,
                alpha,
            ),
        ]
    }
}
