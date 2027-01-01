// SPDX-License-Identifier: MPL-2.0
//! The people of the others, as they are seen: where they are shown, and how their bodies move for it.

use std::collections::BTreeMap;

use rsz_core::WalkerId;
use rsz_core::glam::DVec2;
use rsz_net::roles::Role;
use rsz_scenery::Name;
use rsz_sim::FRAME;
use rsz_walk::{Animator, Avatar, Body, WalkState};

use crate::session::SessionScene;
use crate::world::blend;
use crate::world::scene::PersonScene;

struct Seen {
    before: WalkState,
    now: WalkState,
    animator: Animator,
    avatar: Avatar,
    torch: bool,
}

/// Everybody but the player.
#[derive(Default)]
pub struct Company {
    seen: BTreeMap<WalkerId, Seen>,
    body: Body,
}

impl Company {
    /// Takes where they are after a frame, and whose torches are lit.
    pub fn follow(&mut self, people: &[(WalkerId, WalkState)], torches: &[WalkerId]) {
        self.seen
            .retain(|id, _| people.iter().any(|(other, _)| other == id));
        for (id, state) in people {
            let seen = self.seen.entry(*id).or_insert_with(|| Seen {
                before: *state,
                now: *state,
                animator: Animator::new(),
                avatar: Avatar::default(),
                torch: false,
            });
            seen.before = seen.now;
            seen.now = *state;
            seen.torch = torches.contains(id);
            seen.avatar = seen.animator.update(state, DVec2::ZERO, FRAME, &self.body);
        }
    }

    /// The people for a picture, `share` of the way from the frame before to the last one.
    pub fn show(&self, share: f64, session: &SessionScene) -> Vec<PersonScene> {
        let one = |(id, seen): (&WalkerId, &Seen)| {
            let mut state = seen.now;
            if seen.before.frame == state.frame {
                state.position = blend::point(seen.before.position, state.position, share);
            }
            let player = session
                .players
                .iter()
                .find(|player| rsz_sim::walker_of(player.id) == *id);
            PersonScene {
                id: *id,
                name: player.map(|player| Name::from(player.name.as_str())),
                state,
                avatar: seen.avatar,
                torch: seen.torch,
                role: player.map_or(Role::Passenger, |player| player.role),
            }
        };
        self.seen.iter().map(one).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_core::Frame;
    use rsz_core::glam::DVec3;
    use rsz_walk::Posture;

    fn at(x: f64) -> Vec<(WalkerId, WalkState)> {
        let state = WalkState {
            frame: Frame::World,
            position: DVec3::new(x, 0.0, 0.0),
            velocity: DVec3::new(1.4, 0.0, 0.0),
            yaw: std::f64::consts::FRAC_PI_2,
            pitch: 0.0,
            height: 1.8,
            posture: Posture::Ground,
        };
        vec![(WalkerId(3), state)]
    }

    #[test]
    fn somebody_who_walks_moves_their_legs_and_is_seen_between_two_frames() {
        let mut company = Company::default();
        for frame in 0..100 {
            company.follow(&at(f64::from(frame) * 0.028), &[]);
        }
        let session = SessionScene::default();
        let half = company.show(0.5, &session);
        assert_eq!(half.len(), 1);
        assert!((half[0].state.position.x - 98.5 * 0.028).abs() < 1e-9);
        assert!(half[0].avatar.walk > 0.5 && half[0].avatar.speed > 1.0);
        for (torches, lit) in [
            (vec![], false),
            (vec![WalkerId(3)], true),
            (vec![WalkerId(4)], false),
        ] {
            company.follow(&at(2.8), &torches);
            assert_eq!(company.show(1.0, &session)[0].torch, lit, "{torches:?}");
        }
        company.follow(&[], &[]);
        assert!(company.show(1.0, &session).is_empty());
    }
}
