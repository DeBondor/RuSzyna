// SPDX-License-Identifier: MPL-2.0
//! Draws the shapes of `figure` into a picture: `cargo run -p rsz-wildlife --example shapes -- picture.png`.

use rsz_core::glam::{Mat3, Vec3};
use rsz_wildlife::figure::{Mesh, shape};
use rsz_wildlife::{Clip, Kind, Species, Stance};

const CELL: usize = 300;
const COLUMNS: usize = 6;

/// Draws a shape into a cell, `scale` pixels a unit, seen from the given yaw and height (degrees).
fn draw(image: &mut image::RgbImage, cell: usize, mesh: &Mesh, scale: f32, middle: f32, view: (f32, f32)) {
    let turn = Mat3::from_rotation_x(view.1.to_radians()) * Mat3::from_rotation_y(view.0.to_radians());
    let (left, top) = (cell % COLUMNS * CELL, cell / COLUMNS * CELL);
    let half = CELL as f32 / 2.0;
    let mut depth = vec![f32::NEG_INFINITY; CELL * CELL];
    let sun = Vec3::new(0.4, 0.8, 0.5).normalize();
    for triangle in mesh.indices.as_chunks::<3>().0 {
        let corners = triangle.map(|index| {
            let vertex = mesh.vertices[usize::from(index)];
            let place = turn * (Vec3::from(vertex.position) - Vec3::Y * middle);
            let light = 0.35 + 0.75 * (turn * Vec3::from(vertex.normal)).dot(sun).max(0.0);
            let screen = Vec3::new(half + place.x * scale, half - place.y * scale, place.z);
            (screen, Vec3::from(vertex.color) * light)
        });
        let [a, b, c] = corners.map(|corner| corner.0);
        let area = (b - a).truncate().perp_dot((c - a).truncate());
        // the screen has its y down, so what is seen counterclockwise has an area below 0
        if area >= 0.0 {
            continue;
        }
        let bound = |low: f32, high: f32| (low.max(0.0) as usize, (high.max(0.0) as usize + 1).min(CELL));
        let (x0, x1) = bound(a.x.min(b.x).min(c.x), a.x.max(b.x).max(c.x));
        let (y0, y1) = bound(a.y.min(b.y).min(c.y), a.y.max(b.y).max(c.y));
        for y in y0..y1 {
            for x in x0..x1 {
                let p = Vec3::new(x as f32 + 0.5, y as f32 + 0.5, 0.0);
                let part = |u: Vec3, v: Vec3| (v - u).truncate().perp_dot((p - u).truncate()) / area;
                let parts = [part(b, c), part(c, a), part(a, b)];
                if parts.iter().any(|part| *part < 0.0) {
                    continue;
                }
                let z = parts[0] * a.z + parts[1] * b.z + parts[2] * c.z;
                if z > depth[y * CELL + x] {
                    depth[y * CELL + x] = z;
                    let color: Vec3 = (0..3).map(|i| corners[i].1 * parts[i]).sum();
                    let rgb = color
                        .to_array()
                        .map(|value| (value.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8);
                    image.put_pixel((left + x) as u32, (top + y) as u32, image::Rgb(rgb));
                }
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let path = std::env::args().nth(1).unwrap_or_else(|| "shapes.png".into());
    let clip = |clip, variant, seconds| Stance::Clip {
        clip,
        variant,
        seconds,
    };
    let side = (-100.0, 8.0);
    let front = (-40.0, 12.0);
    let above = (25.0, 55.0);
    let deer = |stance, view| (Kind::Deer, stance, 125.0, 0.85, view);
    let boar = |stance, view| (Kind::Boar, stance, 190.0, 0.45, view);
    let sparrow = |stance, view| (Kind::Sparrow, stance, 900.0, 0.0, view);
    let raven = |stance, view| (Kind::Raven, stance, 190.0, 0.0, view);
    let butterfly = |species, angle, view| (Kind::Butterfly(species), Stance::Wings(angle), 115.0, 0.0, view);
    let mut shapes = vec![
        deer(clip(Clip::DeerGrazing, 0, 0.0), side),
        deer(clip(Clip::DeerGrazing, 0, 7.0), front),
        deer(clip(Clip::DeerFlight, 1, 0.5), side),
        deer(clip(Clip::DeerFlight, 0, 1.60), side),
        deer(clip(Clip::DeerFlight, 0, 1.70), side),
        deer(clip(Clip::DeerFlight, 0, 1.80), front),
        boar(clip(Clip::BoarRooting, 0, 0.25), side),
        boar(clip(Clip::BoarRooting, 0, 5.5), front),
        boar(clip(Clip::BoarStart, 3, 0.35), side),
        boar(clip(Clip::BoarGallop, 0, 0.05), side),
        boar(clip(Clip::BoarGallop, 0, 0.12), side),
        boar(clip(Clip::BoarGallop, 0, 0.20), front),
        sparrow(clip(Clip::SparrowBeating, 0, 0.0), above),
        sparrow(clip(Clip::SparrowBeating, 0, 0.02), above),
        sparrow(clip(Clip::SparrowBeating, 0, 0.035), above),
        sparrow(clip(Clip::SparrowBounding, 0, 0.45), above),
        raven(clip(Clip::RavenGliding, 0, 0.0), above),
        raven(clip(Clip::RavenBeating, 0, 0.0), above),
        (Kind::Fly, Stance::Wings(0.6), 160.0, 0.0, above),
        (Kind::Moth(0), Stance::Wings(0.1), 115.0, 0.0, above),
        (Kind::Moth(2), Stance::Wings(0.7), 115.0, 0.0, above),
        butterfly(Species::Peacock, 0.1, above),
        butterfly(Species::OldWorldSwallowtail, 0.4, above),
        butterfly(Species::Camberwell, 1.0, above),
    ];
    shapes.extend(Species::ALL.map(|species| butterfly(species, 0.05, (0.0, 85.0))));
    let rows = shapes.len().div_ceil(COLUMNS);
    let ground = image::Rgb([168, 190, 160]);
    let mut image = image::RgbImage::from_pixel((COLUMNS * CELL) as u32, (rows * CELL) as u32, ground);
    let mut mesh = Mesh::default();
    for (cell, (kind, stance, scale, middle, view)) in shapes.into_iter().enumerate() {
        shape(kind, stance, &mut mesh);
        draw(&mut image, cell, &mesh, scale, middle, view);
    }
    image.save(&path)?;
    println!("{path}");
    Ok(())
}
