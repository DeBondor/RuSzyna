// SPDX-License-Identifier: MPL-2.0
//! The smoke of the installation in `RSZ_MASZYNA_DIR`.

use std::path::PathBuf;

use rsz_text::Diagnostics;

use super::loader::Loader;
use super::*;

fn root() -> Option<PathBuf> {
    let root = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from);
    if root.is_none() {
        println!("RSZ_MASZYNA_DIR isn't set, nothing is checked");
    }
    root
}

/// The descriptions in `data`, by their names.
fn templates(root: &std::path::Path) -> Vec<(String, EmitterTemplate)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(root.join("data"))
        .expect("the folder is there")
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let Some(name) = name
            .strip_suffix(".txt")
            .filter(|name| name.starts_with("smokesource_"))
        else {
            continue;
        };
        let bytes = std::fs::read(entry.path()).expect("the file is read");
        let diagnostics = Diagnostics::default();
        let template = EmitterTemplate::parse(name, &String::from_utf8_lossy(&bytes), &diagnostics);
        assert!(diagnostics.is_empty(), "{name}: {:?}", diagnostics.list());
        found.push((name.to_owned(), template));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_description_makes_smoke() {
    let Some(root) = root() else { return };
    let templates = templates(&root);
    assert!(!templates.is_empty());
    let Some(mut stage) = Stage::new((160, 160), airy()) else {
        return;
    };
    let wall = stage.plate(Vec2::splat(3000.0), [70, 90, 120, 255]);
    let instances = [thing(1, wall, at(0.0, 0.0, 2000.0))];
    for (name, template) in templates {
        assert!(
            template.spawn_rate > 0.0 && template.opacity_change.step < 0.0,
            "{name}: {template:?}"
        );
        let frame = Frame {
            camera: north(),
            sky: noon(),
            instances: &instances,
            ..Frame::default()
        };
        blow_away(&mut stage, &frame);
        let clean = run(&mut stage, &frame, 0.1);
        // as far away as it takes to see it whole
        let far = 7.0 * f64::from(template.size[1]).max(0.6);
        let emitters = [Emitter {
            burning: true,
            ..Emitter::new(1, &template, DVec3::new(0.0, -0.2 * far, far))
        }];
        let picture = run(
            &mut stage,
            &Frame {
                particles: from(&emitters),
                ..frame
            },
            2.0,
        );
        picture.save(&format!("installation {name}"));
        // the thinnest of them are hardly more than a breath
        let seen = change(&picture, &clean, 2).1;
        println!("{name}: lives {:.1} s, {seen} pixels", template.mean_life());
        assert!(seen > 30, "{name}: {seen} pixels");
    }
}

/// The engine with a source in its model, and a description for it: `RSZ_MODEL` names another one.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_engine_smokes_where_its_model_says() {
    let Some(root) = root() else { return };
    let templates = templates(&root);
    let Some(mut stage) = Stage::new((1280, 720), Settings::of(Quality::High)) else {
        return;
    };
    let path = std::env::var("RSZ_MODEL").unwrap_or_else(|_| "dynamic/cd/754_v1/754".into());
    let folder = path[..=path.rfind('/').expect("a path with a folder")].to_owned();
    let mut loader = Loader::new(root);
    let (id, model) = loader
        .model(&mut stage.renderer.resources, &path, &folder)
        .expect("the model is read");
    let places = model.rest_transforms();
    let sources: Vec<(String, Vec3)> = model
        .iter()
        .filter(|(_, submodel)| submodel.is_smoke_source())
        .map(|(id, submodel)| {
            let place = places[id.index()].transform_point3(Vec3::ZERO);
            (submodel.name.to_ascii_lowercase(), place)
        })
        .collect();
    println!("{path}: {sources:?}");
    assert!(!sources.is_empty());
    let grey = stage.colour([118, 116, 110, 255]);
    let ground = stage.model("ground", floor(1500.0), grey);
    let instances = [
        thing(1, id, at(0.0, 0.0, 0.0)),
        thing(2, ground, at(0.0, -0.01, 0.0)),
    ];
    let emitters: Vec<_> = sources
        .iter()
        .zip(0..)
        .filter_map(|((name, place), id)| {
            let (_, template) = templates
                .iter()
                .find(|(other, _)| name.starts_with(other.as_str()))?;
            Some(Emitter {
                vehicle_speed: Some(0.0),
                ..Emitter::new(id, template, place.as_dvec3())
            })
        })
        .collect();
    assert_eq!(emitters.len(), sources.len(), "each has its description");
    let frame = Frame {
        camera: Camera {
            fov: 0.8,
            ..Camera::looking_at(DVec3::new(13.0, 3.5, 17.0), DVec3::new(0.0, 3.2, 0.0))
        },
        sky: noon(),
        instances: &instances,
        ..Frame::default()
    };
    for _ in 0..100 {
        stage.draw(&frame);
        loader.serve(&mut stage.renderer.resources);
    }
    let clean = run(&mut stage, &frame, 0.2);
    let picture = run(
        &mut stage,
        &Frame {
            particles: from(&emitters),
            ..frame
        },
        5.0,
    );
    picture.save("installation engine");
    let (middle, count) = change(&picture, &clean, 12);
    println!("{count} pixels around {middle}");
    assert!(count > 1000 && middle.y < 360.0, "{count} pixels around {middle}");
}
