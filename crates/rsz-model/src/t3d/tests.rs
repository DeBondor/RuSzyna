// SPDX-License-Identifier: MPL-2.0
use rsz_core::glam::Quat;
use rsz_text::{MemoryFiles, NoFiles};

use super::*;
use crate::animation::Animation;
use crate::geometry::Geometry;
use crate::model::{Normals, Passes, Skin, Submodel, Surface};

const IDENTITY: &str = "1 0 0 0  0 1 0 0  0 0 1 0  0 0 0 1";

fn read_with(text: &str, options: &LoadOptions<'_>) -> (Model, Vec<(Severity, u32)>) {
    let diagnostics = Diagnostics::default();
    let model = read_from(
        Reader::from_text(&NoFiles, "", "test.t3d", text, &diagnostics),
        options,
    );
    let faults = diagnostics
        .list()
        .iter()
        .map(|fault| (fault.severity, fault.at.line))
        .collect();
    (model, faults)
}

fn good(text: &str) -> Model {
    let (model, faults) = read_with(text, &LoadOptions::scenery());
    assert_eq!(faults, [], "{text}");
    model
}

fn group(parent: &str, name: &str, transform: &str) -> String {
    format!(
        "Parent: {parent} Type: Dummy Name: {name} Anim: false Diffuse: 255 0 51 SelfIllum: 0.5
         MaxDistance: -1 MinDistance: 10 Transform: {transform}\n"
    )
}

fn mesh(name: &str, opacity: &str, map: &str, transform: &str, vertices: &str) -> String {
    format!(
        "Parent: none Type: Mesh Name: {name} Anim: false Ambient: 51 0 0 Diffuse: 0 51 0 Specular: 0 0 51
         SelfIllum: true Wire: false WireSize: 1.0 Opacity: {opacity} Map: {map}
         MaxDistance: 100 MinDistance: 0 Transform: {transform}\n{vertices}\n"
    )
}

fn only(model: &Model) -> &Submodel {
    assert_eq!(model.len(), 1);
    &model.submodels[0]
}

/// The geometry of a mesh with these vertices.
fn geometry(vertices: &str) -> Geometry {
    only(&good(&mesh("m", "100", "none", IDENTITY, vertices)))
        .geometry()
        .unwrap()
        .clone()
}

#[test]
fn later_submodels_are_drawn_first() {
    let text = group("none", "A", IDENTITY)
        + &group("a", "a1", IDENTITY)
        + &group("A", "x", IDENTITY)
        + &group("none", "B", IDENTITY)
        + &group("b", "x", IDENTITY)
        // that of the root which is drawn last, the first in the file
        + &group("X", "deep", IDENTITY);
    let model = good(&text);
    let names: Vec<&str> = model.iter().map(|(_, submodel)| submodel.name.as_str()).collect();
    assert_eq!(names, ["B", "x", "A", "x", "deep", "a1"]);
    let submodel = &model.submodels[0];
    assert_eq!(submodel.diffuse, Vec3::new(1.0, 0.0, 0.2));
    assert_eq!((submodel.self_illumination, submodel.passes), (0.5, Passes::None));
    assert_eq!(
        (submodel.min_distance_squared, submodel.max_distance_squared),
        (100.0, 225_000_000.0)
    );

    let (model, faults) = read_with(&group("nobody", "lost", IDENTITY), &LoadOptions::scenery());
    assert_eq!((model.roots().len(), faults), (1, vec![(Severity::Error, 1)]));
}

#[test]
fn surface_says_how_a_mesh_is_drawn() {
    let triangle = "NumVerts: 3 1 0 0 0 0 0 1 0 0 0 0 0 1 0 0 0";
    let surface = |opacity: &str, map: &str| {
        let model = good(&mesh("m", opacity, map, IDENTITY, triangle));
        (only(&model).surface.clone(), only(&model).passes)
    };
    let skin = |number: u32| Skin::numbered(number).unwrap();
    let wall = || Surface::Material("dir/wall.dds".into());
    assert_eq!(surface("100", "Dir\\Wall.dds"), (wall(), Passes::Opaque));
    assert_eq!(surface("1", "Dir/Wall.dds"), (wall(), Passes::Opaque));
    assert_eq!(surface("99", "Dir/Wall.dds"), (wall(), Passes::Translucent));
    assert_eq!(surface("0", "none"), (Surface::Colour, Passes::Opaque));
    assert_eq!(
        surface("0.0", "-3"),
        (Surface::Skin(skin(3)), Passes::BySkin(skin(3)))
    );
    assert_eq!(
        surface("100", "ReplacableSkin1"),
        (Surface::Skin(skin(1)), Passes::Opaque)
    );
    let model = good(&mesh("cien", "100", "none", IDENTITY, triangle));
    let submodel = only(&model);
    assert_eq!(submodel.ambient, Vec3::new(0.2, 0.0, 0.0));
    assert_eq!((submodel.specular, submodel.self_illumination), (Vec3::ZERO, 2.0));
    // without vertices it is a group
    let model = good(&mesh("mark", "100", "none", IDENTITY, "NumVerts: 0"));
    assert_eq!(
        (&only(&model).kind, only(&model).passes),
        (&Kind::Group, Passes::None)
    );
}

#[test]
fn normals_are_smoothed_within_the_groups() {
    // two squares at a right angle along the y axis, one triangle of each
    let corners = |mask: i32| {
        format!("NumVerts: 6 1  0 0 0 0 0  1 0 0 1 0  0 1 0 0 1   {mask}  0 0 0 0 0  0 1 0 0 1  0 0 1 1 0")
    };
    let normals = |mask: i32| {
        let geometry = geometry(&corners(mask));
        let corner = |index: usize| geometry.vertices()[geometry.indices()[index] as usize].normal;
        // back in the axes of the file
        [0, 1, 3, 5].map(corner).map(|n| Vec3::new(-n.x, n.z, n.y))
    };
    let half = 0.5_f32.sqrt();
    let between = Vec3::new(half, 0.0, half);
    for (found, expected) in normals(1).into_iter().zip([between, Vec3::Z, between, Vec3::X]) {
        assert!((found - expected).length() < 1e-6, "{found}");
    }
    assert_eq!(normals(2), [Vec3::Z, Vec3::Z, Vec3::X, Vec3::X]);
    assert_eq!(normals(3)[0], normals(1)[0], "one group in common is enough");
    assert_eq!(normals(0), [Vec3::Z, Vec3::Z, Vec3::X, Vec3::X]);

    // the two sides of a sheet stay flat
    let sheet = "NumVerts: 6 1  0 0 0 0 0  1 0 0 1 0  0 1 0 0 1   1  0 0 0 0 0  0 1 0 0 1  1 0 0 1 0";
    let sheet = geometry(sheet);
    assert_eq!(sheet.vertices().len(), 6);
    assert!(
        sheet
            .vertices()
            .iter()
            .all(|vertex| vertex.normal.x == 0.0 && vertex.normal.y.abs() == 1.0)
    );

    // given ones are only made of unit length, and the masks of others don't touch them
    let given = "NumVerts: 6 -1  0 0 0 0 0 5 0 0  1 0 0 0 3 0 1 0  0 1 0 0 0 0 0 1
                 1  0 0 0 0 0  0 1 0 0 1  0 0 1 1 0";
    let given = geometry(given);
    let first: Vec<Vec3> = given.vertices()[..3].iter().map(|vertex| vertex.normal).collect();
    assert_eq!(first, [Vec3::Y, Vec3::Z, Vec3::ZERO]);
}

#[test]
fn vertices_are_put_together_by_how_large_they_come_out() {
    // two corners 5 mm apart, under transforms which make them smaller or larger
    let square = "NumVerts: 6 1  0 0 0 0 0  1 0 0 0 0  1 1 0 0 0   1  0 0.005 0 0 0  1 1 0 0 0  0 1 0 0 0";
    let count = |outer: &str, inner: &str| {
        let below = mesh("m", "100", "none", inner, square).replace("Parent: none", "Parent: p");
        let model = good(&(group("none", "p", outer) + &below));
        let mesh = model.find("m").unwrap();
        model[mesh].geometry().unwrap().vertices().len()
    };
    let hundred = "100 0 0 0  0 100 0 0  0 0 100 0  0 0 0 1";
    let ten = "10 0 0 0  0 10 0 0  0 0 10 0  0 0 0 1";
    assert_eq!(
        [
            count(IDENTITY, IDENTITY),
            count(hundred, IDENTITY),
            count(hundred, ten)
        ],
        [5, 5, 4]
    );
}

#[test]
fn faulty_triangles_are_left_out() {
    let text = "NumVerts: 9 1 0 0 0 0 0 0 0 0 0 0 1 0 0 0 0
                1 0 0 0 0 0 2000 0 0 0 0 0 1 0 0 0
                1 0 0 0 0 0 1 0 0 1 0 0 1 0 0 1";
    let (model, faults) = read_with(&mesh("m", "100", "none", IDENTITY, text), &LoadOptions::scenery());
    assert_eq!(only(&model).geometry().unwrap().indices().len(), 3);
    assert_eq!(
        faults.iter().map(|fault| fault.0).collect::<Vec<_>>(),
        [Severity::Info, Severity::Warning]
    );
}

#[test]
fn meshes_with_indices_and_data_for_the_shader_are_read() {
    let text = "UserData: true NumIndices: 6 0 1 2 0 2 3 NumVerts: 4
        0 0 0  0 0 1  0 0  1 0 0 1
        1 0 0  0 0 1  1 0  1 0 0 1
        1 1 0  0 0 1  1 1  1 0 0 1
        0 1 0  0 0 1  0 1  1 0 0 -1
        1 2 3 4  5 6 7 8  0 0 0 0  0.5 0 0 0";
    let geometry = geometry(text);
    assert_eq!(geometry.indices(), [0, 1, 2, 0, 2, 3]);
    let last = geometry.vertices()[3];
    assert_eq!((last.position, last.normal), (Vec3::new(0.0, 0.0, 1.0), Vec3::Y));
    assert_eq!((last.uv.y, last.tangent), (1.0, Vec4::new(-1.0, 0.0, 0.0, -1.0)));
    assert_eq!(geometry.user_data()[1], Vec4::new(5.0, 6.0, 7.0, 8.0));

    // an index past the vertices leaves no mesh, and the submodel after it is read
    let text = mesh(
        "m",
        "100",
        "none",
        IDENTITY,
        &text.replace("2 3 NumVerts", "2 4 NumVerts"),
    );
    let (model, faults) = read_with(&(text + &group("m", "next", IDENTITY)), &LoadOptions::scenery());
    assert_eq!(
        (model.len(), faults.len(), &model.submodels[0].kind),
        (2, 1, &Kind::Group)
    );
}

#[test]
fn stars_and_lights_are_read() {
    let stars = group("none", "s", IDENTITY).replace("Dummy", "Stars")
        + "NumVerts: 4 1 1 2 3 255 0  0 0 0 65280 0  0 0 0 16711680 0 1 0 0 0 16777215 0";
    let model = good(&stars);
    let Kind::Stars(stars) = &only(&model).kind else {
        panic!("no stars")
    };
    assert_eq!(stars[0].position, Vec3::new(-1.0, 3.0, 2.0));
    let colours: Vec<Vec3> = stars.iter().map(|star| star.colour).collect();
    assert_eq!(colours, [Vec3::X, Vec3::Y, Vec3::Z, Vec3::ONE]);
    assert_eq!(only(&model).passes, Passes::Opaque);

    let lamp = |more: &str| {
        let text = group("none", "Light_On01", IDENTITY)
            .replace("Dummy", "FreeSpotLight")
            .replace(
                "MaxDistance",
                &format!(
                "NearAttenStart: 1 NearAttenEnd: 2 UseNearAtten: true FarAttenDecayType: 2 FarDecayRadius: 30
                 FalloffAngle: 120 HotspotAngle: 0.9 {more} MaxDistance"
            ),
            );
        let (model, faults) = read_with(&text, &LoadOptions::scenery());
        let submodel = only(&model).clone();
        assert_eq!(
            (submodel.passes, submodel.animated, submodel.visible),
            (Passes::Both, true, false)
        );
        let Kind::Light(light) = submodel.kind else {
            panic!("no light")
        };
        (light, submodel.max_distance_squared, faults.len())
    };
    let (light, far, faults) = lamp("");
    assert_eq!(
        (light.near_fade, light.decay, light.decay_radius),
        (Some((1.0, 2.0)), 2, 30.0)
    );
    assert!((light.cos_falloff - 0.5).abs() < 1e-6 && light.cos_hotspot == 0.9);
    assert_eq!(
        (light.power, light.casts_shadows, far, faults),
        (1.0, true, 225_000_000.0, 0)
    );
    let (light, _, faults) = lamp(
        "Radius: 0.2 HotspotPower: 250 LightOnly: true CastShadows: false ShadeSelf: yes SoftFalloff: 1",
    );
    assert_eq!((light.power, light.radius, faults), (2.5, 0.2, 0));
    assert!(light.unseen && !light.casts_shadows && light.shades_own_model && light.soft_falloff);
    let (light, far, faults) = lamp("Radius: -1 HotspotPower: 0");
    assert_eq!(
        (light.power, light.radius, far, faults),
        (1.0, 0.0, 225_000_000.0, 2)
    );
}

#[test]
fn axes_are_turned_once_on_the_way_down() {
    let triangle = "NumVerts: 3 -1 1 2 3 0 0 1 0 0  2 2 3 0 0 1 1 0  2 3 3 0 0 1 1 1";
    let placed = "1 0 0 0  0 1 0 0  0 0 1 0  10 20 30 1";
    let turned = Vec3::new(-1.0, 3.0, 2.0);
    let moved = turned + Vec3::new(-10.0, 30.0, 20.0);
    let first = |model: &Model| {
        let pose = model.rest_transforms();
        let (id, submodel) = model
            .iter()
            .find(|(_, submodel)| submodel.geometry().is_some())
            .unwrap();
        let vertex = submodel.geometry().unwrap().vertices()[0];
        let transform = pose[id.index()];
        (
            transform.transform_point3(vertex.position),
            transform.transform_vector3(vertex.normal),
        )
    };
    // by the vertices, or by the transform of the submodel or of one above it
    let plain = good(&mesh("m", "100", "none", IDENTITY, triangle));
    assert_eq!(only(&plain).transform, Mat4::IDENTITY);
    assert_eq!(first(&plain), (turned, Vec3::Y));
    let own = good(&mesh("m", "100", "none", placed, triangle));
    assert_eq!(
        only(&own).geometry().unwrap().vertices()[0].position,
        Vec3::new(1.0, 2.0, 3.0)
    );
    assert_eq!(first(&own), (moved, Vec3::Y));
    for parent in [placed, IDENTITY] {
        let below = mesh("m", "100", "none", IDENTITY, triangle).replace("Parent: none", "Parent: p");
        let model = good(&(group("none", "p", parent) + &below));
        let expected = if parent == placed { moved } else { turned };
        assert_eq!(first(&model), (expected, Vec3::Y));
    }

    // one which will move has the turn in its transform, so that it moves about its own axes
    let moves = |name: &str| name == "m";
    let text = mesh("m", "100", "none", IDENTITY, triangle);
    let (moving, _) = read_with(&text, &LoadOptions::vehicle(&moves));
    assert!(only(&moving).animated && only(&moving).transform != Mat4::IDENTITY);
    assert_eq!(first(&moving), (turned, Vec3::Y));
}

#[test]
fn transforms_and_animations_are_taken_as_written() {
    let matrix =
        Mat4::from_scale_rotation_translation(Vec3::new(2.0, 2.0, 3.0), Quat::from_rotation_y(0.5), Vec3::X);
    let numbers = matrix.to_cols_array().map(|value| value.to_string()).join(" ");
    let text = group("none", "wind_on", &numbers).replace("Anim: false", "Anim: Wind");
    let model = good(&text);
    let submodel = only(&model);
    assert_eq!((submodel.animation, submodel.animated), (Animation::Wind, true));
    assert_eq!((submodel.normals, submodel.visible), (Normals::Normalize, true));
    let turn = |v: Vec4| Vec4::new(-v.x, v.z, v.y, v.w);
    assert_eq!(
        submodel.transform.to_cols_array_2d().map(Vec4::from),
        matrix.to_cols_array_2d().map(|c| turn(c.into()))
    );
    let (vehicle, _) = read_with(&text, &LoadOptions::vehicle(&|_| false));
    assert!(!only(&vehicle).visible);
}

#[test]
fn reading_goes_on_after_a_fault() {
    use Severity::{Error, Warning};
    let names = |text: &str| {
        let (model, faults) = read_with(text, &LoadOptions::scenery());
        let names: Vec<String> = model.iter().map(|(_, submodel)| submodel.name.clone()).collect();
        (names.join(" "), faults)
    };
    let (a, b) = (group("none", "a", IDENTITY), group("a", "b", IDENTITY));
    // the second one begins within the first: what hangs on it finds it
    let short = "Parent: none Type: Mesh Name: a Anim: false Ambient: 1 2\n";
    assert_eq!(names(&(short.to_owned() + &b)), ("a b".into(), vec![(Error, 2)]));
    let cut = mesh("a", "100", "none", IDENTITY, "NumVerts: 2000000000 1 0 0 0");
    assert_eq!(names(&(cut.clone() + &b)).0, "a b");
    assert_eq!(names(&cut).1.len(), 1);
    assert_eq!(
        names(&(mesh("a", "1", "none", IDENTITY, "NumVerts: 4 1 1 1 1") + &b))
            .1
            .len(),
        1
    );
    assert_eq!(
        names(&(mesh("a", "1", "none", IDENTITY, "Vertices: 4 1 1") + &b))
            .1
            .len(),
        1
    );
    // words between the submodels
    let (between, faults) = names(&(a.clone() + "what is this\n" + &b));
    assert_eq!((between.as_str(), faults), ("a b", vec![(Error, 3)]));
    // another key, and a word for a number
    assert_eq!(
        names(&a.replace("Diffuse:", "Colour:")),
        ("a".into(), vec![(Warning, 1)])
    );
    assert_eq!(names(&a.replace("255", "red")), ("a".into(), vec![(Warning, 1)]));
    assert_eq!(names("Parent:"), (String::new(), vec![(Error, 1)]));
    assert_eq!(names(""), (String::new(), vec![]));
}

#[test]
fn included_files_are_named_from_the_folder_of_the_game() {
    let mut files = MemoryFiles::default();
    files.insert(
        "models/a/pole.t3d",
        group("none", "pole", IDENTITY) + "include models/a/arm.inc pole end",
    );
    files.insert("models/a/arm.inc", group("(p1)", "arm", IDENTITY));
    let diagnostics = Diagnostics::default();
    let model = read(&files, "models/a/pole.t3d", &LoadOptions::scenery(), &diagnostics).unwrap();
    assert_eq!((model.len(), model.roots().len(), diagnostics.len()), (2, 1, 0));
    assert!(
        read(
            &files,
            "models/a/other.t3d",
            &LoadOptions::scenery(),
            &diagnostics
        )
        .is_err()
    );
}
