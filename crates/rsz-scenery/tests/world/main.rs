// SPDX-License-Identifier: MPL-2.0
//! Reads world packages written for these tests.

mod folder;
mod garbage;
mod index;
mod reading;
mod real;
mod reference;
mod stored;
mod writer;

use rsz_scenery::world::{Header, Region, Statement, StatementKind, Template};

use folder::Folder;
use writer::{Package, Piece, Run, Use, source_hash};

/// The part of `yard.scn` its first package stands for.
const FIRST_RUN: &str = "include map/a.scm end\n// between the maps\ninclude tpl/pole.inc Pole_1 12.5 end\n\
    include map/b.scm end\ninclude tpl/empty.inc end";
/// Where the package of that part is.
const FIRST: &str = "scenery/source/map/a.0123abcd.eu07";

fn lamp(folder: &Folder) -> Template {
    let places = vec![(11, 1)];
    let statements = vec![Statement {
        kind: StatementKind::Geometry,
        keyword: "model".to_owned(),
        name: "(p1)_lamp".to_owned(),
    }];
    Template {
        parameters: 1,
        places,
        statements,
        text: folder.get("scenery/tpl/lamp.inc").to_vec(),
        ..Template::default()
    }
}

fn pole(folder: &Folder) -> Template {
    let statement = |kind, keyword: &str, name: &str| Statement {
        kind,
        keyword: keyword.to_owned(),
        name: name.to_owned(),
    };
    Template {
        parameters: 2,
        places: vec![(11, 1), (22, 2), (80, 1)],
        statements: vec![
            statement(StatementKind::Geometry, "model", "(p1)"),
            statement(StatementKind::Include, "include", "tpl/lamp.inc"),
        ],
        nested: vec![("tpl/lamp.inc".to_owned(), lamp(folder).number())],
        leaves_rotation: false,
        text: folder.get("scenery/tpl/pole.inc").to_vec(),
    }
}

fn text(text: impl AsRef<[u8]>) -> Piece {
    Piece::Text(text.as_ref().to_vec())
}

fn region(number: u64) -> Region {
    Region {
        surroundings: false,
        number,
    }
}

/// The header of a package of the files, all of them there and current.
fn header(folder: &Folder, stands_for: &str, layers: &[&str], templates: &[&str]) -> Header {
    let path = |file: &&str| format!("scenery/{file}");
    let files: Vec<String> = layers.iter().chain(templates).map(path).collect();
    let stamps: Vec<_> = files.iter().map(|file| folder.stamp(file)).collect();
    Header {
        stands_for: stands_for.into(),
        source: source_hash(&files, &stamps),
        files,
        stamps,
        layers: layers.iter().map(path).collect(),
        ..Header::default()
    }
}

/// The first package of the yard, cut by hand.
fn first_package(folder: &Folder) -> Package {
    let a = String::from_utf8(folder.get("scenery/map/a.scm").to_vec()).unwrap();
    let line = |start: &str| {
        let line = a.lines().find(|line| line.contains(start)).unwrap();
        format!("{line}\n")
    };
    let definition = pole(folder).number();
    let use_of_pole = |parameters: [&'static str; 2], marks, separators: &[&'static str]| {
        Piece::Use(Use {
            definition,
            file: "tpl/pole.inc",
            parameters: parameters.to_vec(),
            marks,
            separators: separators.to_vec(),
        })
    };
    let (a_scm, b_scm) = ("scenery/map/a.scm", "scenery/map/b.scm");
    let b = folder.get("scenery/map/b.scm");
    let event = b.windows(12).position(|part| part == b"include map/").unwrap();
    let run = |region, layer, pieces| Run {
        region,
        layer,
        pieces,
    };
    let tree = "rotate 0 33.3 0\n".to_owned() + &line("tree.t3d");
    let surroundings = Region {
        surroundings: true,
        number: 0x99,
    };
    let runs = vec![
        run(
            region(7),
            a_scm,
            vec![text("// the map\n".to_owned() + &line("tower.t3d"))],
        ),
        run(surroundings, a_scm, vec![text(tree)]),
        run(
            region(9),
            a_scm,
            vec![
                use_of_pole(["\"Two words\"", "3.5"], "", &[" ", " ", "  ", " "]),
                text("\n".to_owned() + &line("ground") + &line("none triangles")),
            ],
        ),
        run(
            region(7),
            "",
            vec![use_of_pole(["Pole_1", "12.5"], "//$a mark\n", &[]), text("\n")],
        ),
        run(
            region(9),
            b_scm,
            vec![text([&b[..event], b"endorigin\n"].concat())],
        ),
        run(
            region(0),
            b_scm,
            vec![text(
                "origin 100.125 0 -50.0000001 event e1 updatevalues 1 cell a 1 2 endevent endorigin\n\
                include tpl/empty.inc end\n",
            )],
        ),
    ];
    let layers = ["map/a.scm", "map/b.scm", "map/e.scm"];
    let templates = ["tpl/empty.inc", "tpl/lamp.inc", "tpl/pole.inc"];
    Package {
        header: header(folder, FIRST_RUN, &layers, &templates),
        runs,
    }
}

fn put_package(package: &Package, folder: &mut Folder, at: &str, version: u32) {
    for (file, bytes) in package.write(version) {
        folder.put(&format!("{at}/{file}"), bytes);
    }
}

/// A package of one file of the map with its text as it is.
fn plain_package(folder: &Folder, file: &'static str) -> Package {
    let bytes = folder.get(&format!("scenery/{file}")).to_vec();
    Package {
        header: header(folder, &format!("include {file} end"), &[file], &[]),
        runs: vec![Run {
            region: region(3),
            layer: file,
            pieces: vec![text(bytes)],
        }],
    }
}

fn put_templates(folder: &mut Folder) {
    for template in [lamp(folder), pole(folder)] {
        folder.put(&Template::path(template.number()), writer::template(&template));
    }
}
