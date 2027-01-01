// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_dust.cpp (rail heights of the parts of the lines)
//! Dust and snow on the overhead lines made by types: how high each corner is over the rails of its pole, and how much lies there in a
//! frame. The card works the rest out (`rsz_render::dust`).

use rsz_core::glam::{DVec2, DVec3};
use rsz_render::dust::{LineDust, NO_RAILS};
use rsz_track::catenary::dust::Dust;
use rsz_track::catenary::solid::Shape;
use rsz_weather::Season;

use crate::content::structures::TypedLine;
use crate::stage::line::built::Item;

/// A corner so near the foot of a leg in plan is of this leg and not of the beam, metres.
const LEG: f64 = 1.0;
/// What hangs so near the end of a span takes the dust of the pole there, metres.
const END: f64 = 3.0;

/// What the card needs for a season.
pub fn of_frame(dust: &Dust, season: Season) -> LineDust {
    // the renderer adds where the camera is
    let frame = dust.frame(DVec3::ZERO, season == Season::Winter);
    LineDust {
        colour: frame.colour,
        params: frame.params,
        params2: frame.params2,
        profile: frame.profile,
        snow_colour: frame.snow_colour,
        snow_params: frame.snow_params,
        snow_params2: frame.snow_params2,
    }
}

/// How high the rails are for the corners of a thing.
enum Rails {
    /// The same for all of it.
    One(Option<f64>),
    /// For what is so near one of two places in plan, and for the rest.
    Two([(DVec2, Option<f64>); 2], f64, Option<f64>),
}

impl Rails {
    fn of(line: &TypedLine, item: Item) -> Self {
        let rails = line.rails();
        let one = |all: &[Option<f64>], index: usize| Self::One(all.get(index).copied().flatten());
        match item {
            Item::Pole(index) => one(&rails.poles, index),
            Item::Suspension(index) => one(&rails.brackets, index),
            Item::Anchor(index) => one(&rails.anchors, index),
            Item::Gantry(index) => {
                let [first, second, beam] = rails.gantries[index];
                let [a, b] = line.catenary.gantries[index].1.points.map(flat);
                Self::Two([(a, first.or(beam)), (b, second.or(beam))], LEG, beam)
            }
            Item::Span(index) => {
                let [first, second] = rails.spans[index];
                let [a, b] = line.catenary.spans[index].traction.contact.map(flat);
                Self::Two([(a, first), (b, second)], END, None)
            }
            _ => Self::One(None),
        }
    }

    fn at(&self, corner: DVec3) -> Option<f64> {
        match self {
            Self::One(rail) => *rail,
            Self::Two(ends, near, rest) => {
                let away = |place: DVec2| place.distance(flat(corner));
                let [one, other] = ends;
                let (place, rail) = if away(one.0) <= away(other.0) { one } else { other };
                if away(*place) <= *near { *rail } else { *rest }
            }
        }
    }
}

fn flat(point: DVec3) -> DVec2 {
    DVec2::new(point.x, point.z)
}

/// How high the rails are for a part of a thing which is a model of its own.
pub(super) fn rail_at(line: Option<&TypedLine>, item: Item, at: DVec3) -> Option<f64> {
    Rails::of(line?, item).at(at)
}

/// Writes into the place of `u` how high each corner of a thing is over its rails.
pub(super) fn write_heights(line: Option<&TypedLine>, item: Item, origin: DVec3, shapes: &mut [Shape]) {
    if shapes.is_empty() {
        return;
    }
    let rails = line.map_or(Rails::One(None), |line| Rails::of(line, item));
    for vertex in shapes.iter_mut().flat_map(|shape| &mut shape.vertices) {
        let corner = origin + vertex.position.as_dvec3();
        vertex.uv.x = rails.at(corner).map_or(NO_RAILS, |rail| (corner.y - rail) as f32);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_legs_of_a_portal_have_their_own_rails_and_the_beam_those_of_the_pole_beside() {
        let ends = [(DVec2::ZERO, Some(10.0)), (DVec2::new(12.0, 0.0), Some(11.0))];
        let portal = Rails::Two(ends, LEG, Some(10.5));
        assert_eq!(portal.at(DVec3::new(0.3, 14.0, 0.2)), Some(10.0));
        assert_eq!(portal.at(DVec3::new(11.8, 14.0, 0.2)), Some(11.0));
        assert_eq!(portal.at(DVec3::new(6.0, 17.0, 0.0)), Some(10.5));
        let span = Rails::Two(ends, END, None);
        assert_eq!(span.at(DVec3::new(9.5, 16.0, 0.0)), Some(11.0));
        assert_eq!(
            span.at(DVec3::new(6.0, 16.0, 0.0)),
            None,
            "the middle of a span is clean"
        );
    }
}
