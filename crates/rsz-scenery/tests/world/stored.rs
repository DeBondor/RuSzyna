// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_world_source.cpp, tests/unit/test_world_source_prefab.cpp
//! A scenery whose files are gone.

use rsz_scenery::read_header;
use rsz_scenery::world::{Error, StoredFiles, Template, stored_scenarios};
use rsz_text::{Diagnostics, Files};

use crate::folder::{Folder, assert_same, yard};
use crate::writer::{self, stored_file, stored_scenario};
use crate::{FIRST, FIRST_RUN, first_package, lamp, plain_package, pole, put_package, put_templates};

/// The yard with all of its files kept, and those themselves removed.
fn kept(version: u32) -> Folder {
    let mut folder = yard();
    put_package(&first_package(&folder), &mut folder, FIRST, version);
    let scenario = String::from_utf8(folder.get("scenery/yard.scn").to_vec()).unwrap();
    let (head, tail) = scenario.split_once(FIRST_RUN).unwrap();
    let parts = [Ok(head), Err("source/map/a.0123abcd.eu07"), Ok(tail)];
    let stored = stored_scenario("yard.scn", &parts);
    folder.put("scenery/source/files/yard.scn.eu07", stored);
    if version == 6 {
        put_templates(&mut folder);
    } else {
        for name in ["tpl/lamp.inc", "tpl/pole.inc"] {
            let bytes = stored_file(name, folder.get(&format!("scenery/{name}")));
            folder.put(&format!("scenery/source/files/{name}.eu07"), bytes);
        }
    }
    for name in ["tpl/empty.inc", "map/c.scm", "map/d.scm", "map/consists.scm"] {
        let bytes = stored_file(name, folder.get(&format!("scenery/{name}")));
        folder.put(&format!("scenery/source/files/{name}.eu07"), bytes);
    }
    folder.remove_sources();
    folder
}

#[test]
fn scenery_without_any_of_its_files_is_the_same() {
    let plain = yard().read("yard.scn");
    for version in [5, 6] {
        let folder = kept(version);
        let (packaged, said) = folder.read_packaged("yard.scn");
        assert_eq!(said, [""; 0], "version {version}");
        assert_same(&packaged, &plain);
    }
}

#[test]
fn stored_scenario_is_the_text_of_the_file() {
    let folder = kept(6);
    let files = StoredFiles::new(&folder);
    let whole = yard();
    let text = files.open("scenery/Yard.scn").unwrap();
    assert_eq!(text.as_slice(), whole.get("scenery/yard.scn"));
    let header = read_header(text.as_slice(), "yard.scn", &Diagnostics::default());
    assert_eq!(header.title.as_deref(), Some("The yard"));
    // a file which is there wins
    let mut both = folder.clone();
    both.put("scenery/yard.scn", "other");
    assert_eq!(
        StoredFiles::new(&both)
            .open("scenery/yard.scn")
            .unwrap()
            .as_slice(),
        b"other"
    );
    // one put under another name, and one whose package is gone
    let fault = |folder: &Folder, path: &str| StoredFiles::new(folder).open(path).unwrap_err().to_string();
    let mut moved = folder.clone();
    moved.put(
        "scenery/source/files/other.scn.eu07",
        folder.get("scenery/source/files/yard.scn.eu07"),
    );
    let misplaced = fault(&moved, "scenery/other.scn");
    assert_eq!(
        misplaced,
        "scenery/source/files/other.scn.eu07: it isn't where its name puts it"
    );
    let mut gone = folder;
    gone.remove(&format!("{FIRST}/package.eu07"));
    let missing = fault(&gone, "scenery/yard.scn");
    assert_eq!(
        missing,
        "can't open scenery/source/map/a.0123abcd.eu07/package.eu07"
    );
}

#[test]
fn scenarios_with_only_a_stored_file_are_listed() {
    let mut folder = yard();
    for name in [
        "yard.scn",
        "gone.scn",
        "$gone.scn",
        "Another.scn",
        "map/deep.scn",
        "gone.scm",
    ] {
        folder.put(&format!("scenery/source/files/{name}.eu07"), b"");
    }
    assert_eq!(stored_scenarios(&folder), ["another.scn", "gone.scn"]);
    assert_eq!(stored_scenarios(&Folder::default()), [""; 0]);
}

#[test]
fn only_files_of_the_sceneries_are_kept() {
    let mut folder = Folder::default();
    folder.put(
        "scenery/source/files/a.scm.eu07",
        stored_file("a.scm", b"text \xBF"),
    );
    folder.put("scenery/source/files/../b.scm.eu07", stored_file("b.scm", b""));
    let files = StoredFiles::new(&folder);
    assert_eq!(files.open("scenery\\A.scm").unwrap().as_slice(), b"text \xBF");
    let missing = |path: &str| files.open(path).unwrap_err().kind() == std::io::ErrorKind::NotFound;
    assert!(
        missing("scenery/b.scm") && missing("a.scm") && missing("scenery/../b.scm") && missing("scenery/")
    );
}

#[test]
fn definition_is_read_only_by_its_own_number() {
    let folder = yard();
    let (lamp, pole) = (lamp(&folder), pole(&folder));
    let bytes = writer::template(&pole);
    assert_eq!(Template::parse(&bytes, pole.number()).unwrap(), pole);
    assert!(matches!(
        Template::parse(&bytes, lamp.number()),
        Err(Error::OtherTemplate)
    ));
    // a template whose nested one is another is another too
    let mut other = pole.clone();
    other.nested[0].1 += 1;
    assert_ne!(other.number(), pole.number());
    // its number is that of its text and of the nested ones, the rest is told by whoever made it
    other.nested[0].1 -= 1;
    other.statements.clear();
    assert_eq!(other.number(), pole.number());
    assert_eq!(
        Template::path(0xAB),
        "scenery/source/prefabs/00000000000000ab.eu07"
    );
}

#[test]
fn noted_templates_are_read_with_those_in_them() {
    let mut folder = yard();
    put_templates(&mut folder);
    let (lamp, pole) = (lamp(&folder), pole(&folder));
    folder.remove_sources();
    let files = StoredFiles::new(&folder);
    assert!(files.open("scenery/tpl/pole.inc").is_err());
    assert!(files.note("tpl\\Pole.inc", pole.number()));
    // the first one stays
    assert!(files.note("tpl/pole.inc", pole.number()) && !files.note("tpl/pole.inc", 5));
    assert!(files.open("scenery/tpl/lamp.inc").is_err());
    assert_eq!(files.open("scenery/tpl/pole.inc").unwrap().as_slice(), pole.text);
    assert_eq!(files.open("scenery/TPL/lamp.inc").unwrap().as_slice(), lamp.text);
    // with the definition gone the stored file is as good
    folder.remove(&Template::path(pole.number()));
    folder.put(
        "scenery/source/files/tpl/pole.inc.eu07",
        stored_file("tpl/pole.inc", b"stored"),
    );
    let files = StoredFiles::new(&folder);
    files.note("tpl/pole.inc", pole.number());
    assert_eq!(files.open("scenery/tpl/pole.inc").unwrap().as_slice(), b"stored");
}

#[test]
fn two_definitions_of_one_template_are_told_of() {
    let mut folder = kept(6);
    let mut package = plain_package(&yard(), "map/d.scm");
    let changed = Template {
        text: b"node 300 0 (p1) model 0 0 0 0 other.t3d none endmodel".to_vec(),
        ..Template::default()
    };
    folder.put(&Template::path(changed.number()), writer::template(&changed));
    package.header.rotation = [0.0, 33.3, 0.0];
    package.runs[0].pieces.push(writer::Piece::Use(writer::Use {
        definition: changed.number(),
        file: "tpl/pole.inc",
        parameters: vec!["late", "1"],
        marks: "\n",
        separators: Vec::new(),
    }));
    put_package(&package, &mut folder, "scenery/source/map/d.eu07", 6);
    let (scenery, said) = folder.read_packaged("yard.scn");
    let expected =
        "the packages have different definitions of the template tpl/pole.inc, the first one is used";
    assert_eq!(said, [expected]);
    let mut models = scenery.items(|item| match item {
        rsz_scenery::Item::Model(model) => Some(&*model.model),
        _ => None,
    });
    assert!(models.all(|file| file != "other.t3d"));
}

#[test]
fn small_stored_scenario_can_not_make_a_huge_text() {
    let mut folder = yard();
    let mut package = first_package(&folder);
    package.header.stands_for = vec![b' '; 1 << 20];
    put_package(&package, &mut folder, FIRST, 5);
    folder.remove("scenery/yard.scn");
    for (count, fits) in [(64, true), (66, false)] {
        let parts = vec![Err("source/map/a.0123abcd.eu07"); count];
        folder.put(
            "scenery/source/files/yard.scn.eu07",
            stored_scenario("yard.scn", &parts),
        );
        let text = StoredFiles::new(&folder).open("scenery/yard.scn");
        assert_eq!(
            text.map(|text| text.as_slice().len()).ok(),
            fits.then_some(64 << 20)
        );
    }
}
