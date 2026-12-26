// SPDX-License-Identifier: MPL-2.0
//! The wipers of our own on glass of several forms.

use rsz_model::{Geometry, Kind, Model, Submodel, Surface, Vertex};

use super::super::known::WET;
use super::*;

/// A cab with panes given by their left, lower, right and upper edges at a distance ahead; the glass leans back by `lean`.
fn cab(panes: &[([f32; 4], f32)], lean: f32) -> GlassOfCab {
    let mut model = Model::default();
    let mut add = |name: &str, corners: [Vec3; 4], surface: Surface| {
        let [a, b, c, d] = corners;
        let points = [a, b, c, a, c, d].map(|position| Vertex {
            position,
            ..Vertex::default()
        });
        let geometry = Geometry::new(points.to_vec(), None).expect("two triangles");
        let mut submodel = Submodel::new(name, Kind::Mesh(geometry));
        submodel.surface = surface;
        model.add(None, submodel);
    };
    for ([left, low, right, high], ahead) in panes {
        let corner = |x: f32, y: f32| Vec3::new(x, y, ahead - (y - low) * lean * ahead.signum());
        let corners = [
            corner(*left, *low),
            corner(*right, *low),
            corner(*right, *high),
            corner(*left, *high),
        ];
        add("glass", corners, Surface::Material(format!("glass{WET}")));
    }
    // the floor of the vehicle, for its middle
    let floor = [(-1.5, -8.0), (1.5, -8.0), (1.5, 8.0), (-1.5, 8.0)].map(|(x, z)| Vec3::new(x, 1.0, z));
    add("floor", floor, Surface::Material("steel".into()));
    GlassOfCab::find(&model, |_| None)
}

const EYES: Vec3 = Vec3::new(-0.7, 2.7, 6.0);

/// Where the driver looks at the track through glass ahead.
fn looks_at(ahead: f32) -> Vec3 {
    Vec3::new(EYES.x, EYES.y - DOWN * (ahead - EYES.z).abs(), ahead)
}

#[test]
fn wide_glass_has_two_which_go_the_same_way() {
    let glass = cab(&[([-1.3, 2.0, 1.3, 3.0], 7.0)], 0.0);
    let arms = stand(&glass, EYES, End::Front);
    assert_eq!(arms.len(), 2);
    assert!(arms[0].wipes(&glass, looks_at(7.0)));
    assert!(stand(&glass, Vec3::new(-0.7, 2.7, -6.0), End::Rear).is_empty());
}

#[test]
fn two_panes_have_one_each_and_the_sides_none() {
    let mut glass = cab(
        &[([-1.3, 2.1, -0.15, 3.0], 7.0), ([0.15, 2.1, 1.3, 3.0], 7.0)],
        0.3,
    );
    let arms = stand(&glass, EYES, End::Front);
    assert_eq!(arms.len(), 2);
    assert_ne!(arms[0].pane, arms[1].pane);
    assert!(
        glass.panes.list()[arms[0].pane].centre.x < 0.0,
        "the first one is the driver's"
    );
    // of the rear cab, seen the other way
    glass = cab(
        &[([-1.3, 2.1, -0.15, 3.0], -7.0), ([0.15, 2.1, 1.3, 3.0], -7.0)],
        0.0,
    );
    let eyes = Vec3::new(0.7, 2.7, -6.0);
    let arms = stand(&glass, eyes, End::Rear);
    assert!(glass.panes.list()[arms[0].pane].centre.x > 0.0);
    assert!(stand(&glass, eyes, End::Front).is_empty());
}

#[test]
fn the_blade_stays_on_the_glass_and_parks_out_of_the_way() {
    let glass = cab(&[([-1.1, 2.1, -0.2, 2.9], 7.0)], 0.2);
    let arm = stand(&glass, EYES, End::Front)[0];
    let (parked, far) = (
        arm.blade(&glass, 0.0).expect("a blade"),
        arm.blade(&glass, 1.0).expect("a blade"),
    );
    assert!(parked.to.distance(far.to) > 0.4, "it sweeps");
    for step in 0..=10 {
        let blade = arm.blade(&glass, step as f32 / 10.0).expect("a blade");
        for end in [blade.from, blade.to] {
            assert!(
                (-1.11..=-0.19).contains(&end.x) && (2.09..=2.91).contains(&end.y),
                "{end}"
            );
            assert!(
                (end.z - (7.0 - (end.y - 2.1) * 0.2)).abs() < 0.01,
                "{end} is on the glass"
            );
        }
        assert_eq!(arm.boxes(&glass, step as f32 / 10.0).len(), 3 + PIECES);
    }
    let middle = (parked.from + parked.to) * 0.5;
    assert!(middle.distance(looks_at(6.9)) > 0.25, "{middle}");
}

#[test]
fn small_glass_and_none_have_no_wipers() {
    assert!(stand(&cab(&[([-0.8, 2.6, -0.6, 2.8], 7.0)], 0.0), EYES, End::Front).is_empty());
    assert!(stand(&GlassOfCab::default(), EYES, End::Front).is_empty());
}
