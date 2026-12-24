// SPDX-License-Identifier: MPL-2.0
//! Small shadows where things touch: src/contact.

mod common;

use common::*;
use glam::{DVec3, Vec2, Vec3};
use rsz_render::contact::ContactSettings;
use rsz_render::frame::{Lamp, LampShape};
use rsz_render::mesh::MeshVertex;
use rsz_render::*;

fn block(low: Vec3, high: Vec3) -> (Vec<MeshVertex>, Vec<u32>) {
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    let (centre, half) = ((low + high) * 0.5, (high - low) * 0.5);
    for (normal, side) in [
        (Vec3::X, Vec3::NEG_Z),
        (Vec3::NEG_X, Vec3::Z),
        (Vec3::Z, Vec3::X),
        (Vec3::NEG_Z, Vec3::NEG_X),
        (Vec3::Y, Vec3::X),
        (Vec3::NEG_Y, Vec3::X),
    ] {
        let up = normal.cross(side);
        let base = vertices.len() as u32;
        vertices.extend(
            [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| MeshVertex {
                position: centre + (normal + side * x + up * y) * half,
                normal,
                uv: Vec2::new(x, y),
            }),
        );
        indices.extend([0, 1, 2, 0, 2, 3].map(|corner| base + corner));
    }
    (vertices, indices)
}

/// A desk with a knob of 2 cm. The maps of the shadows are switched off, so that whatever is dark is so by the ray.
fn desk(contact: ContactSettings, lamp: Option<Lamp>, samples: AntiAliasing) -> Option<(Picture, Picture)> {
    let mut stage = Stage::new(
        (320, 240),
        Settings {
            contact,
            shadow_cascades: 0,
            lamp_shadows: 0,
            anti_aliasing: samples,
            ..plain_settings()
        },
    )?;
    let grey = stage.colour([170, 170, 170, 255]);
    let desk = stage.model("desk", floor(20.0), grey);
    let knob = stage.model(
        "knob",
        block(Vec3::new(-0.01, 0.0, -0.01), Vec3::new(0.01, 0.02, 0.01)),
        grey,
    );
    let place = DVec3::new(0.0, 0.0, 0.5);
    // from the north, where the shadow of noon falls
    let camera = Camera {
        near: 0.05,
        fov: 0.5,
        ..Camera::looking_at(DVec3::new(0.0, 0.35, 0.95), place)
    };
    let lamps: Vec<Lamp> = lamp.into_iter().collect();
    let mut shoot = |with: bool| {
        let mut instances = vec![thing(1, desk, at(0.0, 0.0, 0.0))];
        if with {
            instances.push(thing(2, knob, at(place.x, place.y, place.z)));
        }
        stage.shoot(&Frame {
            camera,
            sky: if lamps.is_empty() { noon() } else { night() },
            instances: &instances,
            lamps: &lamps,
            ..Frame::default()
        })
    };
    Some((shoot(false), shoot(true)))
}

/// Pixels of the desk which got darker by the knob.
fn darker((without, with): &(Picture, Picture)) -> usize {
    (0..with.width * with.height)
        .filter(|index| {
            let (x, y) = (index % with.width, index / with.width);
            with.brightness(x, y) < without.brightness(x, y) * 8 / 10
        })
        .count()
}

#[test]
fn a_knob_casts_a_shadow_the_maps_are_too_coarse_for() {
    let on = ContactSettings {
        steps: 16,
        ..ContactSettings::nothing()
    };
    for samples in [
        AntiAliasing::None,
        AntiAliasing::Samples(4),
        AntiAliasing::Temporal,
    ] {
        let (Some(off), Some(with)) = (
            desk(ContactSettings::nothing(), None, samples),
            desk(on.clone(), None, samples),
        ) else {
            return;
        };
        with.1.save(&format!("contact {samples:?}"));
        // the sides of the knob itself are darker too
        let (own, all) = (darker(&off), darker(&with));
        assert!(all > own + 25, "{samples:?}: {own} without them, {all} with them");
        // the desk does not shade itself
        assert!(
            off.0.changed(&with.0, 3) < 40,
            "{samples:?}: {}",
            off.0.changed(&with.0, 3)
        );
    }
}

#[test]
fn it_goes_for_lamps_as_well_but_only_for_those_which_cast_shadows() {
    let lamp = Lamp {
        position: DVec3::new(0.25, 0.25, 0.6),
        colour: Vec3::splat(0.2),
        range: 3.0,
        radius: 0.01,
        shape: LampShape::Point,
        shadows: true,
        beam: 0.0,
    };
    let on = ContactSettings {
        lamp_steps: 16,
        lamps: 2,
        ..ContactSettings::nothing()
    };
    let count = |settings: &ContactSettings| {
        desk(settings.clone(), Some(lamp), AntiAliasing::None).map(|pictures| {
            pictures.1.save("contact lamp");
            darker(&pictures)
        })
    };
    let (Some(without), Some(with)) = (count(&ContactSettings::nothing()), count(&on)) else {
        return;
    };
    assert!(with > without + 40, "{without} {with}");
}
