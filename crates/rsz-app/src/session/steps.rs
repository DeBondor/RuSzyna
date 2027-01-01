// SPDX-License-Identifier: MPL-2.0
//! The steps of the others, their jumps and their landings: heard from where their feet are, as the player's own are.

use std::collections::HashMap;

use rsz_audio::Audio;
use rsz_core::glam::DVec3;
use rsz_core::{Frame, WalkerId};
use rsz_walk::{Posture, WalkState};

use crate::content::footing::Floor;
use crate::sound::footfalls::{Footfalls, Gait, RANGE, Stand};
use crate::world::scene::Scene;

/// Who leaves the ground faster than this jumps, and doesn't only fall, m/s.
const JUMP: f64 = 1.2;

/// What is remembered of a person.
#[derive(Clone, Copy, Debug)]
struct Seen {
    gait: Gait,
    posture: Posture,
    frame: Frame,
    /// Downwards, the last time they were in the air, m/s.
    falls: f64,
}

/// What somebody did between two looks.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Did {
    Jumped,
    /// At so many m/s.
    Landed(f64),
    /// Onto an edge, or into or out of a seat.
    Moved,
}

impl Seen {
    fn new(state: &WalkState) -> Self {
        Self {
            gait: Gait::default(),
            posture: state.posture,
            frame: state.frame,
            falls: 0.0,
        }
    }

    /// Goes on to how they are now.
    fn look(&mut self, state: &WalkState) -> Option<Did> {
        let before = std::mem::replace(&mut self.posture, state.posture);
        // in another frame the speed is another one
        let same = std::mem::replace(&mut self.frame, state.frame) == state.frame;
        let fell = self.falls;
        self.falls = match state.posture {
            Posture::Air => -state.velocity.y,
            _ => 0.0,
        };
        match (before, state.posture) {
            (Posture::Ground, Posture::Air) if same && state.velocity.y > JUMP => Some(Did::Jumped),
            (Posture::Air, Posture::Ground) if same => Some(Did::Landed(fell)),
            (Posture::Moving, _) => None,
            (_, Posture::Moving) => Some(Did::Moved),
            _ => None,
        }
    }
}

/// The steps which sound now.
#[derive(Default)]
pub struct Steps {
    people: HashMap<WalkerId, Seen>,
    falls: Footfalls,
}

impl Steps {
    /// Goes on with the people of a scene. `ear` is where one listens, `floor` tells what is under a place in the world.
    pub fn update(
        &mut self,
        audio: &mut Audio,
        scene: &Scene,
        ear: DVec3,
        floor: impl Fn(DVec3) -> Option<Floor>,
    ) {
        self.falls.clear(audio);
        self.people
            .retain(|id, _| scene.people.iter().any(|person| person.id == *id));
        for person in &scene.people {
            let state = &person.state;
            let new = !self.people.contains_key(&person.id);
            let seen = self.people.entry(person.id).or_insert_with(|| Seen::new(state));
            let (did, tread) = (seen.look(state), seen.gait.follow(&person.avatar));
            if new || (did.is_none() && tread.is_none()) {
                continue;
            }
            let Some(pose) = scene.pose(state.frame) else {
                continue;
            };
            let feet = pose.to_parent(state.position);
            if feet.distance(ear) > f64::from(RANGE) {
                continue;
            }
            let below = match state.frame {
                Frame::World => floor(feet),
                Frame::Vehicle(_) => None,
            };
            let stand = Stand::new(scene, state.frame, state.position, state.yaw, below);
            match did {
                Some(Did::Jumped) => self.falls.jump(audio, scene, &stand),
                Some(Did::Landed(speed)) => self.falls.land(audio, scene, &stand, speed),
                Some(Did::Moved) => self.falls.cloth(audio, scene, &stand, 0.3),
                None => {}
            }
            if let Some(tread) = tread {
                self.falls.tread(audio, scene, &stand, tread);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::Sound;
    use crate::world::scene::PersonScene;
    use crate::world::walking::Walking;

    fn person() -> PersonScene {
        let player = Walking::new(DVec3::ZERO, 0.0).show(0.0).expect("somebody");
        PersonScene {
            id: WalkerId(1),
            name: None,
            state: WalkState {
                frame: Frame::World,
                position: DVec3::ZERO,
                velocity: DVec3::ZERO,
                yaw: 0.0,
                pitch: 0.0,
                height: 1.8,
                posture: Posture::Ground,
            },
            avatar: player.avatar,
            torch: false,
            role: rsz_net::roles::Role::Driver,
        }
    }

    #[test]
    fn the_jump_of_somebody_else_begins_and_ends_with_a_sound() {
        let mut state = person().state;
        let mut seen = Seen::new(&state);
        assert_eq!(seen.look(&state), None);
        (state.posture, state.velocity.y) = (Posture::Air, 2.5);
        assert_eq!(seen.look(&state), Some(Did::Jumped));
        state.velocity.y = -2.4;
        assert_eq!(seen.look(&state), None);
        (state.posture, state.velocity.y) = (Posture::Ground, 0.0);
        assert_eq!(seen.look(&state), Some(Did::Landed(2.4)));
        // off an edge: no jump
        (state.posture, state.velocity.y) = (Posture::Air, -0.2);
        assert_eq!(seen.look(&state), None);
        state.frame = Frame::Vehicle(rsz_core::VehicleId(1));
        state.posture = Posture::Ground;
        assert_eq!(seen.look(&state), None, "the speed was that beside the train");
        state.posture = Posture::Moving;
        assert_eq!(seen.look(&state), Some(Did::Moved));
        state.posture = Posture::Sitting(0);
        assert_eq!(seen.look(&state), None);
    }

    #[test]
    fn others_are_heard_near_and_not_far() {
        let count = |ear: DVec3| {
            let mut sound = Sound::new(None);
            let (mut steps, mut scene) = (Steps::default(), Scene::default());
            let mut person = person();
            person.avatar.walk = 1.0;
            for turn in 0..30 {
                person.avatar.phase = 0.1 + f64::from(turn) * 0.05;
                scene.people = vec![person.clone()];
                steps.update(&mut sound.audio, &scene, ear, |_| Some(Floor::Stone));
            }
            steps.falls.count()
        };
        assert_eq!(count(DVec3::ZERO), 3);
        assert_eq!(count(DVec3::X * 40.0), 0);
    }
}
