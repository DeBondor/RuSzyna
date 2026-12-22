// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_scenario_index.cpp, tests/unit/test_georeference.cpp
//! What a launcher reads.

use rsz_scenery::{Georeference, Header, Link, Mark, Time, read_header};
use rsz_text::Diagnostics;

const SCENARIO: &str = "//$n Test scenario\n\
    //$d The first line\n\
    //$d The second line\n\
    //$i test.jpg\n\
    //$l Tests\n\
    //$f pl inne/test/opis.txt The description\n\
    //$a\n\
    time 10:30 06:00 16:30 endtime\n\
    atmo 0.6 0.7 0.7 1000 3000 0.7 0.7 0.6 -1.2 endatmo\n\
    config movelight 172\n\
    scenario.weather.temperature 26 endconfig\n\
    include maps/track.scm end\n\
    include maps/template.inc 1 2 end\n\
    FirstInit\n\
    trainset Own_Train Track_A 12.5 30\n\
    //$o The train of the player\n\
    node -1 0 Loco1 dynamic pkp/EP07 ep07-1.dds EP07 0.0 headdriver 3.ab 0 enddynamic\n\
    endtrainset\n\
    include maps/consists.scm end\n\
    include maps/nothing.scm end\n\
    include maps\\Consists.scm end\n\
    include maps/gone.scm end\n";

/// Line ends of both kinds, a loose vehicle, and vehicles with a load, parameters and a folder with a backslash.
const CONSISTS: &str = "// the consists\r\n\
    trainset Decor1 Track_B 0 0 reversed\r\n\
    //$o A decoration\r\n\
    node -1 0 Wagon1 dynamic pkp/wagon skin.dds wagon 1.5 nobody 3 10 coal enddynamic\r\n\
    node -1 0 Wagon2 dynamic pkp\\wagon none wagon 0 nobody 0.x 0 enddynamic\r\n\
    endtrainset\n\
    node -1 0 Car dynamic cars/car none car 0 nobody 0 0 enddynamic\n\
    trainset Decor2 Track_C -3 0\n\
    endtrainset\n";

fn header(text: &str) -> Header {
    read_header(text.as_bytes(), "test.scn", &Diagnostics::default())
}

#[test]
fn the_header_of_a_scenery() {
    let header = header(SCENARIO);
    assert_eq!(header.title.as_deref(), Some("Test scenario"));
    assert_eq!(header.title_or("scenery/test.scn"), "Test scenario");
    assert_eq!(header.description, ["The first line", "The second line"]);
    assert_eq!(
        (header.image.as_deref(), header.category.as_deref()),
        (Some("test.jpg"), Some("Tests"))
    );
    let link = Link {
        language: "pl".into(),
        file: "inne/test/opis.txt".into(),
        label: "The description".into(),
    };
    assert_eq!(
        (header.links, header.old, header.georeference),
        (vec![link], true, None)
    );
    assert_eq!(header.time, Some(Time { hour: 10, minute: 30 }));
    let atmosphere = header.atmosphere.expect("it is there");
    assert_eq!(
        (atmosphere.fog, atmosphere.overcast),
        ([1000.0, 3000.0], Some(-1.2))
    );
    assert_eq!(
        header.config,
        ["movelight", "172", "scenario.weather.temperature", "26"]
    );
    // once each, and none with parameters
    let includes: Vec<_> = header.includes.iter().map(|name| &**name).collect();
    assert_eq!(
        includes,
        [
            "maps/track.scm",
            "maps/consists.scm",
            "maps/nothing.scm",
            "maps/gone.scm"
        ]
    );

    let [own] = &header.trainsets[..] else { panic!() };
    assert_eq!(
        (own.lines, &*own.name, &*own.track, own.offset, own.velocity),
        ((15, 18), "own_train", "track_a", 12.5, 30.0)
    );
    assert_eq!(own.description.as_deref(), Some("The train of the player"));
    let [vehicle] = &own.vehicles[..] else { panic!() };
    assert_eq!(vehicle.node.name.as_deref(), Some("Loco1"));
    assert_eq!(
        (&*vehicle.folder, vehicle.skin.as_deref(), &*vehicle.definition),
        ("pkp/EP07", Some("ep07-1.dds"), "EP07")
    );
    assert_eq!(
        (&*vehicle.driver, vehicle.coupling, vehicle.parameters.as_deref()),
        ("headdriver", 3, Some("ab"))
    );
    assert_eq!((vehicle.offset, vehicle.load.clone()), (0.0, None));

    let mark = |line, letter, text: &str| Mark {
        line,
        letter,
        text: text.into(),
    };
    assert_eq!(header.marks.len(), 8);
    assert_eq!(header.marks[0], mark(1, 'n', "Test scenario"));
    assert_eq!(header.marks[6], mark(7, 'a', ""));
    assert_eq!(header.marks[7], mark(16, 'o', "The train of the player"));
}

#[test]
fn the_trainsets_of_an_included_file() {
    let header = header(CONSISTS);
    assert_eq!(
        (header.title.as_deref(), header.title_or("maps\\consists.scm")),
        (None, "consists")
    );
    let [first, second] = &header.trainsets[..] else {
        panic!()
    };
    assert_eq!((first.lines.0, &*first.name, first.reversed), (2, "decor1", true));
    assert_eq!(first.description.as_deref(), Some("A decoration"));
    let [loaded, empty] = &first.vehicles[..] else {
        panic!()
    };
    let load = loaded.load.as_ref().expect("it is loaded");
    assert_eq!((loaded.offset, load.count, &*load.kind), (1.5, 10, "coal"));
    assert_eq!((&*empty.folder, empty.skin.as_deref()), ("pkp/wagon", None));
    assert_eq!((empty.coupling, empty.parameters.as_deref()), (0, Some("x")));
    assert_eq!(
        (&*second.name, second.offset, second.vehicles.len()),
        ("decor2", -3.0, 0)
    );
}

#[test]
fn a_trainset_without_its_end() {
    let vehicle = "node -1 0 a dynamic d s v 0 nobody 0 0 enddynamic";
    let header = header(&format!(
        "trainset a t 0 0 {vehicle}\n trainset b t 0 0 {vehicle} {vehicle}"
    ));
    let counts: Vec<_> = header
        .trainsets
        .iter()
        .map(|trainset| trainset.vehicles.len())
        .collect();
    assert_eq!(counts, [1, 2]);
}

#[test]
fn where_a_scenery_is() {
    let puwg = |east, north| Some(Georeference::Puwg1992 { east, north });
    // kilometres as a rule, metres from the editor
    assert_eq!(
        Georeference::from_text("PUWG1992 488 320"),
        puwg(488_000.0, 320_000.0)
    );
    assert_eq!(
        Georeference::from_text("PUWG1992 488123.5 320456.25"),
        puwg(488_123.5, 320_456.25)
    );
    let grid = Some(Georeference::Eu07 {
        east: 514.0,
        north: 441.0,
    });
    assert_eq!(Georeference::from_text("EU07-424 514 441 //Somewhere"), grid);
    assert_eq!(Georeference::from_text("UTM34 488 320"), None);
    assert_eq!(Georeference::from_text("PUWG1992"), None);
    assert_eq!(
        header("//$g PUWG1992 488 320\n").georeference,
        puwg(488_000.0, 320_000.0)
    );
}

#[test]
fn texts_in_the_old_encoding() {
    // "Łódź" in Windows-1250
    let header = read_header(b"//$n \xA3\xF3d\x9F\n", "a.scn", &Diagnostics::default());
    assert_eq!(header.title.as_deref(), Some("\u{141}\u{f3}d\u{17a}"));
}
