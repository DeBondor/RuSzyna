// SPDX-License-Identifier: MPL-2.0
//! Files with anything in them, through all the parsers: the check has to come to its end and to its reports.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use proptest::prelude::*;
use rsz_addon::Language;
use rsz_check::{Options, Terrain, TextOptions, Watch, check};
use rsz_vfs::{Layer, LayerSource, Vfs};

/// Words the parsers know, so that the garbage gets further into them.
const WORDS: &str = "node|-1|0|none|track|normal|switch|model|dynamic|car|x|event|multiple|endevent|include|a.inc|end|(p1)|trainset|\
    endtrainset|endtrack|endmodel|enddynamic|triangles|endtri|origin|rotate|models:|animations:|endmodels|sounds:|{|}|[|]|\
    internaldata:|cab1definition:|cab1model:|a.t3d|mainctrl:|Parent:|Type:|Mesh|Name:|Map:|NumVerts:|1000000000|Transform:|\
    texture1:|winter:|shader:|Param.|Load:|LoadAccepted=coal|=|,|;|//|/*|\n|!=e,a|x=a,b,c//d|1e999|nan|condition|memcompare|*|\
    config|joinduplicatedevents|yes|endconfig|../../x|C:/x|ł";

const FILES: [&str; 9] = [
    "scenery/a.scn",
    "scenery/a.inc",
    "scenery/a.txt",
    "dynamic/car/x.fiz",
    "dynamic/car/x.mmd",
    "dynamic/car/textures.txt",
    "models/a.t3d",
    "models/b.e3d",
    "textures/a.mat",
];

fn content() -> impl Strategy<Value = Vec<u8>> {
    let words: Vec<&'static str> = WORDS.split('|').collect();
    prop_oneof![
        3 => prop::collection::vec(prop::sample::select(words), 0..60).prop_map(|words| words.join(" ").into_bytes()),
        1 => prop::collection::vec(any::<u8>(), 0..200),
    ]
}

fn write(root: &Path, files: &[Vec<u8>]) {
    for (path, content) in FILES.iter().zip(files) {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    // the header of a texture, and what is no texture at all
    fs::write(root.join("textures/a.dds"), files.first().unwrap()).unwrap();
    fs::write(root.join("textures/b.png"), files.last().unwrap()).unwrap();
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn anything_can_be_checked(files in prop::collection::vec(content(), FILES.len())) {
        let folder = tempfile::tempdir().unwrap();
        write(folder.path(), &files);
        let layer = Layer::scan(LayerSource::installation(folder.path())).unwrap();
        let vfs = Vfs::new(vec![Arc::new(layer)]).unwrap();
        let options = Options { terrain: Terrain::All, pixels: true, threads: 2, ..Options::default() };
        let report = check(&vfs, &options, &Watch::default()).unwrap();
        prop_assert!(report.complete);
        // the same content gives the same report
        prop_assert_eq!(&check(&vfs, &options, &Watch::default()).unwrap(), &report);
        let disk = folder.path().to_string_lossy().into_owned();
        for language in [Language::Polish, Language::English] {
            let text = report.to_text(&TextOptions::new(language));
            prop_assert!(!text.contains(&disk));
            let json: serde_json::Value = serde_json::from_str(&report.to_json(language).unwrap()).unwrap();
            prop_assert!(json["groups"].is_array());
        }
    }
}
