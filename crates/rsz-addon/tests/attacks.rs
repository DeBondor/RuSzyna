// SPDX-License-Identifier: MPL-2.0
//! Archives made to do harm, one test for each way. Whatever they are refused for, nothing of them may be on the disk
//! afterwards, neither in the folder of the add-ons nor anywhere around it.

mod common;

use common::{Raw, World, raw, raw_zip, seven, seven_of, tree, zip};
use proptest::prelude::*;
use rsz_addon::{Error, Fault, InspectOptions, InstallOptions, Limits, Plan, Scripts, Store, inspect};
use sevenz_rust2::ArchiveEntry;

/// Something an add-on may have, so that the attack isn't refused only for having nothing.
fn honest() -> Raw {
    raw("dynamic/pkp/x_v1/x.fiz", "fiz")
}

fn look(world: &World, archive: &[u8]) -> Result<Plan, Error> {
    look_with(world, archive, Limits::default())
}

fn look_with(world: &World, archive: &[u8], limits: Limits) -> Result<Plan, Error> {
    let path = world.write("downloads/atak.zip", archive);
    let options = InspectOptions {
        limits,
        ..InspectOptions::default()
    };
    inspect(&path, &options, Some(&world.game()), None, &mut ())
}

/// Installs an archive which can be looked at, though it should fail, and makes sure that nothing is left of it.
fn install_fails(world: &World, plan: &Plan) -> Error {
    let before = tree(world.folder.path());
    let error = {
        let mut store = Store::open(world.addons()).unwrap();
        let options = InstallOptions {
            scripts: Scripts::Install,
            ..InstallOptions::default()
        };
        let error = store.install(plan, &options, None, &mut ()).unwrap_err();
        assert!(store.addons().is_empty());
        error
    };
    let mut after = tree(world.folder.path());
    after.retain(|name| !["addons/addons.toml", "addons/addons.lock"].contains(&name.as_str()));
    assert_eq!(after, before, "{error}");
    error
}

/// The archive is refused, among others for `expected`, and can't be installed all the same.
fn refused(archive: &[u8], expected: impl Fn(&Fault) -> bool) {
    let world = World::new();
    let plan = look(&world, archive).unwrap();
    assert!(plan.refusals().any(expected), "{:?}", plan.faults);
    assert!(!plan.is_installable());
    assert!(matches!(install_fails(&world, &plan), Error::Refused(_)));
}

fn refused_name(name: &str, expected: impl Fn(&Fault) -> bool) {
    refused(&raw_zip(&[honest(), raw(name, "zło")]), &expected);
    // a 7z keeps the names as they are too
    refused(
        &seven(&[("dynamic/pkp/x_v1/x.fiz", b"fiz"), (name, b"evil")]),
        &expected,
    );
}

#[test]
fn paths_out_of_the_folder() {
    for name in [
        "../../game/eu07.ini",
        "dynamic/../../../evil.txt",
        "dynamic\\..\\..\\evil.txt",
        "dynamic/.. /.. /evil.txt",
        "..",
    ] {
        refused_name(name, |fault| matches!(fault, Fault::LeadsOut { .. }));
    }
}

#[test]
fn absolute_paths() {
    for name in [
        "/etc/passwd",
        "\\Windows\\win.ini",
        "C:\\evil.txt",
        "c:evil.txt",
        "\\\\server\\share\\evil",
        "//./com1",
    ] {
        refused_name(name, |fault| matches!(fault, Fault::Absolute { .. }));
    }
}

#[test]
fn a_folder_leading_out() {
    let mut folder = raw("../evil/", "");
    folder.attributes = 0x10;
    refused(&raw_zip(&[honest(), folder]), |fault| {
        matches!(fault, Fault::LeadsOut { .. })
    });
}

#[test]
fn symlinks() {
    let mut link = raw("dynamic/link", "../../../game");
    link.attributes = 0o120_777 << 16;
    refused(
        &raw_zip(&[honest(), link.clone(), raw("dynamic/link/evil.txt", "x")]),
        |fault| matches!(fault, Fault::Link { .. }),
    );
    // a junction packed on Windows
    link.attributes = 0x400;
    refused(&raw_zip(&[honest(), link]), |fault| {
        matches!(fault, Fault::Link { .. })
    });

    let mut entry = ArchiveEntry::new_file("dynamic/link");
    entry.has_windows_attributes = true;
    entry.windows_attributes = 0o120_777 << 16 | 0x8000;
    let honest = ArchiveEntry::new_file("dynamic/pkp/x_v1/x.fiz");
    refused(
        &seven_of(vec![(honest, b"fiz"), (entry, b"../../game")], false),
        |fault| matches!(fault, Fault::Link { .. }),
    );
}

#[test]
fn devices_and_pipes_of_unix() {
    for mode in [0o010_644, 0o020_644, 0o060_644, 0o140_644] {
        let mut special = raw("dynamic/special", "");
        special.attributes = mode << 16;
        refused(&raw_zip(&[honest(), special]), |fault| {
            matches!(fault, Fault::Special { .. })
        });
    }
}

#[test]
fn names_of_devices() {
    for name in [
        "dynamic/pkp/x_v1/nul",
        "scenery/CON.scn",
        "Com1.txt",
        "textures/aux .dds",
        "lpt9/x.dds",
    ] {
        refused_name(name, |fault| matches!(fault, Fault::Device { .. }));
    }
}

#[test]
fn hidden_streams_and_letters() {
    // another stream of the same file, a name turned around, a zero which ends the name for some programs
    for name in [
        "dynamic/x.txt:evil.exe",
        "dynamic/x\u{202e}sdd.exe",
        "dynamic/x.exe\u{200b}.dds",
    ] {
        refused_name(name, |fault| matches!(fault, Fault::BadCharacter { .. }));
    }
    refused(&raw_zip(&[honest(), raw("dynamic/x.exe\0.dds", "x")]), |fault| {
        matches!(fault, Fault::BadCharacter { .. })
    });
}

#[test]
fn a_bomb_by_its_ratio() {
    // real zeros, 1 to 1000
    let zeros = vec![0; 40 << 20];
    let limits = Limits {
        ratio_free: 1 << 20,
        ..Limits::default()
    };
    for archive in [
        zip(&[("textures/a.bmp", &zeros)]),
        seven(&[("textures/a.bmp", &zeros)]),
    ] {
        let world = World::new();
        assert!(archive.len() < 1 << 20);
        let plan = look_with(&world, &archive, limits.clone()).unwrap();
        assert!(plan.refusals().any(|fault| matches!(fault, Fault::Bomb { .. })));
        install_fails(&world, &plan);
        // small ones do no harm
        assert!(look(&world, &archive).unwrap().is_installable());
    }
}

#[test]
fn a_bomb_which_lies_about_its_size() {
    let world = World::new();
    let zeros = vec![0; 8 << 20];
    let mut archive = zip(&[("textures/a.bmp", &zeros)]);
    let size = (zeros.len() as u32).to_le_bytes();
    let places: Vec<_> = (0..archive.len() - 4)
        .filter(|&at| archive[at..at + 4] == size)
        .collect();
    assert_eq!(places.len(), 2, "one in each of the two headers");
    for at in places {
        archive[at..at + 4].copy_from_slice(&100u32.to_le_bytes());
    }
    let plan = look(&world, &archive).unwrap();
    assert_eq!(plan.size, 100);
    assert!(matches!(install_fails(&world, &plan), Error::Damaged(_)));
}

#[test]
fn files_sharing_their_bytes() {
    // as in the bomb of David Fifield, each entry small and all of them together huge
    let entries: Vec<_> = (0..50)
        .map(|number| {
            let mut entry = raw(
                format!("textures/{number}.dds"),
                if number == 0 { vec![7; 1000] } else { vec![] },
            );
            if number > 0 {
                entry.shares = Some(0);
                entry.crc = crc32fast::hash(&[7; 1000]);
                entry.size = 1000;
            }
            entry
        })
        .collect();
    refused(&raw_zip(&entries), |fault| *fault == Fault::Overlapping);
}

#[test]
fn too_large_in_total_and_in_one_file() {
    let world = World::new();
    let mut huge = raw("textures/a.dds", "x");
    huge.size = u32::MAX - 1;
    let archive = raw_zip(&[huge]);
    let limits = Limits {
        total_size: 1 << 30,
        file_size: 2 << 30,
        ..Limits::default()
    };
    let plan = look_with(&world, &archive, limits).unwrap();
    assert!(
        plan.refusals()
            .any(|fault| matches!(fault, Fault::TooLarge { .. }))
    );
    assert!(
        plan.refusals()
            .any(|fault| matches!(fault, Fault::LargeFile { .. }))
    );
    assert!(plan.refusals().any(|fault| matches!(fault, Fault::Bomb { .. })));
    install_fails(&world, &plan);
}

#[test]
fn too_many_files() {
    let world = World::new();
    let names: Vec<_> = (0..3000).map(|number| format!("textures/{number}.dds")).collect();
    let limits = Limits {
        files: 2000,
        ..Limits::default()
    };
    let archive = raw_zip(&names.iter().map(|name| raw(name, "x")).collect::<Vec<_>>());
    let error = look_with(&world, &archive, limits.clone()).unwrap_err();
    assert!(matches!(error, Error::TooManyFiles { limit: 2000 }), "{error}");
    let files: Vec<_> = names
        .iter()
        .map(|name| (name.as_str(), b"x".as_slice()))
        .collect();
    let error = look_with(&world, &seven(&files), limits).unwrap_err();
    assert!(matches!(error, Error::TooManyFiles { limit: 2000 }), "{error}");

    // so many that not even the list is read to its end
    let limits = Limits {
        files: 10,
        ..Limits::default()
    };
    let long = vec![raw(format!("textures/{}", "x".repeat(200)), ""); 20_000];
    let error = look_with(&world, &raw_zip(&long), limits).unwrap_err();
    assert!(matches!(error, Error::TooManyFiles { limit: 10 }), "{error}");
}

#[test]
fn archives_in_the_archive() {
    let world = World::new();
    let inner = zip(&[("dynamic/pkp/y_v1/y.fiz", b"y")]);
    let archive = zip(&[
        ("dynamic/pkp/x_v1/x.fiz", b"x"),
        ("dynamic/pkp/x_v1/42.zip", &inner),
        ("more.7Z", b"7z"),
    ]);
    let plan = look(&world, &archive).unwrap();
    let nested = plan
        .faults
        .iter()
        .filter(|fault| matches!(fault, Fault::NestedArchive { .. }));
    assert_eq!(nested.count(), 2);
    let mut store = Store::open(world.addons()).unwrap();
    store
        .install(&plan, &InstallOptions::default(), None, &mut ())
        .unwrap();
    assert_eq!(tree(&store.folder("atak").unwrap()), ["dynamic/pkp/x_v1/x.fiz"]);

    // nothing but archives is nothing
    refused(&zip(&[("a.zip", &inner)]), |fault| *fault == Fault::NothingFound);
}

#[test]
fn names_differing_in_case_only() {
    refused(
        &raw_zip(&[
            honest(),
            raw("Textures/A.dds", "seen"),
            raw("textures\\a.DDS", "used"),
        ]),
        |fault| matches!(fault, Fault::Repeated { .. }),
    );
    // and the very same name, of which most programs show one and unpack the other
    refused(
        &raw_zip(&[
            honest(),
            raw("textures/a.dds", "seen"),
            raw("textures/a.dds", "used"),
        ]),
        |fault| *fault == Fault::RepeatedNames,
    );
    // some programs do pack a file twice
    let world = World::new();
    let archive = raw_zip(&[raw("Textures/A.dds", "same"), raw("textures/a.dds", "same")]);
    let plan = look(&world, &archive).unwrap();
    assert!(plan.is_installable(), "{:?}", plan.faults);
    assert_eq!(plan.files.len(), 1);
}

#[test]
fn a_file_which_is_also_a_folder() {
    refused(
        &raw_zip(&[honest(), raw("textures/a", "x"), raw("textures/A/b.dds", "x")]),
        |fault| matches!(fault, Fault::FileAndFolder { .. }),
    );
}

#[test]
fn encrypted_files() {
    let mut secret = raw("textures/a.dds", "0123456789abcdef");
    secret.flags = 1;
    refused(&raw_zip(&[honest(), secret]), |fault| {
        matches!(fault, Fault::Encrypted { .. })
    });

    let world = World::new();
    for hide_names in [false, true] {
        let mut writer = sevenz_rust2::ArchiveWriter::new(std::io::Cursor::new(Vec::new())).unwrap();
        let options = sevenz_rust2::encoder_options::AesEncoderOptions::new("hasło".into());
        writer.set_content_methods(vec![options.into(), sevenz_rust2::EncoderMethod::LZMA2.into()]);
        writer.set_encrypt_header(hide_names);
        let entry = ArchiveEntry::new_file("dynamic/pkp/x_v1/x.fiz");
        writer.push_archive_entry(entry, Some(b"fiz".as_slice())).unwrap();
        match look(&world, &writer.finish().unwrap().into_inner()) {
            Err(Error::Encrypted) => assert!(hide_names),
            Ok(plan) => assert!(
                plan.refusals()
                    .any(|fault| matches!(fault, Fault::Encrypted { .. }))
            ),
            Err(error) => panic!("{error}"),
        }
    }
}

#[test]
fn archives_cut_short() {
    let world = World::new();
    let noise: Vec<u8> = (0..50_000u32)
        .flat_map(|n| n.wrapping_mul(2_654_435_761).to_le_bytes())
        .collect();
    let files: [(&str, &[u8]); 2] = [("dynamic/pkp/x_v1/x.fiz", b"fiz"), ("textures/a.dds", &noise)];
    for archive in [zip(&files), seven(&files)] {
        assert!(look(&world, &archive).unwrap().is_installable());
        for length in [
            9,
            31,
            100,
            archive.len() / 2,
            archive.len() - 30,
            archive.len() - 1,
        ] {
            let error = look(&world, &archive[..length]).unwrap_err();
            assert!(matches!(error, Error::Damaged(_)), "{length}: {error:?}");
        }
    }
}

#[test]
fn damaged_content_installs_nothing() {
    let noise: Vec<u8> = (0..50_000u32)
        .flat_map(|n| n.wrapping_mul(2_654_435_761).to_le_bytes())
        .collect();
    let files: [(&str, &[u8]); 3] = [
        ("dynamic/pkp/x_v1/x.fiz", b"fiz"),
        ("textures/a.dds", &noise),
        ("textures/b.dds", b"b"),
    ];
    for mut archive in [zip(&files), seven(&files)] {
        let world = World::new();
        let middle = archive.len() / 2;
        archive[middle] ^= 0x55;
        let plan = look(&world, &archive).unwrap();
        assert!(matches!(install_fails(&world, &plan), Error::Damaged(_)));
    }
}

#[test]
fn programs_are_reported_and_left_out() {
    let world = World::new();
    let archive = zip(&[
        ("setup.exe", b"MZ"),
        ("dynamic/pkp/x_v1/x.fiz", b"x"),
        ("dynamic/pkp/x_v1/X.DLL", b"MZ"),
        ("dynamic/pkp/x_v1/install.bat", b"del"),
        ("scripts/a.pyc", b"code"),
        ("strona.url", b"[InternetShortcut]"),
    ]);
    let plan = look(&world, &archive).unwrap();
    let programs: Vec<_> = plan
        .faults
        .iter()
        .filter_map(|fault| match fault {
            Fault::Program { path } => Some(path.as_str()),
            _ => None,
        })
        .collect();
    assert_eq!(programs.len(), 5, "{programs:?}");
    let mut store = Store::open(world.addons()).unwrap();
    store
        .install(&plan, &InstallOptions::default(), None, &mut ())
        .unwrap();
    let files: Vec<_> = tree(&world.path("addons/atak"));
    assert!(
        files
            .iter()
            .all(|name| !name.to_lowercase().contains("dll") && !name.contains("bat"))
    );
    assert_eq!(tree(&store.folder("atak").unwrap()), ["dynamic/pkp/x_v1/x.fiz"]);
}

#[test]
fn a_program_under_a_false_name() {
    let mut program = vec![0u8; 500];
    program[..2].copy_from_slice(b"MZ");
    program[0x3c] = 0x80;
    program[0x80..0x84].copy_from_slice(b"PE\0\0");
    for name in ["textures/trawa2.dds", "czytaj.txt"] {
        let world = World::new();
        let plan = look(
            &world,
            &zip(&[("dynamic/pkp/x_v1/x.fiz", b"x"), (name, &program)]),
        )
        .unwrap();
        assert!(
            matches!(install_fails(&world, &plan), Error::HiddenProgram(_)),
            "{name}"
        );
    }
}

#[test]
fn what_is_no_archive() {
    let world = World::new();
    let error = |content: &[u8]| look(&world, content).unwrap_err();
    assert!(matches!(error(b"Rar!\x1a\x07\x01\0rest"), Error::Rar));
    assert!(matches!(error(b"MZ\x90\0\x03\0\0\0"), Error::Program));
    assert!(matches!(error(b"<html>not found</html>"), Error::NotAnArchive));
    assert!(matches!(error(b""), Error::NotAnArchive));
    assert!(matches!(error(b"PK\x07\x08PK\x03\x04"), Error::Part));
    let part = world.write("downloads/x.7z.001", seven(&[("textures/a.dds", b"a")]));
    let options = InspectOptions::default();
    assert!(matches!(
        inspect(&part, &options, None, None, &mut ()),
        Err(Error::Part)
    ));
    let missing = world.path("downloads/none.zip");
    assert!(matches!(
        inspect(&missing, &options, None, None, &mut ()),
        Err(Error::Io { .. })
    ));
}

#[test]
fn an_archive_changed_after_the_player_saw_it() {
    let world = World::new();
    let plan = look(&world, &zip(&[("dynamic/pkp/x_v1/x.fiz", b"x")])).unwrap();
    look(&world, &zip(&[("dynamic/pkp/x_v1/x.fiz", b"y")])).unwrap();
    assert!(matches!(install_fails(&world, &plan), Error::ArchiveChanged));
}

#[test]
fn a_7z_which_wants_all_the_memory() {
    let world = World::new();
    // the dictionary is never larger than what is packed
    let archive = seven(&[("dynamic/pkp/x_v1/x.fiz", &vec![1; 6 << 20])]);
    let limits = Limits {
        memory: 1 << 20,
        ..Limits::default()
    };
    let plan = look_with(&world, &archive, limits).unwrap();
    assert!(matches!(install_fails(&world, &plan), Error::Memory));
}

/// Looks at a mangled archive and installs it if it can be, which only must not panic nor leave the folder.
fn survives(archive: &[u8]) {
    let world = World::new();
    let before = tree(world.folder.path());
    if let Ok(plan) = look(&world, archive) {
        let mut store = Store::open(world.addons()).unwrap();
        let options = InstallOptions {
            scripts: Scripts::Install,
            ..InstallOptions::default()
        };
        let _ = store.install(&plan, &options, None, &mut ());
    }
    let mut after = tree(world.folder.path());
    after.retain(|name| !name.starts_with("addons/") && name != "downloads/atak.zip");
    assert_eq!(after, before);
}

fn mangle(mut archive: Vec<u8>, changes: &[(usize, u8)]) -> Vec<u8> {
    for &(at, byte) in changes {
        let at = at % archive.len();
        archive[at] = byte;
    }
    archive
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(120))]

    #[test]
    fn a_mangled_zip_does_no_harm(changes in proptest::collection::vec((any::<usize>(), any::<u8>()), 1..6)) {
        let files: [(&str, &[u8]); 3] = [("dynamic/pkp/x_v1/x.fiz", b"fiz fiz fiz"), ("a.txt", b"readme"), ("scripts/a.py", b"1")];
        survives(&mangle(zip(&files), &changes));
    }

    #[test]
    fn a_mangled_7z_does_no_harm(
        changes in proptest::collection::vec((any::<usize>(), any::<u8>()), 1..4),
        solid in any::<bool>(),
    ) {
        let entry = |name| ArchiveEntry::new_file(name);
        let archive = seven_of(vec![(entry("dynamic/pkp/x_v1/x.fiz"), b"fiz fiz"), (entry("a.txt"), b"a")], solid);
        // the header's checksum is made right again, or nothing behind it would be tried
        let mut archive = mangle(archive, &changes);
        archive[..6].copy_from_slice(b"7z\xbc\xaf\x27\x1c");
        let at = u64::from_le_bytes(archive[12..20].try_into().unwrap()) as usize;
        let size = u64::from_le_bytes(archive[20..28].try_into().unwrap()) as usize;
        let header = at.checked_add(32).and_then(|at| archive.get(at..at.checked_add(size)?));
        if let Some(sum) = header.map(crc32fast::hash) {
            archive[28..32].copy_from_slice(&sum.to_le_bytes());
        }
        let sum = crc32fast::hash(&archive[12..32]);
        archive[8..12].copy_from_slice(&sum.to_le_bytes());
        survives(&archive);
    }

    #[test]
    fn garbage_with_the_mark_of_an_archive_does_no_harm(
        mark in prop::sample::select(vec![b"PK\x03\x04".as_slice(), b"PK\x05\x06", b"7z\xbc\xaf\x27\x1c\0\x04"]),
        rest in proptest::collection::vec(any::<u8>(), 0..300),
    ) {
        survives(&[mark, &rest].concat());
    }

    #[test]
    fn any_names_do_no_harm(names in proptest::collection::vec("[./\\\\a-c:*~ \u{202e}ł]{0,12}(/dynamic/x\\.fiz)?", 1..6)) {
        let entries: Vec<_> = names.iter().map(|name| raw(name, name)).collect();
        survives(&raw_zip(&entries));
    }
}
