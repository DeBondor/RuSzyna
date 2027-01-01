// SPDX-License-Identifier: MPL-2.0
//! Generated trees: they go in the wind as their corners say, and their levels of detail pass into each other.

mod common;

use std::collections::HashMap;

use common::*;
use glam::{DMat4, DVec2, DVec3, Vec2, Vec3, Vec4};
use rsz_model::{Geometry, Kind, Model, Passes, Submodel, Surface, Vertex};
use rsz_render::frame::{Gusts, Instance, Weather};
use rsz_render::lamps::{DarkPlaces, LampEffectInput, LampEffectSettings, LightMeter};
use rsz_render::material::{Features, MaterialDesc, ModelMaterials, Role};
use rsz_render::mesh::PrepareOptions;
use rsz_render::*;
use rsz_trees::{MadeAs, Season, TreeMaterialKind, resolve_tree_model, sway_shift, tree_tint, wind_gust};

/// Plates of a tree with levels: the name of the material, the middle, half of the sides, from which distance to which, the sway.
type Plate<'p> = (&'p str, Vec3, Vec2, (f32, f32), Vec4);

fn model_of(plates: &[Plate<'_>]) -> Model {
    let mut model = Model::default();
    for (material, middle, half, (nearest, farthest), sway) in plates {
        let (corners, indices) = plate(*half);
        let vertices: Vec<Vertex> = corners
            .iter()
            .map(|corner| Vertex {
                position: corner.position + *middle,
                normal: corner.normal,
                uv: corner.uv,
                tangent: Vec4::X,
            })
            .collect();
        let count = vertices.len();
        let geometry = Geometry::new(vertices, Some(indices))
            .and_then(|geometry| geometry.with_user_data(vec![*sway; count]))
            .expect("a sound plate");
        let mut submodel = Submodel::new(*material, Kind::Mesh(geometry));
        submodel.surface = Surface::Material((*material).to_owned());
        submodel.passes = Passes::Opaque;
        submodel.diffuse = Vec3::ONE;
        submodel.min_distance_squared = nearest * nearest;
        submodel.max_distance_squared = farthest * farthest;
        model.add(None, submodel);
    }
    model
}

/// Materials of plain colours on a generated tree.
fn painted(stage: &mut Stage, colours: &[(&str, [u8; 4])], wind: bool) -> ModelMaterials {
    let named = colours.iter().map(|(name, rgba)| {
        let resources = &mut stage.renderer.resources;
        let texture = resources.texture(&format!("{name} {rgba:?}"), Role::Diffuse);
        resources.supply_texture(texture, PreparedTexture::plain(*rgba));
        let desc = MaterialDesc::of_texture(texture).on_generated_tree(wind);
        ((*name).to_owned(), resources.material(desc))
    });
    ModelMaterials {
        named: named.collect::<HashMap<_, _>>(),
        ..ModelMaterials::default()
    }
}

/// A tree of `rsz-trees` with its own textures.
fn grown(stage: &mut Stage, name: &str, made_as: MadeAs, wind: bool) -> ModelId {
    let tree = resolve_tree_model(name, made_as, None, None)
        .expect("a species the game knows")
        .expect("the name of a tree");
    let mut named = HashMap::new();
    for material in tree.materials.iter() {
        let Some(image) = &material.diffuse_texture else {
            continue;
        };
        let resources = &mut stage.renderer.resources;
        let texture = resources.texture(&format!("{name} {wind} {}", material.name), Role::Diffuse);
        let texels = image.rgb.as_chunks::<3>().0.iter();
        let texels = texels.flat_map(|[r, g, b]| [*r, *g, *b, 255]).collect();
        let prepared = PreparedTexture::of_rgba(image.width, image.height, texels);
        resources.supply_texture(texture, prepared.expect("a texture"));
        let mut desc = MaterialDesc::of_texture(texture);
        if material.two_sided {
            desc.features = desc.features | Features::TWO_SIDED;
        }
        if matches!(material.kind, TreeMaterialKind::Leaves(_)) {
            desc.features = desc.features | Features::LEAVES;
        }
        named.insert(
            material.name.clone(),
            resources.material(desc.on_generated_tree(wind)),
        );
    }
    let materials = ModelMaterials {
        named,
        ..ModelMaterials::default()
    };
    let model = PreparedModel::tree(&tree.model, &materials);
    stage.supply(&format!("{name} {wind} {made_as:?}"), model)
}

const WIND: Vec2 = Vec2::new(-12.0, 0.0);
const CARRIED: Vec2 = Vec2::new(31.0, 17.0);

fn windy(wind: Vec2) -> Weather<'static> {
    Weather {
        wind,
        gusts: Some(Gusts {
            carried: CARRIED,
            here: wind,
        }),
        ..Weather::default()
    }
}

/// The middle of the pixels of a kind, and how many they are.
fn middle_of(picture: &Picture, is: impl Fn([i32; 3]) -> bool) -> (Vec2, usize) {
    let (mut sum, mut count) = (DVec2::ZERO, 0);
    for y in 0..picture.height {
        for x in 0..picture.width {
            if is(picture.pixel(x, y)) {
                sum += DVec2::new(x as f64, y as f64);
                count += 1;
            }
        }
    }
    ((sum / f64::from(count.max(1) as u32)).as_vec2(), count)
}

/// The card moves a corner exactly as far as `rsz_trees::sway_shift` says, which is the sum of the original.
#[test]
fn a_corner_goes_as_far_as_it_was_told() {
    let sways = [
        Vec4::new(1.2, 0.0, 0.0, 2.0),
        Vec4::new(0.001, 0.8, 0.3, 2.0),
        Vec4::new(0.001, 0.0, 0.0, 2.0 + 50.0 + 0.4),
    ];
    for sway in sways {
        let Some(mut stage) = Stage::new((400, 400), plain_settings()) else {
            return;
        };
        // others lie before it in the page and in the buffer
        let materials = painted(&mut stage, &[("red", [220, 20, 20, 255])], true);
        let one = |sway: Vec4| ("red", Vec3::Y * 10.0, Vec2::splat(0.5), (0.0, 1000.0), sway);
        for number in 0..3 {
            let other = PreparedModel::tree(&model_of(&[one(Vec4::ZERO); 2]), &materials);
            stage.supply(&format!("other {number}"), other);
            stage.plate(Vec2::splat(number as f32 + 1.0), [20, 20, 220, 255]);
        }
        let model = PreparedModel::tree(&model_of(&[one(sway)]), &materials);
        let model = stage.supply("tree", model);
        let place = DVec3::new(1234.0, 2.0, -777.0);
        // turned and scaled: the wind takes it as far all the same
        let transform = DMat4::from_scale_rotation_translation(
            DVec3::new(1.5, 1.0, 1.5),
            glam::DQuat::from_rotation_y(0.4),
            place,
        );
        let instances = [Instance::new(1, model, transform)];
        let eye = place + DVec3::new(0.0, 10.0, -8.0);
        let camera = Camera::looking_at(eye, place + DVec3::Y * 10.0);
        let mut seconds = 0.0_f32;
        let mut shoot = |stage: &mut Stage, wind: Vec2| {
            let frame = Frame {
                camera,
                sky: noon(),
                elapsed: 0.1,
                instances: &instances,
                weather: windy(wind),
                ..Frame::default()
            };
            for number in 0..4 {
                // in a calm nothing sways, and the clock of the swing stands
                if wind != Vec2::ZERO {
                    seconds += 0.1;
                }
                stage.draw(&Frame {
                    cut: number == 0,
                    ..frame
                });
            }
            let (middle, count) = middle_of(&stage.read(), is_red);
            assert!(count > 500, "it is seen: {count}");
            (middle, seconds)
        };
        let (still, _) = shoot(&mut stage, Vec2::ZERO);
        let (moved, time) = shoot(&mut stage, WIND);
        let spot = Vec2::new(place.x as f32, place.z as f32);
        let gust = wind_gust(spot - CARRIED);
        let shift = sway_shift(sway, Vec3::new(WIND.x, 0.0, WIND.y), time, spot, gust);
        // west is on the left
        let pixels = 400.0 / (2.0 * 8.0 * (camera.fov * 0.5).tan());
        let expected = Vec2::new(-shift.x, -shift.y) * pixels;
        assert!(
            shift.truncate().length() > 0.05,
            "{sway}: it moves enough to be measured: {shift}"
        );
        let went = moved - still;
        assert!(
            (went - expected).length() < 1.0 + expected.length() * 0.05,
            "{sway}: went {went} pixels, not {expected}"
        );
    }
}

#[test]
fn a_grown_tree_sways_and_its_root_stands() {
    let Some(mut stage) = Stage::new((240, 240), plain_settings()) else {
        return;
    };
    let made_as = MadeAs {
        time: Season::Summer,
        share: 0.4,
        detailed: true,
    };
    let name = "treegenx/brzoza_brodawkowata_h10_o_v1";
    let (swaying, standing) = (
        grown(&mut stage, name, made_as, true),
        grown(&mut stage, name, made_as, false),
    );
    let shoot = |stage: &mut Stage, model: ModelId, wind: Vec2| {
        let instances = [thing(1, model, at(3.0, 0.0, 5.0))];
        stage.shoot(&Frame {
            camera: Camera::looking_at(DVec3::new(3.0, 5.0, -10.0), DVec3::new(3.0, 5.0, 5.0)),
            sky: noon(),
            elapsed: 0.1,
            instances: &instances,
            weather: windy(wind),
            ..Frame::default()
        })
    };
    let calm = shoot(&mut stage, swaying, Vec2::ZERO);
    calm.save("trees calm");
    let is_leaf = |[r, g, b]: [i32; 3]| g > b + 10 && g >= r;
    let (_, leaves) = middle_of(&calm, is_leaf);
    assert!(leaves > 1500, "its crown is seen: {leaves}");
    let storm = shoot(&mut stage, swaying, Vec2::new(-16.0, 0.0));
    storm.save("trees storm");
    assert!(storm.changed(&calm, 12) > 1000, "{}", storm.changed(&calm, 12));
    let moved = (0..240).any(|y| stage.motion(120, y).length() * 240.0 > 0.05);
    assert!(moved, "the blur and the smoothing over time know of it");
    // a player who wants no wind in the trees
    let calm = shoot(&mut stage, standing, Vec2::ZERO);
    let storm = shoot(&mut stage, standing, Vec2::new(-16.0, 0.0));
    assert!(storm.changed(&calm, 3) < 20, "{}", storm.changed(&calm, 3));
}

/// A model which leaves the card and comes again has its place in the buffer again.
#[test]
fn a_tree_comes_back_with_its_sway() {
    let Some(mut stage) = Stage::new((160, 160), plain_settings()) else {
        return;
    };
    let materials = painted(&mut stage, &[("red", [220, 20, 20, 255])], true);
    let sway = Vec4::new(1.5, 0.0, 0.0, 2.0);
    let made = || {
        let plates = [("red", Vec3::ZERO, Vec2::splat(0.5), (0.0, 1000.0), sway)];
        PreparedModel::tree(&model_of(&plates), &materials)
    };
    let model = stage.supply("tree", made());
    let instances = [thing(1, model, at(0.0, 0.0, 9.0))];
    let shoot = |stage: &mut Stage, wind: Vec2| {
        let frame = Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            weather: windy(wind),
            ..Frame::default()
        };
        middle_of(&stage.shoot(&frame), is_red)
    };
    let (calm, there) = shoot(&mut stage, Vec2::ZERO);
    // it swings a little about where the wind bends it, so one picture isn't as the next
    let bent = [(); 4].map(|()| (shoot(&mut stage, WIND).0 - calm).x);
    let least = bent.iter().map(|x| x.abs()).fold(f32::INFINITY, f32::min);
    assert!(least > 3.0, "{bent:?}");
    stage.renderer.resources.model_missing(model);
    assert_eq!(shoot(&mut stage, WIND).1, 0);
    stage.renderer.resources.supply_model(model, made());
    let (after, again) = shoot(&mut stage, WIND);
    let after = (after - calm).x;
    println!("bent by {bent:?} pixels, and {after} when it came back");
    assert!((after - bent[3]).abs() < 0.4 * least, "{bent:?} {after}");
    assert!(there.abs_diff(again) < there / 10);
}

/// Near a bound each pixel shows one of the two levels, never none and never both; far from it one level is there alone.
#[test]
fn a_level_passes_into_the_next_pixel_by_pixel() {
    let settings = |fades: bool| {
        let mut settings = plain_settings();
        settings.nature.tree_level_fade = fades;
        settings
    };
    let Some(mut stage) = Stage::new((120, 120), settings(true)) else {
        return;
    };
    let colours = [("red", [220, 20, 20, 255]), ("green", [20, 200, 20, 255])];
    let materials = painted(&mut stage, &colours, true);
    let plates = [
        ("red", Vec3::ZERO, Vec2::splat(60.0), (0.0, 100.0), Vec4::ZERO),
        ("green", Vec3::ZERO, Vec2::splat(60.0), (100.0, 200.0), Vec4::ZERO),
    ];
    let model = stage.supply("levels", PreparedModel::tree(&model_of(&plates), &materials));
    let shares = |stage: &mut Stage, distance: f64| {
        let instances = [thing(1, model, at(0.0, 0.0, distance))];
        let picture = stage.shoot(&Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        });
        let (red, green) = (middle_of(&picture, is_red).1, middle_of(&picture, is_green).1);
        [red, green].map(|count| count as f32 / (120.0 * 120.0))
    };
    // a view narrower than 45 degrees makes things nearer for the levels
    let nearer = f64::from((north().fov * 0.5).tan() / 22.5_f32.to_radians().tan()).min(1.0);
    let place = |level: f64| level * f64::from(plain_settings().detail_distance) / nearer;
    let [red, green] = shares(&mut stage, place(80.0));
    assert!(red > 0.99 && green == 0.0, "{red} {green}");
    for (level, passed) in [(92.0, 0.2), (95.0, 0.5), (98.0, 0.8)] {
        let [red, green] = shares(&mut stage, place(level));
        assert!((green - passed).abs() < 0.05, "at {level} m {green} has passed");
        assert!(
            (red + green - 1.0).abs() < 0.01,
            "no pixel shows none: {red} {green}"
        );
    }
    let [red, green] = shares(&mut stage, place(110.0));
    assert!(green > 0.99 && red == 0.0, "{red} {green}");
    stage.renderer.set_settings(settings(false));
    let [red, green] = shares(&mut stage, place(98.0));
    assert!(
        red > 0.99 && green == 0.0,
        "without it the level holds up to its end: {red} {green}"
    );
}

/// Near by the shadow is that of the second level when the player wants it so.
#[test]
fn the_shadow_has_a_level_of_its_own() {
    let settings = |levels: bool| {
        let mut settings = plain_settings();
        settings.nature.tree_shadow_levels = levels;
        settings
    };
    let Some(mut stage) = Stage::new((160, 120), settings(false)) else {
        return;
    };
    let grey = stage.colour([150, 150, 150, 255]);
    let ground = stage.model("ground", floor(60.0), grey);
    let colours = [("red", [220, 20, 20, 255]), ("green", [20, 200, 20, 255])];
    let materials = painted(&mut stage, &colours, true);
    // the first level is a narrow post, the second one a wall
    let plates = [
        (
            "red",
            Vec3::Y * 3.0,
            Vec2::new(0.2, 3.0),
            (0.0, 100.0),
            Vec4::ZERO,
        ),
        (
            "green",
            Vec3::Y * 3.0,
            Vec2::new(4.0, 3.0),
            (100.0, 200.0),
            Vec4::ZERO,
        ),
    ];
    let model = stage.supply("levels", PreparedModel::tree(&model_of(&plates), &materials));
    let instances = [
        thing(1, ground, at(0.0, 0.0, 0.0)),
        thing(2, model, at(0.0, 0.0, 0.0)),
    ];
    let mut shoot = |levels: bool| {
        stage.renderer.set_settings(settings(levels));
        stage.shoot(&Frame {
            camera: Camera::looking_at(DVec3::new(0.0, 14.0, -14.0), DVec3::ZERO),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        })
    };
    let own = shoot(false);
    let coarse = shoot(true);
    coarse.save("trees shadow level");
    let lit = own.brightness(5, 110);
    let dark = |picture: &Picture| {
        let pixels = (0..160 * 120).filter(|index| {
            let [r, g, b] = picture.pixel(index % 160, index / 160);
            r + g + b < lit * 7 / 10 && (r - g).abs() < 40 && (g - b).abs() < 60
        });
        pixels.count()
    };
    let (narrow, wide) = (dark(&own), dark(&coarse));
    assert!(wide > narrow * 4 && wide > 300, "{narrow} {wide}");
    assert_eq!(
        middle_of(&coarse, is_green).1,
        0,
        "in the picture it is the first level"
    );
}

/// The leaves of a tree in more detail have the shade of the place it stands on.
#[test]
fn each_tree_has_a_shade_of_its_own() {
    let Some(mut stage) = Stage::new((60, 60), plain_settings()) else {
        return;
    };
    let materials = painted(&mut stage, &[("leaf", [120, 120, 120, 255])], true);
    let of = |stage: &mut Stage, mark: f32, place: DVec3| {
        let sway = Vec4::new(0.0, 0.01, 0.3 + mark, 2.0);
        let plates = [("leaf", Vec3::ZERO, Vec2::splat(4.0), (0.0, 100.0), sway)];
        let model = stage.supply(
            &format!("leaves {mark}"),
            PreparedModel::tree(&model_of(&plates), &materials),
        );
        let instances = [thing(1, model, DMat4::from_translation(place))];
        let picture = stage.shoot(&Frame {
            camera: Camera::looking_at(place - DVec3::Z * 4.0, place),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        });
        picture.middle()
    };
    let places = [
        DVec3::new(2.0, 0.0, 1.0),
        DVec3::new(5.0, 0.0, 9.0),
        DVec3::new(-40.0, 0.0, 3.0),
    ];
    let plain = places.map(|place| of(&mut stage, 0.0, place));
    assert!(
        plain
            .iter()
            .all(|colour| (0..3).all(|part| (colour[part] - plain[0][part]).abs() < 4))
    );
    for place in places {
        let [r, _, b] = of(&mut stage, 2.0, place).map(|part| part as f32);
        let tint = tree_tint(Vec2::new(place.x as f32, place.z as f32));
        // yellower where the original has it yellower
        let (warmth, usual) = (r / b, plain[0][0] as f32 / plain[0][2] as f32);
        let wanted = tint.x / tint.z;
        assert_eq!(warmth > usual, wanted > 1.0, "{place}: {warmth} {usual}, {tint}");
        assert!((warmth - usual).abs() > 0.02, "{place}: {warmth} {usual}");
    }
}

/// Light comes through a crown: it isn't as dark below as under a roof of the same size, or trunks are black by day.
#[test]
fn it_is_not_dark_under_a_crown() {
    let sky_under = |as_tree: bool| {
        let settings = Settings {
            lamp_effects: LampEffectSettings {
                dark_places: DarkPlaces::Near,
                ..LampEffectSettings::default()
            },
            ..plain_settings()
        };
        let mut stage = Stage::new((60, 60), settings)?;
        let grey = stage.colour([150, 150, 150, 255]);
        let ground = stage.model("ground", floor(60.0), grey);
        let materials = painted(&mut stage, &[("leaf", [60, 150, 60, 255])], true);
        // a slab 16 m wide, 4 m over the ground
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        for (height, up) in [(4.5, 1.0), (4.0, -1.0)] {
            let first = vertices.len() as u32;
            for (x, z) in [(-8.0, -8.0), (-8.0, 8.0), (8.0, 8.0), (8.0, -8.0)] {
                vertices.push(Vertex {
                    position: Vec3::new(x, height, z),
                    normal: Vec3::Y * up,
                    uv: Vec2::ZERO,
                    tangent: Vec4::X,
                });
            }
            let order = if up > 0.0 {
                [0, 1, 2, 0, 2, 3]
            } else {
                [0, 2, 1, 0, 3, 2]
            };
            indices.extend(order.map(|index| first + index));
        }
        let geometry = Geometry::new(vertices, Some(indices))
            .and_then(|geometry| geometry.with_user_data(vec![Vec4::ZERO; 8]))
            .expect("a sound slab");
        let mut submodel = Submodel::new("leaf", Kind::Mesh(geometry));
        submodel.surface = Surface::Material("leaf".to_owned());
        submodel.passes = Passes::Opaque;
        let mut model = Model::default();
        model.add(None, submodel);
        let slab = if as_tree {
            PreparedModel::tree(&model, &materials)
        } else {
            PreparedModel::new(&model, &materials, &PrepareOptions::default())
        };
        let slab = stage.supply("slab", slab);
        let gpu = stage.renderer.gpu.clone();
        let things = vec![
            Instance::new(1, ground, DMat4::IDENTITY),
            Instance::new(2, slab, DMat4::IDENTITY),
        ];
        stage.renderer.scenery.add(&gpu, things, &[]);
        let meter = LightMeter::default();
        meter.ask(&[DVec3::new(0.0, 1.5, 0.0)]);
        let frame = Frame {
            camera: Camera::looking_at(DVec3::new(0.0, 2.0, -20.0), DVec3::Y * 1.5),
            sky: noon(),
            lamp_effects: LampEffectInput {
                meter: Some(&meter),
                ..LampEffectInput::default()
            },
            ..Frame::default()
        };
        for number in 0..60 {
            stage.draw(&Frame {
                cut: number == 0,
                ..frame
            });
        }
        // the meter answers when the card has done a frame
        for _ in 0..6 {
            let device = &stage.renderer.gpu.device;
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("the card goes on");
            stage.draw(&frame);
        }
        Some(meter.light(0).sky)
    };
    let (Some(roof), Some(crown)) = (sky_under(false), sky_under(true)) else {
        return;
    };
    assert!(roof < 0.75, "a roof keeps the sky off: {roof}");
    assert!(crown > 0.95, "a crown doesn't: {crown}");
}
