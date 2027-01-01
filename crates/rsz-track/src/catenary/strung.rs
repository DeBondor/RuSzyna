// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! Makes the spans of the chains.

use rsz_core::glam::DVec3;
use rsz_scenery::{Name, Node, SpanEnd, Traction, WireMaterial};
use rsz_text::{Diagnostics, Location, Severity};

use super::entry::Chain;
use super::scene::{Catenary, Place, Span, Strung};
use super::span::plan;
use crate::num::clamp;

/// Half the length of a section insulator in the contact wires and in the messenger, metres: for one wire of resin, of ceramic.
const RESIN: [f64; 2] = [1.453, 0.4742];
const CERAMIC: [f64; 2] = [0.5, 0.55];
/// The insulators of an insulated overlap: half their length, and how far from the pole they are.
const OVERLAP: [f64; 2] = [0.4742, 2.0];
/// The resistance of a wire whose type isn't known, ohms for a kilometre, instead of the 0.01 sceneries have.
const USUAL_RESISTANCE: f64 = 0.075;

impl Catenary {
    /// The part of its tension a span has where the weights of the nearer anchor are not all there.
    pub(super) fn tension_share(&self, chain: &Strung, span: usize) -> Option<f64> {
        let points = chain.entry.points();
        let mut along = vec![0.0];
        for point in 1..points {
            let [a, b] = [point - 1, point].map(|point| self.place(chain, point));
            along.push(along[point - 1] + plan(a?.contact, b?.contact));
        }
        let middle = 0.5 * (along[span] + along[span + 1]);
        let fast = chain.entry.point_of(&chain.entry.middle);
        let mut best = (f64::MAX, 1.0);
        for end in 0..2 {
            // held fast in the middle, a side has the tension of its own anchor
            if fast.is_some_and(|fast| if end == 0 { span >= fast } else { span < fast }) {
                continue;
            }
            let Some(anchor) = self.anchor(chain.file, &chain.entry.anchors[end]) else {
                continue;
            };
            let Some(device) = anchor.device.filter(|device| !device.tension.grounded) else {
                continue;
            };
            let reach = if end == 0 {
                middle
            } else {
                along[points - 1] - middle
            };
            if reach <= anchor.entry.distance && reach < best.0 {
                best = (reach, device.tension.share);
            }
        }
        ((best.1 - 1.0).abs() >= 1e-3 && best.1 > 0.0).then_some(best.1)
    }

    /// Makes the spans of all chains.
    pub(super) fn string(&mut self, diagnostics: &Diagnostics) {
        for index in 0..self.chains.len() {
            let chain = &self.chains[index];
            let count = chain.entry.points().saturating_sub(1);
            if chain.entry.is_too_short() {
                continue;
            }
            // most lines have all their weights, and to look for those which don't costs a walk along the chain for each span
            let weighed = chain.entry.anchors.iter().any(|name| {
                let device = self.anchor(chain.file, name).and_then(|anchor| anchor.device);
                device.is_some_and(|device| device.tension.share < 1.0)
            });
            let places: Vec<_> = (0..=count).map(|point| self.place(chain, point)).collect();
            let spans: Vec<Option<Traction>> = (0..count)
                .map(|span| {
                    let ends = [places[span]?, places[span + 1]?];
                    let share = if weighed {
                        self.tension_share(chain, span)
                    } else {
                        None
                    };
                    Some(self.traction(chain, span, ends, share))
                })
                .collect();
            if spans.iter().any(Option::is_none) {
                let message = format!(
                    "chain \"{}\": a suspension or an anchor of it has no place; its spans there are left out",
                    chain.entry.head.name
                );
                let at = Location::new(self.files[chain.file].as_str(), 0);
                diagnostics.report(Severity::Error, at, message);
            }
            let numbers = spans.into_iter().enumerate().map(|(number, traction)| {
                self.spans.push(Span {
                    chain: index,
                    number,
                    traction: traction?,
                    wire: None,
                    beside: None,
                });
                Some(self.spans.len() - 1)
            });
            let numbers = numbers.collect();
            self.chains[index].spans = numbers;
        }
    }

    /// A span as a node of the scenery says it.
    pub(super) fn traction(
        &self,
        chain: &Strung,
        span: usize,
        ends: [Place; 2],
        share: Option<f64>,
    ) -> Traction {
        let entry = &chain.entry;
        let line = self.line_type(entry);
        // to the millimetre, as the original writes it
        let round = |at: DVec3| (at * 1000.0).round() / 1000.0;
        let contact = ends.map(|end| round(end.contact));
        let messenger = ends.map(|end| round(end.rope));
        let anchored = ends[0].anchored || ends[1].anchored;
        // the nearest insulator before the span, whatever the order of the entries; one which names no source goes back to that of the
        // chain (MaSzyna since #1365)
        let before = (entry.insulators.iter())
            .filter_map(|insulator| Some((entry.point_of(&insulator.after)?, insulator)))
            .filter(|(point, _)| *point < span)
            .max_by_key(|(point, _)| *point);
        let power = match before {
            Some((_, insulator)) if !insulator.power.is_empty() => &insulator.power,
            _ => &entry.power,
        };
        let resistance = match (entry.resistivity as f32) == 0.01 {
            true => USUAL_RESISTANCE,
            false => entry.resistivity,
        };
        let raised: f64 = (0..2).map(|end| messenger[end].y - contact[end].y).sum();
        let mut traction = Traction {
            node: Node {
                range_max: entry.head.range_max,
                range_min: entry.head.range_min,
                name: Some(self.span_name(entry, span)),
            },
            supply: power.as_str().into(),
            nominal_voltage: entry.voltage,
            max_current: entry.current,
            resistivity: resistance * 0.001,
            material: match entry.material.as_str() {
                "none" => WireMaterial::None,
                "al" => WireMaterial::Aluminium,
                _ => WireMaterial::Copper,
            },
            wire_thickness: entry.thickness as f32,
            damage: entry.state,
            contact,
            messenger,
            sag: raised * 0.5 - entry.hangers[0],
            wires: entry.hangers[2] as i32,
            wire_offset: entry.hangers[3] as f32,
            visible: true,
            line_type: (!entry.kind.is_empty()).then(|| entry.kind.as_str().into()),
            ..Traction::default()
        };
        if !anchored && entry.hangers[1] > 0.0 {
            let length = contact[0].distance(contact[1]);
            traction.sections = clamp(length / entry.hangers[1], 0.0, 100_000.0) as u32;
        }
        if let Some((line, share)) = line.zip(share) {
            // daN, whole ones
            let tension = |newtons: f64| (0.1 * newtons * share).round();
            traction.tension = [tension(line.messenger_tension), tension(line.contact_tension)];
        }
        for (end, to) in traction.ends.iter_mut().enumerate() {
            let name = entry.suspension_at(span + end);
            let held = name.and_then(|name| self.suspension(chain.file, name));
            let second = ends[end].anchored.then(|| {
                let name = &entry.anchors[usize::from(span + end > 0)];
                self.anchor(chain.file, name)?.device?.ends.second
            });
            *to = SpanEnd {
                second_messenger: second.flatten().map(round),
                spread: name
                    .filter(|name| line.is_some_and(|line| line.contacts > 1) && !entry.is_second_net(name))
                    .and_then(|name| self.suspension_index(chain.file, name))
                    .map_or(0.0, |index| self.held_apart(index)),
                no_stitch: held.is_some_and(|held| held.entry.no_stitch),
            };
        }
        traction.pull = self.divided(chain, span).map(|(_, _, from, full)| [from, full]);
        let gaps = self.gaps(chain, span, contact);
        [traction.contact_gap, traction.messenger_gap] = gaps.map_or([None; 2], |gaps| gaps.map(Some));
        traction
    }

    pub(super) fn span_name(&self, chain: &Chain, span: usize) -> Name {
        if chain.head.name.is_empty() {
            return "none".into();
        }
        format!("{}_{}", chain.head.name, span + 1).to_lowercase().into()
    }

    /// The gaps of the contact wires and of the messenger of a span with a section insulator, or with the insulators of an
    /// insulated overlap, metres in plan from its first end.
    pub(super) fn gaps(&self, chain: &Strung, span: usize, ends: [DVec3; 2]) -> Option<[[f64; 2]; 2]> {
        let entry = &chain.entry;
        let level = plan(ends[0], ends[1]);
        let length = ends[0].distance(ends[1]).max(1e-3);
        let gap = |middle: f64, half: f64| [middle - half * level / length, middle + half * level / length];
        let insulator = entry
            .insulators
            .iter()
            .find(|item| entry.point_of(&item.after) == Some(span));
        if let Some(insulator) = insulator {
            let half = if insulator.ceramic { CERAMIC } else { RESIN };
            let margin = half[0].max(half[1]) / length;
            let t = insulator.at.map_or(0.5, |at| {
                clamp(at / length, margin.min(0.5), (1.0 - margin).max(0.5))
            });
            return Some(half.map(|half| gap(t * level, half)));
        }
        let count = entry.points();
        for (end, isolation) in entry.isolated.iter().enumerate() {
            let last = if end == 0 { 0 } else { count.saturating_sub(2) };
            let Some(isolation) = isolation.filter(|item| !item.hidden) else {
                continue;
            };
            if entry.anchors[end].is_empty() || count < 2 || span != last {
                continue;
            }
            let from = isolation.at.unwrap_or(OVERLAP[1]);
            let t = clamp(
                from / length,
                (0.5 / length).min(0.5),
                (1.0 - 0.5 / length).max(0.5),
            );
            let middle = if end == 0 { 1.0 - t } else { t } * level;
            return Some([gap(middle, OVERLAP[0]); 2]);
        }
        None
    }
}
