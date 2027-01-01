// SPDX-License-Identifier: MPL-2.0
//! What of a vehicle moves, is shown and shines, in the words of the scene.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_cab::{Cab, Movement, Whence};
use rsz_core::End;
use rsz_core::glam::Vec3;
use rsz_model::Motion;
use rsz_physics::types::LampSet;
use rsz_scenery::Name;
use rsz_sim::Simulation;
use rsz_sim::load::kind::Kind;
use rsz_sim::people::doors::physical;
use rsz_sim::view::VehicleView;
use rsz_walk::VehicleWalk;
use rsz_walk::vehicle::OpeningKind;

use super::works::{hundredths, works};
use crate::content::vehicle::VehicleKind;
use crate::world::looks::{headlight_strength, headlights};
use crate::world::scene::{Below, PartState, SceneLamp, VehicleModel};
use crate::world::works::Works;

/// Openings of two forms of a vehicle farther apart than this aren't the same one, metres.
const SAME: f64 = 1.0;

/// The names of the submodels, each kept once.
#[derive(Default)]
pub struct Names(HashMap<String, Name>);

impl Names {
    /// A name, the same one each time.
    pub fn get(&mut self, name: &str) -> Name {
        if let Some(known) = self.0.get(name) {
            return Name::clone(known);
        }
        let own = Name::from(name);
        self.0.insert(name.to_owned(), Name::clone(&own));
        own
    }
}

/// What there is to look at.
pub struct Look<'l> {
    pub simulation: &'l Simulation,
    pub seen: &'l VehicleView<'l>,
    pub kind: &'l VehicleKind,
    /// How the player walks in it, once that is known.
    pub form: Option<&'l VehicleWalk>,
    /// Its files as the simulation has them.
    pub own: Option<&'l Kind>,
    /// The cab somebody works in, and its number.
    pub cab: Option<(&'l Cab, u8)>,
    /// The player looks out of it.
    pub from_cab: bool,
}

/// A vehicle as the scene has it. The same `Arc` as before means that nothing changed.
pub struct Shape {
    pub parts: Arc<[PartState]>,
    pub doors: Arc<[f32]>,
    pub lamps: Arc<[SceneLamp]>,
    pub works: Arc<Works>,
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            parts: Arc::from([]),
            doors: Arc::from([]),
            lamps: Arc::from([]),
            works: Arc::default(),
        }
    }
}

fn keep<T: PartialEq>(old: &mut Arc<[T]>, new: Vec<T>) {
    if **old != *new {
        *old = new.into();
    }
}

impl Shape {
    /// Brings it to how the vehicle is now.
    pub fn update(&mut self, look: &Look<'_>, names: &mut Names) {
        keep(&mut self.parts, parts(look, names));
        keep(&mut self.lamps, lamps(look));
        let mut works = works(look.simulation, look.seen, look.cab.map(|(cab, _)| cab), names);
        if self.works.sections == works.sections {
            works.sections = Arc::clone(&self.works.sections);
        }
        if *self.works != works {
            self.works = Arc::new(works);
        }
        if let Some(form) = look.form {
            keep(&mut self.doors, doors(look, form));
        }
    }
}

fn parts(look: &Look<'_>, names: &mut Names) -> Vec<PartState> {
    let mut all = Vec::with_capacity(usual_count(look));
    for (part, motion) in look.seen.parts() {
        let state = PartState {
            submodel: names.get(&part.name),
            motion,
            ..PartState::default()
        };
        if part.moves_interior() {
            all.push(PartState {
                model: VehicleModel::Interior,
                ..state.clone()
            });
        }
        all.push(state);
    }
    for (clip, share) in look.seen.clips() {
        all.push(PartState {
            submodel: names.get(clip),
            clip: Some(share),
            ..PartState::default()
        });
    }
    if let Some(fire) = &look.seen.vehicle().stock.mmd.models.fire
        && let Some(glow) = look.simulation.vehicles().fire(look.seen.id())
    {
        // it may be seen by the door in the cab and through the ashpan from outside
        let level = hundredths(glow.brightness);
        let models = look.kind.models.iter().map(|(model, _)| *model);
        let models = models.filter(|model| {
            matches!(
                model,
                VehicleModel::Main | VehicleModel::Interior | VehicleModel::Cab(_)
            )
        });
        let submodel = names.get(fire);
        all.extend(models.map(|model| PartState {
            model,
            submodel: Name::clone(&submodel),
            visible: Some(level > 0.0),
            emission: Some(level),
            ..PartState::default()
        }));
    }
    for shown in look.seen.shown(look.from_cab) {
        all.push(PartState {
            model: if shown.interior {
                VehicleModel::Interior
            } else {
                VehicleModel::Main
            },
            submodel: names.get(&shown.name),
            visible: Some(shown.visible),
            ..PartState::default()
        });
    }
    if let Some((cab, place)) = look.cab {
        let own = VehicleModel::Cab(place);
        let cabs = || look.kind.models.iter().map(|(which, _)| *which);
        // one model may hold the cabs of both ends, and some have their controls in the model of the vehicle
        let model = cabs()
            .find(|which| *which == own)
            .or_else(|| cabs().find(|which| matches!(which, VehicleModel::Cab(_))));
        let parts = cab.kit().parts(cab.place());
        for pose in cab.poses() {
            let (motion, below) = movement(&pose.movement);
            let state = PartState {
                submodel: names.get(pose.submodel),
                motion,
                visible: pose.visible,
                below,
                ..PartState::default()
            };
            let models = match parts.whence(pose.submodel) {
                Some(Whence::Cab) => [Some(model.unwrap_or_default()), None],
                Some(Whence::Interior) => [Some(VehicleModel::Interior), None],
                Some(Whence::Outside) => [Some(VehicleModel::Main), None],
                None => [model, Some(VehicleModel::Main)],
            };
            all.extend(models.into_iter().flatten().map(|model| PartState {
                model,
                ..state.clone()
            }));
        }
    }
    all
}

fn usual_count(look: &Look<'_>) -> usize {
    if look.cab.is_some() { 512 } else { 96 }
}

fn movement(movement: &Movement) -> (Motion, Below) {
    let turn = |turns: f32| Motion::Rotate {
        axis: Vec3::Y,
        degrees: turns * 360.0,
    };
    match movement {
        Movement::None => (Motion::None, Below::Nothing),
        Movement::Turn(turns) => (turn(*turns), Below::Nothing),
        Movement::Slide(metres) => (Motion::Translate(Vec3::Z * *metres), Below::Nothing),
        Movement::Wiper(turns) => (turn(*turns), Below::Wiper(*turns)),
        Movement::Digits(turns) => (Motion::None, Below::Drums(*turns)),
        Movement::Knob(turns) => (Motion::None, Below::Knob(*turns)),
    }
}

/// The beams of the headlights. The red lamps are only seen.
fn lamps(look: &Look<'_>) -> Vec<SceneLamp> {
    let lit = look.seen.lamps();
    let switches = &look.seen.vehicle().state.lamp_switches;
    let fleet = look.simulation.vehicles().fleet();
    let is_powered = fleet
        .vehicle(look.seen.id())
        .is_some_and(|body| rsz_vehicle::lights::are_powered(&body.state));
    let mut all = Vec::new();
    if !is_powered {
        return all;
    }
    for end in End::BOTH {
        let lit = lit[end];
        let white = [
            LampSet::HEADLIGHT_LEFT,
            LampSet::HEADLIGHT_RIGHT,
            LampSet::HEADLIGHT_UPPER,
        ];
        let high = [
            Some(LampSet::HIGH_BEAM_LEFT),
            Some(LampSet::HIGH_BEAM_RIGHT),
            None,
        ];
        if switches.off[end] {
            continue;
        }
        let shines =
            |(low, high): (LampSet, Option<LampSet>)| lit.has(low) || high.is_some_and(|high| lit.has(high));
        // the high beams count by themselves, as in the original
        let count = white
            .iter()
            .chain(high.iter().flatten())
            .filter(|lamp| lit.has(**lamp))
            .count();
        let strength = headlight_strength(count, look.seen.headlights() as f32, switches.dimmed);
        let of_kind = headlights(look.kind, end, strength)
            .into_iter()
            .zip(white.into_iter().zip(high));
        all.extend(of_kind.filter(|(_, lamps)| shines(*lamps)).map(|(lamp, _)| lamp));
    }
    all
}

/// How far the openings of the form the player walks in are open.
fn doors(look: &Look<'_>, form: &VehicleWalk) -> Vec<f32> {
    let id = look.seen.id();
    let by_hand = look.simulation.folk().doors();
    let openings = form.openings.iter().enumerate().map(|(number, opening)| {
        let open = match opening.kind {
            OpeningKind::Side(side) => look.simulation.vehicles().doors(id, physical(side)).openness,
            OpeningKind::Manual => look
                .own
                .and_then(|own| same_opening(form, number, own))
                .map_or(0.0, |number| by_hand.openness(id, number)),
            OpeningKind::Interior | OpeningKind::Gangway(_) => 0.0,
        };
        open as f32
    });
    openings.collect()
}

/// The number in the form of the simulation of an opening of the player's form. Both are usually one form.
pub fn same_opening(form: &VehicleWalk, number: usize, kind: &Kind) -> Option<u16> {
    let wanted = form.openings.get(number)?;
    if !kind.has_walk() {
        return None;
    }
    let own = &kind.walk().openings;
    let same = |number: &usize| {
        own.get(*number)
            .is_some_and(|opening| opening.center.distance(wanted.center) < 1e-6)
    };
    let found = Some(number).filter(same).or_else(|| {
        let away = |number: &usize| own[*number].center.distance(wanted.center);
        let nearest = (0..own.len()).min_by(|one, other| away(one).total_cmp(&away(other)))?;
        (away(&nearest) < SAME).then_some(nearest)
    });
    found.and_then(|number| u16::try_from(number).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_control_moves_as_the_cab_says() {
        let quarter = Motion::Rotate {
            axis: Vec3::Y,
            degrees: 90.0,
        };
        assert_eq!(movement(&Movement::Turn(0.25)), (quarter, Below::Nothing));
        assert_eq!(movement(&Movement::Wiper(0.25)), (quarter, Below::Wiper(0.25)));
        assert_eq!(
            movement(&Movement::Slide(0.02)).0,
            Motion::Translate(Vec3::new(0.0, 0.0, 0.02))
        );
        let turns = std::array::from_fn(|digit| digit as f32 * 0.1);
        assert_eq!(
            movement(&Movement::Digits(turns)),
            (Motion::None, Below::Drums(turns))
        );
    }

    #[test]
    fn what_did_not_change_stays_the_same_one() {
        let mut kept: Arc<[f32]> = Arc::from([1.0, 2.0]);
        let before = Arc::clone(&kept);
        keep(&mut kept, vec![1.0, 2.0]);
        assert!(Arc::ptr_eq(&before, &kept));
        keep(&mut kept, vec![1.0, 2.5]);
        assert!(!Arc::ptr_eq(&before, &kept) && *kept == [1.0, 2.5]);
    }
}
