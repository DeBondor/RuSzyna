// SPDX-License-Identifier: MPL-2.0
//! People as the renderer draws them.

use rsz_core::Frame;
use rsz_core::glam::{DMat4, DQuat, DVec3};
use rsz_net::roles::Role;
use rsz_render::avatar::{Avatar, Motion, Outfit};

use crate::stage::figures::Look;
use crate::stage::ids;
use crate::world::scene::{PersonScene, PlayerScene, Scene};

/// The motion of a figure from that of a person.
pub fn motion(avatar: &rsz_walk::Avatar, seat: f32) -> Motion {
    // whoever begins to walk makes whole steps at once, or the feet would slide until they do
    let walk = (avatar.walk as f32 * 2.2).min(1.0);
    let run = avatar.run as f32;
    Motion {
        // the figure itself is turned with its hips
        body_yaw: 0.0,
        head_yaw: avatar.head_yaw as f32,
        head_pitch: avatar.head_pitch as f32,
        phase: avatar.phase.rem_euclid(1.0) as f32,
        walk: walk.max(run).max((avatar.turning.abs() * 0.4).min(0.6) as f32),
        run,
        way: avatar.way().as_vec2(),
        slope: avatar.slope as f32,
        bend: avatar.bend as f32,
        lean: avatar.lean.as_vec2(),
        air: avatar.air as f32,
        sit: avatar.sit as f32,
        seat,
        ladder: avatar.ladder as f32,
        rung: avatar.rung as f32,
        climb: avatar.climb as f32,
        wave: 0.0,
    }
}

fn figure(
    scene: &Scene,
    frame: Frame,
    feet: DVec3,
    avatar: &rsz_walk::Avatar,
    seat: f32,
    id: u64,
) -> Option<Avatar> {
    let of = scene.pose(frame)?;
    let own = DMat4::from_rotation_translation(DQuat::from_rotation_y(avatar.body_yaw), feet);
    Some(Avatar {
        motion: motion(avatar, seat),
        time: (scene.time % 3600.0) as f32,
        inside: frame != Frame::World,
        ..Avatar::new(id, of.matrix() * own)
    })
}

/// Everybody else, with what they look like.
pub fn others(scene: &Scene) -> impl Iterator<Item = (Avatar, Look)> {
    scene.people.iter().filter_map(|person: &PersonScene| {
        let id = ids::PERSON | u64::from(person.id.0);
        let mut figure = figure(
            scene,
            person.state.frame,
            person.state.position,
            &person.avatar,
            0.45,
            id,
        )?;
        figure.outfit = Outfit::numbered(person.id.0);
        Some((figure, Look::of(person.role, person.id.0)))
    })
}

/// What the player looks like, to themselves as to the others.
pub fn own_look(scene: &Scene) -> Look {
    let Some(session) = &scene.session else {
        return Look::of(Role::Driver, 0);
    };
    let me = session.players.iter().find(|player| player.id == session.me);
    let number = rsz_sim::walker_of(session.me).0;
    Look::of(me.map_or(Role::Driver, |me| me.role), number)
}

/// The player themselves, seen from outside.
pub fn player(scene: &Scene, player: &PlayerScene) -> Option<Avatar> {
    let id = ids::PERSON | u64::from(u32::MAX);
    figure(scene, player.frame, player.feet, &player.avatar, player.seat, id)
}
