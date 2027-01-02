// SPDX-License-Identifier: MPL-2.0
//! A long line made up for the tests of the regions, of this crate's own and of a session.

use std::path::Path;
use std::sync::Arc;

use rsz_vfs::{Layer, LayerSource, Vfs};

/// The scenery of the line.
pub const SCENERY: &str = "linia.scn";
/// How many tracks of a kilometre the line has.
const TRACKS: u32 = 40;

/// A line of 40 km from the first region to the fifth, with its wire, a switch beside its start and one beside the twentieth
/// kilometre, and events along it.
fn text() -> String {
    let mut text = String::from("time 10:20 6:00 19:30 endtime\n");
    let look = "1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1";
    for number in 0..TRACKS {
        let (from, to) = (number * 1000, number * 1000 + 1000);
        let event = if number % 5 == 2 { "event2 licz" } else { "" };
        text += &format!(
            "node -1 0 tor{number} track normal 1000 {look} 0 0 {from} 0  0 0 0  0 0 0  0 0 {to} 0  0 {event} endtrack\n\
             node -1 0 none traction none 3000 2000 0.01 0.1 0.2 Cu 12 7 0 6 {from}.0 0 6 {to}.0 \
             0 7.5 {from}.0 0 7.5 {to}.0 0.5 2 0.1 vis endtraction\n\
             node 900 0 slup{number} model 4 0.2 {from}.5 {number} slup.t3d none endmodel\n"
        );
    }
    for (name, from) in [("zwr", 0), ("daleki", 20_000)] {
        let to = from + 34;
        text += &format!(
            "node -1 0 {name} track switch 34 {look} 50 0 {from} 0  0 0 0  0 0 0  50 0 {to} 0  0 \
             50 0 {from} 0  0 0 11  -0.6 0 -11  48.2 0 {to} 0  190 endtrack\n"
        );
    }
    text += "node -1 0 ile memcell 5 0 5 razy 0 0 none endmemcell\n\
         event licz addvalues 0 ile * 1 * endevent\n\
         event onstart_wolno trackvel 1 tor1 40 endevent\n\
         event onstart_zwr switch 1 zwr 1 endevent\n";
    let coach = "node -1 0 wagon dynamic zmyslone none wagon 0 nobody 0 0 enddynamic\n";
    text + &format!("FirstInit\ntrainset none tor0 500 0\n{coach}endtrainset\n")
}

/// The files of the line, and the folder they are in, which goes when it is dropped.
pub fn files() -> (tempfile::TempDir, Vfs) {
    let folder = tempfile::tempdir().expect("a folder for a test");
    let write = |path: &str, text: &str| {
        let path = folder.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).expect("a folder");
        std::fs::write(path, text).expect("a file");
    };
    write("scenery/linia.scn", &text());
    write(
        "dynamic/zmyslone/wagon.fiz",
        include_str!("../fixtures/steam/wagon.fiz"),
    );
    write("dynamic/zmyslone/wagon.mmd", "models: wagon.t3d\nendmodels\n");
    let layer = Layer::scan(LayerSource::installation(folder.path())).expect("it was just written");
    (folder, Vfs::new(vec![Arc::new(layer)]).expect("one layer"))
}
