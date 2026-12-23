// SPDX-License-Identifier: MPL-2.0
//! The glass of the installation in `RSZ_MASZYNA_DIR`, and what it costs.

use super::*;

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
    fn load(
        root: &std::path::Path,
        path: &str,
        folder: &str,
        size: (u32, u32),
        settings: Settings,
    ) -> Option<Self> {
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
            (
                3,
                Vec2::new(12.0, 5.0),
                [186, 92, 70, 255],
                DVec3::new(18.0, 5.0, 60.0),
            ),
            (
                4,
                Vec2::new(9.0, 7.0),
                [206, 196, 160, 255],
                DVec3::new(-20.0, 7.0, 75.0),
            ),
            (
                5,
                Vec2::new(0.15, 4.0),
                [60, 60, 66, 255],
                DVec3::new(-3.6, 4.0, 24.0),
            ),
            (
                6,
                Vec2::new(1.6, 30.0),
                [130, 122, 112, 255],
                DVec3::new(0.0, 0.05, 40.0),
            ),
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
    fn model(
        stage: &mut Stage,
        root: &std::path::Path,
        path: &str,
        folder: &str,
    ) -> Option<(ModelId, Panes, Skins)> {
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
        let mut wanted: Vec<(String, String, bool, Option<usize>)> =
            rsz_render::windscreen::split_glass(&mut model)
                .into_iter()
                .map(|(skin, name)| (name, format!("{livery},{}", skin.index() + 1), true, None))
                .collect();
        wanted
            .extend((0..4).map(|skin| (String::new(), format!("{livery},{}", skin + 1), false, Some(skin))));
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
            for part in model
                .parts(|_| true)
                .iter()
                .filter(|part| glass_of(part.submodel).is_some())
            {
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
    fn go(
        &mut self,
        camera: Camera,
        seconds: f32,
        weather: Weather<'_>,
        wipe: f32,
        change: WetCab<'_>,
    ) -> Picture {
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
        (
            "dynamic/pkp/ep09_v1/104ec/104ec_kab_a",
            "dynamic/pkp/ep09_v1/",
            true,
        ),
        (
            "dynamic/pkp/vectron_v1/cab/kabina1_wysoka",
            "dynamic/pkp/vectron_v1/",
            true,
        ),
        ("dynamic/pkp/e186_v2/kabina_a", "dynamic/pkp/e186_v2/", false),
        (
            "dynamic/pkp/impuls_v1/kabina_a_pr_poznan_ed78",
            "dynamic/pkp/impuls_v1/",
            true,
        ),
        ("dynamic/cd/810_v2/cab/kabina_a_cz", "dynamic/cd/810_v2/", false),
        (
            "dynamic/pkp/ep09_v1/kabina-ep09_klim-a",
            "dynamic/pkp/ep09_v1/",
            false,
        ),
        (
            "dynamic/pkp/en57_v1/cab_cfg/drewno/a/kabina_a_drewno_3000p",
            "dynamic/pkp/en57_v1/",
            false,
        ),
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
        let bodies = [(
            "dynamic/pkp/ep09_v1/104ec/104ec_kab_a",
            "dynamic/pkp/ep09_v1/104e-012'06",
        )];
        let body = bodies.iter().find(|(cab, _)| *cab == path);
        let body = body.and_then(|(_, body)| RealCab::model(&mut cab.stage, &root, body, folder));
        if let Some((body, glass, skins)) = body {
            for other in glass.list() {
                let nearest = cab
                    .panes
                    .list()
                    .iter()
                    .filter(|pane| pane.out.dot(other.out) > 0.8);
                let away = nearest
                    .map(|pane| {
                        (
                            pane.centre.distance(other.centre),
                            (other.centre - pane.centre).dot(pane.out),
                        )
                    })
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
        let body: Vec<Instance> = cab
            .instances
            .iter()
            .filter(|instance| instance.id == 50)
            .cloned()
            .collect();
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
                cab.go(&Going {
                    seconds: 0.0,
                    ..going
                });
                let times = cab.stage.renderer.times().expect("the clock is there");
                for (sum, name) in sums.iter_mut().zip(names) {
                    *sum += if name == "all" {
                        times.whole
                    } else {
                        times.of(name)
                    };
                }
            }
            let line: Vec<_> = names
                .iter()
                .zip(sums)
                .map(|(name, sum)| format!("{name} {:.3}", sum / count as f32))
                .collect();
            println!(
                "{quality:?} {}: {}",
                if water { "with" } else { "without" },
                line.join(", ")
            );
        }
    }
}
