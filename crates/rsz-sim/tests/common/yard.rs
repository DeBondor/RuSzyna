// SPDX-License-Identifier: MPL-2.0
//! The small station of `docs/SCENERY-LUA.md` (`tests/fixtures/script/`), made up to the last file, with a script of the test on it.
#![allow(dead_code)] // each test takes its part

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{Happening, Simulation};
use rsz_text::Severity;
use rsz_vfs::{Layer, LayerSource, Vfs};
use rsz_weather::Date;

const VEHICLES: [(&str, &str); 6] = [
    ("engine.fiz", include_str!("../fixtures/script/engine.fiz")),
    ("engine.mmd", include_str!("../fixtures/script/engine.mmd")),
    ("engine.t3d", include_str!("../fixtures/script/engine.t3d")),
    (
        "engine.walk.toml",
        include_str!("../fixtures/script/engine.walk.toml"),
    ),
    ("wagon.fiz", include_str!("../fixtures/script/wagon.fiz")),
    ("wagon.mmd", "models: wagon.t3d\nendmodels\n"),
];

/// Where the files of a test are.
fn root(name: &str) -> PathBuf {
    Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("yard-{name}"))
}

pub fn wish() -> Wish {
    Wish {
        scenery: "yard.scn".into(),
        seed: 7,
        date: Some(Date {
            year: 2026,
            month: 6,
            day: 15,
        }),
        ground: GroundDetail::None,
        vehicle_models: false,
        ..Wish::default()
    }
}

/// The station with these lines more in its scenery, and with these scripts, `station.lua` and on.
pub fn yard(name: &str, more: &str, scripts: &[&str]) -> Arc<Content> {
    let root = root(name);
    // of an earlier run
    let _ = std::fs::remove_dir_all(&root);
    let vehicles = root.join("dynamic/made");
    let scenery = root.join("scenery");
    for folder in [&vehicles, &scenery] {
        std::fs::create_dir_all(folder).expect("a folder for tests");
    }
    let write = |path: PathBuf, text: &str| std::fs::write(path, text).expect("it can be written");
    for (file, text) in VEHICLES {
        write(vehicles.join(file), text);
    }
    let mut main = format!("{}\n{more}\n", include_str!("../fixtures/script/yard.scn"));
    for (number, script) in scripts.iter().enumerate() {
        let file = match number {
            0 => "station.lua".to_owned(),
            number => format!("station{number}.lua"),
        };
        write(scenery.join(&file), script);
        main += &format!("lua {file}\n");
    }
    main += include_str!("../fixtures/script/train.scn");
    write(scenery.join("yard.scn"), &main);
    write(
        scenery.join("line.txt"),
        include_str!("../fixtures/script/line.txt"),
    );
    write(scenery.join("arrivals.txt"), "1012\n1020\n");
    let layer = Layer::scan(LayerSource::installation(root.clone())).expect("it was just written");
    let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer");
    let wish = Wish {
        script_data: Some(root.join("data")),
        ..wish()
    };
    let content = Content::load(files, &wish, &Watch::new()).expect("it can be read");
    let faults = content.report.faults.iter();
    let errors: Vec<String> = faults
        .filter(|fault| fault.severity == Severity::Error)
        .map(ToString::to_string)
        .collect();
    assert_eq!(errors, [] as [String; 0], "{name}");
    content
}

/// What the scripts wrote since the last time: the lines of `print`, and the errors.
pub fn told(simulation: &mut Simulation) -> (Vec<String>, Vec<String>) {
    let (mut lines, mut errors) = (Vec::new(), Vec::new());
    for happening in simulation.take_happenings() {
        if let Happening::Script { error, text } = happening {
            if error { &mut errors } else { &mut lines }.push(text);
        }
    }
    (lines, errors)
}
