// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_scenario_index.cpp
//! The index of a scenario.

use rsz_scenery::{IndexError, PERMANENT_COUPLING, ScenarioIndex, read_header};
use rsz_text::Diagnostics;

use crate::folder::{Folder, said};

const SCENARIO: &str = "//$n Test scenario\n//$d The first line\n//$d The second line\n//$i test.jpg\n//$l Tests\n\
    //$f pl inne/test/opis.txt The description\n//$a\n\
    time 10:30 06:00 16:30 endtime\n\
    atmo 0.6 0.7 0.7 1000 3000 0.7 0.7 0.6 -1.2 endatmo\n\
    config movelight 172\nscenario.weather.temperature 26 endconfig\n\
    include maps/track.scm end\ninclude maps/template.inc 1 2 end\nFirstInit\n\
    trainset Own_Train Track_A 12.5 30\n//$o The train of the player\n\
    node -1 0 Loco1 dynamic wagon/loco ep07-1.dds EP07 0.0 headdriver 3.ab 0 enddynamic\nendtrainset\n\
    include maps/consists.scm end\ninclude maps/nothing.scm end\ninclude maps\\Consists.scm end\n\
    include maps/gone.scm end\n";

const CONSISTS: &str = "// the consists\r\ntrainset Decor1 Track_B 0 0 reversed\r\n//$o A decoration\r\n\
    node -1 0 Wagon1 dynamic wagon/a skin.dds wagon 1.5 nobody 3 10 coal enddynamic\r\n\
    node -1 0 Wagon2 dynamic wagon\\b none wagon 0 nobody 0.x 0 enddynamic\r\nendtrainset\n\
    node -1 0 Car dynamic cars/car none car 0 nobody 0 0 enddynamic\n\
    trainset Decor2 Track_C -3 0\nendtrainset\n";

/// The index the original makes of the scenario above.
pub fn index() -> String {
    format!(
        "// the index of a scenario\nversion\t1\nscenario\ttest.scn\n\
        mark\t1\tn Test scenario\nmark\t2\td The first line\nmark\t3\td The second line\nmark\t4\ti test.jpg\n\
        mark\t5\tl Tests\nmark\t6\tf pl inne/test/opis.txt The description\nmark\t7\ta\n\
        mark\t16\to The train of the player\n\
        statement\t8\ttime 10:30 06:00 16:30 endtime\n\
        statement\t9\tatmo 0.6 0.7 0.7 1000 3000 0.7 0.7 0.6 -1.2 endatmo\n\
        statement\t10\tconfig movelight 172 scenario.weather.temperature 26 endconfig\n\
        held\tmaps/track.scm\nstoredfiles\t2\nstored\tmaps/template.inc\nstored\tmaps/track.scm\n\
        trainset\ttest.scn\t15\t18\town_train\ttrack_a\t12.5\t30\t0\n\
        description\tThe train of the player\n\
        vehicle\tLoco1\twagon/loco\tep07-1.dds\tEP07\t0\theaddriver\t3\tab\t0\tnone\n\
        trainset\tmaps/consists.scm\t2\t6\tdecor1\ttrack_b\t0\t0\t1\ndescription\tA decoration\r\n\
        vehicle\tWagon1\twagon/a\tskin.dds\twagon\t1.5\tnobody\t3\t\t10\tcoal\n\
        vehicle\tWagon2\twagon\\b\tnone\twagon\t0\tnobody\t0\tx\t0\tnone\n\
        trainset\tmaps/consists.scm\t8\t9\tdecor2\ttrack_c\t-3\t0\t0\n\
        text\tmaps/consists.scm\t{}\n{CONSISTS}\n",
        CONSISTS.len()
    )
}

fn folder() -> Folder {
    let mut folder = Folder::default();
    folder.put("scenery/test.scn", SCENARIO);
    folder.put("scenery/maps/consists.scm", CONSISTS);
    folder.put("scenery/maps/nothing.scm", "// nothing\n");
    folder.put(
        "scenery/maps/track.scm",
        "node -1 0 rail track normal 100 1.435 endtrack",
    );
    folder
}

#[test]
fn index_has_what_a_launcher_shows() {
    let mut folder = Folder::default();
    folder.put("scenery/source/test.scenario.eu07", index());
    let index = ScenarioIndex::read(&folder, "test.scn").unwrap().unwrap();
    assert_eq!(index.scenario, "test.scn");
    assert_eq!(index.held, ["maps/track.scm"]);
    assert_eq!(
        index.stored.as_deref().unwrap(),
        ["maps/template.inc", "maps/track.scm"]
    );
    assert_eq!(index.texts.len(), 1);
    assert_eq!(index.texts[0].bytes, CONSISTS.as_bytes());
    let [own, decoration, last] = &index.trainsets[..] else {
        panic!("three trainsets")
    };
    assert_eq!((&*own.file, own.trainset.lines), ("test.scn", (15, 18)));
    assert_eq!(
        (&*own.trainset.name, &*own.trainset.track),
        ("own_train", "track_a")
    );
    assert_eq!((own.trainset.offset, own.trainset.velocity), (12.5, 30.0));
    let loco = &own.trainset.vehicles[0];
    assert_eq!(
        (loco.node.name.as_deref(), &*loco.folder),
        (Some("Loco1"), "wagon/loco")
    );
    assert_eq!((loco.coupling, loco.parameters.as_deref()), (3, Some("ab")));
    assert_eq!((&*loco.driver, &loco.load), ("headdriver", &None));
    assert!(decoration.trainset.reversed);
    assert_eq!(decoration.trainset.description.as_deref(), Some("A decoration"));
    let [first, second] = &decoration.trainset.vehicles[..] else {
        panic!("two vehicles")
    };
    // the gap leaves it uncoupled
    assert_eq!(
        (first.offset, first.coupling, &*first.definition),
        (1.5, 0, "wagon")
    );
    assert_eq!(
        first.load.as_ref().map(|load| (load.count, &*load.kind)),
        Some((10, "coal"))
    );
    assert_eq!((&*second.folder, &second.skin), ("wagon/b", &None));
    assert_eq!((last.trainset.offset, last.trainset.vehicles.len()), (-3.0, 0));
    assert!(ScenarioIndex::read(&folder, "other.scn").unwrap().is_none());
}

#[test]
fn index_made_from_the_files_is_the_same() {
    let folder = folder();
    let diagnostics = Diagnostics::default();
    let mut made = ScenarioIndex::make(&folder, "test.scn", &diagnostics).unwrap();
    assert_eq!(said(&diagnostics), [""; 0]);
    let read = ScenarioIndex::parse(index().as_bytes()).unwrap();
    // what only the packages know, and what the index doesn't say
    made.held = read.held.clone();
    made.stored = read.stored.clone();
    for set in &mut made.trainsets {
        for vehicle in &mut set.trainset.vehicles {
            vehicle.at.1 = set.trainset.lines.0;
        }
    }
    assert_eq!(made, read);
    let header = made.header(&diagnostics);
    assert_eq!(header, read.header(&diagnostics));
    let mut plain = read_header(SCENARIO.as_bytes(), "scenery/test.scn", &diagnostics);
    plain.trainsets[0].vehicles[0].at.1 = 15;
    plain.includes = header.includes.clone();
    assert_eq!(header, plain);
    assert_eq!(
        header.config,
        ["movelight", "172", "scenario.weather.temperature", "26"]
    );
    assert!(ScenarioIndex::make(&folder, "other.scn", &diagnostics).is_err());
}

#[test]
fn places_of_indexes_follow_the_scenario() {
    assert_eq!(
        ScenarioIndex::path("l61+l144_tlk.scn"),
        "scenery/source/l61+l144_tlk.scenario.eu07"
    );
    assert_eq!(
        ScenarioIndex::path("map/l1.scn"),
        "scenery/source/map/l1.scenario.eu07"
    );
}

#[test]
fn later_keys_are_passed_over_and_later_versions_refused() {
    let parse = |text: &str| ScenarioIndex::parse(text.as_bytes());
    let later = parse("version\t1\nscenario\ttest.scn\nfuture\tsomething\nheld\tmaps/track.scm\n").unwrap();
    assert_eq!((later.held.len(), later.stored), (1, None));
    let fault = |text: &str| parse(text).unwrap_err().to_string();
    assert_eq!(
        fault("version\t2\nscenario\ttest.scn\n"),
        "the index is of version 2, newer than this build reads (1)"
    );
    assert_eq!(
        fault("version\t1\ntext\tmaps/a.scm\t100\nshort\n"),
        "line 2: a bad text"
    );
    assert_eq!(
        fault("version\t1\ntext\ta\t4\n1\n2\n\nmark\tx\ty"),
        "line 5: a bad mark"
    );
    for (line, what) in [
        ("version\tx", "version"),
        ("mark\t1", "mark"),
        ("statement\t+1\ttime", "statement"),
        ("stored\ta", "stored"),
        ("description\ta", "description"),
        ("vehicle\ta\tb\tc\td\t0\te\t3\t\t0\tnone", "vehicle"),
        ("trainset\ta\t1\t2\tb\tc\t0\t0", "trainset"),
        ("trainset\ta\t1\t2\tb\tc\t0\t0\t2", "trainset"),
        ("trainset\ta\t1\t2\tb\tc\tinf\t0\t1", "trainset"),
    ] {
        assert_eq!(fault(line), format!("line 1: a bad {what}"));
        assert!(matches!(parse(line), Err(IndexError::Line { line: 1, .. })));
    }
}

#[test]
fn couplings_and_places_of_vehicles_are_as_in_the_scenery() {
    let vehicle = |offset: &str, coupling: &str| {
        let text = format!(
            "trainset\ta\t1\t2\tb\tc\t0\t0\t0\nvehicle\tnone\ta\tb\tc\t{offset}\td\t{coupling}\t\t5\tnone"
        );
        let index = ScenarioIndex::parse(text.as_bytes()).unwrap();
        index.trainsets[0].trainset.vehicles[0].clone()
    };
    let turned = vehicle("-1", "3");
    assert_eq!((turned.turned, turned.offset, turned.coupling), (true, 0.0, 3));
    assert_eq!(turned.node.name, None);
    // -3 as the original has it, a number without a sign
    assert_eq!(vehicle("0", "4294967293").coupling, 3 | PERMANENT_COUPLING);
}
