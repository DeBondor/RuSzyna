// SPDX-License-Identifier: MPL-2.0
//! Archives as people pack them: what is in them and where it would go.

mod common;

use common::{World, raw, raw_zip, seven, zip};
use rsz_addon::{Fault, InspectOptions, Kind, Plan, Relation, ScriptLanguage, Store, inspect};
use rsz_vfs::VfsPath;

struct Look {
    world: World,
    options: InspectOptions,
    file: &'static str,
}

impl Default for Look {
    fn default() -> Self {
        Self {
            world: World::new(),
            options: InspectOptions::default(),
            file: "dodatek.zip",
        }
    }
}

impl Look {
    fn at_bytes(&self, archive: &[u8]) -> Plan {
        let path = self.world.write(&format!("downloads/{}", self.file), archive);
        inspect(&path, &self.options, Some(&self.world.game()), None, &mut ()).unwrap()
    }

    /// The files go to the same places from a zip and from a 7z.
    fn at(&self, names: &[&str]) -> Plan {
        let files: Vec<_> = names.iter().map(|&name| (name, name.as_bytes())).collect();
        let plan = self.at_bytes(&zip(&files));
        assert_eq!(targets(&self.at_bytes(&seven(&files))), targets(&plan));
        plan
    }
}

fn targets(plan: &Plan) -> Vec<&str> {
    let mut targets: Vec<_> = plan.files.iter().map(|file| file.target.as_str()).collect();
    targets.sort_unstable();
    targets
}

fn guessed(plan: &Plan) -> bool {
    plan.faults
        .iter()
        .any(|fault| matches!(fault, Fault::Guessed { .. }))
}

fn path(path: &str) -> VfsPath {
    VfsPath::parse(path).unwrap()
}

#[test]
fn the_whole_game() {
    let plan = Look::default().at(&[
        "MaSzyna 24.05/eu07.exe",
        "MaSzyna 24.05/SDL2.dll",
        "MaSzyna 24.05/eu07.ini",
        "MaSzyna 24.05/readme.html",
        "MaSzyna 24.05/errors.txt",
        "MaSzyna 24.05/dynamic/pkp/ep07_v1/ep07.fiz",
        "MaSzyna 24.05/dynamic/pkp/ep07_v1/textures/a.dds",
        "MaSzyna 24.05/dynamic/road/bus_v1/models/x.e3d",
        "MaSzyna 24.05/scenery/l053.scn",
        "MaSzyna 24.05/scenery/models/x.inc",
        "MaSzyna 24.05/models/a.e3d",
        "MaSzyna 24.05/textures/python/dynamic/b.dds",
        "MaSzyna 24.05/sounds/c.ogg",
        "MaSzyna 24.05/scripts/d.py",
        "MaSzyna 24.05/python/local/e.py",
        "MaSzyna 24.05/python/Lib/os.py",
        "MaSzyna 24.05/data/f.txt",
        "MaSzyna 24.05/fonts/g.ttf",
        "MaSzyna 24.05/shaders/h.frag",
        "MaSzyna 24.05/shaders/i.frag",
        "MaSzyna 24.05/przepisy/ir1.pdf",
    ]);
    assert_eq!(
        targets(&plan),
        [
            "data/f.txt",
            "dynamic/pkp/ep07_v1/ep07.fiz",
            "dynamic/pkp/ep07_v1/textures/a.dds",
            "dynamic/road/bus_v1/models/x.e3d",
            "fonts/g.ttf",
            "models/a.e3d",
            "python/local/e.py",
            "scenery/l053.scn",
            "scenery/models/x.inc",
            "scripts/d.py",
            "sounds/c.ogg",
            "textures/python/dynamic/b.dds",
        ]
    );
    assert_eq!(plan.roots, ["MaSzyna 24.05"]);
    assert!(plan.is_installable() && !guessed(&plan));
    let documents: Vec<_> = plan.documents.iter().map(|file| file.source.as_str()).collect();
    assert_eq!(documents, ["MaSzyna 24.05/readme.html"]);
    let left_out = |folder: &str| {
        plan.faults.iter().find_map(|fault| match fault {
            Fault::NotContent { folder: name, files } if name == folder => Some(*files),
            _ => None,
        })
    };
    assert_eq!(left_out("MaSzyna 24.05/shaders"), Some(2));
    assert_eq!(left_out("MaSzyna 24.05/przepisy"), Some(1));
    assert_eq!(left_out("MaSzyna 24.05/python"), Some(1));
    // the settings and the log beside the program
    assert_eq!(left_out("MaSzyna 24.05/"), Some(2));
    let programs = plan
        .faults
        .iter()
        .filter(|fault| matches!(fault, Fault::Program { .. }));
    assert_eq!(programs.count(), 2);
    assert_eq!(
        plan.kinds,
        [
            Kind::Vehicles,
            Kind::Liveries,
            Kind::Scenery,
            Kind::Models,
            Kind::Textures,
            Kind::Sounds,
            Kind::Scripts,
            Kind::Other
        ]
    );
    assert_eq!(plan.vehicles, [path("dynamic/pkp/ep07_v1")]);
    assert_eq!(plan.sceneries, [path("scenery/l053.scn")]);
}

#[test]
fn one_vehicle_with_its_folders_and_any_around() {
    for around in ["", "EP99/", "Pobrane/EP99 v2/pliki do gry/"] {
        let names = [
            format!("{around}dynamic/pkp/ep99_v1/ep99.fiz"),
            format!("{around}dynamic/pkp/ep99_v1/sounds/a.ogg"),
        ];
        let plan = Look::default().at(&names.each_ref().map(String::as_str));
        assert_eq!(
            targets(&plan),
            ["dynamic/pkp/ep99_v1/ep99.fiz", "dynamic/pkp/ep99_v1/sounds/a.ogg"]
        );
        assert_eq!(plan.kinds, [Kind::Vehicles]);
        assert_eq!(plan.faults, []);
    }
}

#[test]
fn a_vehicle_without_the_folders_of_the_game() {
    // from `pkp` on, so that nothing has to be guessed
    let plan = Look::default().at(&["pkp/ep99_v1/ep99.mmd", "pkp/ep99_v1/textures/a.dds"]);
    assert_eq!(
        targets(&plan),
        [
            "dynamic/pkp/ep99_v1/ep99.mmd",
            "dynamic/pkp/ep99_v1/textures/a.dds"
        ]
    );
    assert!(!guessed(&plan));
    let plan = Look::default().at(&["coś/CD/bdmtee_v1/nowy.dds"]);
    assert_eq!(targets(&plan), ["dynamic/cd/bdmtee_v1/nowy.dds"]);

    // only the folder of the vehicle
    let plan = Look::default().at(&["ep99_v1/ep99.fiz", "ep99_v1/models/a.e3d", "czytaj.txt"]);
    assert_eq!(
        targets(&plan),
        ["dynamic/pkp/ep99_v1/ep99.fiz", "dynamic/pkp/ep99_v1/models/a.e3d"]
    );
    assert!(guessed(&plan));
    assert_eq!(plan.documents.len(), 1);

    // the railway of one which the game has is known
    let plan = Look::default().at(&["bdmtee_v1/bdmtee.fiz"]);
    assert_eq!(targets(&plan), ["dynamic/cd/bdmtee_v1/bdmtee.fiz"]);
    let plan = Look::default().at(&["BDMTEE poprawka/bdmtee.fiz"]);
    assert_eq!(targets(&plan), ["dynamic/cd/bdmtee_v1/bdmtee.fiz"]);

    // only the files, for which the name of the archive has to do
    let look = Look {
        file: "ET99 v1.2.zip",
        ..Look::default()
    };
    let plan = look.at(&["et99.fiz", "et99.mmd", "readme.txt"]);
    assert_eq!(
        targets(&plan),
        ["dynamic/pkp/et99/et99.fiz", "dynamic/pkp/et99/et99.mmd"]
    );
    assert_eq!(
        (plan.about.name.as_str(), plan.about.version.as_str()),
        ("ET99", "1.2")
    );
}

#[test]
fn liveries_for_a_vehicle_of_the_game() {
    let plan = Look::default().at(&[
        "dynamic/pkp/ep07_v1/ep07-9999.dds",
        "dynamic/pkp/ep07_v1/textures.txt",
    ]);
    assert_eq!(plan.kinds, [Kind::Liveries]);
    let conflicts: Vec<_> = plan
        .conflicts
        .iter()
        .map(|c| (c.path.as_str(), c.merged))
        .collect();
    assert_eq!(conflicts, [("dynamic/pkp/ep07_v1/textures.txt", true)]);

    let plan = Look::default().at(&[
        "malowanie/EP07_v1/ep07-9999.dds",
        "malowanie/EP07_v1/ep07-9999.mat",
    ]);
    assert_eq!(
        targets(&plan),
        [
            "dynamic/pkp/ep07_v1/ep07-9999.dds",
            "dynamic/pkp/ep07_v1/ep07-9999.mat"
        ]
    );
    // a new version of a file which the game has
    let plan = Look::default().at(&["nowe/ep07-1002.mat"]);
    assert_eq!(targets(&plan), ["dynamic/pkp/ep07_v1/ep07-1002.mat"]);
}

#[test]
fn textures_which_belong_anywhere_need_the_player() {
    let mut look = Look::default();
    let plan = look.at(&["malowanie/nowe.dds", "malowanie/nowe.mat"]);
    assert!(plan.refusals().eq([&Fault::NoPlace]));
    look.options.place = Some(path("dynamic/pkp/ep07_v1"));
    let plan = look.at(&["malowanie/nowe.dds", "malowanie/nowe.mat", "czytaj.txt"]);
    assert_eq!(
        targets(&plan),
        ["dynamic/pkp/ep07_v1/nowe.dds", "dynamic/pkp/ep07_v1/nowe.mat"]
    );
    assert!(plan.is_installable());
}

#[test]
fn a_folder_named_as_one_of_the_game_around_all() {
    let plan = Look::default().at(&[
        "Scenery/dynamic/pkp/x_v1/x.fiz",
        "Scenery/scenery/x.scn",
        "Scenery/models/a.e3d",
    ]);
    assert_eq!(
        targets(&plan),
        ["dynamic/pkp/x_v1/x.fiz", "models/a.e3d", "scenery/x.scn"]
    );
    let plan = Look::default().at(&["textures/dynamic/pkp/ep07_v1/a.dds"]);
    assert_eq!(targets(&plan), ["dynamic/pkp/ep07_v1/a.dds"]);
    // `data` alone is anybody's
    let plan = Look::default().at(&["data/dynamic/pkp/x_v1/x.fiz"]);
    assert_eq!(targets(&plan), ["dynamic/pkp/x_v1/x.fiz"]);
}

#[test]
fn sceneries() {
    let plan = Look::default().at(&[
        "L999/$l999.scn",
        "L999/l999/tory.scm",
        "L999/l999/opis.txt",
        "L999/czytaj.txt",
        "L999/textures/l999/a.dds",
    ]);
    assert_eq!(
        targets(&plan),
        [
            "scenery/$l999.scn",
            "scenery/czytaj.txt",
            "scenery/l999/opis.txt",
            "scenery/l999/tory.scm",
            "textures/l999/a.dds"
        ]
    );
    assert_eq!(plan.sceneries, [path("scenery/$l999.scn")]);
    let plan = Look::default().at(&["l999.scn", "czytaj.txt", "tory/a.inc"]);
    assert_eq!(targets(&plan), ["scenery/l999.scn", "scenery/tory/a.inc"]);
    assert_eq!(plan.documents.len(), 1);
    let plan = Look::default().at(&["paczka/l999/tory.scm"]);
    assert_eq!(targets(&plan), ["scenery/l999/tory.scm"]);
}

#[test]
fn models_without_folders() {
    let plan = Look::default().at(&[
        "domki/dom.e3d",
        "domki/dom.dds",
        "domki/readme.txt",
        "domki/x.dat",
    ]);
    assert_eq!(targets(&plan), ["models/dom.e3d", "textures/dom.dds"]);
    assert!(guessed(&plan) && plan.is_installable());
}

#[test]
fn backslashes_and_wrong_case() {
    let plan = Look::default().at_bytes(&raw_zip(&[
        raw("Dodatek\\DYNAMIC\\PKP\\Ep99_V1\\EP99.FIZ", "a"),
        raw("Dodatek\\Dynamic\\pkp\\ep99_v1\\b.dds", "b"),
        raw("Dodatek\\Textures\\", ""),
        raw("Dodatek\\TEXTURES\\c.dds", "c"),
    ]));
    // folders written in two ways are one
    assert_eq!(
        targets(&plan),
        [
            "dynamic/PKP/Ep99_V1/EP99.FIZ",
            "dynamic/PKP/Ep99_V1/b.dds",
            "textures/c.dds"
        ]
    );
    assert_eq!(plan.faults, []);
}

#[test]
fn polish_names_in_any_code_page() {
    let names = [
        "Świętokrzyski żółw/scenery/Łódź Główna.scn",
        "Świętokrzyski żółw/czytaj_koniecznie_źródła.txt",
    ];
    let cp852: [&[u8]; 2] = [
        b"\x97wi\xa9tokrzyski \xbe\xa2\x88w/scenery/\x9d\xa2d\xab G\x88\xa2wna.scn",
        b"\x97wi\xa9tokrzyski \xbe\xa2\x88w/czytaj_koniecznie_\xabr\xa2d\x88a.txt",
    ];
    let cp1250 = names.map(rsz_text::encode_1250);
    let zips = [
        raw_zip(&cp852.map(|name| raw(name, "x"))),
        raw_zip(&cp1250.map(|name| raw(name, "x"))),
        raw_zip(&names.map(|name| raw(name, "x"))),
        zip(&names.map(|name| (name, b"x".as_slice()))),
        seven(&names.map(|name| (name, b"x".as_slice()))),
    ];
    for (number, archive) in zips.iter().enumerate() {
        let plan = Look::default().at_bytes(archive);
        assert_eq!(targets(&plan), ["scenery/Łódź Główna.scn"], "{number}");
        assert_eq!(plan.documents[0].source, names[1], "{number}");
        assert_eq!(plan.readme.as_deref(), Some("x"));
    }
}

#[test]
fn several_versions_in_one_archive() {
    let mut look = Look::default();
    let archive = zip(&[
        ("Wersja letnia/textures/drzewo.dds", b"summer"),
        ("Wersja zimowa/textures/drzewo.dds", b"winter"),
        ("Wersja zimowa/textures/snieg.dds", b"snow"),
    ]);
    let plan = look.at_bytes(&archive);
    let roots = vec!["Wersja letnia".to_owned(), "Wersja zimowa".into()];
    assert!(plan.refusals().eq([&Fault::Variants { roots: roots.clone() }]));
    assert_eq!(plan.roots, roots);
    look.options.root = Some("wersja zimowa".into());
    let plan = look.at_bytes(&archive);
    assert!(plan.is_installable());
    assert_eq!(targets(&plan), ["textures/drzewo.dds", "textures/snieg.dds"]);
    assert!(
        plan.files
            .iter()
            .all(|file| file.source.starts_with("Wersja zimowa"))
    );

    // two folders which only complete each other
    let plan = Look::default().at(&["1 pojazd/dynamic/pkp/x_v1/x.fiz", "2 sceneria/scenery/x.scn"]);
    assert!(plan.is_installable());
    assert_eq!(plan.files.len(), 2);
}

#[test]
fn a_description_by_the_author() {
    let manifest = "id = \"ep99-pack\"\nname = \"Pakiet EP99\"\nversion = \"2.1\"\nauthors = [\"Ktoś\"]\n\
                    licence = \"CC BY 4.0\"\ndependencies = [\"tory >= 1.0\"]";
    for name in [
        "ruszyna-addon.toml",
        "EP99/RuSzyna-Addon.toml",
        "EP99/ruszyna.toml",
    ] {
        let files: [(&str, &[u8]); 2] = [
            (name, manifest.as_bytes()),
            ("EP99/dynamic/pkp/ep99_v1/ep99.fiz", b"x"),
        ];
        for archive in [zip(&files), seven(&files)] {
            let plan = Look::default().at_bytes(&archive);
            assert!(plan.declared);
            assert_eq!(plan.about.id, "ep99-pack");
            assert_eq!(plan.about.name, "Pakiet EP99");
            assert_eq!(plan.about.version, "2.1");
            assert_eq!(plan.about.dependencies[0].id, "tory");
            assert_eq!(targets(&plan), ["dynamic/pkp/ep99_v1/ep99.fiz"]);
            assert_eq!(plan.faults, []);
        }
    }
    let plan = Look::default().at_bytes(&zip(&[
        ("ruszyna-addon.toml", b"name = \"x\"\nid = 5"),
        ("dynamic/pkp/ep99_v1/ep99.fiz", b"x"),
    ]));
    assert!(plan.is_installable() && !plan.declared);
    assert_eq!(plan.about.id, "dodatek");
    assert!(matches!(&plan.faults[..], [Fault::BadManifest { reason }] if reason.starts_with("line 2")));
}

#[test]
fn a_missing_dependency_is_told_of() {
    let look = Look::default();
    let store = Store::open(look.world.addons()).unwrap();
    let archive = zip(&[
        ("ruszyna-addon.toml", b"dependencies = [\"tory >= 1.0\"]"),
        ("dynamic/pkp/ep99_v1/ep99.fiz", b"x"),
    ]);
    let path = look.world.write("downloads/a.zip", archive);
    let plan = inspect(&path, &look.options, None, Some(&store), &mut ()).unwrap();
    let expected = Fault::MissingDependency {
        id: "tory".into(),
        version: "1.0".into(),
    };
    assert_eq!(plan.faults, [expected]);
    assert!(plan.is_installable());
    assert_eq!(plan.relation, Relation::New);
}

#[test]
fn scripts_are_shown() {
    let plan = Look::default().at_bytes(&zip(&[
        ("scripts/ekran.py", b"print('game')"),
        (
            "dynamic/pkp/ep99_v1/ekran.py",
            b"import os\nos.remove('x')  # \xbf\xf3\xb3w",
        ),
        ("dynamic/pkp/ep99_v1/tablica.lua", b"return 1"),
        ("dynamic/pkp/ep99_v1/tablica.wasm", b"\0asm"),
    ]));
    let scripts: Vec<_> = plan
        .scripts
        .iter()
        .map(|script| {
            (
                script.path.file_name(),
                script.language,
                script.text.as_deref(),
                script.in_game,
            )
        })
        .collect();
    assert_eq!(
        scripts,
        [
            ("ekran.py", ScriptLanguage::Python, Some("print('game')"), true),
            (
                "ekran.py",
                ScriptLanguage::Python,
                Some("import os\nos.remove('x')  # żółw"),
                false
            ),
            ("tablica.lua", ScriptLanguage::Lua, Some("return 1"), false),
            ("tablica.wasm", ScriptLanguage::Wasm, None, false),
        ]
    );
    assert!(plan.kinds.contains(&Kind::Scripts));
}

#[test]
fn nothing_for_the_game() {
    let plan = Look::default().at(&["dokumenty/pit.pdf", "a.txt"]);
    assert!(plan.refusals().eq([&Fault::NothingFound]));
    let plan = Look::default().at_bytes(&zip(&[]));
    assert!(plan.refusals().eq([&Fault::NothingFound]));
}

#[test]
fn junk_of_other_systems_is_left_out_quietly() {
    let plan = Look::default().at(&[
        "dynamic/pkp/x_v1/x.fiz",
        "dynamic/pkp/x_v1/Thumbs.db",
        "dynamic/pkp/x_v1/._x.fiz",
        "__MACOSX/dynamic/pkp/x_v1/._x.fiz",
    ]);
    assert_eq!(targets(&plan), ["dynamic/pkp/x_v1/x.fiz"]);
    assert_eq!(plan.faults, []);
}

#[test]
fn names_no_file_can_have_are_left_out() {
    let plan = Look::default().at_bytes(&raw_zip(&[
        raw("dynamic/pkp/x_v1/x.fiz", "x"),
        raw("dynamic/pkp/x_v1/g?owny.dds", "x"),
    ]));
    assert_eq!(targets(&plan), ["dynamic/pkp/x_v1/x.fiz"]);
    assert!(plan.is_installable());
    assert!(matches!(plan.faults[..], [Fault::UnusableName { .. }]));
}
