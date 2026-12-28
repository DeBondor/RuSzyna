// SPDX-License-Identifier: MPL-2.0
//! Draws a model of an installation of MaSzyna into a PNG file, without a window:
//!
//! ```text
//! cargo run --release -p rsz-render --example view-model -- dynamic/pkp/x/body.e3d out.png --skin name --yaw 30
//! ```
//!
//! The installation is the folder in `RSZ_MASZYNA_DIR`. Don't put the pictures into the repository: they show the work of others.

use glam::{DMat4, DVec3, Vec3};
use rsz_render::capture::Offscreen;
use rsz_render::frame::{Instance, SubmodelState, Surrounding};
use rsz_render::material::MaterialDesc;
use rsz_render::mesh::MeshVertex;
use rsz_render::sky::{Moment, Sky};
use rsz_render::*;

#[path = "support/installation.rs"]
mod installation;

use installation::Loader;

type Failure = Box<dyn std::error::Error>;

const USAGE: &str = "view-model <model.e3d, from the installation> <out.png>
    --folder <f>    folder of the materials, from the installation (that of the model)
    --skin <name>   material of the replaceable skins
    --with <model>  another model at the same place, such as a cab; any number of times
    --yaw <deg>     where it is seen from: 0 the front, 90 its left side (35)
    --pitch <deg>   how much from above (8)
    --near <x>      distance, 1 fits the whole model (1)
    --eye x,y,z --look x,y,z   the camera in the frame of the model instead
    --size WxH      (1280x720)
    --time <s>      seconds since the start, for what moves by itself (0)
    --hour <h>      hours of UTC on the 21st of June (9)
    --clouds <c>    0 to 2 (0)
    --quality low|medium|high|ultra
    --lights        the lit parts of the lamps are shown
    --list          tells the submodels";

struct Wish {
    model: String,
    out: String,
    folder: Option<String>,
    skin: Option<String>,
    with: Vec<String>,
    yaw: f64,
    pitch: f64,
    near: f64,
    eye: Option<DVec3>,
    look: Option<DVec3>,
    size: (u32, u32),
    time: f64,
    hour: f64,
    clouds: f32,
    quality: Quality,
    lights: bool,
    list: bool,
}

fn place(text: &str) -> Result<DVec3, Failure> {
    let numbers = text
        .split(',')
        .map(|number| number.trim().parse())
        .collect::<Result<Vec<f64>, _>>()?;
    match numbers[..] {
        [x, y, z] => Ok(DVec3::new(x, y, z)),
        _ => Err("a place is x,y,z".into()),
    }
}

fn wish() -> Result<Wish, Failure> {
    let mut wish = Wish {
        model: String::new(),
        out: String::new(),
        folder: None,
        skin: None,
        with: Vec::new(),
        yaw: 35.0,
        pitch: 8.0,
        near: 1.0,
        eye: None,
        look: None,
        size: (1280, 720),
        time: 0.0,
        hour: 9.0,
        clouds: 0.0,
        quality: Quality::High,
        lights: false,
        list: false,
    };
    let mut plain = Vec::new();
    let mut arguments = std::env::args().skip(1);
    while let Some(argument) = arguments.next() {
        let mut value = || {
            arguments
                .next()
                .ok_or_else(|| format!("{argument} needs a value"))
        };
        match argument.as_str() {
            "--folder" => wish.folder = Some(value()?),
            "--skin" => wish.skin = Some(value()?),
            "--with" => wish.with.push(value()?),
            "--yaw" => wish.yaw = value()?.parse()?,
            "--pitch" => wish.pitch = value()?.parse()?,
            "--near" => wish.near = value()?.parse()?,
            "--eye" => wish.eye = Some(place(&value()?)?),
            "--look" => wish.look = Some(place(&value()?)?),
            "--size" => {
                let text = value()?;
                let (width, height) = text.split_once('x').ok_or("the size is WxH")?;
                wish.size = (
                    width.parse::<u32>()?.clamp(16, 8192),
                    height.parse::<u32>()?.clamp(16, 8192),
                );
            }
            "--time" => wish.time = value()?.parse()?,
            "--hour" => wish.hour = value()?.parse()?,
            "--clouds" => wish.clouds = value()?.parse()?,
            "--quality" => {
                wish.quality = match value()?.as_str() {
                    "low" => Quality::Low,
                    "medium" => Quality::Medium,
                    "high" => Quality::High,
                    "ultra" => Quality::Ultra,
                    _ => return Err("low, medium, high or ultra".into()),
                }
            }
            "--lights" => wish.lights = true,
            "--list" => wish.list = true,
            _ if argument.starts_with("--") => return Err(USAGE.into()),
            _ => plain.push(argument),
        }
    }
    let [model, out] = <[String; 2]>::try_from(plain).map_err(|_| USAGE)?;
    (wish.model, wish.out) = (model, out);
    Ok(wish)
}

/// The path of a model as the loader takes it.
fn stem(path: &str) -> String {
    let path = path.replace('\\', "/");
    let short = path.strip_suffix(".e3d").or_else(|| path.strip_suffix(".t3d"));
    short.unwrap_or(&path).to_owned()
}

fn main() -> Result<(), Failure> {
    let wish = wish()?;
    let root = std::env::var("RSZ_MASZYNA_DIR").map_err(|_| "RSZ_MASZYNA_DIR is not set")?;
    let gpu = Gpu::headless(&GpuOptions::default())?;
    let settings = Settings {
        upload_bytes: 256 << 20,
        upload_time: f32::INFINITY,
        ..Settings::of(wish.quality)
    };
    let mut renderer = Renderer::new(&gpu, settings);
    let mut loader = Loader::new(root);
    let model = stem(&wish.model);
    let folder = match &wish.folder {
        Some(folder) => format!("{}/", folder.trim_end_matches(['/', '\\']).replace('\\', "/")),
        None => model
            .rfind('/')
            .map_or(String::new(), |slash| model[..=slash].to_owned()),
    };
    let skins = match &wish.skin {
        Some(name) => loader.skins(&mut renderer.resources, &folder, name),
        None => [None; 4],
    };
    let mut instances = Vec::new();
    let mut bounds = None;
    for (number, path) in std::iter::once(&model).chain(&wish.with).enumerate() {
        let (id, model) = loader.model(&mut renderer.resources, &stem(path), &folder)?;
        let mut states = Vec::new();
        if wish.list {
            for part in model.parts(|_| true) {
                let Some(at) = part.bounds() else { continue };
                let submodel = part.submodel;
                println!(
                    "{:?} {:?} {:?} {:.1} to {:.1} visible {} moves {} {:?} shown from {} to {}",
                    submodel.name,
                    submodel.surface,
                    submodel.passes,
                    at.min,
                    at.max,
                    submodel.visible,
                    submodel.animated,
                    submodel.animation,
                    submodel.min_distance_squared.sqrt(),
                    submodel.max_distance_squared.sqrt()
                );
            }
        }
        for (id, submodel) in model.iter() {
            let name = submodel.name.to_ascii_lowercase();
            if wish.lights && name.ends_with("_on") {
                states.push(SubmodelState {
                    submodel: id.index() as u32,
                    visible: Some(true),
                    ..SubmodelState::default()
                });
            } else if wish.lights && name.ends_with("_off") {
                states.push(SubmodelState {
                    submodel: id.index() as u32,
                    visible: Some(false),
                    ..SubmodelState::default()
                });
            }
        }
        bounds = bounds.or(model.bounds());
        instances.push(Instance {
            skins,
            states: states.into(),
            place: if number == 0 {
                Surrounding::Open
            } else {
                Surrounding::Inside
            },
            ..Instance::new(number as u64 + 1, id, DMat4::IDENTITY)
        });
    }
    let bounds: rsz_model::Aabb = bounds.ok_or("the model is empty")?;
    let (low, high) = (bounds.min.as_dvec3(), bounds.max.as_dvec3());

    // something to stand on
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
    let side = 2000.0;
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
    instances.push(Instance::new(
        0,
        ground_id,
        DMat4::from_translation(DVec3::Y * (low.y.min(0.0) - 0.01)),
    ));

    let (middle, half) = ((low + high) * 0.5, (high - low) * 0.5);
    let (yaw, pitch) = (wish.yaw.to_radians(), wish.pitch.to_radians());
    let way = DVec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos());
    let mut camera = Camera {
        fov: 0.6,
        ..Camera::default()
    };
    // how wide the model looks from there
    let wide = half.x * yaw.cos().abs() + half.z * yaw.sin().abs();
    let deep = half.x * yaw.sin().abs() + half.z * yaw.cos().abs();
    let tan = f64::from(camera.fov * 0.5).tan();
    let aspect = f64::from(wish.size.0) / f64::from(wish.size.1);
    let distance = ((wide / aspect).max(half.y) / tan * 1.1 + deep) * wish.near;
    let (eye, look) = (
        wish.eye.unwrap_or(middle + way * distance),
        wish.look.unwrap_or(middle),
    );
    camera = Camera {
        fov: if wish.eye.is_some() { 1.0 } else { camera.fov },
        ..Camera::looking_at(eye, look)
    };

    let target = Offscreen::new(&gpu, wish.size.0, wish.size.1);
    let sky = Sky {
        moment: Moment {
            year: 2024,
            month: 6,
            day: 21,
            hours: wish.hour,
        },
        overcast: wish.clouds,
        ..Sky::default()
    };
    let mut stats = Stats::default();
    // the first frame tells which textures are seen
    let mut calm = 0;
    let mut number = 0;
    while calm < 4 && number < 400 {
        let frame = Frame {
            camera,
            sky,
            instances: &instances,
            time: wish.time + f64::from(number) / 60.0,
            cut: number < 2,
            ..Frame::default()
        };
        stats = renderer.render(&frame, &target.target());
        let asked = loader.serve(&mut renderer.resources);
        calm = if asked == 0 && stats.uploaded == 0 {
            calm + 1
        } else {
            0
        };
        number += 1;
    }
    let picture = target.read(&gpu)?;
    std::fs::write(&wish.out, picture.to_png()?)?;
    let size = high - low;
    println!(
        "{} | {:.1} x {:.1} x {:.1} m | {number} frames, {:.2?} of reading",
        gpu.name(),
        size.x,
        size.y,
        size.z,
        loader.reading
    );
    println!("{:?} {:?}", stats.counts, renderer.resources.holdings());
    let mut missing: Vec<_> = loader.missing.iter().collect();
    missing.sort();
    for name in missing {
        println!("not found: {name}");
    }
    Ok(())
}
