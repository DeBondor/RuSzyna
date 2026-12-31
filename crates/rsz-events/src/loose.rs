// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/AnimModel.cpp (TAnimContainer)
//! Submodels turned and shifted which no event of the scenery moves: those a script moves.

use rsz_core::InstanceId;
use rsz_scenery::{Animation, Name};
use serde::{Deserialize, Serialize};

use crate::motion::{Motion, MovedPart};

/// The parts of models moved by hand, in the order they first moved. They move as those of [`Events`](crate::Events) do.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LooseParts(Vec<(InstanceId, Name, Motion)>);

impl LooseParts {
    /// Begins to turn or to shift a submodel. Any other animation does nothing here.
    pub fn go(&mut self, model: InstanceId, animation: &Animation) {
        let (Animation::Rotate { submodel, values } | Animation::Translate { submodel, values }) = animation
        else {
            return;
        };
        let known = |(own, name, _): &(InstanceId, Name, Motion)| *own == model && name == submodel;
        let place = self.0.iter().position(known).unwrap_or_else(|| {
            self.0.push((model, submodel.clone(), Motion::default()));
            self.0.len() - 1
        });
        let motion = &mut self.0[place].2;
        if matches!(animation, Animation::Rotate { .. }) {
            motion.turn_to(*values);
        } else {
            motion.shift_to(*values);
        }
    }

    /// Moves them on. Returns those whose movement ended, as often as a turn or a shift did.
    pub fn step(&mut self, dt: f64) -> Vec<(InstanceId, Name)> {
        let mut ended = Vec::new();
        for (model, submodel, motion) in &mut self.0 {
            for ends in motion.go_on(dt) {
                if ends {
                    ended.push((*model, submodel.clone()));
                }
            }
        }
        ended
    }

    /// How they stand.
    pub fn iter(&self) -> impl Iterator<Item = MovedPart<'_>> {
        let parts = self.0.iter();
        parts.map(|(model, submodel, motion)| MovedPart::of(*model, submodel, motion))
    }

    /// How many there are.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether none was ever moved.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether all their numbers are numbers, for a state from a file.
    pub fn is_sound(&self) -> bool {
        self.0.iter().all(|(_, _, motion)| motion.is_finite())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_loose_part_moves_as_one_of_an_event() {
        let mut parts = LooseParts::default();
        let turn = Animation::Rotate {
            submodel: "arm".into(),
            values: [0.0, 0.0, -80.0, 10.0],
        };
        parts.go(InstanceId(3), &turn);
        for _ in 0..40 {
            assert!(parts.step(0.1).is_empty());
        }
        let part = parts.iter().next().expect("it moves");
        assert!(part.moving && (part.angles.z + 40.0).abs() < 1e-3, "{part:?}");
        let ended: Vec<_> = (0..45).flat_map(|_| parts.step(0.1)).collect();
        assert_eq!(ended, [(InstanceId(3), "arm".into())]);
        parts.go(InstanceId(3), &turn);
        assert_eq!((parts.len(), parts.is_sound()), (1, true));
    }
}
