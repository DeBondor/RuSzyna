// SPDX-License-Identifier: MPL-2.0

use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use rsz_vfs::{Layer, LayerSource};

use super::*;
use crate::text::Language;
use crate::train::Crew;

fn write(root: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = root.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, rsz_text::encode_1250(text)).unwrap();
    }
}

/// tests/unit/test_scenario_index.cpp, with an own line, a title in two languages and vehicles which are there
const SCENARIO: &str = "//$n Test scenario\n//$d The first line\n//$d The second line\n//$i test.jpg\n//$l Tests\n\
    //$f pl inne/test/opis.txt The description\n//$a\ntime 10:30 06:00 16:30 endtime\n\
    include maps/track.scm end\ninclude maps/template.inc 1 2 end\nFirstInit\ntrainset Own_Train Track_A 12.5 30\n\
    //$o @train\nnode -1 0 Loco1 dynamic made/fox fox-1.dds Fox 0.0 headdriver 3.ab 0 enddynamic\nendtrainset\n\
    include maps/consists.scm end\ninclude maps\\Consists.scm end\ninclude maps/gone.scm end\n";
const CONSISTS: &str = "// the consists\r\ntrainset 40 Track_B 0 0 reversed\r\n//$o - a decoration\r\n\
    node -1 0 Wagon1 dynamic made/wagon skin.dds wagon 1.5 nobody 3 10 coal enddynamic\r\n\
    node -1 0 Wagon2 dynamic made\\wagon none wagon -1 nobody -3.x 0 enddynamic\r\nendtrainset\n";

fn game(root: &Path) {
    write(
        root,
        &[
            ("scenery/test.scn", SCENARIO),
            ("scenery/$test.scn", SCENARIO),
            ("scenery/Zażółć.scn", "trainset none t 0 0\nendtrainset"),
            ("scenery/maps/track.scm", "node -1 0 rail track normal 100"),
            ("scenery/maps/consists.scm", CONSISTS),
            (
                "scenery/i18n/test_en.json",
                "{ \"train\": \"The train of the player\" }",
            ),
            ("scenery/i18n/test_pl.json", "{ \"train\": \"Pociag gracza\" }"),
            ("scenery/images/test.jpg", "not really"),
            (
                "scenery/source/packed.scenario.eu07",
                "version\t1\nscenario\tpacked.scn\nmark\t1\tn Packed\nstatement\t8\ttime 12:15 endtime\n\
                 trainset\tpacked.scn\t3\t5\tnone\tt\t0\t0\t0\nvehicle\ta\tmade/fox\tnone\tfox\t0\theaddriver\t0\t\t0\tnone\n",
            ),
            (
                "scenery/source/test.scenario.eu07",
                "version\t1\nscenario\ttest.scn\n",
            ),
            (
                "dynamic/made/fox/textures.txt",
                "!=e,fox\nfox-1.mat=Fox,FOX,fox-1//v1,Fox-1,RSZ,Old_Town,02.05.1995,Works,Ann,Bob\n@fox=1\n",
            ),
            (
                "dynamic/made/fox/fox.fiz",
                "Param. Category=train M=80000 Vmax=125\nDimensions: L=16 H=4 W=3\n",
            ),
            (
                "dynamic/made/wagon/wagon.fiz",
                "Param. Category=train M=20000 Vmax=100\nDimensions: L=14 H=4 W=3\n",
            ),
            ("data/load_weights.txt", "{ people: 80 }"),
        ],
    );
    let picture = [b"BM".as_slice(), &[0; 100]].concat();
    fs::create_dir_all(root.join("textures/mini")).unwrap();
    fs::write(root.join("textures/mini/fox-1.bmp"), picture).unwrap();
}

struct Setup {
    folder: tempfile::TempDir,
    cache: UserDir,
}

impl Setup {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        game(&folder.path().join("game"));
        let cache = UserDir::open(&folder.path().join("cache"), &[&folder.path().join("game")]).unwrap();
        Self { folder, cache }
    }

    fn vfs(&self) -> Vfs {
        let mut layers =
            vec![Layer::scan(LayerSource::installation(self.folder.path().join("game"))).unwrap()];
        for id in ["one", "two"] {
            let root = self.folder.path().join(id);
            if root.exists() {
                layers.push(Layer::scan(LayerSource::addon(id, root)).unwrap());
            }
        }
        Vfs::new(layers.into_iter().map(Arc::new).collect()).unwrap()
    }
}

#[test]
fn sceneries_and_their_trains() {
    let setup = Setup::new();
    let library = Library::load(&setup.vfs(), &setup.cache);
    let files: Vec<_> = library
        .sceneries
        .iter()
        .map(|scenery| scenery.file.as_str())
        .collect();
    assert_eq!(files, ["packed.scn", "test.scn", "Zażółć.scn"]);

    let test = library.scenery("TEST").unwrap();
    assert_eq!(test.title.text(Language::English), "Test scenario");
    assert_eq!(
        test.description.text(Language::Polish),
        "The first line\nThe second line"
    );
    assert_eq!(test.picture.as_deref(), Some("scenery/images/test.jpg"));
    assert_eq!((test.old, test.begins), (true, Some((10, 30))));
    assert_eq!(
        (test.documents[0].label.as_str(), test.documents[0].there),
        ("The description", false)
    );
    let [own, decoration] = &test.trains[..] else {
        panic!("{:#?}", test.trains);
    };
    assert_eq!((own.file.as_str(), own.lines), ("test.scn", (12, 15)));
    assert_eq!(own.timetable.as_deref(), Some("own_train"));
    assert_eq!(own.description.text(Language::Polish), "Pociag gracza");
    assert_eq!(own.description.text(Language::English), "The train of the player");
    assert!(own.drivable && !own.automatic);
    assert_eq!(own.start_in.as_deref(), Some("Loco1"));
    assert_eq!(
        (own.cars[0].coupling, own.cars[0].parameters.as_deref()),
        (3, Some("ab"))
    );
    assert_eq!(
        (decoration.file.as_str(), decoration.speed_limit),
        ("maps/consists.scm", Some(40.0))
    );
    assert!(decoration.reversed && decoration.automatic && !decoration.drivable);
    let [first, second] = &decoration.cars[..] else {
        panic!("two vehicles are expected");
    };
    assert_eq!(
        (first.load.as_ref().unwrap().count, first.crew.clone()),
        (10, Crew::Nobody)
    );
    assert_eq!((second.turned, second.coupling), (true, 0x83));
    assert_eq!(test.train("test.scn", 12), Some(own));
    assert_eq!(test.drivable().count(), 1);

    // the index of a packed one, and a name with Polish letters
    let packed = library.scenery("packed.scn").unwrap();
    assert_eq!(
        (packed.title.text(Language::Polish), packed.begins),
        ("Packed", Some((12, 15)))
    );
    assert!(packed.trains[0].drivable);
    assert_eq!(
        library.scenery("zażółć").unwrap().title,
        LocalText::plain("Zażółć")
    );
}

/// Some sceneries name a page of the net among their documents.
#[test]
fn a_page_of_the_net_is_a_document_too() {
    let setup = Setup::new();
    write(
        &setup.folder.path().join("game"),
        &[(
            "scenery/linked.scn",
            "//$n Linked\r\n//$f en https://example.org/line/ The line\r\n//$f en docs/none.html The signals\r\n\
             trainset none t 0 0\r\nendtrainset\r\n",
        )],
    );
    let library = Library::load(&setup.vfs(), &setup.cache);
    let documents = &library.scenery("linked.scn").unwrap().documents;
    let found: Vec<_> = (documents.iter())
        .map(|document| (document.path.as_str(), document.there))
        .collect();
    assert_eq!(
        found,
        [("https://example.org/line/", true), ("docs/none.html", false)]
    );
}

/// A file as it is kept beside the packages when the file itself is gone: a head, then a frame of zstd which packs nothing.
pub(crate) fn kept(name: &str, content: &str) -> Vec<u8> {
    let mut fields = Vec::new();
    for text in [name.as_bytes(), content.as_bytes()] {
        fields.extend((text.len() as u64).to_le_bytes());
        fields.extend(text);
    }
    let mut file = b"EU07ESFL".to_vec();
    file.extend(6_u32.to_le_bytes());
    file.extend(0_u32.to_le_bytes());
    file.extend((fields.len() as u64).to_le_bytes());
    // one segment with its size in four bytes, and one last block as it is
    file.extend([0x28, 0xB5, 0x2F, 0xFD, 0xA0]);
    file.extend((fields.len() as u32).to_le_bytes());
    file.extend(&((fields.len() as u32) << 3 | 1).to_le_bytes()[..3]);
    file.extend(fields);
    file
}

#[test]
fn scenarios_kept_beside_the_packages() {
    let setup = Setup::new();
    let root = setup.folder.path().join("game/scenery/source/files");
    fs::create_dir_all(root.join("maps")).unwrap();
    let scenario = "//$n Kept\ninclude maps/kept.scm end\nFirstInit\ntrainset none t 0 0\n\
        node -1 0 one dynamic made/fox fox-1 fox 0 headdriver 0 0 enddynamic\nendtrainset\n";
    fs::write(root.join("Kept.scn.eu07"), kept("Kept.scn", scenario)).unwrap();
    fs::write(root.join("maps/kept.scm.eu07"), kept("maps/kept.scm", CONSISTS)).unwrap();
    // its file is there as well, so what is kept of it isn't looked at
    fs::write(root.join("test.scn.eu07"), "damaged").unwrap();
    // of this one nothing can be read
    fs::write(root.join("lost.scn.eu07"), "damaged").unwrap();
    let vfs = setup.vfs();
    let library = Library::load(&vfs, &setup.cache);
    let files: Vec<_> = library.sceneries.iter().map(|scenery| &*scenery.file).collect();
    assert_eq!(files, ["Kept.scn", "packed.scn", "test.scn", "Zażółć.scn"]);
    let kept = library.scenery("kept").unwrap();
    assert_eq!(kept.title.text(Language::Polish), "Kept");
    let trains: Vec<_> = kept
        .trains
        .iter()
        .map(|train| (&*train.file, train.lines, train.drivable))
        .collect();
    assert_eq!(
        trains,
        [("Kept.scn", (4, 6), true), ("maps/kept.scm", (2, 6), false)]
    );
    // its texts can be had for a changed train
    let text = stored::read_included(&vfs, "Kept.scn", "maps\\KEPT.scm", 1 << 20).unwrap();
    assert_eq!(text, CONSISTS.as_bytes());
    assert_eq!(stored::read(&vfs, "Kept.scn", 10), None);
}

#[test]
fn vehicles_with_their_figures() {
    let setup = Setup::new();
    // an add-on brings a skin for a vehicle of the game, and a picture
    write(
        &setup.folder.path().join("one"),
        &[(
            "dynamic/made/fox/textures.txt",
            "!=e,fox\nfox-1.mat=Fox,OTHER\nfox-2.mat=Fox,FOX\n",
        )],
    );
    let library = Library::load(&setup.vfs(), &setup.cache);
    let fox = &library.vehicles()["made/fox/fox"];
    assert_eq!(
        (fox.kind, fox.is_drivable()),
        (VehicleKind::ElectricLocomotive, true)
    );
    let facts = fox.facts.as_ref().unwrap();
    assert!((facts.mass - 80_000.0).abs() < 1e-6 && (facts.length - 16.0).abs() < 1e-6 && facts.rail);
    assert_eq!(library.facts("made\\WAGON", "Wagon").unwrap().length, 14.0);
    let names: Vec<_> = fox
        .skins
        .iter()
        .map(|skin| (skin.name.as_str(), skin.group.as_str()))
        .collect();
    // the add-on lies on top, so its word counts; what it doesn't have comes from the game
    assert_eq!(names, [("fox-1", "OTHER"), ("fox-2", "FOX")]);

    let of = |search: &str| {
        library.find_vehicles(&VehicleQuery {
            search: search.into(),
            ..VehicleQuery::default()
        })
    };
    assert_eq!(of("fox").total, 2);
    assert_eq!(of("fox-2").hits[0].skin.name, "fox-2");
    assert_eq!(
        library
            .find_vehicles(&VehicleQuery {
                limit: 1,
                skip: 1,
                ..VehicleQuery::default()
            })
            .hits
            .len(),
        1
    );
    assert_eq!(library.groups()["FOX"], 1);
    assert_eq!(
        (library.load_weight("People"), library.load_weight("coal")),
        (80.0, 1000.0)
    );
}

#[test]
fn the_second_time_nothing_is_read() {
    let setup = Setup::new();
    let first = Library::load(&setup.vfs(), &setup.cache);
    assert_eq!(first.work.files, first.work.read);
    let second = Library::load(&setup.vfs(), &setup.cache);
    assert_eq!((second.work.files, second.work.read), (first.work.files, 0));
    assert_eq!(second.sceneries, first.sceneries);
    assert_eq!(second.vehicles(), first.vehicles());
    // an add-on with its own version of a scenery
    write(
        &setup.folder.path().join("two"),
        &[("scenery/test.scn", "//$n Another\n")],
    );
    let third = Library::load(&setup.vfs(), &setup.cache);
    assert_eq!(third.work.read, 1);
    let test = third.scenery("test").unwrap();
    assert_eq!(
        (test.addon.as_deref(), test.title.text(Language::Polish)),
        (Some("two"), "Another")
    );
}

#[test]
fn small_pictures_are_kept() {
    let setup = Setup::new();
    let root = setup.folder.path().join("game/textures/mini");
    // 4 by 2 dots of 24 bits
    let mut bytes = Vec::new();
    bytes.extend(b"BM");
    bytes.extend(78_u32.to_le_bytes());
    bytes.extend([0; 4]);
    bytes.extend(54_u32.to_le_bytes());
    for number in [40_u32, 4, 2, 24 << 16 | 1, 0, 24, 0, 0, 0, 0] {
        bytes.extend(number.to_le_bytes());
    }
    bytes.extend([200; 24]);
    fs::write(root.join("small.bmp"), &bytes).unwrap();
    let vfs = setup.vfs();
    let place = picture(&vfs, &setup.cache, "textures/mini/small.dds", 64).unwrap();
    assert!(fs::read(&place).unwrap().starts_with(b"\x89PNG"));
    assert_eq!(
        picture(&vfs, &setup.cache, "textures/mini/small.bmp", 64).unwrap(),
        place
    );
    assert_eq!(
        picture(&vfs, &setup.cache, "textures/none.dds", 64)
            .unwrap_err()
            .message
            .key,
        "library.no_picture"
    );
    assert_eq!(
        picture(&vfs, &setup.cache, "scenery/test.scn", 64)
            .unwrap_err()
            .message
            .key,
        "library.bad_picture"
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_real_one() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let cache = UserDir::open(folder.path(), &[Path::new(&root)]).unwrap();
    for turn in ["first", "second", "third"] {
        let start = Instant::now();
        let (layer, _) = rsz_vfs::open_cached(LayerSource::installation(&root), &cache).unwrap();
        let vfs = Vfs::new(vec![Arc::new(layer)]).unwrap();
        let listed = start.elapsed();
        let library = Library::load(&vfs, &cache);
        println!(
            "{turn}: {:.0} ms with {:.0} ms for the list of files; {:?}",
            start.elapsed().as_secs_f64() * 1000.0,
            listed.as_secs_f64() * 1000.0,
            library.work,
        );
        if turn == "third" {
            assert_eq!(library.work.read, 0);
            assert!(start.elapsed().as_secs_f64() < 1.0);
            continue;
        }
        let trains = library
            .sceneries
            .iter()
            .map(|scenery| scenery.trains.len())
            .sum::<usize>();
        let drivable = library
            .sceneries
            .iter()
            .map(|scenery| scenery.drivable().count())
            .sum::<usize>();
        let skins = library
            .vehicles()
            .values()
            .map(|vehicle| vehicle.skins.len())
            .sum::<usize>();
        let without = library
            .vehicles()
            .values()
            .filter(|vehicle| vehicle.facts.is_none())
            .count();
        let pictures = library.vehicles().values().flat_map(|vehicle| &vehicle.skins);
        println!(
            "{} sceneries, {trains} trains, {drivable} to drive; {} vehicles, {skins} skins, {} with a picture, {without} \
             vehicles without a definition",
            library.sceneries.len(),
            library.vehicles().len(),
            pictures.filter(|skin| skin.picture.is_some()).count(),
        );
        assert!(library.sceneries.len() > 100 && drivable > 100 && skins > 3000);
    }
}

/// The series there are, and that a unit of the installation is put together from the front with its joints for good.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_series_of_the_real_one() {
    let Some(root) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let folder = tempfile::tempdir().unwrap();
    let cache = UserDir::open(folder.path(), &[Path::new(&root)]).unwrap();
    let (layer, _) = rsz_vfs::open_cached(LayerSource::installation(&root), &cache).unwrap();
    let vfs = Vfs::new(vec![Arc::new(layer)]).unwrap();
    let library = Library::load(&vfs, &cache);
    let start = Instant::now();
    let series = library.vehicle_series(&VehicleQuery::default());
    println!("{} series in {:?}", series.len(), start.elapsed());
    let (mut units, mut parted) = (0, 0);
    for series in &series {
        let lengths = 1 + series.example.rest.len();
        println!("{:?} {} {} x{lengths}", series.kind, series.name, series.count);
    }
    let all = library.find_vehicles(&VehicleQuery {
        limit: usize::MAX,
        ..VehicleQuery::default()
    });
    for hit in all.hits.iter().filter(|hit| !hit.rest.is_empty()) {
        let rest = hit.rest.iter().map(|part| (&part.id, &part.skin));
        let mut cars = Vec::new();
        for (id, skin) in std::iter::once((&hit.id, &hit.skin.name)).chain(rest) {
            let vehicle = &library.vehicles()[id];
            let skin = vehicle.skins.iter().find(|known| known.name == *skin).unwrap();
            cars.push(crate::train::Car::new(
                vehicle,
                skin,
                &std::collections::HashSet::new(),
            ));
        }
        crate::train::couple(&mut cars, &library, true);
        units += 1;
        if crate::train::units(&cars).len() != 1 {
            parted += 1;
            println!("can be parted: {} {}", hit.id, hit.skin.name);
        }
    }
    println!("{units} units, {parted} which can be parted");
    assert!(units > 0 && parted < units);
}
