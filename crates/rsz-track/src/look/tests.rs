// SPDX-License-Identifier: MPL-2.0
//! What is worked out before anything is drawn. What is drawn is looked at in `tests/look.rs`.

mod models;

use std::f64::consts::PI;

use proptest::prelude::*;
use rsz_core::glam::{DVec3, dvec3};
use rsz_scenery::{Buckle, Path, Stretch, TrackKind, TrackLook, Uneven};

use super::knots;
use super::layout::End;
use super::rules::*;
use super::shape::RailShape;
use super::*;
use crate::tests::{Layout, at, line};

fn info(_: &str) -> TextureInfo {
    TextureInfo::default()
}

fn shown(track: &mut rsz_scenery::Track) -> &mut rsz_scenery::Track {
    let ballast = if track.kind == TrackKind::Switch {
        "rail"
    } else {
        "tpb-stone"
    };
    track.width = 1.435;
    track.joint_distance = 0.0;
    track.quality = 20;
    track.look = Some(TrackLook {
        texture: Some("rail".into()),
        texture_length: 4.0,
        side_texture: Some(ballast.into()),
        height: 0.5,
        width: 1.0,
        slope: 0.75,
    });
    track
}

/// Two tracks crossing in the middle, the second at an angle to the first, degrees.
fn crossing(angle: f64) -> Layout {
    let mut layout = Layout::default();
    let (sin, cos) = angle.to_radians().sin_cos();
    shown(layout.plain("one", at(0.0, -40.0), at(0.0, 40.0)));
    shown(layout.plain("other", at(-40.0 * sin, -40.0 * cos), at(40.0 * sin, 40.0 * cos)));
    layout
}

/// A switch 1:9 of 190 m in one curve, with tracks on its ends.
fn switch() -> Layout {
    let mut layout = Layout::default();
    let end = at(1.847, 27.138);
    let way = at(0.110_43, 0.993_88);
    let branch = Path {
        whole: Stretch {
            start: DVec3::ZERO,
            control1: at(0.0, 9.0),
            control2: -way * 9.0,
            end,
            ..Stretch::default()
        },
        pieces: Vec::new(),
    };
    shown(layout.track(
        "points",
        TrackKind::Switch,
        vec![line(at(0.0, 0.0), at(0.0, 27.138)), branch],
    ));
    shown(layout.plain("before", at(0.0, -20.0), at(0.0, 0.0)));
    shown(layout.plain("main", at(0.0, 27.138), at(0.0, 60.0)));
    shown(layout.plain("branch", end, end + way * 30.0));
    layout
}

fn look(layout: &Layout) -> Look {
    Look::new(&layout.build(), &layout.entries, &info, Options::default())
}

#[test]
fn four_crossings_two_of_them_obtuse() {
    let look = look(&crossing(9.0));
    let found = look.world.crossings(0, true);
    assert_eq!(found.len(), 4);
    let (acute, obtuse): (Vec<_>, Vec<_>) = found
        .iter()
        .copied()
        .partition(|c: &super::crossings::Crossing| c.facing < 0.0);
    assert_eq!((acute.len(), obtuse.len()), (2, 2));
    // the corners of the rhomb between two gauges
    let half = 4.5_f64.to_radians();
    for (list, away) in [
        (&acute, 0.7175 / half.sin() * half.cos()),
        (&obtuse, 0.7175 / half.cos() * half.sin()),
    ] {
        for crossing in list {
            assert!(
                ((crossing.at - 40.0).abs() - away).abs() < 1e-3,
                "{crossing:?} {away}"
            );
            assert!((crossing.angle - 2.0 * half).abs() < 1e-6 && crossing.aligned);
        }
    }
    // and the same from the other track
    let mirrored = look.world.crossings(1, false);
    assert!(found.iter().all(|c| {
        mirrored
            .iter()
            .any(|m| (m.at - c.other_at).abs() < 1e-6 && m.side == c.other_side)
    }));
}

/// A double slip 1:9 about (0, 40): four switches with the middle of it on plain tracks, and a track out of each end.
fn slip() -> Layout {
    let mut layout = Layout::default();
    let half = 0.055_33_f64;
    let way = |angle: f64| at(angle.sin(), angle.cos());
    let middle = at(0.0, 40.0);
    for (name, angle, side) in [
        ("a", half, -1.0),
        ("b", -half, 1.0),
        ("c", half + PI, -1.0),
        ("d", PI - half, 1.0),
    ] {
        let start = middle - way(angle) * 10.52;
        // the slip bulges to its side: its middle is 29 cm off that of the crossing
        let end = middle + at(side * 0.29, 0.0) * if name > "b" { -1.0 } else { 1.0 };
        let slip = Path {
            whole: Stretch {
                start,
                control1: way(angle) * 3.5,
                control2: -way(angle + side * half) * 3.5,
                end,
                ..Stretch::default()
            },
            pieces: Vec::new(),
        };
        let paths = vec![line(start, middle - way(angle)), slip];
        shown(layout.track(&format!("slip_{name}"), TrackKind::Switch, paths));
        if name < "c" {
            shown(layout.plain(
                &format!("{name}-middle"),
                middle - way(angle),
                middle + way(angle),
            ));
        }
        shown(layout.plain(&format!("{name}-out"), start, start - way(angle) * 30.0));
    }
    layout
}

#[test]
fn the_blades_of_a_slip_end_before_its_crossings() {
    let layout = slip();
    let network = layout.build();
    let look = look(&layout);
    let world = &look.world;
    let track = |name: &str| world.index[&network.find(name).expect("a track")];
    for name in ["a-out", "b-out", "c-out", "d-out"] {
        let found = world.crossings(track(name), false);
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        // the acute frog, 12.97 m from the middle
        assert!(
            (found[0].at - 2.45).abs() < 0.02 && found[0].facing < 0.0,
            "{found:?}"
        );
    }
    for name in ["a-middle", "b-middle"] {
        let found = world.crossings(track(name), false);
        assert!(found.iter().filter(|c| c.facing > 0.0).count() >= 2, "{found:?}");
    }
    for name in ["slip_a", "slip_b", "slip_c", "slip_d"] {
        let blades = [0, 1].map(|path| world.blade(track(name), path));
        assert!(
            blades.iter().all(|blade| blade.valid && blade.heel < 9.0),
            "{blades:?}"
        );
    }
}

#[test]
fn a_nose_begins_blunt_and_its_wing_ends_in_a_point() {
    let look = look(&crossing(9.0));
    let plan = look.world.plan(0);
    let head = look.world.shape(0).size.head;
    let mut noses = 0;
    for cut in plan.plans.iter().flatten().flatten().filter(|cut| !cut.obtuse) {
        noses += 1;
        for (part, end, step) in [(&cut.ending, cut.end, -1.0), (&cut.starting, cut.start, 1.0)] {
            let width = |at: f64| {
                head.min(knots::sample(&part.extents, at, head))
                    - knots::sample(&part.inner, at, 0.0).max(0.0)
            };
            if part.kind == End::Blunt {
                assert!((width(end) - 0.5 * NOSE_TIP).abs() < 0.002, "{}", width(end));
                assert!(width(end + step * 0.5) > 0.04, "{}", width(end + step * 0.5));
            } else {
                // bent out by the way of the flanges, along the other gauge line
                assert_eq!(part.kind, End::Point);
                assert!(knots::sample(&part.offsets, end, 0.0) > FLANGEWAY);
            }
        }
    }
    assert_eq!(noses, 2);
}

#[test]
fn the_frog_and_the_blades_of_a_switch() {
    let look = look(&switch());
    let world = &look.world;
    let points = world.index[&TrackId(0)];
    let frog = world.frog(points).expect("a frog");
    // where the branch is a gauge away from the main path
    assert!((frog.at[0] - 23.4).abs() < 0.8, "{frog:?}");
    assert!((frog.angle - 0.1107).abs() < 0.01);
    for path in 0..2 {
        let blade = world.blade(points, path);
        assert!(
            blade.valid && blade.tip > 0.0 && blade.tip < 1.5 && blade.heel > 6.0 && blade.heel < 16.0,
            "{blade:?}"
        );
        assert!(blade.opening >= BLADE_CLEARANCE - 1e-6);
        // thin and low at the tip, whole at the heel, moved over by all of the throw at the tip only
        assert!(blade.extents[0].y < 0.006 && blade.extents.windows(2).all(|pair| pair[1].y > pair[0].y));
        assert!(blade.drops[0].y > 0.01);
        assert_eq!(
            (blade.bends[0].y, blade.bends[blade.bends.len() - 1].y),
            (1.0, 0.0)
        );
    }
    // a check rail opposite the frog on each path, clear of the blades
    let checks = world.checks(points);
    for (path, sides) in checks.iter().enumerate() {
        let opposite = usize::from(frog.side[path] < 0.0);
        assert!(sides[1 - opposite].is_empty());
        let [check] = &sides[opposite][..] else {
            panic!("{sides:?}")
        };
        assert!(
            check.from < frog.at[path] - 1.0
                && check.to > frog.at[path]
                && check.from > world.blade(points, path).heel
        );
    }
}

#[test]
fn crossings_at_wide_angles_have_guard_rails() {
    for (angle, guards) in [(35.0, 1), (60.0, 1), (90.0, 1)] {
        let look = look(&crossing(angle));
        let plan = look.world.plan(0);
        for own in &plan.guards[0] {
            assert_eq!(own.len(), guards, "{angle} {own:?}");
            assert!(own[0].from < 40.0 && own[0].to > 40.0);
        }
        assert!(plan.checks.iter().flatten().all(Vec::is_empty));
    }
}

#[test]
fn a_marked_switch_only_is_cut_if_asked_so() {
    let mut layout = switch();
    let options = Options {
        crossings: Crossings::Marked,
        ..Options::default()
    };
    let frog = |layout: &Layout| {
        let look = Look::new(&layout.build(), &layout.entries, &info, options);
        look.world.frog(0).is_some()
    };
    assert!(!frog(&layout));
    if let Item::Track(track) = &mut layout.entries[0].item {
        track.switch.frogs = true;
    }
    assert!(frog(&layout));
}

#[test]
fn textures_and_wear_pass_over_at_a_joint() {
    let mut layout = Layout::default();
    let one = shown(layout.plain("one", at(0.0, 0.0), at(0.0, 50.0)));
    one.blend_trackbed = [Some(0.0), Some(10.0), None];
    let other = shown(layout.plain("other", at(0.0, 50.0), at(0.0, 100.0)));
    other.blend_trackbed = [Some(6.0), None, None];
    if let Some(look) = &mut other.look {
        look.side_texture = Some("tpd-old".into());
        look.texture = Some("rail_unused".into());
    }
    let look = look(&layout);
    let whole = Stretch0 { from: -1e9, to: 1e9 };
    let bed = |track: usize| {
        look.world
            .ballast(track, Level::Near, whole, DVec3::ZERO, &|_| None)
            .expect("ballast")
    };
    let (one, other) = (bed(0), bed(1));
    assert_eq!(one.neighbours, [None, Some("tpd-old".into()), None]);
    assert_eq!(other.neighbours[0], Some("tpb-stone".into()));
    // both have half of each at the joint, and nothing of the other past the length of the blend
    let weights = |bed: &Ballast, z: f32, end: usize| {
        let near = |i: &usize| (bed.mesh.vertices[*i].position.z - z).abs() < 0.01;
        let i = (0..bed.mesh.vertices.len()).find(near).expect("a corner there");
        passing_weights(bed.passing[i])[end]
    };
    assert!((weights(&one, 50.0, 1) - 0.5).abs() < 1e-3 && (weights(&other, 50.0, 0) - 0.5).abs() < 1e-3);
    assert_eq!((weights(&one, 0.0, 1), weights(&other, 100.0, 0)), (0.0, 0.0));
    // the rails: as bright on both sides of the joint, and as their own away from it
    let state = |track: usize, z: f64| look.world.wear(track, 0, z);
    assert!((state(0, 50.0).polish - state(1, 0.0).polish).abs() < 1e-6);
    assert!(state(0, 10.0).polish > state(1, 40.0).polish + 0.3);
}

#[test]
fn ballast_of_two_heights_and_widths_meets_at_the_joint() {
    let bed = |change: fn(&mut TrackLook), turned: bool, track: usize| {
        let mut layout = Layout::default();
        shown(layout.plain("one", at(0.0, 0.0), at(0.0, 50.0)));
        let (from, to) = if turned { (100.0, 50.0) } else { (50.0, 100.0) };
        change(
            (shown(layout.plain("other", at(0.0, from), at(0.0, to)))
                .look
                .as_mut())
            .expect("its look"),
        );
        let whole = Stretch0 { from: -1e9, to: 1e9 };
        (look(&layout).world)
            .ballast(track, Level::Near, whole, DVec3::ZERO, &|_| None)
            .expect("ballast")
            .mesh
    };
    let ring = |mesh: &Mesh, z: f32| -> Vec<_> {
        let mut ring: Vec<_> = (mesh.vertices.iter())
            .filter(|v| (v.position.z - z).abs() < 1e-4)
            .map(|v| v.position)
            .collect();
        ring.sort_by(|a, b| a.x.total_cmp(&b.x));
        ring
    };
    let other = |look: &mut TrackLook| (look.height, look.width) = (0.8, 1.4);
    for turned in [false, true] {
        let (one, two) = (bed(other, turned, 0), bed(other, turned, 1));
        let (one, two) = (ring(&one, 50.0), ring(&two, 50.0));
        assert_eq!((one.len(), two.len()), (5, 5));
        for (a, b) in one.iter().zip(&two) {
            assert!(a.distance(*b) < 1e-4, "{a} {b}");
        }
        // halfway: the shoulder 1.2 m out of the rail
        assert!((one[4].x - (0.7175 + 1.2 + 0.75)).abs() < 1e-4, "{}", one[4]);
    }
    // the foot goes 0.2 m aside and 0.15 m down: half of the step, climbed at 30 degrees
    let length = (0.2_f32.powi(2) + 0.15_f32.powi(2)).sqrt() * 3.0_f32.sqrt();
    let joined = bed(other, false, 0);
    assert_eq!(ring(&joined, 50.0 - length).len(), 5);
    // and nothing but that changes: the rest is as it was, and two alike have no ramp
    let alike = bed(|_| {}, false, 0);
    assert_eq!(joined.vertices.len(), alike.vertices.len() + 5);
    assert_eq!(ring(&joined, 0.0), ring(&alike, 0.0));
}

/// The places of the fishplates along `z`, those of the left and those of the right rail.
fn plates(layout: &Layout, options: Options) -> [Vec<f64>; 2] {
    let look = Look::new(&layout.build(), &layout.entries, &info, options);
    let mut found = [Vec::new(), Vec::new()];
    for index in 0..look.chunks().len() {
        let chunk = look.build(ChunkId(index as u32), Level::Near);
        for places in chunk
            .places
            .iter()
            .filter(|places| places.shape == Shape::Fishplates)
        {
            for at in &places.at {
                let at = chunk.origin + at.w_axis.truncate().as_dvec3();
                found[usize::from(at.x > 0.0)].push((at.z * 1e3).round() / 1e3);
            }
        }
    }
    found.iter_mut().for_each(|found| found.sort_by(f64::total_cmp));
    found
}

#[test]
fn rails_meet_by_the_run_of_tracks_they_lie_on() {
    let mut layout = Layout::default();
    shown(layout.plain("one", at(0.0, 0.0), at(0.0, 60.0))).joint_distance = 25.0;
    // the other way round
    shown(layout.plain("two", at(0.0, 120.0), at(0.0, 60.0))).joint_distance = 25.0;
    // none at the free end; the joints of the second track go on from those of the first
    let expected = vec![25.0, 50.0, 75.0, 100.0];
    assert_eq!(plates(&layout, Options::default()), [expected.clone(), expected]);
    for (distance, count) in [(5.5, 0), (6.0, 0), (60.0, 1), (999.0, 0), (-1.0, 0)] {
        let mut layout = Layout::default();
        shown(layout.plain("one", at(0.0, 0.0), at(0.0, 110.0))).joint_distance = distance;
        let found = plates(&layout, Options::default());
        assert_eq!(found.map(|found| found.len()), [count; 2], "{distance}");
    }
    // welded whatever the distance
    let mut layout = Layout::default();
    let track = shown(layout.plain("one", at(0.0, 0.0), at(0.0, 110.0)));
    (track.joint_distance, track.welded) = (25.0, Some(rsz_scenery::WeldedRail::default()));
    assert!(plates(&layout, Options::default()).iter().all(Vec::is_empty));
    // and none in rails which are cut for a crossing
    let mut layout = crossing(60.0);
    for entry in &mut layout.entries {
        if let rsz_scenery::Item::Track(track) = &mut entry.item {
            track.joint_distance = 25.0;
        }
    }
    assert!(plates(&layout, Options::default()).iter().all(Vec::is_empty));
}

#[test]
fn the_gap_between_two_rails_goes_by_the_heat() {
    let gap = |temperature: f64| {
        let mut layout = Layout::default();
        shown(layout.plain("one", at(0.0, 0.0), at(0.0, 60.0))).joint_distance = 25.0;
        let mut look = look(&layout);
        look.set_rail_temperature(temperature);
        let (mut before, mut after) = (f64::MIN, f64::MAX);
        for index in 0..look.chunks().len() {
            let chunk = look.build(ChunkId(index as u32), Level::Near);
            for vertex in chunk.batches.iter().flat_map(|(_, mesh)| &mesh.vertices) {
                let z = chunk.origin.z + f64::from(vertex.position.z);
                if (z - 24.98).abs() < 0.0199 {
                    before = before.max(z);
                } else if (z - 25.02).abs() < 0.0199 {
                    after = after.min(z);
                }
            }
        }
        1000.0 * (after - before)
    };
    assert!((gap(20.0) - 7.1875).abs() < 0.02, "{}", gap(20.0));
    assert!((gap(-30.0) - 20.0).abs() < 0.02, "{}", gap(-30.0));
}

#[test]
fn only_chunks_with_joints_are_laid_again_as_the_heat_changes() {
    let mut layout = Layout::default();
    shown(layout.plain("jointed", at(0.0, 0.0), at(0.0, 60.0))).joint_distance = 25.0;
    shown(layout.plain("whole", at(900.0, 0.0), at(900.0, 60.0)));
    let look = look(&layout);
    assert!(look.has_rail_joints());
    assert!((look.rail_temperature() - 20.0).abs() < 1e-9);
    // 25 m of rail open by 0.29 mm a kelvin
    assert!(look.opened_by(20.5).is_empty());
    let opened = look.opened_by(10.0);
    assert!(!opened.is_empty());
    for chunk in &opened {
        assert!(look.chunks()[chunk.0 as usize].centre.x < 400.0);
    }
    // beyond where they are shut, or as wide open as they get, nothing changes any more
    let mut cold = look;
    cold.set_rail_temperature(-40.0);
    assert!(cold.opened_by(-50.0).is_empty());

    let mut layout = Layout::default();
    shown(layout.plain("whole", at(0.0, 0.0), at(0.0, 60.0)));
    let look = self::look(&layout);
    assert!(!look.has_rail_joints() && look.opened_by(-20.0).is_empty());
}

use super::lay::Stretch as Stretch0;

#[test]
fn uneven_and_buckled_track_moves_with_what_is_on_it() {
    let mut layout = Layout::default();
    shown(layout.plain("one", at(0.0, 0.0), at(0.0, 80.0))).uneven = Some(Uneven {
        value: 18.0,
        ..Uneven::default()
    });
    let mut network = layout.build();
    let mut look = Look::new(&network, &layout.entries, &info, Options::default());
    let spread = |look: &Look| {
        let mut x = (0.0_f64, 0.0_f64);
        for index in 0..look.chunks().len() {
            let chunk = look.build(ChunkId(index as u32), Level::Middle);
            for place in chunk.places.iter().flat_map(|places| &places.at) {
                let at = chunk.origin.x + f64::from(place.w_axis.x);
                x = (x.0.min(at), x.1.max(at));
            }
        }
        x.1 - x.0
    };
    let before = spread(&look);
    assert!(before > 0.002 && before < 0.1, "{before}");
    let buckle = Buckle {
        amplitude: 400.0,
        ..crate::buckle::natural(false)
    };
    assert!(network.buckle(TrackId(0), &buckle, &mut Vec::new()));
    let changed = look.refresh(&network, &[TrackId(0)]);
    assert_eq!(changed.len(), look.chunks().len());
    assert!(spread(&look) > 0.3, "{}", spread(&look));
    assert!(look.refresh(&network, &[TrackId(77)]).is_empty());
}

#[test]
fn a_buffer_stop_stands_at_a_free_end_only() {
    let mut layout = Layout::default();
    let stops = [Some("friction;4;5".into()), Some("rigid".into())];
    shown(layout.plain("one", at(0.0, 0.0), at(0.0, 30.0))).buffer_stops = stops.clone();
    shown(layout.plain("two", at(0.0, 30.0), at(0.0, 60.0))).buffer_stops = [None, Some("no such".into())];
    let look = look(&layout);
    assert_eq!(look.stops.values().map(Vec::len).sum::<usize>(), 1);
    // a friction one stands as far before the end as it may slide
    let stop = &look.stops[&0][0];
    assert!((stop.origin.z - 5.0).abs() < 1e-6, "{stop:?}");
    let chunk = look.build(ChunkId(0), Level::Near);
    assert!(
        chunk
            .batches
            .iter()
            .any(|(surface, _)| *surface == Surface::Paint)
    );
}

fn place() -> impl Strategy<Value = DVec3> {
    (-40.0..40.0, -0.3..0.3, -40.0..40.0).prop_map(|(x, y, z): (f64, f64, f64)| dvec3(x, y, z))
}

fn some_track() -> impl Strategy<Value = (bool, bool, Vec<Path>)> {
    let path = (place(), place(), place(), place(), -8.0_f32..8.0).prop_map(
        |(start, control1, control2, end, roll)| Path {
            whole: Stretch {
                start,
                control1: control1 * 0.3,
                control2: control2 * 0.3,
                end,
                roll: [roll, 0.0],
                ..Stretch::default()
            },
            pieces: Vec::new(),
        },
    );
    (any::<bool>(), any::<bool>(), proptest::collection::vec(path, 2)).prop_map(
        |(switch, nose, mut paths)| {
            if switch {
                paths[1].whole.start = paths[0].whole.start;
            } else {
                paths.truncate(1);
            }
            (switch, nose, paths)
        },
    )
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, ..ProptestConfig::default() })]

    /// Tracks thrown together at random make sound meshes, however they lie.
    #[test]
    fn any_tangle_can_be_built(tracks in proptest::collection::vec(some_track(), 1..5)) {
        let mut layout = Layout::default();
        for (index, (switch, nose, paths)) in tracks.into_iter().enumerate() {
            let kind = if switch { TrackKind::Switch } else { TrackKind::Plain };
            let track = shown(layout.track(&format!("t{index}_a"), kind, paths));
            track.switch.movable_nose = nose;
        }
        let (network, _) = layout.build_with(crate::Settings::default());
        let look = Look::new(&network, &layout.entries, &info, Options::default());
        for level in Level::ALL {
            for index in 0..look.chunks().len() {
                let chunk = look.build(ChunkId(index as u32), level);
                let mut meshes: Vec<Mesh> = chunk.batches.iter().map(|(_, mesh)| mesh.clone()).collect();
                meshes.extend(chunk.ballast.iter().map(|bed| bed.mesh.clone()));
                meshes.extend(chunk.switches.iter().map(|id| look.moving(*id, &network.blades(*id), level, chunk.origin)));
                for mesh in &meshes {
                    prop_assert!(mesh.vertices.iter().all(|v| v.position.is_finite() && v.normal.is_finite() && v.uv.is_finite()));
                    prop_assert!(mesh.indices.iter().all(|i| (*i as usize) < mesh.vertices.len()));
                }
                prop_assert!(chunk.places.iter().flat_map(|places| &places.at).all(|at| at.is_finite()));
            }
        }
    }

    /// Nor do numbers which are none break it.
    #[test]
    fn broken_numbers_are_left_out(numbers in proptest::array::uniform12(any::<f64>()), width: f32) {
        let mut layout = Layout::default();
        let p = |i: usize| DVec3::new(numbers[i], numbers[i + 1], numbers[i + 2]);
        let whole = Stretch { start: p(0), control1: p(3), control2: p(6), end: p(9), ..Stretch::default() };
        shown(layout.track("broken", TrackKind::Plain, vec![Path { whole, pieces: Vec::new() }])).width = width;
        let (network, _) = layout.build_with(crate::Settings::default());
        let look = Look::new(&network, &layout.entries, &info, Options::default());
        for index in 0..look.chunks().len().min(3) {
            look.build(ChunkId(index as u32), Level::Far);
        }
    }
}

#[test]
fn the_ballast_between_the_beams_is_not_let_sink_into_the_ground() {
    let mut layout = Layout::default();
    shown(layout.plain("a", at(0.0, 0.0), at(0.0, 60.0)));
    let network = layout.build();
    let look = Look::new(&network, &layout.entries, &info, Options::default());
    let top = |ground: Option<f64>| {
        let built = look.build_on(ChunkId(0), Level::Near, &|_| ground);
        let bed = &built.ballast[0];
        assert!(bed.beams);
        let heights = bed.mesh.vertices.iter();
        heights
            .map(|vertex| f64::from(vertex.position.y) + built.origin.y)
            .fold(f64::MIN, f64::max)
    };
    let free = top(None);
    assert!(
        (top(Some(free - 0.5)) - free).abs() < 1e-6,
        "a ground far under it does nothing"
    );
    let over = top(Some(free + 0.01));
    assert!(over > free + 0.02 && over < free + 0.05, "{free} {over}");
    // from afar it lies as sceneries reckon with, higher than between beams
    let far = look.build(ChunkId(0), Level::Far);
    let highest = far.ballast[0]
        .mesh
        .vertices
        .iter()
        .map(|vertex| vertex.position.y);
    assert!(f64::from(highest.fold(f32::MIN, f32::max)) + far.origin.y > free + 0.03);
}

#[test]
fn a_hidden_track_is_left_out_and_the_one_beside_it_stays() {
    let mut layout = Layout::default();
    shown(layout.plain("one", at(0.0, 0.0), at(0.0, 20.0)));
    shown(layout.plain("other", at(10.0, 0.0), at(10.0, 20.0)));
    // the corners of the rails and the places of what holds them, left and right of the middle
    let count = |look: &Look| {
        let mut count = [0; 2];
        for index in 0..look.chunks().len() {
            let chunk = look.build(ChunkId(index as u32), Level::Near);
            let corners = chunk.batches.iter().flat_map(|(_, mesh)| &mesh.vertices);
            let places = chunk.places.iter().flat_map(|places| &places.at);
            let along = corners.map(|corner| f64::from(corner.position.x));
            let along = along.chain(places.map(|place| f64::from(place.w_axis.x)));
            for x in along {
                count[usize::from(chunk.origin.x + x > 5.0)] += 1;
            }
        }
        count
    };
    let mut look = look(&layout);
    let before = count(&look);
    assert!(before[0] > 100 && before[1] > 100, "{before:?}");
    let other = layout.build().find("other").expect("a track");
    look.leave_out(|track| track == other);
    assert_eq!(count(&look), [before[0], 0]);
}
