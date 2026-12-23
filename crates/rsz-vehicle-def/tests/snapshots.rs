// SPDX-License-Identifier: MPL-2.0
//! The definitions the C++ keeps for its unit tests (`tests/unit/data/fiz`), against the files they were made from. They are
//! read from the checkout of the C++ in `RSZ_CPP_DIR`, and never copied here.

mod common;

use std::fmt;
use std::path::Path;

use common::{Disk, folder};
use rsz_text::{Diagnostics, NoFiles, Severity};
use rsz_vehicle_def::fiz::{FizDef, read_fiz, read_fiz_text};
use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::Value;

/// The sections in the order of the file; one may be there more than once.
struct Sections(Vec<(String, Value)>);

impl<'de> Deserialize<'de> for Sections {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Pairs;
        impl<'de> Visitor<'de> for Pairs {
            type Value = Sections;
            fn expecting(&self, text: &mut fmt::Formatter) -> fmt::Result {
                text.write_str("the sections of a definition")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Sections, A::Error> {
                let mut sections = Vec::new();
                while let Some(section) = map.next_entry()? {
                    sections.push(section);
                }
                Ok(Sections(sections))
            }
        }
        deserializer.deserialize_map(Pairs)
    }
}

/// The marks the tables end with.
const ENDS: [(&str, &str); 22] = [
    ("MotorParamTable", "END-MPT"),
    ("MotorParamTable0", "END-MPT"),
    ("RList", "END-RL"),
    ("UCList", "END-UCL"),
    ("DList", "END-DL"),
    ("DMList", "END-DML"),
    ("HTCList", "END-HTCL"),
    ("PmaxList", "END-PML"),
    ("V2NList", "END-V2NL"),
    ("ffList", "endff"),
    ("ffBrakeList", "endff"),
    ("WWList", "END-WWL"),
    ("WWListEmergency", "END-WWLE"),
    ("DEGenUI", "END-DGU"),
    ("DEGenUIEmergency", "END-DGUE"),
    ("DieselFullLoad", "END-DFL"),
    ("DieselPartLoad", "END-DPL"),
    ("DieselFillSteps", "END-DFS"),
    ("WiperList", "endwl"),
    ("DimmerList", "endDimmerList"),
    ("LightsList", "endL"),
    ("CompressorList", "endCL"),
];

/// The snapshot as the text of a `.fiz` file, and the name of the file it was made from.
fn text(json: &str) -> (String, String) {
    let sections: Sections = serde_json::from_str(json).unwrap();
    let mut source = String::new();
    let mut text = String::new();
    for (name, section) in sections.0 {
        if name.starts_with('_') {
            if name == "_source" {
                section.as_str().unwrap_or_default().clone_into(&mut source);
            }
            continue;
        }
        let dot = matches!(
            name.as_str(),
            "Param" | "BuffCoupl" | "BuffCoupl1" | "BuffCoupl2" | "Cntrl"
        );
        text += &format!("{name}{}", if dot { '.' } else { ':' });
        for (key, value) in section.as_object().into_iter().flatten() {
            if let Some(value) = value.as_str() {
                text += &format!(" {key}={value}");
            }
        }
        text.push('\n');
        for row in section["rows"].as_array().into_iter().flatten() {
            let words: Vec<&str> = row
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .collect();
            text += &words.join(" ");
            text.push('\n');
        }
        if let Some((_, end)) = ENDS.iter().find(|(known, _)| *known == name) {
            text += &format!("{end}\n");
        }
    }
    (source, text)
}

/// The names of the fields which differ.
fn differences(a: &Value, b: &Value, path: &str, found: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(a), Value::Object(b)) if a.len() == b.len() => {
            for (key, value) in a {
                differences(
                    value,
                    b.get(key).unwrap_or(&Value::Null),
                    &format!("{path}.{key}"),
                    found,
                );
            }
        }
        (a, b) if a != b => found.push(format!("{path}: snapshot {a}, file {b}")),
        _ => {}
    }
}

fn snapshots(root: &Path) -> Vec<std::path::PathBuf> {
    walkdir::WalkDir::new(root.join("tests/unit/data/fiz"))
        .sort_by_file_name()
        .into_iter()
        .filter_map(Result::ok)
        .map(walkdir::DirEntry::into_path)
        .filter(|path| path.extension().is_some_and(|ending| ending == "json"))
        .collect()
}

#[test]
#[ignore = "needs the C++ sources, and a MaSzyna installation"]
fn the_snapshots_of_the_original_read_as_their_files() {
    let Some(cpp) = folder("RSZ_CPP_DIR") else { return };
    let paths = snapshots(&cpp);
    assert!(!paths.is_empty());
    let disk = folder("RSZ_MASZYNA_DIR").map(Disk);
    let (mut same, mut other, mut absent) = (0, 0, 0);
    for path in &paths {
        let (source, text) = text(&std::fs::read_to_string(path).unwrap());
        let diagnostics = Diagnostics::default();
        let def = read_fiz_text(&NoFiles, "", &source, &text, &diagnostics);
        let errors: Vec<_> = diagnostics
            .list()
            .into_iter()
            .filter(|fault| fault.severity == Severity::Error)
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        // what the test of the C++ asks of every one of them
        assert!(def.body.empty_mass > 0.0 && def.body.max_speed > 0.0, "{source}");
        assert!(def.wheels.axles > 0 && def.wheels.diameter > 0.0, "{source}");
        assert!(def.wheels.powered_axles <= def.wheels.axles, "{source}");

        let Some(disk) = &disk else { continue };
        let (folder, name) = source.rsplit_once('/').unwrap();
        let Ok(real) = read_fiz(disk, &format!("dynamic/{folder}/"), name, &Diagnostics::default()) else {
            absent += 1;
            continue;
        };
        let mut found = Vec::new();
        let json = |def: &FizDef| serde_json::to_value(def).unwrap();
        differences(&json(&def), &json(&real), "", &mut found);
        if found.is_empty() {
            same += 1;
        } else {
            other += 1;
            println!("{source}:\n  {}", found.join("\n  "));
        }
    }
    println!(
        "{} snapshots: {same} as their files, {other} differ, {absent} have no file",
        paths.len()
    );
}
