// SPDX-License-Identifier: MPL-2.0

use std::collections::HashSet;

use rsz_model::{Kind, Model, Skin, Surface};
use rsz_vehicle_def::mmd::SlottedLever;
use rsz_walk::VehicleMotion;

use super::*;
use crate::stage::controls::apart;
use crate::world::works::Works;

fn kind() -> VehicleKind {
    let mut def = rsz_vehicle_def::VehicleDef::default();
    def.mmd.models.slotted_levers.push(SlottedLever {
        name: "naped".into(),
        ..SlottedLever::default()
    });
    VehicleKind {
        folder: "dynamic/made/".into(),
        type_name: "coach".into(),
        skin: None,
        load: None,
        def,
        models: vec![(VehicleModel::Main, "dynamic/made/coach".into())],
        loads: [("", "dynamic/made/stakes"), ("passengers", "dynamic/made/people")]
            .map(|(load, path)| (load.to_owned(), path.to_owned()))
            .into(),
        marks: 0,
    }
}

fn model(names: &[&str]) -> Model {
    let mut model = Model::default();
    for name in names {
        model.add(None, Submodel::new(*name, Kind::Group));
    }
    model
}

fn scene(kind: VehicleKind, parts: Vec<PartState>, works: Works) -> Scene {
    Scene {
        vehicles: vec![VehicleScene {
            id: VehicleId(3),
            name: "coach".into(),
            kind: Arc::new(kind),
            motion: VehicleMotion::at(Pose::IDENTITY),
            shake: Default::default(),
            parts: parts.into(),
            doors: Arc::from([]),
            coupled: [None, None],
            lamps: Arc::from([]),
            works: Arc::new(works),
        }],
        ..Scene::default()
    }
}

#[test]
fn what_the_game_changes_stays_apart_from_the_walls() {
    let names = [
        "wall",
        "cpneumatic1_xon",
        "naped",
        "boogie01",
        "Korytarz00",
        "przedzial3",
        "external_load0",
        "Winter_variant",
        "tablica",
        "compartment",
    ];
    let mut model = model(&names);
    let sign = model.find("tablica").expect("it");
    let mut other = Model::default();
    for (id, submodel) in model.iter() {
        let mut own = Submodel::new(submodel.name.clone(), Kind::Group);
        if id == sign {
            own.surface = Surface::Skin(Skin::numbered(4).expect("a skin"));
        }
        other.add(None, own);
    }
    model = other;
    let room = model.find("przedzial3").expect("it");
    let person = model.add(Some(room), Submodel::new("babcia", Kind::Group));
    let named = |ids: HashSet<u32>| -> Vec<String> {
        let own = model.iter().filter(|(id, _)| ids.contains(&(id.index() as u32)));
        own.map(|(_, submodel)| submodel.name.clone()).collect()
    };
    let kind = kind();
    // `compartment` has no number, but the names of that beginning were always kept
    assert_eq!(named(apart(&kind, &model, false)), names[1..]);
    let of_load = apart(&kind, &model, true);
    assert!(
        of_load.contains(&(person.index() as u32)),
        "people get in one by one"
    );
}

#[test]
fn a_vehicle_has_a_model_for_whatever_it_carries_now() {
    let kind = kind();
    assert_eq!(
        kind.model_of_load(Some("Passengers")),
        Some("dynamic/made/people")
    );
    assert_eq!(kind.model_of_load(None), Some("dynamic/made/stakes"));
    assert_eq!(kind.model_of_load(Some("coal")), None);
    assert!(kind.is_load("dynamic/made/people") && !kind.is_load("dynamic/made/coach"));
    let other = VehicleKind {
        marks: 1,
        ..self::kind()
    };
    assert_ne!(
        kind.name_of("cab"),
        other.name_of("cab"),
        "it moves other parts of the same file"
    );
}

#[test]
fn the_first_of_two_submodels_of_one_name_is_shown() {
    let info = ModelInfo::of(&model(&["lamp_on", "lamp_on"]));
    let lamp = PartState {
        submodel: "Lamp_on".into(),
        visible: Some(true),
        ..PartState::default()
    };
    let scene = scene(kind(), vec![lamp], Works::default());
    let (_, states) = look_of(
        &info,
        VehicleModel::Main,
        &scene.vehicles[0],
        &scene,
        false,
        None,
        &mut Default::default(),
    );
    let shown: Vec<_> = states
        .iter()
        .map(|state| (state.submodel, state.visible))
        .collect();
    assert_eq!(shown, [(0, Some(true))]);
}

#[test]
fn snow_lies_on_a_vehicle_only_in_winter() {
    let info = ModelInfo::of(&model(&["body", "winter_variant"]));
    let mut scene = scene(kind(), Vec::new(), Works::default());
    for (season, lies) in [(Season::Winter, true), (Season::Summer, false)] {
        scene.weather.season = season;
        let look = |which| {
            look_of(
                &info,
                which,
                &scene.vehicles[0],
                &scene,
                false,
                None,
                &mut Default::default(),
            )
            .1
        };
        assert_eq!(look(VehicleModel::Main)[0].visible, Some(lies));
        assert!(look(VehicleModel::Attachment(0)).is_empty());
    }
}

/// The files of the livery of a kind which comes for the first time are read by other threads: nothing of it is drawn before.
#[test]
fn a_new_livery_is_asked_for_and_not_read_while_a_picture_is_made() {
    use crate::content::files::{mount, own_world};
    use crate::content::{Watch, Wish};
    let options = rsz_render::GpuOptions::default();
    let Ok(gpu) = rsz_render::Gpu::headless(&options) else {
        println!("SKIPPED, there is no graphics card");
        return;
    };
    let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
    let wish = Wish {
        scenery: "testowo_spacer.scn".into(),
        seed: 1,
        ..Wish::default()
    };
    let content = Content::load(files, &wish, &Watch::default()).expect("it can be read");
    let low = rsz_render::Settings::of(rsz_render::Quality::Low);
    let mut renderer = Renderer::new(&gpu, low);
    let painted = VehicleKind {
        folder: "dynamic/testowo/".into(),
        skin: Some("tek4_mieta".into()),
        ..kind()
    };
    let scene = scene(painted, Vec::new(), Works::default());
    let (mut trains, mut book) = (Trains::default(), Book::default());
    let (infos, mut sources, known) = (HashMap::new(), HashMap::new(), HashMap::new());
    let mut draw = |trains: &mut Trains| {
        let view = View {
            content: &content,
            infos: &infos,
            sources: &mut sources,
            book: &mut book,
            scene: &scene,
            eye: DVec3::new(5.0, 2.0, 0.0),
            wet: None,
            known: &known,
        };
        let mut instances = Vec::new();
        trains.add(
            &mut renderer,
            view,
            &mut instances,
            &mut Vec::new(),
            &mut Vec::new(),
        );
        instances
    };
    assert!(draw(&mut trains).is_empty(), "it waits for its livery");
    let [kind] = trains.take_unread().try_into().expect("one kind");
    assert!(
        draw(&mut trains).is_empty() && trains.take_unread().is_empty(),
        "it is asked for once"
    );
    let specs = content.materials.skins(&kind.folder, "tek4_mieta");
    assert!(specs[0].is_some());
    trains.set_livery(kind, specs);
    for _ in 0..2 {
        let drawn = draw(&mut trains);
        assert!(!drawn.is_empty());
        assert!(
            drawn.iter().all(|instance| instance.skins[0].is_some()),
            "it wears it, and its load too"
        );
    }
}

#[test]
fn the_lamps_of_an_end_shine_as_one_by_their_picture() {
    let kind = kind();
    let [left, right, upper] = crate::world::looks::headlights(&kind, rsz_core::End::Front, 2.0 / 3.0);
    let desk = SceneLamp {
        direction: None,
        beam: false,
        ..upper
    };
    let mut lamps = Vec::new();
    super::headlights(&[left, upper, desk], &kind, &Pose::IDENTITY, &mut lamps);
    assert_eq!(lamps.len(), 2, "the one of the desk stays by itself");
    let LampShape::Headlights {
        direction, back, lit, ..
    } = lamps[1].shape
    else {
        panic!("{:?}", lamps[1].shape)
    };
    assert_eq!(lit, [true, true, false]);
    assert!(direction.z > 0.99 && f64::from(back) > 75.0);
    // two of them: once the light of the bulb, as `renderlight.factor`
    assert!((lamps[1].colour.x - 1.0).abs() < 1e-3, "{}", lamps[1].colour);
    assert!(lamps[1].position.x == 0.0 && right.position.x < 0.0);
}

#[test]
fn the_variants_of_a_model_of_a_vehicle_are_in_its_picture() {
    use rsz_model::eu07m::{Attached, Component, Rigged, Target, Variants};

    let mut rigged = Rigged {
        model: model(&["new", "old", "wall"]),
        ..Rigged::default()
    };
    let find = |name: &str| rigged.model.find(name).expect("it");
    let (new, old) = ([find("new")], [find("old")]);
    let variants = Variants::new("age", 1, [("new", &new[..]), ("old", &old[..])]);
    rigged.components.push(Attached {
        target: Target::Model,
        component: Component::Variants(variants),
    });
    let info = ModelInfo::rigged(&rigged);
    let scene = scene(kind(), Vec::new(), Works::default());
    let vehicle = &scene.vehicles[0];
    let (pose, states) = look_of(
        &info,
        VehicleModel::Main,
        vehicle,
        &scene,
        false,
        [],
        &mut Hang::default(),
    );
    assert!(pose.is_none(), "nothing of it moves");
    let seen: Vec<_> = states
        .iter()
        .map(|state| (state.submodel, state.visible))
        .collect();
    assert_eq!(seen, [(0, Some(false)), (1, Some(true))]);
}
