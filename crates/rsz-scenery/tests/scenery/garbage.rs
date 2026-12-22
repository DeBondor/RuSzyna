// SPDX-License-Identifier: MPL-2.0
//! No text may bring the reader down.

use proptest::prelude::*;
use rsz_scenery::{Options, Scenery, read_header};
use rsz_text::{Diagnostics, MemoryFiles};

/// Words which lead the reader deep into its parts.
const WORDS: &[&str] = &[
    "node",
    "-1",
    "0",
    "none",
    "track",
    "normal",
    "switch",
    "table",
    "road",
    "cross",
    "river",
    "tributary",
    "flat",
    "vis",
    "unvis",
    "event0",
    "eventall1",
    "velocity",
    "isolated",
    "blend",
    "blendrails",
    "pieces1",
    "pieces2",
    "sleepermodel",
    "bufferstop1",
    "uneven",
    "18;;22",
    "buckle",
    "cwr",
    "endtrack",
    "traction",
    "rope2",
    "start",
    "end",
    "gap",
    "noy",
    "tension",
    "endtraction",
    "tractionpowersource",
    "section",
    "model",
    "lights",
    "lightcolors",
    "angles",
    "scale",
    "endmodel",
    "dynamic",
    "3.ab",
    "enddynamic",
    "sound",
    "endsound",
    "memcell",
    "endmemcell",
    "eventlauncher",
    "condition",
    "traintriggered",
    "triangles",
    "triangle_strip",
    "triangle_fan",
    "material",
    "ambient:",
    "endmaterial",
    "endtri",
    "lines",
    "line_strip",
    "line_loop",
    "endline",
    "road",
    "endroad",
    "event",
    "endevent",
    "updatevalues",
    "addvalues",
    "copyvalues",
    "putvalues",
    "whois",
    "logvalues",
    "multiple",
    "else",
    "lights",
    "animation",
    "rotate",
    "translate",
    "digital",
    "clip",
    "x.vmd",
    "texture",
    "message",
    "trackbuckle",
    "disconnector",
    "voltage",
    "friction",
    "visible",
    "trackvel",
    "randomdelay",
    "departuredelay",
    "memcompare",
    "memcompareex",
    "any",
    "==",
    "<=",
    "*",
    "probability",
    "trackfree",
    "PassengerStopPoint:A#1",
    "origin",
    "endorigin",
    "endscale",
    "trainset",
    "endtrainset",
    "assignment",
    "endassignment",
    "reversed",
    "include",
    "a.inc",
    "b.scm",
    "terrain",
    "a.txtf",
    "x.sbt",
    "endterrain",
    "heightmap_terrain",
    "endheightmap_terrain",
    "catenary",
    "endcatenary",
    "skin",
    "camera",
    "endcamera",
    "atmo",
    "endatmo",
    "time",
    "12:30",
    "endtime",
    "sky",
    "endsky",
    "config",
    "endconfig",
    "weather",
    "endweather",
    "area",
    "endarea",
    "endisolated",
    "group",
    "endgroup",
    "FirstInit",
    "lua",
    "description",
    "enddescription",
    "1e308",
    "-1e308",
    "nan",
    "inf",
    "1.5",
    "99999999999",
    "-2147483648",
    "\"",
    "/*",
    "*/",
    "//",
    "//$o",
    "//$g",
    "(p1)",
    "(p2)",
    "[",
    "]",
    "|",
    "\n",
    "\n",
    ";",
    ",",
    "\u{105}",
    "",
];

fn words() -> impl Strategy<Value = String> {
    let word = prop_oneof![
        8 => proptest::sample::select(WORDS).prop_map(str::to_owned),
        1 => any::<f32>().prop_map(|number| number.to_string()),
        1 => "\\PC{0,6}",
    ];
    proptest::collection::vec(word, 0..150).prop_map(|words| words.join(" "))
}

fn survives(main: &[u8], inside: &[u8]) {
    let mut files = MemoryFiles::default();
    files.insert("scenery/test.scn", main);
    for name in ["a.inc", "b.scm", "a.txtf"] {
        files.insert(&format!("scenery/{name}"), inside);
    }
    let diagnostics = Diagnostics::default();
    Scenery::read(&files, "test.scn", &Options::default(), &diagnostics).expect("the file is there");
    let alone = Options {
        parallel: false,
        geometry: false,
        overhead_line: false,
        ..Options::default()
    };
    Scenery::read(&files, "test.scn", &alone, &diagnostics).expect("the file is there");
    read_header(main, "test.scn", &diagnostics);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(600))]

    #[test]
    fn any_words(main in words(), inside in words()) {
        survives(main.as_bytes(), inside.as_bytes());
    }

    #[test]
    fn any_bytes(main in proptest::collection::vec(any::<u8>(), 0..600)) {
        survives(&main, &main);
    }
}
