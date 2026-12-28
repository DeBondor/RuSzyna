// SPDX-License-Identifier: MPL-2.0
//! How textures and models come and go: in parts, within a budget of memory, or not at all.

mod common;

use common::*;
use glam::{DMat4, DVec3, Vec2};
use rsz_render::avatar::{Avatar, Motion};
use rsz_render::frame::Wire;
use rsz_render::material::{MaterialDesc, Role};
use rsz_render::*;

#[test]
fn loading_keeps_to_the_budget() {
    let settings = Settings {
        upload_bytes: 300_000,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new((64, 64), settings) else {
        return;
    };
    let side = 1024_u32;
    let texels: Vec<u8> = (0..side * side).flat_map(|_| [220, 20, 20, 255]).collect();
    let name = "large.dds";
    let texture = stage.renderer.resources.texture(name, Role::Diffuse);
    let material = stage
        .renderer
        .resources
        .material(MaterialDesc::of_texture(texture));
    let model = stage.model("large", plate(Vec2::splat(9.0)), material);
    let instances = [thing(1, model, at(0.0, 0.0, 10.0))];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    };
    // the renderer asks for what it sees, once
    stage.draw(&frame);
    stage.draw(&frame);
    let requests = stage.renderer.resources.take_requests();
    assert_eq!(requests.len(), 1, "{requests:?}");
    assert_eq!(
        (&*requests[0].name, requests[0].wanted),
        (name, Wanted::Texture(texture, rsz_texture::ColorSpace::Srgb))
    );
    assert!((0.0..=10.0).contains(&requests[0].distance));
    assert!(stage.renderer.resources.take_requests().is_empty());

    let prepared = PreparedTexture::of_rgba(side, side, texels).expect("a texture");
    stage.renderer.resources.supply_texture(texture, prepared);
    let (mut frames, mut sent, mut first_red) = (0, 0, None);
    loop {
        let stats = stage.draw(&frame);
        assert!(stats.uploaded <= 310_000, "{} bytes in a frame", stats.uploaded);
        sent += stats.uploaded;
        frames += 1;
        if first_red.is_none() && is_red(stage.read().middle()) {
            first_red = Some(frames);
        }
        if !stage.renderer.resources.holdings().busy {
            break;
        }
        assert!(frames < 100, "it never ends");
    }
    let bytes = u64::from(side * side) * 4;
    assert!((bytes..bytes * 3 / 2).contains(&sent), "{sent} bytes");
    assert!(frames >= 10, "{frames} frames");
    assert!(
        first_red.is_some_and(|first| first < frames),
        "the small levels are seen before the large one"
    );
}

#[test]
fn what_nobody_sees_makes_room() {
    // room for three of the textures
    let settings = Settings {
        memory_budget: 4_200_000,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new((32, 32), settings) else {
        return;
    };
    let side = 512_u32;
    let supply = |stage: &mut Stage, id: TextureId| {
        let texels = (0..side * side).flat_map(|_| [30, 200, 30, 255]).collect();
        let texture = PreparedTexture::of_rgba(side, side, texels).expect("a texture");
        stage.renderer.resources.supply_texture(id, texture);
    };
    let make = |stage: &mut Stage, index: usize| {
        let texture = stage
            .renderer
            .resources
            .texture(&format!("texture {index}"), Role::Diffuse);
        let material = stage
            .renderer
            .resources
            .material(MaterialDesc::of_texture(texture));
        stage.model(&format!("model {index}"), plate(Vec2::splat(9.0)), material)
    };
    let models: Vec<ModelId> = (0..6).map(|index| make(&mut stage, index)).collect();
    let mut asked = 0;
    let mut see = |stage: &mut Stage, model: ModelId| {
        let instances = [thing(1, model, at(0.0, 0.0, 10.0))];
        for _ in 0..120 {
            stage.draw(&Frame {
                camera: north(),
                sky: noon(),
                instances: &instances,
                ..Frame::default()
            });
            for request in stage.renderer.resources.take_requests() {
                match request.wanted {
                    Wanted::Texture(id, _) => {
                        asked += 1;
                        supply(stage, id);
                    }
                    // models are sent away too
                    Wanted::Model(id) => {
                        assert_eq!(make(stage, id.index()), id);
                    }
                }
            }
        }
        assert!(is_green(stage.read().middle()), "{:?}", stage.read().middle());
        let holdings = stage.renderer.resources.holdings();
        assert!(
            holdings.texture_bytes + holdings.model_bytes <= 4_200_000,
            "{holdings:?}"
        );
    };
    for &model in &models {
        see(&mut stage, model);
    }
    assert!(
        stage.renderer.resources.holdings().evicted >= 3,
        "{:?}",
        stage.renderer.resources.holdings()
    );
    // the first one went long ago: it is asked for and seen again
    see(&mut stage, models[0]);
    assert_eq!(asked, 7);
}

#[test]
fn missing_things_leave_the_rest_alone() {
    let Some(mut stage) = Stage::new((32, 32), plain_settings()) else {
        return;
    };
    let texture = stage.renderer.resources.texture("nowhere", Role::Diffuse);
    let material = stage
        .renderer
        .resources
        .material(MaterialDesc::of_texture(texture));
    let plate_id = stage.model("plate", plate(Vec2::splat(9.0)), material);
    let lost = stage.renderer.resources.model("lost");
    let mut instances = vec![
        thing(1, plate_id, at(0.0, 0.0, 10.0)),
        thing(2, lost, at(0.0, 0.0, 5.0)),
    ];
    // numbers nobody should give
    instances.push(thing(3, plate_id, DMat4::from_scale(DVec3::splat(f64::NAN))));
    instances.push(thing(4, plate_id, DMat4::ZERO));
    let wires = [Wire {
        to: DVec3::splat(f64::INFINITY),
        ..Wire::default()
    }];
    let lamps = [frame::Lamp {
        range: f32::NAN,
        ..frame::Lamp::default()
    }];
    let avatars = [Avatar {
        motion: Motion {
            phase: f32::NAN,
            ..Motion::default()
        },
        ..Avatar::new(1, at(0.0, 0.0, f64::NAN))
    }];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        wires: &wires,
        lamps: &lamps,
        avatars: &avatars,
        ..Frame::default()
    };
    stage.draw(&frame);
    for request in stage.renderer.resources.take_requests() {
        match request.wanted {
            Wanted::Texture(id, _) => stage.renderer.resources.texture_missing(id),
            Wanted::Model(id) => stage.renderer.resources.model_missing(id),
        }
    }
    let picture = stage.shoot(&frame);
    let sky = stage.shoot(&Frame {
        instances: &[],
        wires: &[],
        lamps: &[],
        avatars: &[],
        ..frame
    });
    assert!(
        picture.changed(&sky, 8) > 500,
        "the plate is drawn, without its texture"
    );
    let wrong = Camera {
        position: DVec3::NAN,
        fov: f32::NAN,
        near: -1.0,
        shift: Vec2::NAN,
        aspect: Some(0.0),
        rotation: glam::DQuat::NAN,
    };
    stage.draw(&Frame {
        camera: wrong,
        elapsed: f32::NAN,
        exposure: f32::NAN,
        ..frame
    });
    // and nothing of it stays
    let after = stage.shoot(&frame);
    assert!(
        after.changed(&picture, 6) < 10,
        "{} pixels",
        after.changed(&picture, 6)
    );
}

/// Textures come one part at a time when a frame has no time for more, and all of them do.
#[test]
fn a_frame_sends_no_longer_than_it_may_and_nothing_starves() {
    const PART: u64 = 1 << 20;
    let settings = Settings {
        upload_time: 0.0,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new((64, 64), settings) else {
        return;
    };
    let side = 1024_u32;
    let mut instances = Vec::new();
    for number in 0..4_u32 {
        let name = format!("large {number}");
        let texture = stage.renderer.resources.texture(&name, Role::Diffuse);
        let texels = (0..side * side).flat_map(|_| [20, 200, 20, 255]).collect();
        let prepared = PreparedTexture::of_rgba(side, side, texels).expect("a texture");
        stage.renderer.resources.supply_texture(texture, prepared);
        let material = stage
            .renderer
            .resources
            .material(MaterialDesc::of_texture(texture));
        let model = stage.model(&name, plate(Vec2::splat(9.0)), material);
        let place = at(0.0, 0.0, 10.0 + f64::from(number));
        instances.push(thing(u64::from(number), model, place));
    }
    let frame = Frame {
        camera: north(),
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    };
    let (mut frames, mut sent) = (0, 0);
    loop {
        let stats = stage.draw(&frame);
        // a part of a model and one of a texture
        assert!(stats.uploaded <= 2 * PART, "{} bytes in a frame", stats.uploaded);
        assert!(stats.uploaded > 0, "nothing in frame {frames}, and more waits");
        sent += stats.uploaded;
        frames += 1;
        if !stage.renderer.resources.holdings().busy {
            break;
        }
        assert!(frames < 200, "it never ends");
    }
    assert!(
        sent > 4 * u64::from(side * side) * 4,
        "{sent} bytes: all four of them"
    );
    // behind a loading screen only the bytes count
    let texture = stage.renderer.resources.texture("one more", Role::Diffuse);
    let texels = (0..side * side).flat_map(|_| [20, 20, 200, 255]).collect();
    let prepared = PreparedTexture::of_rgba(side, side, texels).expect("a texture");
    stage.renderer.resources.supply_texture(texture, prepared);
    stage.renderer.resources.set_patient(true);
    assert!(stage.draw(&frame).uploaded > 5 * PART);
}

/// A model made in code, which nobody could give again, is there for who looks away and back.
#[test]
fn a_model_which_is_kept_never_leaves() {
    let settings = Settings {
        memory_budget: 0,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new((32, 32), settings) else {
        return;
    };
    let kept = stage.plate(Vec2::splat(9.0), [30, 200, 30, 255]);
    let other = stage.plate(Vec2::splat(8.0), [30, 200, 30, 255]);
    stage.renderer.resources.keep_model(kept);
    let of = |model| [thing(1, model, at(0.0, 0.0, 10.0))];
    let look = |stage: &mut Stage, instances: &[frame::Instance], frames: u32| {
        for _ in 0..frames {
            stage.draw(&Frame {
                camera: north(),
                sky: noon(),
                instances,
                ..Frame::default()
            });
        }
        stage.renderer.resources.take_requests()
    };
    look(&mut stage, &of(kept), 3);
    look(&mut stage, &of(other), 3);
    look(&mut stage, &[], 120);
    let models = |requests: Vec<Request>| {
        let wanted = requests.into_iter().map(|request| request.wanted);
        wanted
            .filter(|wanted| matches!(wanted, Wanted::Model(_)))
            .collect::<Vec<_>>()
    };
    assert_eq!(models(look(&mut stage, &of(other), 2)), [Wanted::Model(other)]);
    assert_eq!(models(look(&mut stage, &of(kept), 2)), []);
}

/// What has just come isn't thrown out before anybody could see it, however little room there is.
#[test]
fn a_model_which_has_just_come_is_there_to_be_seen() {
    let settings = Settings {
        memory_budget: 0,
        ..plain_settings()
    };
    let Some(mut stage) = Stage::new((32, 32), settings) else {
        return;
    };
    let look = |stage: &mut Stage, instances: &[frame::Instance], frames: u32| {
        for _ in 0..frames {
            stage.draw(&Frame {
                camera: north(),
                sky: noon(),
                instances,
                ..Frame::default()
            });
        }
    };
    // long after the beginning: what was never seen was last seen then
    look(&mut stage, &[], 120);
    let model = stage.plate(Vec2::splat(9.0), [30, 200, 30, 255]);
    look(&mut stage, &[thing(1, model, at(0.0, 0.0, 10.0))], 3);
    let requests = stage.renderer.resources.take_requests();
    assert!(requests.is_empty(), "it is asked for again: {requests:?}");
    assert!(is_green(stage.read().middle()), "{:?}", stage.read().middle());
}
