// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/aiwire.cpp, vehicle/dynamic/vehicletable.cpp, scene/scene.cpp
//! What a pantograph at a given place touches.

use std::ops::RangeInclusive;

use rsz_core::WireId;
use rsz_core::glam::DVec3;

use crate::wire::{Wire, Wires};

/// How far around a pantograph the wire is looked for, metres. A wire on the slide of one tilted by the cant is less than that to
/// the side.
const REACH: f64 = 10.0;
/// How far under the slide a wire may be without breaking the pantograph, metres.
const PUSH: f64 = 0.15;
/// How much higher a wire on the very end of a horn seems, metres.
const HORN: f64 = 0.15;
/// How many spans are gone along from the one the pantograph had.
const SPANS: usize = 30;
/// Of the flags of damage: a broken wire.
const BROKEN: i32 = 128;

/// A pantograph, as the wire meets it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slide {
    /// Its base, in the world.
    pub base: DVec3,
    /// The axes of the vehicle, unit vectors.
    pub front: DVec3,
    /// The axes of the vehicle, unit vectors.
    pub up: DVec3,
    /// The axes of the vehicle, unit vectors.
    pub left: DVec3,
    /// Half the width of the working part of the slide, metres.
    pub half_width: f64,
    /// The width of a horn, metres.
    pub horn: f64,
    /// The height of the slide over the base now, metres.
    pub height: f64,
}

/// Where a wire crosses the plane a pantograph moves in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    /// The place along the span, from 0 to 1.
    pub parameter: f64,
    /// The place against the base of the pantograph.
    pub offset: DVec3,
    /// The height over the base. Negative for a wire below it.
    pub vertical: f64,
    /// How far to the side of the working part of the slide. The wire is on the slide when it isn't positive.
    pub horizontal: f64,
}

/// What a pantograph has found.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Touch {
    /// The wire it is under, and the height of that one over its base, metres.
    pub wire: Option<(WireId, f64)>,
    /// A wire came in under the slide and broke the pantograph.
    pub broken: bool,
}

/// No wind: the wires hang where they are.
pub fn still(_wire: &Wire, _parameter: f64) -> DVec3 {
    DVec3::ZERO
}

impl Slide {
    /// Where a span meets the plane of the pantograph, if it does between its ends.
    pub fn meet(&self, wire: &Wire) -> Option<Contact> {
        let ahead = wire.along.dot(self.front);
        let parameter = -(wire.ends[0].dot(self.front) - self.base.dot(self.front))
            / (if ahead != 0.0 { ahead } else { 0.001 });
        if !(-0.001..=1.001).contains(&parameter) {
            return None;
        }
        Some(self.contact(parameter, wire.ends[0] + parameter * wire.along - self.base))
    }

    fn contact(&self, parameter: f64, offset: DVec3) -> Contact {
        Contact {
            parameter,
            offset,
            vertical: offset.dot(self.up),
            horizontal: offset.dot(self.left).abs() - self.half_width,
        }
    }

    /// The contact with the wire blown aside.
    pub fn moved(&self, contact: Contact, shift: DVec3) -> Contact {
        if shift == DVec3::ZERO {
            return contact;
        }
        self.contact(contact.parameter, contact.offset + shift)
    }
}

impl Contact {
    /// Whether the wire is on the slide, at one of these heights over the base.
    pub fn is_within(&self, heights: &RangeInclusive<f64>) -> bool {
        self.horizontal <= 0.0 && heights.contains(&self.vertical)
    }
}

impl Wires {
    /// The wire a raised pantograph is under: the one it had, or a neighbour of that one, and otherwise the lowest around.
    ///
    /// With `breaks` a wire more than 15 cm below the slide breaks the pantograph (`enabletraction` of the original).
    /// `sway` tells how far the wind has blown a wire at a place along it; [`still`] for none.
    pub fn touch(
        &self,
        slide: &Slide,
        held: Option<WireId>,
        breaks: bool,
        sway: &dyn Fn(&Wire, f64) -> DVec3,
    ) -> Touch {
        let followed = held.and_then(|wire| self.follow(slide, wire, sway));
        if followed.is_some() {
            return Touch {
                wire: followed,
                broken: false,
            };
        }
        let mut best: Option<(WireId, f64)> = None;
        for index in self.near.near(slide.base, REACH) {
            let wire = &self.wires[index as usize];
            let Some(contact) = slide.meet(wire) else { continue };
            let contact = slide.moved(contact, sway(wire, contact.parameter));
            let (vertical, aside) = (contact.vertical, contact.horizontal);
            // not a wire below, as that of a line under a bridge
            if vertical.is_nan() || vertical < 0.0 {
                continue;
            }
            if breaks && vertical < slide.height - PUSH {
                if aside <= 0.0 {
                    // the original goes on looking, for nothing: a broken one is down
                    return Touch {
                        wire: None,
                        broken: true,
                    };
                }
                continue;
            }
            // on a horn the wire seems a little higher
            let height = if aside <= 0.0 {
                vertical
            } else if aside < slide.horn {
                vertical + HORN * aside / slide.horn
            } else {
                continue;
            };
            if best.is_none_or(|(_, lowest)| height < lowest) {
                best = Some((WireId(index), height));
            }
        }
        Touch {
            wire: best,
            broken: false,
        }
    }

    /// Goes from the wire a pantograph had along its neighbours to the one over it now. None where the others around have to be
    /// looked at.
    fn follow(
        &self,
        slide: &Slide,
        held: WireId,
        sway: &dyn Fn(&Wire, f64) -> DVec3,
    ) -> Option<(WireId, f64)> {
        let mut id = held;
        for _ in 0..SPANS {
            let wire = self.wire(id)?;
            if wire.is_uncertain() {
                return None;
            }
            let parameter = -(wire.ends[0].dot(slide.front) - slide.base.dot(slide.front))
                / wire.along.dot(slide.front);
            let end = if parameter < -0.001 {
                0
            } else if parameter > 1.001 {
                1
            } else {
                let point = wire.ends[0] + parameter * wire.along + sway(wire, parameter);
                let contact = slide.contact(parameter, point - slide.base);
                return (contact.horizontal <= 0.0).then_some((id, contact.vertical));
            };
            id = wire.links[end]?.0;
        }
        // so far along: the original keeps the wire it got to, with the height of the old one, and goes on in the next step
        None
    }

    /// Whether there is a wire, not a broken one, which a pantograph on a level track at a point could reach: over a slide of a
    /// half width, at one of these heights over the point. For a driver who has to stop under the wire.
    pub fn is_covered(
        &self,
        point: DVec3,
        front: DVec3,
        half_width: f64,
        heights: RangeInclusive<f64>,
        sway: &dyn Fn(&Wire, f64) -> DVec3,
    ) -> bool {
        let left = DVec3::Y.cross(front);
        let length = left.length();
        if length.is_nan() || length <= 0.0 {
            return false;
        }
        let slide = Slide {
            base: point,
            front,
            up: DVec3::Y,
            left: left / length,
            half_width,
            horn: 0.0,
            height: 0.0,
        };
        self.near.near(point, REACH).into_iter().any(|index| {
            let wire = &self.wires[index as usize];
            if wire.damage & BROKEN != 0 {
                return false;
            }
            slide.meet(wire).is_some_and(|contact| {
                let sway = sway(wire, contact.parameter);
                slide.moved(contact, sway).is_within(&heights)
            })
        })
    }
}

#[cfg(test)]
#[path = "pantograph_tests.rs"]
mod tests;
