// SPDX-License-Identifier: MPL-2.0
//! What is on the glass of a cab: src/windscreen.

mod common;
#[allow(dead_code, reason = "the example `view-model` takes the rest")]
#[path = "../examples/support/installation.rs"]
mod installation;

use common::*;
use glam::{DMat4, DVec3, Vec2, Vec3, Vec4};
use rsz_render::frame::{Instance, Surrounding, Weather};
use rsz_render::material::{Features, MaterialDesc, Role};
use rsz_render::windscreen::{Blade, Panes, WetCab, WindscreenInput, WindscreenSettings};
use rsz_render::*;

/// How many pixels differ much from their neighbours to the right.
fn edges(picture: &Picture, by: i32) -> usize {
    let (width, height) = (picture.width, picture.height);
    (0..(width - 1) * height)
        .map(|index| (index % (width - 1), index / (width - 1)))
        .filter(|&(x, y)| (picture.brightness(x, y) - picture.brightness(x + 1, y)).abs() > by)
        .count()
}

#[test]
fn drops_stand_on_the_glass_only_when_it_rains() {
    // glass nobody knows the cab of has plain drops, at every level
    for water in [false, true] {
        // the rain in the air is left out, to see that on the glass
        let Some(mut stage) = Stage::new(
            (128, 128),
            Settings {
                precipitation: 0,
                windscreen: WindscreenSettings {
                    water,
                    ..WindscreenSettings::default()
                },
                ..plain_settings()
            },
        ) else {
            return;
        };
        let red = stage.plate(Vec2::splat(20.0), [200, 30, 30, 255]);
        let resources = &mut stage.renderer.resources;
        let clear = resources.texture("clear glass", Role::Diffuse);
        resources.supply_texture(clear, PreparedTexture::plain([255, 255, 255, 0]));
        let material = resources.material(MaterialDesc {
            features: Features::WIPED,
            opacity: Some(0.0),
            special: Vec4::new(14.0, 1.0, 0.0, 0.0),
            ..MaterialDesc::of_texture(clear)
        });
        let glass = stage.model("glass", plate(Vec2::splat(0.6)), material);
        let behind = thing(1, red, at(0.0, 0.0, 20.0));
        let mut shoot = |instances: &[frame::Instance], rain| {
            stage.shoot(&Frame {
                camera: north(),
                sky: noon(),
                instances,
                weather: Weather {
                    rain,
                    ..Weather::default()
                },
                ..Frame::default()
            })
        };
        let pane = thing(2, glass, at(0.0, 0.0, 1.2));
        let (without, without_in_rain) = (
            shoot(std::slice::from_ref(&behind), 0.0),
            shoot(std::slice::from_ref(&behind), 1.0),
        );
        let instances = [behind, pane];
        let (dry, wet) = (shoot(&instances, 0.0), shoot(&instances, 1.0));
        wet.save("glass in the rain");
        let clean = dry.changed(&without, 25);
        assert!(clean < 100, "clean glass hides nothing: {clean} pixels");
        // what is behind is of one colour, so all edges are those of drops
        assert!(edges(&dry, 25) < 10 && edges(&without_in_rain, 25) < 10);
        assert!(edges(&wet, 25) > 1000, "{} edges of drops", edges(&wet, 25));
        let reds = (0..128 * 128).filter(|index| {
            let [r, g, b] = wet.pixel(index % 128, index / 128);
            r > g + 30 && r > b + 30
        });
        assert!(
            reds.count() > 128 * 128 / 2,
            "most of what is behind is still seen"
        );
    }
}

/// Half of the width and height of the windscreen of the tests, metres, and how far before the driver it is.
const HALF: Vec2 = Vec2::new(0.8, 0.45);
const AHEAD: f64 = 1.0;
/// A pixel is less than 2 mm of the glass, as it is for a driver: from farther away drops are too small to be told apart. The parts of a picture
/// are given for one of 320 x 180.
const SIZE: (u32, u32) = (960, 540);

/// A cab which is nothing but a windscreen, before a board with bright and dark squares.
struct Cab {
    stage: Stage,
    panes: Panes,
    instances: [Instance; 2],
    /// Where the camera is and looks to.
    view: [DVec3; 2],
}

/// What goes on in a number of frames.
#[derive(Clone, Copy, Debug)]
struct Going<'a> {
    rain: f32,
    snow: f32,
    seconds: f32,
    /// Seconds in which a wiper goes to and fro; 0: there is none.
    wipe: f32,
    by_mask: bool,
    change: WetCab<'a>,
}

impl Cab {
    fn new(settings: Settings, mask: bool) -> Option<Self> {
        let mut stage = Stage::new(SIZE, settings)?;
        let resources = &mut stage.renderer.resources;
        // squares of 0.5 m, 10 m away
        let squares = resources.texture("squares", Role::Diffuse);
        let texels = (0..64 * 64)
            .flat_map(|index| {
                let light = (index % 64 + index / 64) % 2 == 0;
                if light { [210, 200, 60, 255] } else { [30, 40, 90, 255] }
            })
            .collect();
        let texels = PreparedTexture::of_rgba(64, 64, texels).expect("the numbers fit");
        resources.supply_texture(squares, texels);
        let squares = resources.material(MaterialDesc::of_texture(squares));
        let clear = resources.texture("clear glass", Role::Diffuse);
        resources.supply_texture(clear, PreparedTexture::plain([255, 255, 255, 0]));
        // the wiper goes from the left to the right of the picture and reaches the lower three quarters. The picture is read as one of
        // colours, so its numbers are those of sRGB
        let field = resources.texture("field", Role::Mask);
        let encoded = |value: f32| {
            let value = if value <= 0.003_130_8 {
                value * 12.92
            } else {
                1.055 * value.powf(1.0 / 2.4) - 0.055
            };
            (value * 255.0).round() as u8
        };
        let rows = 64;
        let texels = (0..256 * rows)
            .flat_map(|index| {
                let along = (index % 256) as f32 / 255.0;
                let there = index / 256 >= rows / 4;
                [if there { encoded(along).max(8) } else { 0 }, 0, 0, 0]
            })
            .collect();
        resources.supply_texture(
            field,
            PreparedTexture::of_rgba(256, rows as u32, texels).expect("the numbers fit"),
        );
        let mut desc = MaterialDesc {
            // it is looked at from both sides
            features: Features::WIPED | Features::TWO_SIDED,
            opacity: Some(0.0),
            special: Vec4::new(200.0, 1.0, 0.0, 0.0),
            ..MaterialDesc::of_texture(clear)
        };
        if mask {
            desc = desc.with(Role::Mask, field);
        }
        let glass = resources.material(desc);
        let (corners, indices) = plate(HALF);
        let triangles = indices.as_chunks::<3>().0.iter().map(|which| {
            let corner = |index: u32| corners[index as usize];
            (
                which.map(|index| corner(index).position + Vec3::Z * AHEAD as f32),
                // the picture has its first row on top
                which.map(|index| Vec2::new(corner(index).uv.x, 1.0 - corner(index).uv.y)),
            )
        });
        let panes = Panes::of_mesh(triangles, Vec3::ZERO, mask.then_some(field));
        assert_eq!(panes.list().len(), 1);
        let board = stage.model("board", plate(Vec2::splat(16.0)), squares);
        let mut mesh = plate(HALF);
        for corner in &mut mesh.0 {
            corner.uv.y = 1.0 - corner.uv.y;
        }
        let glass = stage.model("glass", mesh, glass);
        Some(Self {
            panes,
            instances: [
                thing(1, board, at(0.0, 0.0, 10.0)),
                Instance {
                    place: Surrounding::Inside,
                    ..thing(2, glass, at(0.0, 0.0, AHEAD))
                },
            ],
            view: [DVec3::ZERO, DVec3::Z],
            stage,
        })
    }

    /// Lets time go by in steps of a 30th of a second and gives the last picture.
    fn go(&mut self, going: &Going<'_>) -> Picture {
        let steps = (going.seconds * 30.0).ceil() as u32;
        for step in 0..steps.max(1) {
            let time = step as f32 / 30.0;
            // to and fro, and it ends where it began
            let phase = if going.wipe > 0.0 {
                let turn = (time / going.wipe).fract();
                1.0 - (turn * 2.0 - 1.0).abs()
            } else {
                0.0
            };
            let blade_x = HALF.x * (1.0 - 2.0 * phase);
            let blades = [Blade {
                from: Vec3::new(blade_x, -HALF.y, AHEAD as f32),
                to: Vec3::new(blade_x, HALF.y * 0.5, AHEAD as f32),
            }];
            let wipes = going.wipe > 0.0;
            let cab = WetCab {
                panes: &self.panes,
                wipers: [(wipes && going.by_mask).then_some(phase), None, None, None],
                blades: if wipes && !going.by_mask { &blades } else { &[] },
                ..going.change
            };
            self.stage.draw(&Frame {
                camera: Camera {
                    fov: 0.8,
                    ..Camera::looking_at(self.view[0], self.view[1])
                },
                sky: noon(),
                elapsed: 1.0 / 30.0,
                instances: &self.instances,
                weather: Weather {
                    rain: going.rain,
                    snow: going.snow,
                    ..Weather::default()
                },
                windscreen: WindscreenInput { cab: Some(cab) },
                ..Frame::default()
            });
        }
        self.stage.read()
    }
}

fn quiet(panes: &Panes) -> Going<'_> {
    Going {
        rain: 0.0,
        snow: 0.0,
        seconds: 0.2,
        wipe: 0.0,
        by_mask: false,
        change: WetCab::new(DMat4::IDENTITY, panes),
    }
}

fn settings() -> Settings {
    Settings {
        precipitation: 0,
        ..plain_settings()
    }
}

/// Average difference of two pictures in a part, in all channels.
fn change(a: &Picture, b: &Picture, x: std::ops::Range<usize>, y: std::ops::Range<usize>) -> f32 {
    let scale = a.width / 320;
    let (x, y) = (x.start * scale..x.end * scale, y.start * scale..y.end * scale);
    let count = (x.len() * y.len()) as f32;
    y.flat_map(|y| x.clone().map(move |x| (x, y)))
        .map(|(x, y)| {
            let (a, b) = (a.pixel(x, y), b.pixel(x, y));
            (0..3).map(|at| (a[at] - b[at]).abs()).sum::<i32>() as f32
        })
        .sum::<f32>()
        / count
}

/// How much squares of 15 pixels differ from each other in their brightness: the standard deviation.
fn contrast(picture: &Picture) -> f32 {
    let blocks: Vec<f32> = (4..picture.height / 15 - 4)
        .flat_map(|y| (4..picture.width / 15 - 4).map(move |x| (x * 15, y * 15)))
        .map(|(x, y)| picture.average(x..x + 15, y..y + 15))
        .collect();
    let mean = blocks.iter().sum::<f32>() / blocks.len() as f32;
    let sum: f32 = blocks.iter().map(|block| (block - mean).powi(2)).sum();
    (sum / blocks.len() as f32).sqrt()
}

#[test]
fn wipers_wipe_where_their_blades_pass() {
    let panes = Panes::default();
    for by_mask in [false, true] {
        let Some(mut cab) = Cab::new(settings(), by_mask) else {
            return;
        };
        let rain = Going {
            rain: 1.0,
            ..quiet(&panes)
        };
        let dry = cab.go(&quiet(&panes));
        let wet = cab.go(&Going { seconds: 12.0, ..rain });
        let wiped = cab.go(&Going {
            seconds: 6.0,
            wipe: 1.0,
            by_mask,
            ..rain
        });
        dry.save("windscreen dry");
        wet.save("windscreen wet");
        wiped.save(&format!("windscreen wiped by mask {by_mask}"));
        // the glass reaches over the whole picture; the blade goes from its foot to three quarters of its height
        let swept = (60..260, 90..170);
        let above = (60..260, 2..38);
        let of = |picture: &Picture, (x, y): &(std::ops::Range<usize>, std::ops::Range<usize>)| {
            change(picture, &dry, x.clone(), y.clone())
        };
        assert!(of(&wet, &swept) > 25.0 && of(&wet, &above) > 25.0, "{} {}", of(&wet, &swept), of(&wet, &above));
        assert!(
            of(&wiped, &swept) < 0.45 * of(&wet, &swept),
            "mask {by_mask}: {} of {}",
            of(&wiped, &swept),
            of(&wet, &swept)
        );
        assert!(of(&wiped, &above) > 0.7 * of(&wet, &above), "mask {by_mask}");
    }
}

#[test]
fn snow_covers_the_glass_and_melts() {
    let panes = Panes::default();
    let Some(mut cab) = Cab::new(settings(), false) else {
        return;
    };
    let cold = WetCab {
        temperature: -8.0,
        warmth: 0.0,
        velocity: Vec3::Z * 15.0,
        ..WetCab::new(DMat4::IDENTITY, &panes)
    };
    let going = Going {
        change: cold,
        ..quiet(&panes)
    };
    let dry = cab.go(&going);
    // 0.14 mm in a second at this speed: glass is closed by 2 to 3 mm
    let flakes = cab.go(&Going {
        snow: 1.0,
        seconds: 3.0,
        ..going
    });
    let thick = cab.go(&Going {
        snow: 1.0,
        seconds: 30.0,
        ..going
    });
    let wiped = cab.go(&Going {
        snow: 1.0,
        seconds: 3.0,
        wipe: 1.0,
        ..going
    });
    for (name, picture) in [("flakes", &flakes), ("thick", &thick), ("wiped", &wiped)] {
        picture.save(&format!("snow {name}"));
    }
    let swept = (60..260, 90..170);
    let covered = |picture: &Picture| change(picture, &dry, swept.0.clone(), swept.1.clone());
    assert!(covered(&thick) > 1.3 * covered(&flakes) && covered(&flakes) > 5.0, "{} {}", covered(&flakes), covered(&thick));
    assert!(covered(&wiped) < 0.4 * covered(&thick), "{} of {}", covered(&wiped), covered(&thick));
    // what is behind thick snow is no longer told apart: its bright and dark squares were
    let (hidden, clear) = (contrast(&thick), contrast(&dry));
    assert!(hidden * 5.0 < clear, "{hidden} of {clear}");
    // in a warm cab, in mild air it goes
    let warm = WetCab {
        temperature: 8.0,
        warmth: 40.0,
        ..cold
    };
    let mut last = covered(&wiped);
    let mut melted = 0.0;
    for _ in 0..4 {
        melted = covered(&cab.go(&Going {
            change: warm,
            seconds: 30.0,
            ..going
        }));
        assert!(melted < last + 8.0, "{melted} after {last}");
        last = melted;
    }
    assert!(melted < 0.35 * covered(&thick), "{melted} of {}", covered(&thick));
}

#[test]
fn frost_dirt_and_breath_are_seen_from_both_sides() {
    let panes = Panes::default();
    let Some(mut cab) = Cab::new(settings(), false) else {
        return;
    };
    let clean = WetCab {
        temperature: -10.0,
        warmth: 0.0,
        ..WetCab::new(DMat4::IDENTITY, &panes)
    };
    // from outside something bright is behind the glass too
    let views = [
        [DVec3::ZERO, DVec3::Z],
        [DVec3::new(0.0, 0.0, 2.0), DVec3::ZERO],
    ];
    for view in views {
        cab.view = view;
        let mut shoot = |change: WetCab<'_>, name: &str| {
            // water of another cab: the glass is as dirty as it gets from the start
            cab.stage.renderer.set_settings(Settings {
                windscreen: WindscreenSettings {
                    water: false,
                    ..WindscreenSettings::default()
                },
                ..settings()
            });
            cab.stage.renderer.set_settings(settings());
            let picture = cab.go(&Going {
                change,
                ..quiet(&panes)
            });
            picture.save(&format!("{name} from {}", view[0].z));
            picture
        };
        let dry = shoot(clean, "clean glass");
        for (name, change_to, least) in [
            ("frost", WetCab { frost: 1.0, ..clean }, 20.0),
            ("dirt", WetCab { dirt: 1.0, ..clean }, 8.0),
            ("breath", WetCab { breath: 1.0, ..clean }, 2.0),
        ] {
            let picture = shoot(change_to, name);
            let found = change(&picture, &dry, 60..260, 20..160);
            println!("{name} from {}: {found:.1}", view[0].z);
            if view[0].z == 0.0 || name != "breath" {
                assert!(found > least, "{name}: {found}");
            }
        }
    }
}

#[test]
fn a_shelter_keeps_the_rain_off() {
    let panes = Panes::default();
    let Some(mut cab) = Cab::new(settings(), false) else {
        return;
    };
    let dry = cab.go(&quiet(&panes));
    let sheltered = WetCab {
        shelter: 1.0,
        ..WetCab::new(DMat4::IDENTITY, &panes)
    };
    let picture = cab.go(&Going {
        rain: 1.0,
        seconds: 4.0,
        change: sheltered,
        ..quiet(&panes)
    });
    assert!(change(&picture, &dry, 0..320, 0..180) < 1.0);
}

#[test]
fn broken_numbers_do_no_harm() {
    let panes = Panes::default();
    let Some(mut cab) = Cab::new(settings(), true) else {
        return;
    };
    let nan = f32::NAN;
    let broken = WetCab {
        velocity: Vec3::NAN,
        temperature: nan,
        warmth: nan,
        shelter: nan,
        dirt: nan,
        frost: nan,
        breath: nan,
        wipers: [Some(nan); 4],
        blades: &[Blade {
            from: Vec3::NAN,
            to: Vec3::ONE,
        }],
        ..WetCab::new(DMat4::IDENTITY, &panes)
    };
    let picture = cab.go(&Going {
        rain: nan,
        seconds: 0.3,
        change: broken,
        ..quiet(&panes)
    });
    assert!(picture.average(0..960, 0..540) > 60.0, "the board is still seen");
    cab.go(&Going {
        rain: 1.0,
        change: WetCab {
            transform: DMat4::from_cols_array(&[f64::NAN; 16]),
            ..broken
        },
        ..quiet(&panes)
    });
}

// ---- the cabs of an installation

type Skins = [Option<MaterialId>; 4];

/// A cab of the installation in `RSZ_MASZYNA_DIR` with everything the water needs.
struct RealCab {
    stage: Stage,
    loader: installation::Loader,
    panes: Panes,
    instances: Vec<Instance>,
}

struct Disk(std::path::PathBuf);

impl rsz_text::Files for Disk {
    fn open(&self, path: &str) -> std::io::Result<rsz_text::FileBytes> {
        std::fs::read(self.0.join(path)).map(rsz_text::FileBytes::new)
    }
}

impl RealCab {
    /// `path`: the model without its ending, `folder`: where its materials are looked for.
    fn load(root: &std::path::Path, path: &str, folder: &str, size: (u32, u32), settings: Settings) -> Option<Self> {
        let mut stage = Stage::new(size, settings)?;
        let (cab, panes, _) = Self::model(&mut stage, root, path, folder)?;
        let mut instances = vec![Instance {
            place: Surrounding::Inside,
            ..thing(1, cab, DMat4::IDENTITY)
        }];
        // something to look at: ground, two rails, houses, a post
        let green = stage.colour([96, 116, 74, 255]);
        let ground = stage.model("ground", floor(500.0), green);
        instances.push(thing(2, ground, DMat4::IDENTITY));
        for (id, half, colour, place) in [
            (3, Vec2::new(12.0, 5.0), [186, 92, 70, 255], DVec3::new(18.0, 5.0, 60.0)),
            (4, Vec2::new(9.0, 7.0), [206, 196, 160, 255], DVec3::new(-20.0, 7.0, 75.0)),
            (5, Vec2::new(0.15, 4.0), [60, 60, 66, 255], DVec3::new(-3.6, 4.0, 24.0)),
            (6, Vec2::new(1.6, 30.0), [130, 122, 112, 255], DVec3::new(0.0, 0.05, 40.0)),
        ] {
            let plate = stage.plate(half, colour);
            let turn = if id == 6 {
                DMat4::from_rotation_x(std::f64::consts::FRAC_PI_2)
            } else {
                DMat4::IDENTITY
            };
            instances.push(thing(id, plate, DMat4::from_translation(place) * turn));
        }
        Some(Self {
            stage,
            loader: installation::Loader::new(root),
            panes,
            instances,
        })
    }

    /// A model with its materials, all of its glass being such that gets wet, and the panes of it.
    fn model(stage: &mut Stage, root: &std::path::Path, path: &str, folder: &str) -> Option<(ModelId, Panes, Skins)> {
        use rsz_model::{MaterialFile, MaterialName, Surface, material_name, search_paths};
        use rsz_render::windscreen::{Glass, is_glass};
        let disk = Disk(root.to_owned());
        let diagnostics = rsz_text::Diagnostics::default();
        let model = rsz_model::Model::load(
            &disk,
            path,
            &rsz_model::LoadOptions::vehicle(&|_| false),
            &diagnostics,
        );
        let mut model = match model {
            Ok(model) => model,
            Err(error) => {
                println!("{path}: {error}");
                return None;
            }
        };
        let resources = &mut stage.renderer.resources;
        let conditions = rsz_model::Conditions {
            snow_textures: false,
            ..rsz_model::Conditions::default()
        };
        let mut materials = rsz_render::material::ModelMaterials::default();
        let mut wet = std::collections::HashMap::new();
        // the livery of a body: `name,1` and so on, the glass in it apart
        let livery = path.rsplit('/').next().unwrap_or(path).to_owned();
        let mut wanted: Vec<(String, String, bool, Option<usize>)> = rsz_render::windscreen::split_glass(&mut model)
            .into_iter()
            .map(|(skin, name)| (name, format!("{livery},{}", skin.index() + 1), true, None))
            .collect();
        wanted.extend((0..4).map(|skin| (String::new(), format!("{livery},{}", skin + 1), false, Some(skin))));
        for (_, submodel) in model.iter() {
            if let Surface::Material(name) = &submodel.surface
                && !wanted.iter().any(|(known, ..)| known == name)
            {
                wanted.push((name.clone(), name.clone(), is_glass(submodel), None));
            }
        }
        let mut skins: Skins = [None; 4];
        for (name, file, glass, skin) in wanted {
            let MaterialName::File(file) = material_name(&file) else {
                continue;
            };
            let texture_file = |name: &str| {
                let name = rsz_texture::TextureName::parse(name)?.path.replace('\\', "/");
                let MaterialName::File(name) = material_name(&name) else {
                    return None;
                };
                let endings = rsz_model::TEXTURE_EXTENSIONS;
                search_paths(folder, &name)
                    .iter()
                    .flat_map(|path| endings.iter().map(move |ending| format!("{path}.{ending}")))
                    .find(|path| root.join(path).is_file())
            };
            let material = match MaterialFile::find(&disk, folder, &file, &diagnostics) {
                Ok(Some((_, file))) => file.resolve(&conditions, None),
                _ => match texture_file(&file) {
                    Some(file) => rsz_model::Material::of_texture(file),
                    None => continue,
                },
            };
            let desc = MaterialDesc::from_file(&material, 0, |name, role| {
                Some(resources.texture(&texture_file(name)?, role))
            });
            let Ok(mut desc) = desc else { continue };
            // the materials made for windscreens, and all other glass by what it is
            let made_for_it = desc.features.has(Features::WIPED);
            if made_for_it || glass {
                desc = desc.with_weather();
                wet.insert(
                    name.clone(),
                    Glass {
                        mask: desc.textures[Role::Mask as usize],
                    },
                );
            }
            let material = resources.material(desc);
            match skin {
                Some(skin) => skins[skin] = Some(material),
                None => {
                    materials.named.insert(name, material);
                }
            }
        }
        let glass_of = |submodel: &rsz_model::Submodel| match &submodel.surface {
            Surface::Material(name) => wet.get(name).copied(),
            _ => None,
        };
        let panes = Panes::find(&model, |_, submodel| glass_of(submodel));
        if panes.is_empty() {
            for part in model.parts(|_| true).iter().filter(|part| glass_of(part.submodel).is_some()) {
                println!(
                    "    glass which is no pane: {:?} {} visible {} from {} to {} m, {:?}",
                    part.name(),
                    part.surface(),
                    part.submodel.visible,
                    part.submodel.min_distance_squared.sqrt(),
                    part.submodel.max_distance_squared.sqrt(),
                    part.bounds()
                );
            }
            println!("    materials of glass: {:?}", wet.keys().collect::<Vec<_>>());
        }
        let prepared = PreparedModel::new(
            &model,
            &materials,
            &rsz_render::mesh::PrepareOptions {
                join: Some(&|_, _| false),
            },
        );
        Some((stage.supply(path, prepared), panes, skins))
    }

    /// Frames of a 30th of a second; `wipe`: how fast the wipers go, turns a second.
    fn go(&mut self, camera: Camera, seconds: f32, weather: Weather<'_>, wipe: f32, change: WetCab<'_>) -> Picture {
        let steps = (seconds * 30.0).ceil().max(1.0) as u32;
        for step in 0..steps {
            let turn = (step as f32 / 30.0 * wipe).fract();
            let phase = 1.0 - (turn * 2.0 - 1.0).abs();
            let cab = WetCab {
                panes: &self.panes,
                wipers: [(wipe > 0.0).then_some(phase); 4],
                ..change
            };
            self.stage.draw(&Frame {
                camera,
                sky: sky::Sky {
                    overcast: 0.6,
                    ..noon()
                },
                elapsed: 1.0 / 30.0,
                instances: &self.instances,
                weather,
                windscreen: WindscreenInput { cab: Some(cab) },
                ..Frame::default()
            });
            self.loader.serve(&mut self.stage.renderer.resources);
        }
        self.stage.read()
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_glass_of_real_cabs_gets_wet_and_is_wiped() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR").map(std::path::PathBuf::from) else {
        return;
    };
    // some have materials for windscreens, the others plain glass
    let cabs = [
        ("dynamic/pkp/ep09_v1/104ec/104ec_kab_a", "dynamic/pkp/ep09_v1/", true),
        ("dynamic/pkp/vectron_v1/cab/kabina1_wysoka", "dynamic/pkp/vectron_v1/", true),
        ("dynamic/pkp/e186_v2/kabina_a", "dynamic/pkp/e186_v2/", false),
        ("dynamic/pkp/impuls_v1/kabina_a_pr_poznan_ed78", "dynamic/pkp/impuls_v1/", true),
        ("dynamic/cd/810_v2/cab/kabina_a_cz", "dynamic/cd/810_v2/", false),
        ("dynamic/pkp/ep09_v1/kabina-ep09_klim-a", "dynamic/pkp/ep09_v1/", false),
        ("dynamic/pkp/en57_v1/cab_cfg/drewno/a/kabina_a_drewno_3000p", "dynamic/pkp/en57_v1/", false),
    ];
    let mut seen = 0;
    for (path, folder, made_for_it) in cabs {
        let Some(mut cab) = RealCab::load(&root, path, folder, (960, 540), settings()) else {
            continue;
        };
        let name = path.rsplit('/').next().unwrap_or(path).to_owned();
        println!("{name}: {} panes", cab.panes.list().len());
        for pane in cab.panes.list().iter().take(6) {
            println!(
                "    at {:.2}, {:.2} x {:.2} m, bent by {:.2}, out {:.2}, wipers {}",
                pane.centre,
                pane.half.x * 2.0,
                pane.half.y * 2.0,
                pane.bent,
                pane.out,
                pane.mask.is_some()
            );
        }
        let Some(front) = cab
            .panes
            .list()
            .iter()
            .filter(|pane| pane.mask.is_some() || !made_for_it)
            .max_by(|a, b| (a.out.z.abs() * a.area).total_cmp(&(b.out.z.abs() * b.area)))
            .cloned()
        else {
            println!("    no windscreen");
            assert_ne!(name, "104ec_kab_a", "this one has one");
            continue;
        };
        seen += 1;
        let ahead = Vec3::new(front.out.x, 0.0, front.out.z).normalize();
        let eye = front.centre - ahead * 0.9 + Vec3::Y * 0.05;
        let inside = Camera {
            fov: 0.95,
            near: 0.05,
            ..Camera::looking_at(eye.as_dvec3(), (front.centre + ahead * 9.0).as_dvec3())
        };
        let outside = Camera::looking_at(
            (front.centre + ahead * 2.2 + Vec3::new(0.7, 0.2, 0.0)).as_dvec3(),
            front.centre.as_dvec3(),
        );
        // houses and rails before this end of the cab
        if ahead.z < 0.0 {
            let turn = DMat4::from_rotation_y(std::f64::consts::PI);
            for instance in &mut cab.instances[1..] {
                instance.transform = turn * instance.transform;
            }
        }
        let empty = Panes::default();
        let still = WetCab::new(DMat4::IDENTITY, &empty);
        let running = WetCab {
            velocity: ahead * 33.0,
            ..still
        };
        let rain = Weather {
            rain: 0.8,
            ..Weather::default()
        };
        let dry = cab.go(inside, 1.0, Weather::default(), 0.0, still);
        let wet = cab.go(inside, 12.0, rain, 0.0, still);
        // from outside the body of the vehicle is seen, whose glass is no part of the cab
        let bodies = [("dynamic/pkp/ep09_v1/104ec/104ec_kab_a", "dynamic/pkp/ep09_v1/104e-012'06")];
        let body = bodies.iter().find(|(cab, _)| *cab == path);
        let body = body.and_then(|(_, body)| RealCab::model(&mut cab.stage, &root, body, folder));
        if let Some((body, glass, skins)) = body {
            for other in glass.list() {
                let nearest = cab.panes.list().iter().filter(|pane| pane.out.dot(other.out) > 0.8);
                let away = nearest
                    .map(|pane| (pane.centre.distance(other.centre), (other.centre - pane.centre).dot(pane.out)))
                    .min_by(|a, b| a.0.total_cmp(&b.0));
                println!(
                    "    a pane of the body at {:.2}, {:.2} x {:.2} m, {:.2} m2 of it glass: the nearest of the cab is {away:.3?} m away",
                    other.centre,
                    other.half.x * 2.0,
                    other.half.y * 2.0,
                    other.area
                );
            }
            cab.instances.push(Instance {
                skins,
                ..thing(50, body, DMat4::IDENTITY)
            });
        }
        let wet_outside = cab.go(outside, 1.0, rain, 0.0, still);
        let body: Vec<Instance> = cab.instances.iter().filter(|instance| instance.id == 50).cloned().collect();
        cab.instances.retain(|instance| instance.id != 50);
        let wiped = cab.go(inside, 6.0, rain, 0.8, still);
        let fast = cab.go(inside, 5.0, rain, 0.0, running);
        // the water is seen from outside as well
        cab.stage.renderer.set_settings(Settings {
            windscreen: WindscreenSettings {
                water: false,
                ..WindscreenSettings::default()
            },
            ..settings()
        });
        cab.stage.renderer.set_settings(settings());
        cab.instances.extend(body);
        let dry_outside = cab.go(outside, 1.0, Weather::default(), 0.0, still);
        let found = change(&wet_outside, &dry_outside, 0..320, 0..180);
        println!("    seen from outside the rain changes {found:.1}");
        dry_outside.save(&format!("real {name} dry outside"));
        assert!(found > 0.5, "{name}: {found}");
        for (what, picture) in [
            ("dry", &dry),
            ("wet", &wet),
            ("outside", &wet_outside),
            ("wiped", &wiped),
            ("fast", &fast),
        ] {
            picture.save(&format!("real {name} {what}"));
        }
        let all = |picture: &Picture| change(picture, &dry, 0..320, 0..180);
        println!(
            "    changed by the rain {:.1}, after the wipers {:.1}, at speed {:.1}",
            all(&wet),
            all(&wiped),
            all(&fast)
        );
        assert!(all(&wet) > 2.0, "{name}");
        if front.mask.is_some() {
            assert!(all(&wiped) < all(&wet), "{name}");
        }
    }
    assert!(seen >= 1, "none of the cabs is there");
}

#[test]
#[ignore = "measures for some seconds; run it alone, with --release"]
fn what_the_windscreen_costs() {
    let panes = Panes::default();
    for quality in [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra] {
        for water in [false, true] {
            let mut settings = Settings::of(quality);
            settings.upload_bytes = 1 << 30;
            settings.windscreen.water &= water;
            let Some(mut cab) = Cab::new(settings, true) else {
                return;
            };
            cab.stage.target = capture::Offscreen::new(&cab.stage.renderer.gpu, 1920, 1080);
            if !cab.stage.renderer.measure(true) {
                println!("SKIPPED, the card has no clock");
                return;
            }
            // the glass fills the whole picture, it pours, the wipers go and the train too: the most it can cost
            let going = Going {
                rain: 1.0,
                wipe: 1.0,
                by_mask: true,
                seconds: 5.0,
                change: WetCab {
                    velocity: Vec3::Z * 25.0,
                    ..WetCab::new(DMat4::IDENTITY, &panes)
                },
                ..quiet(&panes)
            };
            cab.go(&going);
            let names = ["all", "windscreen", "copy", "transparent", "scene"];
            let mut sums = [0.0; 5];
            let count = 80;
            for _ in 0..count {
                // a single frame, which reads its picture back and so waits for the card
                cab.go(&Going { seconds: 0.0, ..going });
                let times = cab.stage.renderer.times().expect("the clock is there");
                for (sum, name) in sums.iter_mut().zip(names) {
                    *sum += if name == "all" { times.whole } else { times.of(name) };
                }
            }
            let line: Vec<_> = names
                .iter()
                .zip(sums)
                .map(|(name, sum)| format!("{name} {:.3}", sum / count as f32))
                .collect();
            println!("{quality:?} {}: {}", if water { "with" } else { "without" }, line.join(", "));
        }
    }
}
