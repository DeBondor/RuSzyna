// SPDX-License-Identifier: MPL-2.0
//! The lamps of the installation in `RSZ_MASZYNA_DIR`, and what it costs.

use super::*;

fn root() -> Option<std::path::PathBuf> {
    let root = std::env::var_os("RSZ_MASZYNA_DIR").map(std::path::PathBuf::from);
    if root.is_none() {
        println!("RSZ_MASZYNA_DIR isn't set, nothing is checked");
    }
    root
}

struct Disk(std::path::PathBuf);

impl rsz_text::Files for Disk {
    fn open(&self, path: &str) -> std::io::Result<rsz_text::FileBytes> {
        std::fs::read(self.0.join(path)).map(rsz_text::FileBytes::new)
    }
}

/// The models under a folder, by their paths from the installation without the ending.
fn models(root: &std::path::Path, folder: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![root.join(folder)];
    while let Some(folder) = folders.pop() {
        for path in std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
        {
            if path.is_dir() {
                folders.push(path);
            } else if path
                .extension()
                .is_some_and(|ending| ending.eq_ignore_ascii_case("e3d"))
                && let Ok(short) = path.with_extension("").strip_prefix(root)
            {
                found.push(short.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    found.sort();
    found
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_rules_make_lamps_of_the_models_of_an_installation() {
    use rsz_render::lamps::LampRules;
    use std::collections::BTreeMap;
    let Some(root) = root() else { return };
    let (disk, diagnostics) = (Disk(root.clone()), rsz_text::Diagnostics::default());
    let paths = models(&root, "models");
    let (mut read, mut changed) = (0, 0);
    let mut stars = BTreeMap::<String, (u32, String)>::new();
    let mut flat = BTreeMap::<String, (u32, String)>::new();
    let mut sum = rsz_render::lamps::rules::LampChanges::default();
    for path in &paths {
        let options = rsz_model::LoadOptions::scenery();
        let Ok(mut model) = Model::load(&disk, path, &options, &diagnostics) else {
            continue;
        };
        read += 1;
        let shines = model
            .iter()
            .any(|(_, submodel)| matches!(submodel.kind, Kind::Stars(_) | Kind::Light(_)));
        for (_, submodel) in model.iter() {
            if let Kind::Stars(points) = &submodel.kind {
                let name = submodel.name.to_ascii_lowercase();
                let entry = stars.entry(name).or_insert_with(|| (0, path.clone()));
                entry.0 += points.len() as u32;
            }
        }
        if shines {
            // a level sheet close to the ground in a model with lamps is most likely a painted pool of light
            for part in model.parts(|_| true) {
                let (Some(bounds), rsz_model::Surface::Material(name)) = (part.bounds(), part.surface())
                else {
                    continue;
                };
                let size = bounds.size();
                if size.y < 0.05 && size.x > 2.0 && size.z > 2.0 && bounds.min.y.abs() < 0.6 {
                    let entry = flat
                        .entry(name.to_ascii_lowercase().replace('\\', "/"))
                        .or_insert_with(|| (0, path.clone()));
                    entry.0 += 1;
                }
            }
        }
        let before = model.len();
        let changes = LampRules::default().apply(&mut model);
        assert_eq!(
            model.len(),
            before + (changes.lamps + changes.widened) as usize,
            "{path}"
        );
        assert_eq!(LampRules::none().apply(&mut model), Default::default(), "{path}");
        if changes != Default::default() {
            changed += 1;
            sum.lamps += changes.lamps;
            sum.widened += changes.widened;
            sum.painted += changes.painted;
        }
    }
    println!(
        "{read} of {} models read, {changed} changed: {sum:?}",
        paths.len()
    );
    let print = |what: &str, found: &BTreeMap<String, (u32, String)>| {
        let mut list: Vec<_> = found.iter().collect();
        list.sort_by_key(|(_, (count, _))| std::cmp::Reverse(*count));
        println!("{what}: {}", list.len());
        for (name, (count, first)) in list.iter().take(45) {
            println!("    {count:6} {name:?} in {first}");
        }
    };
    print("glowing points by the names of their submodels", &stars);
    print("level sheets in models with lamps", &flat);
    assert!(read > 0);
}

/// Milliseconds of the parts of the lamps by their names, averaged over some frames.
fn times(stage: &mut Stage, frame: &Frame<'_>, names: &[&'static str]) -> Vec<f32> {
    let mut sums = vec![0.0; names.len()];
    let mut count = 0;
    let mut last = 0;
    for _ in 0..90 {
        stage.draw(frame);
        let _ = stage.renderer.gpu.device.poll(wgpu::PollType::Poll);
        if let Some(times) = stage.renderer.times().filter(|times| times.frame > last) {
            last = times.frame;
            count += 1;
            for (sum, name) in sums.iter_mut().zip(names) {
                *sum += if *name == "all" {
                    times.whole
                } else {
                    times.of(name)
                };
            }
        }
    }
    sums.iter().map(|sum| sum / count.max(1) as f32).collect()
}

#[test]
#[ignore = "measures for some seconds; run it alone, with --release"]
fn what_the_lamps_cost() {
    for quality in [Quality::Low, Quality::Medium, Quality::High, Quality::Ultra] {
        for effects in [false, true] {
            let mut settings = Settings {
                upload_bytes: 1 << 30,
                ..Settings::of(quality)
            };
            if !effects {
                settings.lamp_effects = LampEffectSettings::of(Quality::Low);
            }
            let Some(mut stage) = Stage::new((1920, 1080), settings) else {
                return;
            };
            if !stage.renderer.measure(true) {
                println!("SKIPPED, the card has no clock");
                return;
            }
            // a station at night: a hall, 24 street lamps, 12 signals, 40 posts and 10 people who walk by, and a cab around the camera
            let grey = stage.colour([150, 150, 150, 255]);
            let ground = stage.model("ground", floor(200.0), grey);
            let hall = stage.model("hall", hall(), grey);
            let post = stage.plate(Vec2::new(0.15, 1.5), [90, 90, 90, 255]);
            let signal = signal(&mut stage);
            let mut still = vec![
                Instance::new(1, ground, DMat4::IDENTITY),
                Instance::new(2, hall, at(0.0, 0.0, 50.0)),
            ];
            still.extend((0..40).map(|n| {
                Instance::new(
                    10 + n,
                    post,
                    at((n % 8) as f64 * 5.0 - 17.0, 1.5, (n / 8) as f64 * 9.0 + 6.0),
                )
            }));
            let gpu = stage.renderer.gpu.clone();
            stage.renderer.scenery.add(&gpu, still, &[]);
            let mut lamps: Vec<Lamp> = (0..24)
                .map(|n| Lamp {
                    position: DVec3::new((n % 6) as f64 * 7.0 - 17.0, 6.0, (n / 6) as f64 * 14.0 + 4.0),
                    colour: Vec3::new(30.0, 24.0, 16.0),
                    range: 30.0,
                    shape: LampShape::Cone {
                        direction: Vec3::NEG_Y,
                        inner: 0.9,
                        outer: 1.3,
                    },
                    shadows: true,
                    ..Lamp::default()
                })
                .collect();
            lamps.push(Lamp {
                position: DVec3::new(0.0, 2.8, 0.0),
                colour: Vec3::splat(2.0),
                range: 4.0,
                shadows: true,
                ..Lamp::default()
            });
            let mut moving = cab_walls(&mut stage, [[200, 200, 190, 255]; 5]);
            moving.pop();
            for wall in &mut moving {
                wall.transform = at(0.0, 2.0, 0.0);
            }
            moving.extend((0..12).map(|n| lit(100 + n, signal, at(n as f64 * 3.0 - 16.0, 5.0, 120.0))));
            moving.extend((0..10).map(|n| thing(200 + n, post, at(n as f64 * 3.0 - 14.0, 1.0, 12.0))));
            let frame = Frame {
                camera: Camera::looking_at(DVec3::new(0.0, 2.2, -0.4), DVec3::new(0.0, 1.6, 30.0)),
                sky: night(),
                lamps: &lamps,
                instances: &moving,
                lamp_effects: LampEffectInput {
                    cab: Some(CabSpace {
                        transform: at(0.0, 2.0, 0.0),
                        low: Vec3::new(-1.4, -1.1, -1.2),
                        high: Vec3::new(1.4, 1.1, 1.2),
                    }),
                    ..LampEffectInput::default()
                },
                ..Frame::default()
            };
            stage.draw(&Frame { cut: true, ..frame });
            for _ in 0..120 {
                stage.draw(&frame);
            }
            let names = [
                "all",
                "shadows of lamps",
                "dark places",
                "cab light",
                "lamps",
                "opaque",
                "scene",
            ];
            let found = times(&mut stage, &frame, &names);
            let line: Vec<_> = names
                .iter()
                .zip(&found)
                .map(|(name, time)| format!("{name} {time:.3}"))
                .collect();
            println!(
                "{quality:?} {}: {}",
                if effects { "with" } else { "without" },
                line.join(", ")
            );
            if quality == Quality::High && effects {
                stage.read().save("station at night");
            }
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_real_cab_at_night_is_lit_from_wall_to_wall() {
    let Some(root) = root() else { return };
    let mut pictures = Vec::new();
    for quality in [Quality::Low, Quality::High] {
        let settings = Settings {
            upload_bytes: 1 << 30,
            lamp_effects: LampEffectSettings::of(quality),
            auto_exposure: false,
            ..Settings::of(Quality::High)
        };
        let Some(mut stage) = Stage::new((1280, 720), settings) else {
            return;
        };
        let mut loader = installation::Loader::new(&root);
        let path = "dynamic/pkp/ep09_v1/104ec/104ec_kab_a";
        let (cab, model) = match loader.model(&mut stage.renderer.resources, path, "dynamic/pkp/ep09_v1/") {
            Ok(found) => found,
            Err(error) => {
                println!("{path}: {error}");
                return;
            }
        };
        let bounds = model.bounds().expect("it has triangles");
        println!("the cab is {:.2} to {:.2}", bounds.min, bounds.max);
        let middle = bounds.centre();
        let instances = [Instance {
            place: Surrounding::Inside,
            ..thing(1, cab, DMat4::IDENTITY)
        }];
        // the lamp of a cab without light points: under the ceiling, in the middle
        let lamps = [Lamp {
            position: Vec3::new(middle.x, bounds.max.y - 0.25, middle.z).as_dvec3(),
            colour: Vec3::new(1.5, 1.35, 1.05),
            range: 5.0,
            shadows: true,
            ..Lamp::default()
        }];
        let ahead = middle.z.signum();
        let frame = Frame {
            camera: Camera {
                fov: 1.2,
                near: 0.05,
                ..Camera::looking_at(
                    Vec3::new(middle.x + 0.3, middle.y + 0.35, middle.z - ahead * 0.6).as_dvec3(),
                    Vec3::new(middle.x - 0.2, middle.y, middle.z + ahead * 2.0).as_dvec3(),
                )
            },
            sky: night(),
            instances: &instances,
            lamps: &lamps,
            lamp_effects: LampEffectInput {
                cab: Some(CabSpace {
                    transform: DMat4::IDENTITY,
                    low: bounds.min,
                    high: bounds.max,
                }),
                ..LampEffectInput::default()
            },
            ..Frame::default()
        };
        let mut calm = 0;
        for number in 0..300 {
            let stats = stage.draw(&Frame {
                cut: number < 2,
                ..frame
            });
            let asked = loader.serve(&mut stage.renderer.resources);
            calm = if asked == 0 && stats.uploaded == 0 {
                calm + 1
            } else {
                0
            };
            if calm > 40 {
                break;
            }
        }
        let picture = stage.read();
        picture.save(&format!("real cab at night {quality:?}"));
        pictures.push(picture);
    }
    let [off, on] = &pictures[..] else { return };
    let (a, b) = (off.average(0..1280, 0..720), on.average(0..1280, 0..720));
    println!(
        "average brightness without {a:.1}, with {b:.1}, {} pixels changed",
        on.changed(off, 10)
    );
    assert!(on.changed(off, 10) > 50_000);
}

#[test]
#[ignore = "measures how long the pipelines take; run it alone, also with WGPU_BACKEND=dx12"]
fn how_long_the_pipelines_take() {
    let Some(gpu) = gpu() else { return };
    let low = Settings::of(Quality::Low);
    let variants = [
        ("nothing of ours", low.clone()),
        (
            "lamps",
            Settings {
                lamp_effects: LampEffectSettings::default(),
                ..low.clone()
            },
        ),
        (
            "windscreen",
            Settings {
                windscreen: windscreen::WindscreenSettings::default(),
                ..low.clone()
            },
        ),
        ("nothing of ours again", low),
    ];
    for (name, settings) in variants {
        let start = std::time::Instant::now();
        drop(Renderer::new(&gpu, settings));
        println!("{name}: {:.1?}", start.elapsed());
    }
}
