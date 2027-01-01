// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/scene.cpp
//! Nodes placed outside the region of the original, which leaves them out (MaSzyna #1193).

use rsz_core::glam::DVec3;

use crate::input::{Input, shown};
use crate::scene::{Item, Node};
use crate::track::Track;

/// Half the side of the region, metres.
const HALF: f64 = 250_000.0;
/// So many are told of, no more.
const LIMIT: u32 = 50;

/// Tells of the nodes placed where no train comes, the first of them one by one.
#[derive(Debug, Default)]
pub(super) struct LostNodes {
    told: u32,
}

fn is_inside(place: DVec3) -> bool {
    place.x > -HALF && place.x < HALF && place.z > -HALF && place.z < HALF
}

/// The middle of its ends and of the point half way along its first path.
fn middle_of(track: &Track) -> Option<DVec3> {
    let path = track.paths.first()?;
    let first = path.pieces.first().unwrap_or(&path.whole);
    let last = path.pieces.last().unwrap_or(&path.whole);
    let way = path.pieces.get(path.pieces.len() / 2).unwrap_or(&path.whole);
    let half =
        (way.start + (way.start + way.control1) * 3.0 + (way.end + way.control2) * 3.0 + way.end) / 8.0;
    Some((first.start + half + last.end) / 3.0)
}

impl LostNodes {
    /// Looks where the node stands. Memory cells and sounds heard everywhere do their work out there, and `rsz-events` tells of the
    /// launchers.
    pub(super) fn look_at(&mut self, item: &Item, input: &Input<'_>) {
        if self.told >= LIMIT {
            return;
        }
        let (kind, node, place): (_, &Node, _) = match item {
            Item::Track(track) => match middle_of(track) {
                Some(place) => ("track", &track.node, place),
                None => return,
            },
            Item::Traction(wire) => ("wire", &wire.node, (wire.contact[0] + wire.contact[1]) * 0.5),
            // one of terrain is a part of the ground
            Item::Model(model) if model.node.range_min >= 0.0 => ("model", &model.node, model.position),
            Item::Sound(sound) if sound.node.range_max > 0.0 => ("sound", &sound.node, sound.position),
            _ => return,
        };
        if is_inside(place) {
            return;
        }
        self.told += 1;
        let name = node.name.as_ref().map(|name| format!(" \"{}\"", shown(name)));
        input.warning(format!(
            "a {kind}{} stands outside the region, more than 250 km from the zero of the scenery ({} {} {})",
            name.unwrap_or_default(),
            place.x,
            place.y,
            place.z
        ));
        if self.told == LIMIT {
            input.warning(format!(
                "{LIMIT} nodes stand outside the region, further ones aren't listed"
            ));
        }
    }
}
