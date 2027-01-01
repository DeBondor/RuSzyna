// SPDX-License-Identifier: MPL-2.0
//! What is on the glass of a cab: src/windscreen.

mod common;
#[allow(dead_code, reason = "the example `view-model` takes the rest")]
#[path = "../examples/support/installation.rs"]
mod installation;
#[path = "windscreen/installed.rs"]
mod installed;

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
        // the seal round a pane has hardly any of the texture along one of its sides: drops would be long bars there
        let (mut corners, indices) = plate(Vec2::splat(0.6));
        for corner in &mut corners {
            corner.uv.x *= 0.02;
        }
        let seal = stage.model("seal", (corners, indices), material);
        let instances = [instances[0].clone(), thing(2, seal, at(0.0, 0.0, 1.2))];
        let wet = stage.shoot(&Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            weather: Weather {
                rain: 1.0,
                ..Weather::default()
            },
            ..Frame::default()
        });
        assert!(edges(&wet, 25) < 10, "{} edges of bars", edges(&wet, 25));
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
                if light {
                    [210, 200, 60, 255]
                } else {
                    [30, 40, 90, 255]
                }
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
        windscreen: WindscreenSettings::default(),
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
        let wet = cab.go(&Going {
            seconds: 12.0,
            ..rain
        });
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
        assert!(
            of(&wet, &swept) > 25.0 && of(&wet, &above) > 25.0,
            "{} {}",
            of(&wet, &swept),
            of(&wet, &above)
        );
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
    assert!(
        covered(&thick) > 1.3 * covered(&flakes) && covered(&flakes) > 5.0,
        "{} {}",
        covered(&flakes),
        covered(&thick)
    );
    assert!(
        covered(&wiped) < 0.4 * covered(&thick),
        "{} of {}",
        covered(&wiped),
        covered(&thick)
    );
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
    let views = [[DVec3::ZERO, DVec3::Z], [DVec3::new(0.0, 0.0, 2.0), DVec3::ZERO]];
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
