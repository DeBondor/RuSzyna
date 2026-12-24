// SPDX-License-Identifier: MPL-2.0
//! The steps of the others: a foot is heard from where it comes down.

use std::collections::HashMap;

use rsz_audio::{Audio, Play, SampleId, SourceId, SourceSetup};
use rsz_core::glam::DVec3;
use rsz_core::{Frame, WalkerId};

use crate::content::footing::Floor;
use crate::sound::made;
use crate::world::scene::Scene;

/// Steps are heard so far \[m\].
const RANGE: f32 = 22.0;
/// More of them at once aren't told apart.
const MOST: usize = 24;

/// The steps which sound now.
#[derive(Default)]
pub struct Steps {
    phases: HashMap<WalkerId, f64>,
    samples: HashMap<(Floor, usize), SampleId>,
    sounding: Vec<SourceId>,
    turn: usize,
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
        for source in std::mem::take(&mut self.sounding) {
            if audio.is_playing(source) {
                self.sounding.push(source);
            } else {
                audio.remove(source);
            }
        }
        self.phases
            .retain(|id, _| scene.people.iter().any(|person| person.id == *id));
        for person in &scene.people {
            let avatar = &person.avatar;
            let now = avatar.phase.rem_euclid(1.0);
            let last = self.phases.insert(person.id, now).unwrap_or(now);
            let walks = avatar.walk.max(avatar.run) > 0.3 && avatar.air < 0.3 && avatar.sit < 0.3;
            // each foot comes down once in a turn of the phase
            let half = |phase: f64| (phase * 2.0).floor() as i64;
            if !walks || half(last) == half(now) || self.sounding.len() >= MOST {
                continue;
            }
            let Some(pose) = scene.pose(person.state.frame) else {
                continue;
            };
            let feet = pose.to_parent(person.state.position);
            if feet.distance(ear) > f64::from(RANGE) {
                continue;
            }
            let ground = match person.state.frame {
                Frame::World => floor(feet).unwrap_or_default(),
                Frame::Vehicle(_) => Floor::Wood,
            };
            self.turn = (self.turn + 1) % made::STEPS;
            let turn = self.turn;
            let sample = *self.samples.entry((ground, turn)).or_insert_with(|| {
                let name = format!("ruszyna_step_{ground:?}_{turn}").to_lowercase();
                audio
                    .bank()
                    .generated(&name, made::step(ground, turn), made::RATE)
            });
            let source = audio.add_sample(sample, SourceSetup::at(feet, RANGE));
            audio.set_gain(
                source,
                (0.45 + 0.45 * avatar.run as f32) * (1.0 - 0.6 * avatar.bend as f32),
            );
            audio.play(source, Play::ONCE);
            self.sounding.push(source);
        }
    }
}
