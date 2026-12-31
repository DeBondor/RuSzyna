// SPDX-License-Identifier: MPL-2.0
//! Triangles and lines, and how they are put together.

use rsz_core::glam::{DVec3, Vec3};
use rsz_scenery::{CELL, Entry, MOST_VERTICES, Options, Scenery, Triangles};
use rsz_text::{Diagnostics, MemoryFiles};

use crate::{read_files, read_text, says};

/// A vertex with a normal up.
fn corner(x: f64, y: f64, z: f64) -> String {
    format!("{x} {y} {z} 0 1 0 0.25 0.75")
}

fn node(kind: &str, material: &str, corners: &[[f64; 3]]) -> String {
    let corners: Vec<_> = corners.iter().map(|[x, y, z]| corner(*x, *y, *z)).collect();
    format!(
        "node -1 0 none {kind} {material} {} endtri\n",
        corners.join(" end ")
    )
}

fn shapes(text: &str) -> Scenery {
    let (scenery, faults) = read_text(text);
    assert_eq!(faults, Vec::<String>::new());
    scenery
}

/// The corners of the triangles in the world.
fn points(chunk: &Triangles) -> Vec<[f64; 3]> {
    let place =
        |vertex: &rsz_scenery::Vertex| (chunk.origin + Vec3::from(vertex.position).as_dvec3()).to_array();
    chunk.vertices.iter().map(place).collect()
}

const A: [f64; 3] = [0.0, 0.0, 0.0];
const B: [f64; 3] = [0.0, 0.0, 1.0];
const C: [f64; 3] = [1.0, 0.0, 0.0];
const D: [f64; 3] = [1.0, 0.0, 1.0];
const E: [f64; 3] = [2.0, 0.0, 0.0];

#[test]
fn lists_strips_and_fans() {
    let of = |kind, corners: &[[f64; 3]]| {
        let scenery = shapes(&node(kind, "Grass", corners));
        assert_eq!(scenery.triangles.len(), 1);
        assert_eq!(scenery.triangles[0].surface.material.as_deref(), Some("grass"));
        points(&scenery.triangles[0])
    };
    assert_eq!(of("triangles", &[A, B, C, C, B, D]), [A, B, C, C, B, D]);
    // every other one the other way round
    assert_eq!(
        of("triangle_strip", &[A, B, C, D, E]),
        [A, B, C, C, B, D, C, D, E]
    );
    assert_eq!(of("triangle_fan", &[A, B, D, C]), [A, B, D, A, D, C]);
}

#[test]
fn a_triangle_without_an_area_is_left_out() {
    let (scenery, faults) = read_text(&node("triangles", "grass", &[A, B, B, A, B, C]));
    assert_eq!(points(&scenery.triangles[0]), [A, B, C]);
    assert_eq!(faults.len(), 1);
    assert!(
        says(&faults, "1 triangle of the node has no area, it is left out"),
        "{faults:?}"
    );
    let (_, faults) = read_text(&node("triangles", "grass", &[A, B, B, C, C, B, A, B, C]));
    assert!(
        says(&faults, "2 triangles of the node have no area, they are left out"),
        "{faults:?}"
    );
    // the next one of a strip or a fan is made with the same two corners
    for kind in ["triangle_strip", "triangle_fan"] {
        let (scenery, _) = read_text(&node(kind, "grass", &[A, B, B, C]));
        assert_eq!(scenery.triangles[0].vertices.len(), 3, "{kind}");
    }
    let (scenery, faults) = read_text(&node("triangles", "grass", &[A, B, C, D]));
    assert_eq!(scenery.triangles[0].vertices.len(), 3);
    assert!(says(&faults, "the last 1 vertices"), "{faults:?}");
}

#[test]
fn a_missing_normal_is_that_of_the_triangle() {
    let text = "node -1 0 none triangles none 0 0 0 0 0 0 0 0 end 0 0 1 0 0 0 0 0 end 1 0 0 1 0 0 0 0 endtri";
    let scenery = shapes(text);
    let normals: Vec<_> = scenery.triangles[0]
        .vertices
        .iter()
        .map(|vertex| vertex.normal)
        .collect();
    assert_eq!(normals, [[0.0, 1.0, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]]);
    assert_eq!(scenery.triangles[0].surface.material, None);
}

#[test]
fn the_look_of_a_surface() {
    let material = "material ambient: 51 51 51 diffuse: 255 0 102 specular: 0 0 255 endmaterial Dir\\Wall";
    let text = node("triangles", material, &[A, B, C]).replace("node -1 0", "node 500 20");
    let scenery = shapes(&text);
    let surface = &scenery.triangles[0].surface;
    assert_eq!(surface.material.as_deref(), Some("dir/wall"));
    assert_eq!(
        (surface.ambient, surface.diffuse, surface.specular),
        ([0.2; 3], [1.0, 0.0, 0.4], [0.0, 0.0, 1.0])
    );
    assert_eq!((surface.range_min, surface.range_max), (20.0, Some(500.0)));
}

#[test]
fn shapes_turn_and_move_but_keep_their_size() {
    let text = format!(
        "origin 100 1 0 scale 3 3 3 rotate 0 90 0 {} node -1 0 none lines 255 0 51 2 0 0 0 0 0 1 endline endscale endorigin",
        node("triangles", "grass", &[A, B, C])
    );
    let scenery = shapes(&text);
    let expected = [
        DVec3::new(100.0, 1.0, 0.0),
        DVec3::new(101.0, 1.0, 0.0),
        DVec3::new(100.0, 1.0, -1.0),
    ];
    for (point, expected) in points(&scenery.triangles[0]).into_iter().zip(expected) {
        assert!(DVec3::from(point).distance(expected) < 1e-4, "{point:?}");
    }
    let lines = &scenery.lines[0];
    assert_eq!((lines.look.colour, lines.look.width), ([1.0, 0.0, 0.2], 2.0));
    let end = lines.origin + Vec3::from(lines.points[1]).as_dvec3();
    assert!(end.distance(DVec3::new(101.0, 1.0, 0.0)) < 1e-4, "{end}");
}

#[test]
fn lines_strips_and_loops() {
    let count = |kind: &str, end: &str| {
        let scenery = shapes(&format!(
            "node -1 0 none {kind} 0 0 0 1 0 0 0 1 0 0 1 0 1 {end} endline"
        ));
        scenery.lines[0].points.len()
    };
    assert_eq!(count("lines", "0 0 1"), 4);
    assert_eq!(count("line_strip", ""), 4);
    assert_eq!(count("line_loop", ""), 6);
    let (scenery, faults) = read_text("node -1 0 none lines 0 0 0 1 0 0 0 1 0 0 1 0 1 endline");
    assert_eq!(scenery.lines[0].points.len(), 2);
    assert!(says(&faults, "an odd number of points"), "{faults:?}");
}

#[test]
fn shapes_are_put_together_by_their_place_and_look() {
    let at = |x: f64| [[x, 0.0, 0.0], [x, 0.0, 1.0], [x + 1.0, 0.0, 0.0]];
    let text = [
        node("triangles", "grass", &at(10.0)),
        node("triangles", "sand", &at(10.0)),
        node("triangles", "grass", &at(CELL + 10.0)),
        node("triangles", "grass", &at(20.0)),
        node("triangles", "grass", &at(-10.0)),
    ];
    let scenery = shapes(&text.concat());
    let chunks: Vec<_> = scenery
        .triangles
        .iter()
        .map(|chunk| {
            (
                chunk.surface.material.as_deref().unwrap_or(""),
                chunk.origin.x,
                chunk.vertices.len(),
                chunk.at.line,
            )
        })
        .collect();
    let expected = [
        ("grass", -500.0, 3, 5),
        ("grass", 500.0, 6, 1),
        ("grass", 1500.0, 3, 3),
        ("sand", 500.0, 3, 2),
    ];
    assert_eq!(chunks, expected);
}

#[test]
fn a_chunk_never_has_more_than_16_bits_can_count() {
    let corners: Vec<_> = (0..MOST_VERTICES / 3 + 10).flat_map(|_| [A, B, C]).collect();
    let scenery = shapes(&node("triangles", "grass", &corners));
    let sizes: Vec<_> = scenery
        .triangles
        .iter()
        .map(|chunk| chunk.vertices.len())
        .collect();
    assert_eq!(sizes, [MOST_VERTICES, 30]);
}

#[test]
fn what_is_too_far_or_broken_is_left_out() {
    let far = node("triangles", "grass", &[[1e8, 0.0, 0.0], B, C]);
    let (scenery, faults) = read_text(&far);
    assert!(scenery.triangles.is_empty());
    assert!(says(&faults, "farther than"), "{faults:?}");
    let (_, faults) = read_text("node -1 0 none triangles grass 0 0 0 0 1 0 0 0 end 0 0 1");
    assert!(says(&faults, "the text ends"), "{faults:?}");
}

#[test]
fn shapes_can_be_left_out() {
    let trackbed = node("triangles", "dir/zwr41r500-pods", &[A, B, C]);
    let main = format!(
        "include zwrot.inc a end {trackbed} {}",
        node("triangles", "grass", &[A, B, C])
    );
    let inside = format!("{trackbed} node -1 0 (p1) memcell 0 0 0 x 0 0 none endmemcell");
    let files = [("test.scn", main.as_str()), ("zwrot.inc", inside.as_str())];
    let count = |options: &Options| {
        let (scenery, faults) = read_files(&files, options);
        assert_eq!((faults, scenery.entries.len()), (vec![], 2));
        scenery
            .triangles
            .iter()
            .map(|chunk| chunk.vertices.len() / 3)
            .sum::<usize>()
    };
    assert_eq!(count(&Options::default()), 3);
    let without = |switch_trackbeds, geometry| Options {
        switch_trackbeds,
        geometry,
        ..Options::default()
    };
    assert_eq!(count(&without(false, true)), 1);
    assert_eq!(count(&without(true, false)), 0);
}

/// A file large enough to go to other threads.
#[test]
fn threads_read_the_same() {
    let mut terrain = String::new();
    for i in 0..9000 {
        let x = f64::from(i % 90) * 50.0 + 0.125;
        let z = f64::from(i / 90) * 40.0;
        terrain += &node(
            "triangles",
            ["grass", "sand"][i as usize % 2],
            &[[x, 0.5, z], [x, 0.0, z + 1.0], [x + 1.0, 0.0, z]],
        );
    }
    let main = "origin 5 0 0 include land.scm end endorigin include land.scm end terrain more.scm endterrain \
        node -1 0 c memcell 0 0 0 x 0 0 none endmemcell";
    let files = [
        ("test.scn", main),
        ("land.scm", terrain.as_str()),
        ("more.scm", terrain.as_str()),
    ];
    let read = |parallel| {
        let options = Options {
            parallel,
            ..Options::default()
        };
        read_files(&files, &options).0
    };
    let (threads, alone) = (read(true), read(false));
    assert_eq!(threads.entries, alone.entries);
    let sorted = |scenery: &Scenery| {
        let mut all: Vec<_> = scenery
            .triangles
            .iter()
            .flat_map(|chunk| {
                points(chunk)
                    .into_iter()
                    .map(|point| (chunk.surface.material.clone(), point.map(f64::to_bits)))
                    .collect::<Vec<_>>()
            })
            .collect();
        all.sort_unstable();
        all
    };
    assert_eq!(sorted(&threads).len(), 9000 * 2 * 3);
    assert_eq!(sorted(&threads), sorted(&alone));
    assert_eq!(read(true), threads);
}

/// A template used often gives what its text gives each time: the same vertices to the bit, at the same lines, whatever turns it.
#[test]
fn shapes_of_templates_are_read_once_and_placed_as_if_read_again() {
    let corner = |x: &str, y: &str, z: &str| format!("{x} {y} {z} 0.1 0.9 0.2 0.25 0.75");
    let node = |kind: &str, material: &str| {
        let corners = [
            corner("0.123456789", "0", "0"),
            corner("1.5", "0.000001", "-0.25"),
            corner("0.3", "2.125", "0.7"),
            corner("-1.7", "3", "0.1"),
            corner("2", "2.9", "1.1"),
            corner("0.3", "1", "4"),
        ];
        format!(
            "node 750 0 none {kind} {material}\r\n{}\r\nendtri\r\n",
            corners.join(" end\r\n")
        )
    };
    let bush = format!(
        "// {}\r\norigin (p1) 0 (p2)\r\nrotate 3 (p3) -7\r\n{}{}{}node -1 0 none model 0 0 0 0 a.t3d none endmodel\r\nendorigin\r\n",
        "-".repeat(80),
        node("triangles", "bush"),
        node("triangle_strip", "(p4)"),
        node("triangle_fan", "material ambient: 1 2 3 endmaterial tex\\Leaf@"),
    );
    // the comment differs in each copy, so each of those files is read once and never shortened
    let (mut shared, mut apart) = (String::new(), String::new());
    let mut files = vec![("bush.inc".to_owned(), bush.clone())];
    for use_of in 0..6 {
        let words = format!(
            "{}.37 {}.11 {} grass{use_of} end\n",
            use_of * 700,
            900 - use_of * 3,
            use_of * 33
        );
        shared.push_str(&format!("include bush.inc {words}"));
        apart.push_str(&format!("include bush{use_of}.inc {words}"));
        files.push((format!("bush{use_of}.inc"), bush.clone()));
    }
    let read = |main: &str| {
        let mut all: Vec<(&str, &str)> = files.iter().map(|(name, text)| (&**name, &**text)).collect();
        all.push(("test.scn", main));
        read_files(&all, &Options::default())
    };
    let ((shared, faults), (apart, other_faults)) = (read(&shared), read(&apart));
    assert_eq!((faults, other_faults), (vec![], vec![]));
    let models =
        |scenery: &Scenery| -> Vec<u32> { scenery.entries.iter().map(|entry| entry.at.line).collect() };
    assert_eq!(models(&shared), models(&apart));
    let sorted = |scenery: &Scenery| {
        let mut chunks: Vec<_> = (scenery.triangles.iter())
            .map(|chunk| {
                let vertices: &[u8] = bytemuck::cast_slice(&chunk.vertices);
                let material = chunk.surface.material.clone();
                (
                    material,
                    chunk.at.line,
                    chunk.origin.to_string(),
                    vertices.to_vec(),
                )
            })
            .collect();
        chunks.sort();
        chunks
    };
    assert!(shared.triangles.len() > 6);
    assert_eq!(sorted(&shared), sorted(&apart));

    // who takes the shapes with their places gets as many triangles, in the same places
    #[derive(Default)]
    struct Taker(
        Vec<(
            std::sync::Arc<rsz_scenery::TemplateShape>,
            rsz_scenery::Place,
            u32,
        )>,
        usize,
    );
    impl rsz_scenery::Visitor for Taker {
        fn entry(&mut self, _: Entry) {}
        fn triangles(&mut self, triangles: rsz_scenery::Triangles) {
            self.1 += triangles.vertices.len() / 3;
        }
        fn lines(&mut self, _: rsz_scenery::Lines) {}
        fn placed(
            &mut self,
            shape: &std::sync::Arc<rsz_scenery::TemplateShape>,
            place: &rsz_scenery::Place,
            at: &rsz_text::Location,
        ) -> bool {
            self.0.push((shape.clone(), *place, at.line));
            true
        }
    }
    let mut memory = MemoryFiles::default();
    let main: String = (0..6)
        .map(|index| format!("include bush.inc {index} 5 40 grass end\n"))
        .collect();
    memory.insert("scenery/test.scn", main);
    memory.insert("scenery/bush.inc", bush);
    let mut taker = Taker::default();
    let summary = rsz_scenery::read(
        &memory,
        "test.scn",
        &Options::default(),
        &Diagnostics::default(),
        &mut taker,
    );
    let summary = summary.expect("it is there");
    // all three triangle nodes of the template are shared from the second use on
    let of_shapes: usize = taker.0.iter().map(|(shape, ..)| shape.triangles()).sum();
    assert_eq!(
        (taker.0.len(), summary.triangles as usize),
        (15, taker.1 + of_shapes)
    );
    assert!(std::sync::Arc::ptr_eq(&taker.0[0].0, &taker.0[3].0));
    assert!(std::sync::Arc::ptr_eq(&taker.0[1].0, &taker.0[4].0));
    let (shape, place, _) = &taker.0[12];
    assert_eq!(shape.surface().material.as_deref(), Some("bush"));
    let corner = shape.vertices()[1].position.map(f64::from);
    let moved = place.transform().transform_point3(corner.into());
    assert!(
        moved.abs_diff_eq(
            place.vertex(rsz_core::glam::DVec3::new(1.5, 0.000001, -0.25)),
            1e-6
        ),
        "{moved}"
    );
    assert!((shape.reach() - rsz_core::glam::DVec3::new(0.3, 1.0, 4.0).length()).abs() < 1e-9);
}
