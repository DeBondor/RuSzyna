// SPDX-License-Identifier: MPL-2.0
//! Draws people of an installation of MaSzyna with the bones found in them into a PNG file, without a window: each does something, seen at
//! several moments beside each other.
//!
//! ```text
//! cargo run -p rsz-render --example view-person -- casual10,sport4 out.png --does walk --moments 8 --yaw 90
//! ```
//!
//! The installation is the folder in `RSZ_MASZYNA_DIR`. Don't put the pictures into the repository: they show the work of others.

use glam::{DMat4, DVec3, Vec2, Vec3};
use rsz_render::avatar::{Figure, Motion};
use rsz_render::capture::Offscreen;
use rsz_render::frame::Instance;
use rsz_render::material::MaterialDesc;
use rsz_render::mesh::MeshVertex;
use rsz_render::sky::{Moment, Sky};
use rsz_render::*;

#[path = "support/installation.rs"]
#[allow(dead_code)]
mod installation;

use installation::Loader;

type Failure = Box<dyn std::error::Error>;

const USAGE: &str = "view-person <name,name:texture,...> <out.png>
    --does <what>   stand, walk, run, back, aside, stairs, turn, sit, ladder, fall, climb, crouch or wave (walk)
    --moments <n>   how many beside each other (8)
    --apart <m>     how far (0.9)
    --yaw <deg>     where they are seen from: 0 the front, 90 their left side (90)
    --pitch <deg>   how much from above (4)
    --near <x>      distance (1)
    --size WxH      (1920x700)";

/// What somebody does at a share of a round.
fn motion(does: &str, share: f32) -> Result<Motion, Failure> {
    let walk = |left: f32, ahead: f32| Motion {
        walk: 1.0,
        phase: share,
        way: Vec2::new(left, ahead),
        ..Motion::default()
    };
    Ok(match does {
        "stand" => Motion::default(),
        "walk" => walk(0.0, 1.4),
        "run" => Motion {
            run: 1.0,
            ..walk(0.0, 2.7)
        },
        "back" => walk(0.0, -1.2),
        "aside" => walk(1.0, 0.0),
        "stairs" => Motion {
            slope: 0.6,
            ..walk(0.0, 1.0)
        },
        "turn" => walk(0.0, 0.0),
        "sit" => Motion {
            sit: share,
            seat: 0.45,
            ..Motion::default()
        },
        "ladder" => Motion {
            ladder: 1.0,
            rung: share,
            ..Motion::default()
        },
        "fall" => Motion {
            air: share,
            ..Motion::default()
        },
        "climb" => Motion {
            climb: share,
            ..Motion::default()
        },
        "crouch" => Motion {
            bend: share,
            ..Motion::default()
        },
        "wave" => Motion {
            wave: 1.0,
            head_yaw: 0.9 * (share - 0.5),
            ..Motion::default()
        },
        _ => return Err(USAGE.into()),
    })
}

fn main() -> Result<(), Failure> {
    let (mut plain, mut does) = (Vec::new(), String::from("walk"));
    let (mut moments, mut apart, mut yaw, mut pitch, mut near) = (8_u32, 0.9_f64, 90.0_f64, 4.0_f64, 1.0_f64);
    let mut size = (1920_u32, 700_u32);
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        let mut value = || arguments.next().ok_or(USAGE);
        match argument.as_str() {
            "--does" => does = value()?,
            "--moments" => moments = value()?.parse::<u32>()?.clamp(1, 64),
            "--apart" => apart = value()?.parse()?,
            "--yaw" => yaw = value()?.parse()?,
            "--pitch" => pitch = value()?.parse()?,
            "--near" => near = value()?.parse()?,
            "--size" => {
                let text = value()?;
                let (width, height) = text.split_once('x').ok_or(USAGE)?;
                size = (
                    width.parse::<u32>()?.clamp(16, 8192),
                    height.parse::<u32>()?.clamp(16, 8192),
                );
            }
            _ if argument.starts_with("--") => return Err(USAGE.into()),
            _ => plain.push(argument),
        }
    }
    let (yaw, pitch) = (yaw.to_radians(), pitch.to_radians());
    let [names, out] = <[String; 2]>::try_from(plain).map_err(|_| USAGE)?;
    let root = std::env::var("RSZ_MASZYNA_DIR").map_err(|_| "RSZ_MASZYNA_DIR is not set")?;
    let gpu = Gpu::headless(&GpuOptions::default())?;
    let settings = Settings {
        upload_bytes: 256 << 20,
        upload_time: f32::INFINITY,
        ..Settings::of(Quality::High)
    };
    let mut renderer = Renderer::new(&gpu, settings);
    let mut loader = Loader::new(root);
    let mut instances = Vec::new();
    // they stand across the look, whichever way it goes
    let beside = DVec3::new(yaw.cos(), 0.0, -yaw.sin());
    let count = names.split(',').count() as f64 * f64::from(moments);
    for name in names.split(',') {
        let read = |end: &str| {
            let name = name.split(':').next().unwrap_or(name);
            loader.read(&format!("models/posers/{name}_{end}"))
        };
        let (name, look) = name.split_once(':').unwrap_or((name, ""));
        let mut standing = read("st")?;
        if !look.is_empty() {
            let numbers: Vec<_> = standing.iter().map(|(id, _)| id).collect();
            for id in numbers {
                standing[id].surface = rsz_model::Surface::Material(look.to_owned());
            }
        }
        let figure = Figure::new(&standing, &read("se")?).or_else(|failure| {
            println!("{name}: {failure}, so with the bones of casual22");
            let other = |end: &str| loader.read(&format!("models/posers/casual22_{end}"));
            let like = [other("st")?, other("se")?];
            Figure::like(&standing, &read("se")?, [&like[0], &like[1]])
                .map_err(|failure| Failure::from(format!("{name}: {failure}")))
        })?;
        println!(
            "{name}: {:.2} m, off {:.1} mm",
            figure.height,
            figure.off * 1000.0
        );
        let model = loader.rigged(
            &mut renderer.resources,
            &format!("{name}{look}"),
            &figure.rigged,
            "textures/posers/",
        );
        for moment in 0..moments {
            let share = if moments > 1 {
                f64::from(moment)
                    / f64::from(if does == "walk" || does == "run" {
                        moments
                    } else {
                        moments - 1
                    })
            } else {
                1.0
            };
            let place = beside * (instances.len() as f64 - 0.5 * (count - 1.0)) * apart;
            let motion = motion(&does, share as f32)?;
            instances.push(Instance {
                pose: Some(figure.pose(&motion, moment as f32 * 1.7).into()),
                ..Instance::new(instances.len() as u64 + 1, model, DMat4::from_translation(place))
            });
        }
    }
    let grey = renderer
        .resources
        .texture("ground", rsz_render::material::Role::Diffuse);
    renderer
        .resources
        .supply_texture(grey, PreparedTexture::plain([118, 116, 110, 255]));
    let grey = renderer.resources.material(MaterialDesc::of_texture(grey));
    let mut ground = PreparedModel::default();
    let corner = |x: f32, z: f32| MeshVertex {
        position: Vec3::new(x, 0.0, z),
        normal: Vec3::Y,
        ..MeshVertex::default()
    };
    let side = 500.0;
    ground.add_mesh(
        &[
            corner(-side, -side),
            corner(-side, side),
            corner(side, side),
            corner(side, -side),
        ],
        &[0, 1, 2, 0, 2, 3],
        grey,
    );
    let ground_id = renderer.resources.model("ground");
    renderer.resources.supply_model(ground_id, ground);
    instances.push(Instance::new(0, ground_id, DMat4::IDENTITY));

    let fov = 0.35_f32;
    let aspect = f64::from(size.0) / f64::from(size.1);
    let wide = (count * apart / aspect).max(2.1);
    let distance = wide * 0.5 / f64::from(fov * 0.5).tan() * near;
    let middle = DVec3::Y * 0.92;
    let way = DVec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos());
    let camera = Camera {
        fov,
        ..Camera::looking_at(middle + way * distance, middle)
    };
    let target = Offscreen::new(&gpu, size.0, size.1);
    let sky = Sky {
        moment: Moment {
            year: 2024,
            month: 6,
            day: 21,
            hours: 9.0,
        },
        ..Sky::default()
    };
    let (mut calm, mut number) = (0, 0);
    while calm < 4 && number < 400 {
        let frame = Frame {
            camera,
            sky,
            instances: &instances,
            time: f64::from(number) / 60.0,
            cut: number < 2,
            ..Frame::default()
        };
        let stats = renderer.render(&frame, &target.target());
        let asked = loader.serve(&mut renderer.resources);
        calm = if asked == 0 && stats.uploaded == 0 {
            calm + 1
        } else {
            0
        };
        number += 1;
    }
    std::fs::write(&out, target.read(&gpu)?.to_png()?)?;
    for name in &loader.missing {
        println!("not found: {name}");
    }
    Ok(())
}
