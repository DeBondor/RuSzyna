// SPDX-License-Identifier: MPL-2.0
//! Files in memory which can be listed too, and the scenery most of the tests read.

use std::collections::{BTreeMap, BTreeSet};
use std::io;

use rsz_scenery::world::{FileState, Listing, Packages, Stamp, When};
use rsz_scenery::{Item, Options, Scenery};
use rsz_text::{Diagnostics, FileBytes, Files, Severity};

/// The folder of the game.
#[derive(Clone, Debug, Default)]
pub struct Folder {
    pub files: BTreeMap<String, Vec<u8>>,
    /// What the clock says to every file.
    pub time: u64,
}

impl Folder {
    pub fn put(&mut self, path: &str, bytes: impl AsRef<[u8]>) {
        self.files.insert(path.to_lowercase(), bytes.as_ref().to_vec());
    }

    pub fn get(&self, path: &str) -> &[u8] {
        &self.files[&path.to_lowercase()]
    }

    pub fn remove(&mut self, path: &str) {
        assert!(
            self.files.remove(&path.to_lowercase()).is_some(),
            "{path} is there"
        );
    }

    /// Leaves what is kept in `scenery/source/`.
    pub fn remove_sources(&mut self) {
        self.files.retain(|path, _| path.starts_with("scenery/source/"));
    }

    pub fn stamp(&self, path: &str) -> Stamp {
        Stamp::of(self.get(path), self.time)
    }

    /// The names in a folder, with whether each is a folder itself.
    fn names(&self, folder: &str) -> BTreeSet<(bool, String)> {
        let folder = format!("{}/", folder.trim_end_matches('/').to_lowercase());
        let inside = self.files.keys().filter_map(|path| path.strip_prefix(&folder));
        inside
            .map(|path| match path.split_once('/') {
                Some((folder, _)) => (true, folder.to_owned()),
                None => (false, path.to_owned()),
            })
            .collect()
    }

    /// The scenery `scenery/<name>` read with the packages, and what was said on the way.
    pub fn read_with(&self, name: &str, when: When, options: &Options) -> (Scenery, Vec<String>) {
        let diagnostics = Diagnostics::default();
        let packages = Packages { listing: self, when };
        let scenery = Scenery::read_packaged(self, name, options, &packages, &diagnostics).unwrap();
        (scenery, said(&diagnostics))
    }

    pub fn read_packaged(&self, name: &str) -> (Scenery, Vec<String>) {
        self.read_with(name, When::Current, &Options::default())
    }

    /// The scenery read from its files, without faults.
    pub fn read(&self, name: &str) -> Scenery {
        let diagnostics = Diagnostics::default();
        let scenery = Scenery::read(self, name, &Options::default(), &diagnostics).unwrap();
        assert_eq!(said(&diagnostics), [""; 0]);
        scenery
    }
}

pub fn said(diagnostics: &Diagnostics) -> Vec<String> {
    let list = diagnostics.list();
    let messages = list.iter().map(|fault| match fault.severity {
        Severity::Error => format!("error: {}: {}", fault.at, fault.message),
        _ => fault.message.clone(),
    });
    messages.collect()
}

impl Files for Folder {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        let file = self.files.get(&path.to_lowercase());
        file.map(|bytes| FileBytes::new(bytes.clone()))
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }
}

impl Listing for Folder {
    fn folders(&self, folder: &str) -> Vec<String> {
        let names = self.names(folder).into_iter();
        names
            .filter(|(is_folder, _)| *is_folder)
            .map(|(_, name)| name)
            .collect()
    }

    fn files(&self, folder: &str) -> Vec<String> {
        let names = self.names(folder).into_iter();
        names
            .filter(|(is_folder, _)| !is_folder)
            .map(|(_, name)| name)
            .collect()
    }

    fn state(&self, path: &str) -> Option<FileState> {
        self.files.get(&path.to_lowercase()).map(|bytes| FileState {
            size: bytes.len() as u64,
            time: Some(self.time),
        })
    }
}

/// The files the entries are from.
pub fn sources(scenery: &Scenery) -> BTreeSet<String> {
    let files = scenery.entries.iter().map(|entry| entry.at.file.to_string());
    files.collect()
}

/// All of a scenery, whatever files it was read from: the entries in their order, and each triangle and line in the world.
pub fn content(scenery: &Scenery) -> Vec<String> {
    let mut entries = Vec::new();
    for entry in &scenery.entries {
        let mut item = entry.item.clone();
        match &mut item {
            Item::Vehicle(vehicle) => vehicle.at = Default::default(),
            Item::Trainset(trainset) => {
                trainset.lines = (0, 0);
                for vehicle in &mut trainset.vehicles {
                    vehicle.at = Default::default();
                }
            }
            _ => {}
        }
        entries.push(format!("{:?} {:?} {item:?}", entry.template, entry.group));
    }
    let mut shapes = Vec::new();
    for chunk in &scenery.triangles {
        for corners in chunk.vertices.chunks(3) {
            shapes.push(format!("{:?} {:?} {corners:?}", chunk.surface, chunk.origin));
        }
    }
    for chunk in &scenery.lines {
        for ends in chunk.points.chunks(2) {
            shapes.push(format!("{:?} {:?} {ends:?}", chunk.look, chunk.origin));
        }
    }
    shapes.sort();
    entries.extend(shapes);
    entries
}

fn triangle(name: &str, x: f64) -> String {
    let corners = [[0.0, 0.0], [0.0, 1.0], [1.0, 0.0]].map(|[a, z]| format!("{} 0 {z} 0 1 0 0 0", a + x));
    format!(
        "node 500 0 {name} triangles grass {} endtri\r\n",
        corners.join(" end ")
    )
}

/// A scenery with everything which matters to packages: maps one after the other, templates between them and in them, maps
/// in the blocks of the scenario, transformations which stay after a map, names in both encodings and both kinds of line
/// ends.
pub fn yard() -> Folder {
    let mut folder = Folder {
        time: 5,
        ..Folder::default()
    };
    let mut add = |name: &str, text: &[u8]| folder.put(&format!("scenery/{name}"), text);
    add(
        "yard.scn",
        b"//$n The yard\n//$d One line\ntime 10:30 0 0 endtime\n\
        node -1 0 Signal_A model 1.5 2.0 -3.25 0 signals/one.t3d none endmodel\n\
        // ahead of the maps\n\
        include map/a.scm end\n// between the maps\ninclude tpl/pole.inc Pole_1 12.5 end\n\
        include map/b.scm end\ninclude tpl/empty.inc end\n\
        node -1 0 cell memcell 1 0 0 text 1 2 none endmemcell\n\
        include tpl/pole.inc Pole_2 20 end\n\
        origin 10 0 0.1\nscale 2 2 2\ninclude map/c.scm end\nendscale\nendorigin\n\
        include map/d.scm end\n\
        FirstInit\n\
        include map/consists.scm end\n",
    );
    let ground = triangle("ground", 0.0) + &triangle("none", 5.5);
    let a = "\u{feff}// the map, with a mark of its encoding\r\n\
        node -1 0 Wie\u{17c}a model 1 2 3 45 mod/tower.t3d none endmodel\r\n\
        rotate 0 33.3 0\r\n\
        node -1 0 none model 700 2 3 0 mod/tree.t3d none endmodel // after it\r\n\
        include tpl/pole.inc \"Two words\"  3.5 end\r\n"
        .to_owned()
        + &ground;
    add("map/a.scm", a.as_bytes());
    add(
        "map/b.scm",
        b"origin 100.125 0 -50.0000001\nnode -1 0 b\xBF model 1 2 3 0 mod/shed.t3d none endmodel\n\
        include map/e.scm end\nendorigin\n",
    );
    add(
        "map/c.scm",
        b"node -1 0 c1 model 1 2 3 0 mod/shed.t3d none endmodel\norigin 1 2 3\n\
        node -1 0 c2 model 1 2 3 0 mod/shed.t3d none endmodel\nendorigin\n",
    );
    add(
        "map/d.scm",
        b"node -1 0 d1 model 1 2 3 0 mod/shed.t3d none endmodel\nrotate 0 0 0\n",
    );
    add("map/e.scm", b"event e1 updatevalues 1 cell a 1 2 endevent\n");
    add(
        "map/consists.scm",
        b"trainset none rail_1 5 0\n\
        node -1 0 wagon_1 dynamic wagon skin wagon 0 nobody 3 0 enddynamic\nendtrainset\n",
    );
    add(
        "tpl/pole.inc",
        b"node 300 0 (p1) model (p2) 0 0 0 pole.t3d none endmodel\ninclude tpl/lamp.inc (p1) end\n",
    );
    add(
        "tpl/lamp.inc",
        b"node 300 0 (p1)_lamp model 0 8 0 0 lamp.t3d none endmodel\n",
    );
    add("tpl/empty.inc", b"// nothing\n");
    folder
}

/// The two have the same content. Shows the first difference.
#[track_caller]
pub fn assert_same(one: &Scenery, other: &Scenery) {
    let (one, other) = (content(one), content(other));
    for (one, other) in one.iter().zip(&other) {
        assert_eq!(one, other);
    }
    assert_eq!(one.len(), other.len());
}
