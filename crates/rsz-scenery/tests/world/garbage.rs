// SPDX-License-Identifier: MPL-2.0
//! No file may bring the reader down.

use proptest::prelude::*;
use rsz_scenery::ScenarioIndex;
use rsz_scenery::world::{Header, Package, StoredFiles, Template, stored_scenarios};
use rsz_text::Files;

use crate::folder::{Folder, yard};
use crate::writer::{self, stored_file, stored_scenario};
use crate::{FIRST, FIRST_RUN, first_package, pole, put_package, put_templates};

/// A yard whose maps are gone: packages of the version, templates, a stored scenario and a stored file.
fn kept(version: u32) -> Folder {
    let mut folder = yard();
    put_package(&first_package(&folder), &mut folder, FIRST, version);
    put_templates(&mut folder);
    let empty = stored_file("tpl/empty.inc", b"// nothing");
    folder.put("scenery/source/files/tpl/empty.inc.eu07", empty);
    let parts = [Ok("//$n Title\n"), Err("source/map/a.0123abcd.eu07"), Ok("\n")];
    folder.put(
        "scenery/source/files/yard.scn.eu07",
        stored_scenario("yard.scn", &parts),
    );
    folder.remove_sources();
    folder
}

/// Goes through all of it. Whatever comes, it comes.
fn read_all(folder: &Folder) {
    let _ = Package::read(folder, FIRST);
    let files = StoredFiles::new(folder);
    for path in folder.files.keys() {
        let _ = files.open(path);
    }
    for name in stored_scenarios(folder) {
        if files.open(&format!("scenery/{name}")).is_ok() {
            let _ = folder.read_packaged(&name);
        }
    }
}

/// What a damaged file has: some bytes changed, a part left out or put in twice.
fn damage(bytes: &mut Vec<u8>, changes: &[(prop::sample::Index, u8)], cut: Option<(usize, usize, bool)>) {
    for (at, byte) in changes {
        if bytes.is_empty() {
            break;
        }
        let at = at.index(bytes.len());
        bytes[at] = *byte;
    }
    if let Some((from, size, twice)) = cut {
        let from = from.min(bytes.len());
        let to = (from + size).min(bytes.len());
        let part = bytes[from..to].to_vec();
        if twice {
            bytes.splice(from..from, part);
        } else {
            bytes.drain(from..to);
        }
    }
}

fn changes() -> impl Strategy<Value = Vec<(prop::sample::Index, u8)>> {
    prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 0..4)
}

fn cut() -> impl Strategy<Value = Option<(usize, usize, bool)>> {
    prop::option::of((0..500_usize, 1..200_usize, any::<bool>()))
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 400, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn damaged_files_give_errors(
        version in 3..=6_u32,
        file in any::<prop::sample::Index>(),
        changes in changes(),
        cut in cut(),
    ) {
        let mut folder = kept(version);
        let path = folder.files.keys().nth(file.index(folder.files.len())).unwrap().clone();
        damage(folder.files.get_mut(&path).unwrap(), &changes, cut);
        read_all(&folder);
    }

    /// The checksum of the packed part keeps most damage from the fields, so they are damaged before they are packed.
    #[test]
    fn damaged_fields_give_errors(version in 5..=6_u32, changes in changes(), cut in cut()) {
        let mut folder = kept(version);
        let whole = kept(version);
        let files: Vec<String> = folder.files.keys().cloned().collect();
        for path in files {
            let bytes = whole.get(&path);
            let kind = bytes[4..8].try_into().unwrap();
            let version = u32::from_le_bytes(bytes[8..12].try_into().unwrap());
            let mut packed = &bytes[24..];
            let mut fields = Vec::new();
            std::io::copy(&mut ruzstd::decoding::StreamingDecoder::new(&mut packed).unwrap(), &mut fields).unwrap();
            damage(&mut fields, &changes, cut);
            folder.put(&path, writer::Fields(fields).pack(kind, version));
        }
        read_all(&folder);
        for (path, bytes) in &folder.files {
            let mut alone = whole.clone();
            alone.put(path, bytes);
            read_all(&alone);
            let _ = Template::parse(bytes, pole(&yard()).number());
        }
    }

    #[test]
    fn any_bytes_are_no_package(bytes in prop::collection::vec(any::<u8>(), 0..300), kind in 0..5_usize) {
        let _ = Header::parse(&bytes);
        let kind = [b"ESPK", b"ESRG", b"ESFL", b"ESSC", b"ESPF"][kind];
        let _ = Header::parse(&writer::Fields(bytes).pack(kind, 6));
    }

    #[test]
    fn any_lines_are_an_index_or_none(
        lines in prop::collection::vec(
            prop::sample::select(vec![
                "version\t1", "scenario\ta", "mark\t1\tn a", "mark\t1\t", "statement\t1\ttime 1:1", "statement\t2\tatmo",
                "held", "held\ta", "storedfiles\t1", "stored\ta", "trainset\ta\t1\t2\tb\tc\t0\t0\t0", "trainset\ta",
                "vehicle\ta\tb\tc\td\t0\te\t3\t\t0\tnone", "vehicle", "description\ta", "text\ta\t3", "text\ta\t99999999999",
                "text\ta\t18446744073709551616", "abc", "", "\t", "\u{17c}",
            ]),
            0..12,
        ),
        changes in changes(),
    ) {
        let mut bytes = lines.join("\n").into_bytes();
        let whole = ScenarioIndex::parse(&bytes);
        if let Ok(index) = whole {
            index.header(&rsz_text::Diagnostics::default());
        }
        damage(&mut bytes, &changes, None);
        let _ = ScenarioIndex::parse(&bytes);
    }

    /// Whatever the scenario has at the place of its includes, reading it with packages gives what its files give.
    #[test]
    fn scenarios_are_the_same_with_and_without_packages(
        words in prop::collection::vec(
            prop::sample::select(vec![
                FIRST_RUN, FIRST_RUN, "include map/a.scm end", "include MAP/A.SCM end", "include map/a.scm", "end", "include",
                "rotate 0 0 0", "rotate 0 5 0", "origin 1 0 0", "endorigin", "scale 1 1 1", "endscale", "//", "/*", "*/", "\"",
                "node -1 0 c memcell 0 0 0 a 1 2 none endmemcell", "trainset a b 0 0", "endtrainset", "include tpl/pole.inc a 1 end",
            ]),
            0..12,
        ),
        crlf in any::<bool>(),
    ) {
        let mut folder = yard();
        let text = words.join(if crlf { "\r\n" } else { "\n" });
        folder.put("scenery/any.scn", text);
        let diagnostics = rsz_text::Diagnostics::default();
        let options = rsz_scenery::Options::default();
        let plain = rsz_scenery::Scenery::read(&folder, "any.scn", &options, &diagnostics).unwrap();
        put_package(&first_package(&folder), &mut folder, FIRST, 6);
        let (packaged, _) = folder.read_packaged("any.scn");
        prop_assert_eq!(crate::folder::content(&packaged), crate::folder::content(&plain));
    }
}

#[test]
fn small_files_which_claim_much_are_refused() {
    // a frame of blocks which each repeat one byte 128 KiB times
    let block = [&(((1_u32 << 17) << 3) | 2).to_le_bytes()[..3], b" "].concat();
    let last = [&(((1_u32 << 17) << 3) | 3).to_le_bytes()[..3], b" "].concat();
    let count = 4096_u64;
    let size = count << 17;
    let mut file = b"EU07ESFL\x05\0\0\0\0\0\0\0".to_vec();
    file.extend(size.to_le_bytes());
    // no checksum, a window of 128 KiB and the size with 8 bytes
    file.extend([0x28, 0xB5, 0x2F, 0xFD, 0xC0, 0x38]);
    file.extend(size.to_le_bytes());
    for _ in 1..count {
        file.extend(&block);
    }
    file.extend(last);
    let mut folder = Folder::default();
    folder.put("scenery/source/files/a.scm.eu07", &file);
    let fault = StoredFiles::new(&folder).open("scenery/a.scm").unwrap_err();
    assert!(
        fault.to_string().ends_with("its packed fields are broken"),
        "{fault}"
    );
    // lists of more than there is
    let many = writer::Fields::default().text("yard.scn").u64(u64::MAX);
    folder.put("scenery/source/files/yard.scn.eu07", many.pack(b"ESSC", 5));
    assert!(StoredFiles::new(&folder).open("scenery/yard.scn").is_err());
}
