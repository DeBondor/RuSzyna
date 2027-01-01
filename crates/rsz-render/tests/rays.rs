// SPDX-License-Identifier: MPL-2.0
//! Reflections followed by rays: src/rays.

mod common;

use common::*;
use std::sync::{Arc, OnceLock};

use glam::{DMat4, DVec3, Mat4, Vec2, Vec3, Vec4};
use rsz_model::eu07m::Rigged;
use rsz_model::rig::{Animator, Clip, ClipPart, Pose, Rig, Skin, TurnTrack, VertexWeights};
use rsz_model::{Geometry, Kind, Model, Passes, Submodel, SubmodelId, Vertex};
use rsz_render::frame::{Instance, Wire};
use rsz_render::material::{Features, MaterialDesc, ModelMaterials, Role};
use rsz_render::mesh::{MeshVertex, PrepareOptions};
use rsz_render::picture::PictureSettings;
use rsz_render::rays::Ids;
use rsz_render::*;

/// A card with rays, or nothing with a message.
fn rays() -> Option<Gpu> {
    static GPU: OnceLock<Option<Gpu>> = OnceLock::new();
    GPU.get_or_init(|| {
        let gpu = Gpu::headless(&GpuOptions {
            rays: true,
            ..GpuOptions::default()
        });
        match gpu {
            Ok(gpu) if gpu.rays().is_there() => {
                println!("rays on {}", gpu.name());
                Some(gpu)
            }
            Ok(gpu) => {
                println!("SKIPPED, no rays on {}: {:?}", gpu.name(), gpu.rays().reason());
                None
            }
            Err(error) => {
                println!("SKIPPED, there is no graphics card to draw on: {error}");
                None
            }
        }
    })
    .clone()
}

fn on() -> RaySettings {
    RaySettings {
        on: true,
        ..RaySettings::nothing()
    }
}

fn with_rays() -> Settings {
    Settings {
        rays: on(),
        ..plain_settings()
    }
}

/// A mirror of polished metal, which faces the camera 5 m in front of it.
fn mirror(stage: &mut Stage) -> Instance {
    mirror_of(stage, 255)
}

/// The same, which lets through what is behind it when `solid` is less than 255.
fn mirror_of(stage: &mut Stage, solid: u8) -> Instance {
    let resources = &mut stage.renderer.resources;
    let mut desc = MaterialDesc {
        features: Features::PBR,
        reflection: 1.0,
        opacity: (solid < 255).then_some(0.0),
        ..MaterialDesc::default()
    };
    for (role, rgba) in [(Role::Diffuse, [240; 3]), (Role::Gloss, [255, 8, 255])] {
        let texture = resources.texture(&format!("mirror {role:?}"), role);
        let [r, g, b] = rgba;
        let alpha = if role == Role::Diffuse { solid } else { 255 };
        resources.supply_texture(texture, PreparedTexture::plain([r, g, b, alpha]));
        desc = desc.with(role, texture);
    }
    let material = resources.material(desc);
    let model = stage.model("mirror", plate(Vec2::splat(3.0)), material);
    thing(1, model, at(0.0, 0.0, 5.0))
}

/// Something behind the camera which faces the mirror.
fn behind(z: f64) -> DMat4 {
    at(0.0, 0.0, z) * DMat4::from_rotation_y(std::f64::consts::PI)
}

fn frame(instances: &[Instance]) -> Frame<'_> {
    Frame {
        camera: north(),
        sky: noon(),
        instances,
        ..Frame::default()
    }
}

#[test]
fn a_mirror_shows_what_is_behind_the_camera() {
    let Some(gpu) = rays() else { return };
    let mut stage = Stage::on(&gpu, (240, 160), with_rays());
    let mirror = mirror(&mut stage);
    let red = stage.plate(Vec2::splat(1.5), [220, 20, 20, 255]);
    let instances = [mirror.clone(), thing(2, red, behind(-5.0))];
    let seen = stage.shoot(&frame(&instances));
    seen.save("rays mirror");
    assert!(is_red(seen.middle()), "{:?}", seen.middle());
    // 1.5 m from the middle, seen over 15 m
    let scale = 160.0 / (2.0 * 15.0 * 22.5_f32.to_radians().tan());
    let edge = (1.5 * scale) as usize;
    assert!(is_red(seen.pixel(120 + edge - 2, 80)) && !is_red(seen.pixel(120 + edge + 2, 80)));
    // nothing is there without it, and it is gone when the setting is off
    let alone = stage.shoot(&frame(&instances[..1]));
    assert!(!is_red(alone.middle()), "{:?}", alone.middle());
    stage.renderer.set_settings(plain_settings());
    let off = stage.shoot(&frame(&instances));
    off.save("rays mirror off");
    assert!(!is_red(off.middle()), "{:?}", off.middle());
    // and it comes again
    stage.renderer.set_settings(with_rays());
    let again = stage.shoot(&frame(&instances));
    assert!(again.difference(&seen) <= 1);
}

/// Wires are drawn between the transparent things, with a group of their own in the place of the rays.
#[test]
fn glass_before_wires_mirrors_as_well() {
    let Some(gpu) = rays() else { return };
    let mut stage = Stage::on(&gpu, (240, 160), with_rays());
    let pane = mirror_of(&mut stage, 200);
    let red = stage.plate(Vec2::splat(1.5), [220, 20, 20, 255]);
    let instances = [pane, thing(2, red, behind(-5.0))];
    let wires = [3.0, 30.0, 200.0].map(|z| Wire {
        from: DVec3::new(-z, z * 0.3, z),
        to: DVec3::new(z, z * 0.3, z),
        ..Wire::default()
    });
    let nothing = stage.shoot(&frame(&instances[..1]));
    let without = stage.shoot(&frame(&instances));
    let with = stage.shoot(&Frame {
        wires: &wires,
        ..frame(&instances)
    });
    with.save("rays wires");
    // a pane is paler than metal, so what counts is what the thing adds
    let [red, green, _] = nothing.middle();
    for picture in [&without, &with] {
        let [now_red, now_green, _] = picture.middle();
        let more = (now_red - red) - (now_green - green);
        assert!(more > 20, "{:?} {:?}", picture.middle(), nothing.middle());
    }
    assert!(with.difference(&without) > 10, "the wires are there");
}

/// What moves is where it is now, in each frame.
#[test]
fn a_reflection_goes_with_the_thing() {
    let Some(gpu) = rays() else { return };
    let mut stage = Stage::on(&gpu, (240, 160), with_rays());
    let mirror = mirror(&mut stage);
    let red = stage.plate(Vec2::splat(0.7), [220, 20, 20, 255]);
    let shoot = |stage: &mut Stage, x: f64| {
        let place = at(x, 0.0, 0.0) * behind(-5.0);
        stage.draw(&frame(&[mirror.clone(), thing(2, red, place)]));
        let picture = stage.read();
        let red: Vec<usize> = (0..240).filter(|&x| is_red(picture.pixel(x, 80))).collect();
        assert!(!red.is_empty());
        red.iter().sum::<usize>() as f32 / red.len() as f32
    };
    stage.shoot(&frame(&[mirror.clone(), thing(2, red, behind(-5.0))]));
    let scale = 160.0 / (2.0 * 15.0 * 22.5_f32.to_radians().tan());
    for x in [0.0, 1.0, -1.0, 2.0_f32] {
        // the west is on the left
        let (found, due) = (shoot(&mut stage, f64::from(x)), 119.5 - x * scale);
        assert!((found - due).abs() < 1.5, "{x} m: {found} and not {due}");
    }
}

/// A plate with a red and a green half and a hole between them, as leaves and fences have.
#[test]
fn rays_go_through_holes_and_know_textures() {
    let Some(gpu) = rays() else { return };
    let mut stage = Stage::on(&gpu, (240, 160), with_rays());
    let mirror = mirror(&mut stage);
    let mut texels = Vec::new();
    for _ in 0..8 {
        for column in 0..48 {
            texels.extend(match column / 16 {
                0 => [220, 20, 20, 255],
                1 => [20, 20, 220, 0],
                _ => [20, 200, 20, 255],
            });
        }
    }
    let resources = &mut stage.renderer.resources;
    let texture = resources.texture("holes", Role::Diffuse);
    resources.supply_texture(
        texture,
        PreparedTexture::of_rgba(48, 8, texels).expect("a texture"),
    );
    let material = resources.material(MaterialDesc {
        opacity: Some(0.5),
        ..MaterialDesc::of_texture(texture)
    });
    let holes = stage.model("holes", plate(Vec2::new(2.0, 1.0)), material);
    let white = stage.plate(Vec2::splat(4.0), [240, 240, 240, 255]);
    let instances = [
        mirror,
        thing(2, holes, behind(-5.0)),
        thing(3, white, behind(-6.0)),
    ];
    let seen = stage.shoot(&frame(&instances));
    seen.save("rays holes");
    let at = |x: usize| seen.pixel(x, 80);
    let (left, middle, right) = (at(120 - 15), at(120), at(120 + 15));
    let (red, green) = if is_red(left) {
        (left, right)
    } else {
        (right, left)
    };
    assert!(is_red(red) && is_green(green), "{left:?} {right:?}");
    let [r, g, b] = middle;
    assert!(r > 100 && (r - g).abs() < 30 && (g - b).abs() < 40, "{middle:?}");
}

/// Behind the camera no map of the shadows helps, so a ray has to find the shadow.
#[test]
fn what_is_mirrored_has_shadows_too() {
    let Some(gpu) = rays() else { return };
    let mut stage = Stage::on(&gpu, (240, 160), with_rays());
    let mirror = mirror(&mut stage);
    let ground = {
        let material = stage.colour([200, 200, 200, 255]);
        stage.model("ground", floor(40.0), material)
    };
    let roof = {
        let material = stage.colour([90, 90, 90, 255]);
        let (mut corners, mut indices) = floor(3.0);
        // from below it is seen too
        indices.extend([0, 2, 1, 0, 3, 2]);
        corners.iter_mut().for_each(|corner| corner.position.y = 0.0);
        stage.model("roof", (corners, indices), material)
    };
    let floor = thing(2, ground, at(0.0, -1.5, -30.0));
    let lit = stage.shoot(&frame(&[mirror.clone(), floor.clone()]));
    let shaded = stage.shoot(&frame(&[mirror, floor, thing(3, roof, at(0.0, 6.0, -12.0))]));
    lit.save("rays lit");
    shaded.save("rays shaded");
    // the lower half of the mirror shows the ground
    let darker = (82..130)
        .flat_map(|y| (40..200).map(move |x| (x, y)))
        .filter(|&(x, y)| shaded.brightness(x, y) * 3 < lit.brightness(x, y) * 2)
        .count();
    assert!(darker > 150, "{darker} pixels in the shadow");
}

/// A banner 2 m high and 1 m wide whose upper half is bent aside.
fn banner() -> Rigged {
    let corners: Vec<Vertex> = (0..12)
        .map(|index| Vertex {
            position: Vec3::new(
                if index % 2 == 0 { 0.5 } else { -0.5 },
                (index / 2) as f32 * 0.4,
                0.0,
            ),
            normal: Vec3::NEG_Z,
            uv: Vec2::ZERO,
            tangent: Vec4::new(1.0, 0.0, 0.0, 1.0),
        })
        .collect();
    let weights = corners
        .iter()
        .map(|corner| {
            let upper = if corner.position.y > 0.9 { 1.0 } else { 0.0 };
            VertexWeights {
                bones: [0, 1, 0, 0],
                weights: [1.0 - upper, upper, 0.0, 0.0],
            }
        })
        .collect();
    let indices: Vec<u32> = (0..5_u32)
        .flat_map(|row| [0, 1, 3, 0, 3, 2].map(|corner| row * 2 + corner))
        .collect();
    let mut model = Model::default();
    let geometry = Geometry::new(corners, Some(indices)).expect("sound triangles");
    let mut mesh = Submodel::new("banner", Kind::Mesh(geometry));
    mesh.passes = Passes::Opaque;
    mesh.diffuse = Vec3::new(0.9, 0.05, 0.05);
    mesh.max_distance_squared = 1e8;
    let mesh = model.add(None, mesh);
    let lower = model.add(None, Submodel::new("lower", Kind::Group));
    let mut upper = Submodel::new("upper", Kind::Group);
    upper.transform = Mat4::from_translation(Vec3::Y);
    let upper = model.add(Some(lower), upper);
    let mut rig = Rig::new(&model);
    let skeleton = rig.add_skeleton(&model, mesh, &[lower, upper]);
    rig.skins.push((mesh, Skin { skeleton, weights }));
    let quarter = glam::Quat::from_rotation_z(-std::f32::consts::FRAC_PI_2);
    rig.clips.push(Clip {
        name: "nod".into(),
        duration: 1.0,
        parts: vec![ClipPart {
            rotation: TurnTrack::new(vec![0.0, 1.0], vec![glam::Quat::IDENTITY, quarter], false),
            ..ClipPart::new(upper, rig.rest()[upper.index()])
        }],
        ..Clip::default()
    });
    rig.release(&mut model);
    Rigged {
        model,
        rig,
        ..Rigged::default()
    }
}

#[test]
fn what_follows_bones_is_mirrored_as_it_is_bent() {
    let Some(gpu) = rays() else { return };
    let mut stage = Stage::on(&gpu, (240, 160), with_rays());
    let mirror = mirror(&mut stage);
    let rigged = banner();
    let prepared = PreparedModel::rigged(&rigged, &ModelMaterials::default(), &PrepareOptions::default());
    let model = stage.supply("banner", prepared);
    let posed = |seconds: f64| -> Arc<[Mat4]> {
        let mut animator = Animator::default();
        assert!(animator.play(&rigged.rig, "nod", 0.0, Default::default()));
        let mut pose = Pose::new(&rigged.model);
        animator.apply(&rigged.rig, seconds, &mut pose);
        let pose = rigged
            .model
            .pose(&Default::default(), |id: SubmodelId| pose.motion(id));
        pose.into()
    };
    let shoot = |stage: &mut Stage, seconds: f64| {
        let thing = Instance {
            pose: Some(posed(seconds)),
            ..thing(2, model, at(0.0, -1.0, 0.0) * behind(-5.0))
        };
        stage.shoot(&frame(&[mirror.clone(), thing]))
    };
    let (straight, bent) = (shoot(&mut stage, 0.0), shoot(&mut stage, 1.0));
    straight.save("rays straight");
    bent.save("rays bent");
    let scale = 160.0 / (2.0 * 15.0 * 22.5_f32.to_radians().tan());
    let top = (80.0 - 0.8 * scale) as usize;
    assert!(is_red(straight.pixel(120, top)), "{:?}", straight.pixel(120, top));
    assert!(!is_red(bent.pixel(120, top)), "{:?}", bent.pixel(120, top));
    let aside = (0.8 * scale) as usize;
    let sides = [120 - aside, 120 + aside].map(|x| is_red(bent.pixel(x, 79)));
    assert!(sides[0] != sides[1], "the upper half lies on one side: {sides:?}");
    assert!(!is_red(straight.pixel(120 - aside, 79)) && !is_red(straight.pixel(120 + aside, 79)));
}

/// The vehicle one sits in would stand in the way of each ray, and others are mirrored only when they are near.
#[test]
fn vehicles_have_rules_of_their_own() {
    let Some(gpu) = rays() else { return };
    let mut stage = Stage::on(&gpu, (240, 160), with_rays());
    let mirror = mirror(&mut stage);
    let red = stage.plate(Vec2::splat(1.5), [220, 20, 20, 255]);
    let instances = [mirror, thing(500, red, behind(-5.0))];
    let all = Ids {
        first: 400,
        last: 600,
    };
    let mut middle = |settings: RaySettings, input: RayInput| {
        stage.renderer.set_settings(Settings {
            rays: settings,
            ..plain_settings()
        });
        let frame = Frame {
            rays: input,
            ..frame(&instances)
        };
        is_red(stage.shoot(&frame).middle())
    };
    let vehicle = RayInput {
        vehicles: Some(all),
        left_out: None,
    };
    let own = RayInput {
        vehicles: Some(all),
        left_out: Some(Ids {
            first: 500,
            last: 500,
        }),
    };
    assert!(middle(on(), vehicle) && !middle(on(), own));
    let still_only = RaySettings { fidelity: 1, ..on() };
    assert!(!middle(still_only.clone(), vehicle) && middle(still_only, RayInput::default()));
}

/// Where the picture has what is mirrored it comes from there, and the rays give only the rest.
#[test]
fn rays_fill_what_the_picture_lacks() {
    let Some(gpu) = rays() else { return };
    let picture = PictureSettings {
        reflection_steps: 128,
        ..PictureSettings::nothing()
    };
    let by = |rays: RaySettings, picture: &PictureSettings| Settings {
        rays,
        picture: picture.clone(),
        ..plain_settings()
    };
    let mut stage = Stage::on(&gpu, (240, 160), by(on(), &picture));
    let mirror = Instance {
        // it lies before the camera and mirrors what stands behind it
        transform: at(0.0, -1.0, 6.0) * DMat4::from_rotation_x(std::f64::consts::FRAC_PI_2),
        ..mirror(&mut stage)
    };
    let red = stage.plate(Vec2::new(0.8, 1.0), [220, 20, 20, 255]);
    let green = stage.plate(Vec2::new(0.8, 1.0), [20, 200, 20, 255]);
    let camera = Camera::looking_at(DVec3::ZERO, DVec3::new(0.0, -2.0, 6.0));
    // one in the picture and one over its upper edge
    let instances = [
        mirror,
        thing(2, red, at(1.0, 0.1, 9.2)),
        thing(3, green, at(-1.0, 2.0, 12.0)),
    ];
    let scene = Frame {
        camera,
        ..frame(&instances)
    };
    let both = stage.shoot(&scene);
    both.save("rays and picture");
    stage.renderer.set_settings(by(RaySettings::nothing(), &picture));
    let alone = stage.shoot(&scene);
    alone.save("rays picture alone");
    let count = |picture: &Picture, what: fn([i32; 3]) -> bool| {
        // the mirror and what is below it
        let pixels = (40..160).flat_map(|y| (0..240).map(move |x| (x, y)));
        pixels.filter(|&(x, y)| what(picture.pixel(x, y))).count()
    };
    assert!(count(&alone, is_red) > 100, "the picture mirrors what is in it");
    assert!(count(&alone, is_green) < 10 && count(&both, is_green) > 100);
    assert!(count(&both, is_red) >= count(&alone, is_red));
}

/// The setting off, or a card which can't: nothing of it is to be noticed.
#[test]
fn without_rays_the_picture_is_as_before() {
    let options = [
        GpuOptions::default(),
        GpuOptions {
            rays: true,
            ..GpuOptions::default()
        },
        // as a card which has no such thing
        GpuOptions {
            rays: true,
            modest: true,
            ..GpuOptions::default()
        },
    ];
    let mut pictures = Vec::new();
    for (options, settings) in options.iter().zip([with_rays(), plain_settings(), with_rays()]) {
        let Ok(gpu) = Gpu::headless(options) else {
            println!("SKIPPED, there is no graphics card to draw on");
            return;
        };
        if !options.rays {
            assert_eq!(gpu.rays(), RaySupport::NotAsked);
            assert!(!gpu.has(wgpu::Features::EXPERIMENTAL_RAY_QUERY));
        }
        if options.modest {
            assert_eq!(gpu.rays(), RaySupport::NoRays);
            assert!(gpu.rays().reason().is_some());
        }
        let mut stage = Stage::on(&gpu, (240, 160), settings);
        let mirror = mirror(&mut stage);
        let red = stage.plate(Vec2::splat(1.5), [220, 20, 20, 255]);
        let blue = stage.plate(Vec2::splat(0.5), [20, 20, 220, 255]);
        let instances = [
            mirror,
            thing(2, red, behind(-5.0)),
            thing(3, blue, at(1.0, 0.0, 4.0)),
        ];
        pictures.push(stage.shoot(&frame(&instances)));
    }
    assert!(!is_red(pictures[0].middle()));
    assert_eq!(pictures[0].difference(&pictures[1]), 0);
    assert!(pictures[0].difference(&pictures[2]) <= 1);
}

/// Models come and go while the rays are on: nothing is mirrored of what has gone, and another model in its place is.
#[test]
fn a_model_in_the_place_of_another_is_mirrored() {
    let Some(gpu) = rays() else { return };
    let mut stage = Stage::on(&gpu, (240, 160), with_rays());
    let mirror = mirror(&mut stage);
    let (red, green) = (stage.colour([220, 20, 20, 255]), stage.colour([20, 200, 20, 255]));
    let small: (Vec<MeshVertex>, Vec<u32>) = plate(Vec2::splat(0.3));
    let model = stage.model("changing", small, red);
    let instances = [mirror, thing(2, model, behind(-5.0))];
    let first = stage.shoot(&frame(&instances));
    assert!(is_red(first.middle()) && !is_red(first.pixel(135, 80)));
    stage.model("changing", plate(Vec2::splat(1.5)), green);
    let second = stage.shoot(&frame(&instances));
    assert!(is_green(second.middle()) && is_green(second.pixel(135, 80)));
}
