// SPDX-License-Identifier: MPL-2.0
//! What a scenery lays along curves ([`swept`]) on the card: bridges, buildings, platforms, walls. It is made once on another thread, and kept in
//! squares, each as fine as it is near. The original draws all of it in full from any distance.

use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_render::{ModelId, PreparedModel, Resources, SectionId};
use rsz_text::Diagnostics;
use rsz_track::catenary::Detail;

use crate::content::Content;
use crate::stage::book::Book;
use crate::stage::line::swept::{Cover, Covers, Swept, covers_of, swept};

/// So much farther away a square keeps the detail it has.
const SLACK: f64 = 1.15;

/// A square of the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Square(i32, i32);

impl Square {
    /// The side, metres.
    pub const SIDE: f64 = 120.0;

    /// That a place is in.
    pub fn of(place: DVec3) -> Self {
        let number = |at: f64| (at / Self::SIDE).floor() as i32;
        Self(number(place.x), number(place.z))
    }
}

/// How far each detail goes, metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reach {
    /// All of it.
    pub near: f64,
    /// Without what is smaller than some centimetres.
    pub middle: f64,
    /// Without what is smaller than a quarter of a metre.
    pub far: f64,
}

impl Reach {
    /// For a level of quality, and the distance tracks are seen from.
    pub fn of(quality: rsz_render::Quality, factor: f64, tracks: f64) -> Self {
        let (near, middle) = match quality {
            // where the larger grain is a pixel, nobody sees the smaller one
            rsz_render::Quality::Low => (0.0, 100.0),
            rsz_render::Quality::Medium => (50.0, 200.0),
            rsz_render::Quality::High => (100.0, 400.0),
            rsz_render::Quality::Ultra => (250.0, 900.0),
        };
        Self {
            near: near * factor,
            middle: middle * factor,
            far: tracks,
        }
    }

    fn detail(&self, away: f64, now: Option<Detail>) -> Option<Detail> {
        let limits = [
            (Detail::Near, self.near),
            (Detail::Middle, self.middle),
            (Detail::Far, self.far),
        ];
        let is_within = |(detail, limit): &(Detail, f64)| {
            let keeps = now.is_some_and(|now| now <= *detail);
            away < limit * if keeps { SLACK } else { 1.0 }
        };
        limits.into_iter().find(is_within).map(|(detail, _)| detail)
    }
}

/// What was made of a scenery.
pub struct Made {
    squares: Vec<Arc<Swept>>,
    covers: Vec<Cover>,
}

/// Makes it, on any thread. Nothing for a scenery which has none.
pub fn make(content: &Content) -> Option<Made> {
    let raise_cant = rsz_track::Settings::default().raise_cant;
    let start = std::time::Instant::now();
    let faults = Diagnostics::default();
    let squares = swept(&content.files, &content.entries, raise_cant, &faults);
    for fault in faults.take() {
        tracing::warn!(at = %format!("{}:{}", fault.at.file, fault.at.line), "{}", fault.message);
    }
    if squares.is_empty() {
        return None;
    }
    let covers = covers_of(squares.values().flat_map(Swept::looks), &content.materials);
    tracing::info!(
        squares = squares.len(),
        seconds = start.elapsed().as_secs_f64(),
        "what lies along curves is made"
    );
    Some(Made {
        squares: squares.into_values().map(Arc::new).collect(),
        covers,
    })
}

struct Place {
    what: Arc<Swept>,
    centre: DVec3,
    radius: f64,
    shown: Option<(Detail, Option<(ModelId, SectionId)>)>,
    asked: Option<(Detail, u32)>,
}

/// The squares.
#[derive(Default)]
pub struct Laid {
    /// It was asked for.
    begun: bool,
    places: Vec<Place>,
    covers: Option<Arc<Covers>>,
    version: u32,
}

/// What a job needs to make a square.
pub struct Order {
    what: Arc<Swept>,
    covers: Arc<Covers>,
}

impl Order {
    /// Makes the square.
    pub fn make(&self, detail: Detail) -> PreparedModel {
        self.what.model(&self.covers, detail)
    }
}

impl Laid {
    /// Whether it has to be made now: once, as soon as the player wants to see it.
    pub fn begin(&mut self, reach: Option<Reach>) -> bool {
        reach.is_some() && !std::mem::replace(&mut self.begun, true)
    }

    /// It was made.
    pub fn take(
        &mut self,
        made: Made,
        book: &mut Book,
        resources: &mut Resources,
        grey: rsz_render::MaterialId,
    ) {
        self.covers = Some(Arc::new(Covers::new(&made.covers, book, resources, grey)));
        let place = |what: Arc<Swept>| {
            let (low, high) = what.bounds()?;
            Some(Place {
                centre: (low + high) * 0.5,
                radius: low.distance(high) * 0.5,
                what,
                shown: None,
                asked: None,
            })
        };
        self.places = made.squares.into_iter().filter_map(place).collect();
    }

    /// What is to be made with the camera at a place: the square, its detail, a number to bring back and how far away it is. What is too
    /// far, or not wanted, goes to `drop`.
    pub fn plan(
        &mut self,
        reach: Option<Reach>,
        eye: DVec3,
        drop: &mut Vec<(ModelId, SectionId)>,
    ) -> Vec<(usize, Detail, u32, f32)> {
        let mut build = Vec::new();
        for (number, place) in self.places.iter_mut().enumerate() {
            let away = (place.centre.distance(eye) - place.radius).max(0.0);
            let now =
                (place.asked.map(|(detail, _)| detail)).or(place.shown.as_ref().map(|(detail, _)| *detail));
            match reach.and_then(|reach| reach.detail(away, now)) {
                None => {
                    place.asked = None;
                    drop.extend(place.shown.take().and_then(|(_, there)| there));
                }
                Some(detail) if now != Some(detail) => {
                    self.version += 1;
                    place.asked = Some((detail, self.version));
                    build.push((number, detail, self.version, away as f32));
                }
                Some(_) => {}
            }
        }
        build
    }

    /// The square is to be made again: the card threw its triangles out.
    pub fn again(&mut self, number: usize) -> Option<(Detail, u32)> {
        let place = self.places.get_mut(number)?;
        let detail =
            (place.asked.map(|(detail, _)| detail)).or(place.shown.as_ref().map(|(detail, _)| *detail))?;
        self.version += 1;
        place.asked = Some((detail, self.version));
        place.asked
    }

    /// What a job makes of a square.
    pub fn order(&self, number: usize) -> Option<Order> {
        Some(Order {
            what: Arc::clone(&self.places.get(number)?.what),
            covers: Arc::clone(self.covers.as_ref()?),
        })
    }

    /// The place a square is counted from.
    pub fn origin(&self, number: usize) -> DVec3 {
        self.places
            .get(number)
            .map_or(DVec3::ZERO, |place| place.what.origin)
    }

    /// Whether an answer is still wanted.
    pub fn wants(&self, number: usize, version: u32) -> bool {
        let asked = self.places.get(number).and_then(|place| place.asked);
        asked.is_some_and(|(_, asked)| asked == version)
    }

    /// A square is on the card now, or nothing is left of it at its detail. Returns what was there before.
    pub fn put(
        &mut self,
        number: usize,
        detail: Detail,
        there: Option<(ModelId, SectionId)>,
    ) -> Option<(ModelId, SectionId)> {
        let place = self.places.get_mut(number)?;
        place.asked = None;
        place.shown.replace((detail, there))?.1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_gets_finer_near_by_and_goes_far_away() {
        let reach = Reach {
            near: 100.0,
            middle: 400.0,
            far: 3000.0,
        };
        let mut laid = Laid {
            places: vec![Place {
                what: Arc::default(),
                centre: DVec3::ZERO,
                radius: 50.0,
                shown: None,
                asked: None,
            }],
            ..Laid::default()
        };
        assert!(!laid.begin(None), "nobody wants it");
        assert!(laid.begin(Some(reach)) && !laid.begin(Some(reach)));
        let mut drop = Vec::new();
        let mut at = |laid: &mut Laid, x: f64| {
            let build = laid.plan(Some(reach), DVec3::new(x, 0.0, 0.0), &mut drop);
            build.first().map(|(_, detail, version, _)| (*detail, *version))
        };
        assert_eq!(at(&mut laid, 4000.0), None);
        let (detail, version) = at(&mut laid, 1000.0).expect("it is seen");
        assert_eq!(detail, Detail::Far);
        assert!(laid.wants(0, version) && !laid.wants(0, version + 1));
        assert_eq!(at(&mut laid, 900.0), None, "it is on its way");
        laid.put(0, detail, None);
        let near = at(&mut laid, 149.0).expect("a finer one");
        assert_eq!(near.0, Detail::Near);
        laid.put(0, near.0, None);
        assert_eq!(at(&mut laid, 160.0), None, "a little farther away it stays");
        assert_eq!(at(&mut laid, 170.0).map(|one| one.0), Some(Detail::Middle));
        // switched off, whatever there is goes, and an answer which comes late isn't wanted
        let late = laid.again(0).expect("it is wanted").1;
        assert!(laid.plan(None, DVec3::ZERO, &mut drop).is_empty());
        assert!(!laid.wants(0, late));
    }

    #[test]
    fn each_level_shows_no_less_than_the_one_below() {
        use rsz_render::Quality::{High, Low, Medium, Ultra};
        let all = [Low, Medium, High, Ultra].map(|quality| Reach::of(quality, 1.0, 1000.0));
        for two in all.windows(2) {
            assert!(two[0].near < two[1].near && two[0].middle < two[1].middle);
        }
        assert_eq!(all[0].detail(0.0, None), Some(Detail::Middle));
    }
}
