// SPDX-License-Identifier: MPL-2.0
//! Draws the look of the track into PNG files, without a window: `cargo run --release --manifest-path crates/rsz-track/examples/track-look/Cargo.toml -- <folder> [scene...]`.
//! `--scenery <name.scn>,<x>,<y>,<z>,<tx>,<ty>,<tz>` draws a place of a scenery of the installation in RSZ_MASZYNA_DIR instead, seen
//! from one point towards another. Those pictures show the work of others and never go into the repository.

#[allow(dead_code, reason = "it loads vehicles as well")]
#[path = "../../../../rsz-render/examples/support/installation.rs"]
mod installation;
mod scenes;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use rsz_core::glam::{DMat4, DVec3, Vec2, Vec3};
use rsz_render::capture::Offscreen;
use rsz_render::frame::Instance;
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::mesh::{MeshVertex, PreparedModel};
use rsz_render::sky::{Moment, Sky};
use rsz_render::{
    Camera, Frame, Gpu, GpuOptions, MaterialId, ModelId, PreparedTexture, Quality, Renderer, Settings,
};
use rsz_scenery::Entry;
use rsz_text::Diagnostics;
use rsz_track::look::{Chunk, ChunkId, Level, Look, Mesh, Options, Shape, Surface};
use rsz_track::mesh::TextureInfo;
use rsz_track::{Network, NoNames};
use rsz_vfs::{Layer, LayerSource, Vfs};

type Failure = Box<dyn std::error::Error>;

struct Stage {
    gpu: Gpu,
    renderer: Renderer,
    surfaces: HashMap<Surface, MaterialId>,
    shapes: HashMap<(Shape, Level), ModelId>,
    count: usize,
    loader: Option<installation::Loader>,
}

fn noise(x: u32, y: u32) -> u8 {
    let mut state = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77);
    state = (state ^ (state >> 15)).wrapping_mul(0x2c1b_3c6d);
    (state >> 24) as u8
}

impl Stage {
    fn new(loader: Option<installation::Loader>) -> Result<Self, Failure> {
        let gpu = Gpu::headless(&GpuOptions::default())?;
        let renderer = Renderer::new(&gpu, Settings::of(Quality::High));
        Ok(Self {
            gpu,
            renderer,
            surfaces: HashMap::new(),
            shapes: HashMap::new(),
            count: 0,
            loader,
        })
    }

    fn texture(
        &mut self,
        name: &str,
        role: Role,
        size: (u32, u32),
        texels: Vec<u8>,
    ) -> Result<rsz_render::TextureId, Failure> {
        let resources = &mut self.renderer.resources;
        let id = resources.texture(name, role);
        let texture =
            PreparedTexture::of_rgba(size.0, size.1, texels).ok_or("a picture of the wrong size")?;
        resources.supply_texture(id, texture);
        Ok(id)
    }

    fn surface(&mut self, surface: Surface) -> Result<MaterialId, Failure> {
        if let Some(known) = self.surfaces.get(&surface) {
            return Ok(*known);
        }
        let picture = surface.picture();
        let size = (picture.width, picture.height);
        let colour = self.texture(&format!("{surface:?}"), Role::Diffuse, size, picture.colour)?;
        let gloss = self.texture(&format!("{surface:?} gloss"), Role::Gloss, size, picture.gloss)?;
        let desc = MaterialDesc {
            features: Features::GLOSS,
            specular: Some(1.0),
            reflection: 0.6,
            glossiness: 1.0,
            ..MaterialDesc::default()
        };
        let id = self
            .renderer
            .resources
            .material(desc.with(Role::Diffuse, colour).with(Role::Gloss, gloss));
        self.surfaces.insert(surface, id);
        Ok(id)
    }

    /// Stones for the scenes made here, the real one for a scenery.
    fn ballast(&mut self, name: &str) -> Result<MaterialId, Failure> {
        if let Some(loader) = &mut self.loader
            && let Some(id) = loader.material(&mut self.renderer.resources, "textures/", name)
        {
            return Ok(id);
        }
        let texels = (0..256 * 256)
            .flat_map(|i| {
                let (x, y) = (i % 256, i / 256);
                let shade = 45 + noise(x / 4 + y / 5, y / 4) / 4 + noise(x, y) / 9;
                [shade, shade - 6, shade - 14, 255]
            })
            .collect();
        let id = self.texture("stones", Role::Diffuse, (256, 256), texels)?;
        Ok(self.renderer.resources.material(MaterialDesc::of_texture(id)))
    }

    fn model(&mut self, meshes: &[(MaterialId, &Mesh)]) -> ModelId {
        let mut model = PreparedModel::default();
        for (material, mesh) in meshes {
            let vertices: Vec<MeshVertex> = (mesh.vertices.iter())
                .map(|vertex| MeshVertex {
                    position: vertex.position,
                    normal: vertex.normal,
                    uv: vertex.uv,
                })
                .collect();
            model.add_mesh(&vertices, &mesh.indices, *material);
        }
        self.count += 1;
        let id = self.renderer.resources.model(&format!("made {}", self.count));
        self.renderer.resources.supply_model(id, model);
        id
    }

    /// The instances of a built chunk.
    fn put(&mut self, chunk: &Chunk, level: Level, instances: &mut Vec<Instance>) -> Result<(), Failure> {
        let mut meshes = Vec::new();
        for (surface, mesh) in &chunk.batches {
            meshes.push((self.surface(*surface)?, mesh));
        }
        for bed in &chunk.ballast {
            meshes.push((self.ballast(&bed.texture)?, &bed.mesh));
        }
        let place = DMat4::from_translation(chunk.origin);
        if !meshes.is_empty() {
            let model = self.model(&meshes);
            instances.push(Instance::new(0, model, place));
        }
        for places in &chunk.places {
            let key = (places.shape, level);
            let model = match self.shapes.get(&key) {
                Some(known) => *known,
                None => {
                    let material = self.surface(places.shape.surface())?;
                    let model = self.model(&[(material, &places.shape.mesh(level))]);
                    self.shapes.insert(key, model);
                    model
                }
            };
            instances.extend(
                places
                    .at
                    .iter()
                    .map(|at| Instance::new(0, model, place * at.as_dmat4())),
            );
        }
        Ok(())
    }

    fn ground(&mut self, height: f64) -> Result<Instance, Failure> {
        let texels = (0..64 * 64)
            .flat_map(|i| [70 + noise(i % 64, i / 64) / 8, 88, 52, 255])
            .collect();
        let grass = self.texture("grass", Role::Diffuse, (64, 64), texels)?;
        let material = self.renderer.resources.material(MaterialDesc::of_texture(grass));
        let corner = |x: f32, z: f32| rsz_track::mesh::Vertex {
            position: Vec3::new(x, 0.0, z),
            normal: Vec3::Y,
            uv: Vec2::new(x, z),
        };
        let mesh = Mesh {
            vertices: vec![
                corner(-400.0, -400.0),
                corner(-400.0, 400.0),
                corner(400.0, 400.0),
                corner(400.0, -400.0),
            ],
            indices: vec![0, 1, 2, 0, 2, 3],
        };
        let model = self.model(&[(material, &mesh)]);
        Ok(Instance::new(
            0,
            model,
            DMat4::from_translation(DVec3::new(0.0, height, 0.0)),
        ))
    }

    fn picture(&mut self, instances: &[Instance], camera: Camera, path: &PathBuf) -> Result<(), Failure> {
        let (width, height) = (1280, 720);
        let target = Offscreen::new(&self.gpu, width, height);
        for number in 0..12 {
            if let Some(loader) = &mut self.loader {
                loader.serve(&mut self.renderer.resources);
            }
            let frame = Frame {
                camera,
                time: 10.0 + f64::from(number) / 60.0,
                elapsed: 1.0 / 60.0,
                sky: Sky {
                    moment: Moment {
                        year: 2026,
                        month: 6,
                        day: 14,
                        hours: 8.0,
                    },
                    ..Sky::default()
                },
                instances,
                cut: number == 1,
                ..Frame::default()
            };
            self.renderer.render(&frame, &target.target());
        }
        let picture = target.read(&self.gpu)?;
        image::save_buffer(
            path,
            &picture.rgba,
            width,
            height,
            image::ExtendedColorType::Rgba8,
        )?;
        println!("{}", path.display());
        Ok(())
    }
}

/// The stones made here cover 2.5 m.
fn info() -> TextureInfo {
    TextureInfo {
        length: Some(2.5),
        ..TextureInfo::default()
    }
}

/// A view: its name, from where, and to where.
type View = (&'static str, [f64; 3], [f64; 3]);

/// The chunks around a place as instances, with the switches thrown to a path.
fn build(
    stage: &mut Stage,
    look: &Look,
    network: &Network,
    at: DVec3,
    level: Option<Level>,
) -> Result<Vec<Instance>, Failure> {
    let mut instances = Vec::new();
    for (index, chunk) in look.chunks().iter().enumerate() {
        let distance = chunk.centre.distance(at) - chunk.radius;
        let level = level.unwrap_or(match distance {
            d if d < 60.0 => Level::Near,
            d if d < 300.0 => Level::Middle,
            _ => Level::Far,
        });
        if distance > 1500.0 {
            continue;
        }
        let built = look.build(ChunkId(index as u32), level);
        stage.put(&built, level, &mut instances)?;
        for switch in &built.switches {
            let mesh = look.moving(*switch, &network.blades(*switch), level, built.origin);
            let steel = stage.surface(Surface::Steel)?;
            let model = stage.model(&[(steel, &mesh)]);
            instances.push(Instance::new(0, model, DMat4::from_translation(built.origin)));
        }
    }
    Ok(instances)
}

fn draw(
    stage: &mut Stage,
    folder: &std::path::Path,
    name: &str,
    scene: &scenes::Scene,
    views: &[View],
) -> Result<(), Failure> {
    let mut network = scene.network();
    let look = Look::new(&network, &scene.entries, &|_| info(), Options::default());
    let switches: Vec<_> = (0..network.tracks().len())
        .map(rsz_core::TrackId::from)
        .filter(|id| network.tracks()[id.index()].kind == rsz_scenery::TrackKind::Switch)
        .collect();
    let ground = stage.ground(-0.35)?;
    for set in 0..if switches.is_empty() { 1 } else { 2 } {
        for switch in &switches {
            network.throw(*switch, set, 0.0, -1.0, &mut Vec::new());
        }
        for _ in 0..1000 {
            network.update(0.01, &mut Vec::new());
        }
        for (view, from, to) in views {
            let mut instances = build(stage, &look, &network, DVec3::from(*from), None)?;
            instances.push(ground.clone());
            let mut camera = Camera::looking_at(DVec3::from(*from), DVec3::from(*to));
            camera.near = 0.05;
            stage.picture(
                &instances,
                camera,
                &folder.join(format!("{name}-{view}-{set}.png")),
            )?;
        }
    }
    Ok(())
}

fn scenery(folder: &std::path::Path, what: &str) -> Result<(), Failure> {
    let root = PathBuf::from(std::env::var_os("RSZ_MASZYNA_DIR").ok_or("RSZ_MASZYNA_DIR is not set")?);
    let mut parts = what.split(',');
    let name = parts.next().unwrap_or("td.scn");
    let numbers: Vec<f64> = parts.map(str::parse).collect::<Result<_, _>>()?;
    let [x, y, z, tx, ty, tz] = numbers[..] else {
        return Err("six numbers are needed after the name of the scenery".into());
    };
    let layer = Layer::scan(LayerSource::installation(&root))?;
    let files = Vfs::new(vec![Arc::new(layer)])?;
    let read = rsz_scenery::Scenery::read(
        &files,
        name,
        &rsz_scenery::Options::default(),
        &Diagnostics::default(),
    )?;
    let entries: Vec<Entry> = read.entries;
    let network = Network::new(
        &entries,
        &NoNames,
        rsz_track::Settings::default(),
        &Diagnostics::default(),
    );
    let look = Look::new(
        &network,
        &entries,
        &|_| TextureInfo::default(),
        Options::default(),
    );
    let mut stage = Stage::new(Some(installation::Loader::new(root)))?;
    let (from, to) = (DVec3::new(x, y, z), DVec3::new(tx, ty, tz));
    let instances = build(&mut stage, &look, &network, from, None)?;
    let mut camera = Camera::looking_at(from, to);
    camera.near = 0.05;
    stage.picture(&instances, camera, &folder.join("scenery.png"))
}

fn main() -> Result<(), Failure> {
    let mut arguments = std::env::args().skip(1);
    let folder = PathBuf::from(arguments.next().ok_or("where should the pictures go?")?);
    std::fs::create_dir_all(&folder)?;
    let wanted: Vec<String> = arguments.collect();
    if let [flag, what] = &wanted[..]
        && flag == "--scenery"
    {
        return scenery(&folder, what);
    }
    let mut stage = Stage::new(None)?;
    type Row = (&'static str, fn() -> scenes::Scene, &'static [View]);
    let all: [Row; 9] = [
        (
            "straight",
            scenes::straight,
            &[
                ("low", [1.6, 1.4, 20.0], [0.0, 0.0, 26.0]),
                ("joint", [-0.1, 0.55, 23.9], [-0.75, 0.05, 25.05]),
                ("stop", [-1.5, 2.2, 9.0], [-3.0, 0.8, 0.0]),
            ],
        ),
        (
            "curve",
            scenes::curve,
            &[
                ("ahead", [0.0, 2.8, 30.0], [3.0, 0.0, 70.0]),
                ("across", [1.6, 1.0, 38.0], [0.8, 0.1, 46.0]),
            ],
        ),
        (
            "switch",
            scenes::switch,
            &[
                ("blades", [0.6, 1.3, 18.6], [0.1, 0.15, 21.5]),
                ("frog", [2.4, 1.3, 36.5], [0.85, 0.15, 39.8]),
                ("nose", [1.0, 2.2, 42.3], [0.86, 0.0, 43.6]),
                ("above", [0.9, 22.0, 33.0], [0.9, 0.0, 33.1]),
                ("tip", [0.35, 0.45, 19.6], [-0.7, 0.15, 21.2]),
            ],
        ),
        (
            "movable",
            scenes::movable,
            &[("frog", [1.0, 2.2, 41.3], [0.8, 0.0, 42.6])],
        ),
        (
            "crossover",
            scenes::crossover,
            &[("above", [2.4, 30.0, 46.0], [2.4, 0.0, 46.1])],
        ),
        (
            "slip",
            scenes::double_slip,
            &[
                ("above", [0.0, 20.0, 34.0], [0.0, 0.0, 34.1]),
                ("obtuse", [2.2, 1.6, 37.0], [0.0, 0.1, 40.2]),
                ("acute", [0.3, 1.8, 25.6], [0.0, 0.0, 27.0]),
            ],
        ),
        (
            "diamond",
            || scenes::crossing(6.34),
            &[
                ("obtuse", [1.9, 1.2, 38.2], [0.3, 0.1, 40.2]),
                ("acute", [0.3, 1.8, 25.6], [0.0, 0.0, 27.0]),
                ("above", [0.0, 24.0, 40.0], [0.0, 0.0, 40.1]),
            ],
        ),
        (
            "middle",
            || scenes::crossing(35.0),
            &[("above", [2.2, 3.0, 37.5], [0.0, 0.0, 40.1])],
        ),
        (
            "wide",
            || scenes::crossing(75.0),
            &[
                ("low", [2.4, 2.0, 38.0], [0.0, 0.0, 40.1]),
                ("above", [0.0, 8.0, 40.0], [0.0, 0.0, 40.05]),
            ],
        ),
    ];
    for (name, scene, views) in all {
        if wanted.is_empty() || wanted.iter().any(|one| one == name) {
            draw(&mut stage, &folder, name, &scene(), views)?;
        }
    }
    Ok(())
}
