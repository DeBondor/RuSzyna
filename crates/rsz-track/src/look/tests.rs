// SPDX-License-Identifier: MPL-2.0
//! What is worked out before anything is drawn. What is drawn is looked at in `tests/look.rs`.

use proptest::prelude::*;
use rsz_core::glam::{DVec3, dvec3};
use rsz_scenery::{Buckle, Path, Stretch, TrackKind, TrackLook, Uneven};

use super::knots;
use super::layout::End;
use super::rules::*;
use super::*;
use crate::tests::{Layout, at, line};

fn info(_: &str) -> TextureInfo {
    TextureInfo::default()
}

fn shown(track: &mut rsz_scenery::Track) -> &mut rsz_scenery::Track {
    let ballast = if track.kind == TrackKind::Switch { "rail" } else { "tpb-stone" };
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
    shown(layout.track("points", TrackKind::Switch, vec![line(at(0.0, 0.0), at(0.0, 27.138)), branch]));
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
    let (acute, obtuse): (Vec<_>, Vec<_>) = found.iter().copied().partition(|c: &super::crossings::Crossing| c.facing < 0.0);
    assert_eq!((acute.len(), obtuse.len()), (2, 2));
    // the corners of the rhomb between two gauges
    let half = 4.5_f64.to_radians();
    for (list, away) in [(&acute, 0.7175 / half.sin() * half.cos()), (&obtuse, 0.7175 / half.cos() * half.sin())] {
        for crossing in list {
            assert!(((crossing.at - 40.0).abs() - away).abs() < 1e-3, "{crossing:?} {away}");
            assert!((crossing.angle - 2.0 * half).abs() < 1e-6 && crossing.aligned);
        }
    }
    // and the same from the other track
    let mirrored = look.world.crossings(1, false);
    assert!(found.iter().all(|c| mirrored.iter().any(|m| (m.at - c.other_at).abs() < 1e-6 && m.side == c.other_side)));
}

#[test]
fn a_nose_begins_blunt_and_its_wing_ends_in_a_point() {
    let look = look(&crossing(9.0));
    let plan = look.world.plan(0);
    let head = look.world.shape(0).size.head;
    let mut noses = 0;
    for cut in plan.plans.iter().flatten().flatten().filter(|cut| !cut.obtuse) {
        noses += 1;
        assert!(cut.start > cut.end, "the rail is open for the flanges: {cut:?}");
        for (part, end, step) in [(&cut.ending, cut.end, -1.0), (&cut.starting, cut.start, 1.0)] {
            let width = |at: f64| {
                head.min(knots::sample(&part.extents, at, head)) - knots::sample(&part.inner, at, 0.0).max(0.0)
            };
            if part.kind == End::Blunt {
                assert!((width(end) - 0.5 * NOSE_TIP).abs() < 0.002, "{}", width(end));
                assert!(width(end + step * 0.5) > 0.06);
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
        assert!(blade.valid && blade.tip > 0.0 && blade.tip < 1.5 && blade.heel > 6.0 && blade.heel < 16.0, "{blade:?}");
        assert!(blade.opening >= BLADE_CLEARANCE - 1e-6);
        // thin and low at the tip, whole at the heel, moved over by all of the throw at the tip only
        assert!(blade.extents[0].y < 0.006 && blade.extents.windows(2).all(|pair| pair[1].y > pair[0].y));
        assert!(blade.drops[0].y > 0.01);
        assert_eq!((blade.bends[0].y, blade.bends[blade.bends.len() - 1].y), (1.0, 0.0));
    }
    // a check rail opposite the frog on each path, clear of the blades
    let checks = world.checks(points);
    for (path, sides) in checks.iter().enumerate() {
        let opposite = usize::from(frog.side[path] < 0.0);
        assert!(sides[1 - opposite].is_empty());
        let [check] = &sides[opposite][..] else { panic!("{sides:?}") };
        assert!(check.from < frog.at[path] - 1.0 && check.to > frog.at[path] && check.from > world.blade(points, path).heel);
    }
}

#[test]
fn crossings_at_wide_angles_have_guard_rails() {
    for (angle, guards) in [(35.0, 1), (60.0, 1), (90.0, 1)] {
        let look = look(&crossing(angle));
        let plan = look.world.plan(0);
        for side in 0..2 {
            let own = &plan.guards[0][side];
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
    let bed = |track: usize| look.world.ballast(track, Level::Near, whole, DVec3::ZERO).expect("ballast");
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
        amplitude: 0.4,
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
    assert!(chunk.batches.iter().any(|(surface, _)| *surface == Surface::Paint));
}

fn place() -> impl Strategy<Value = DVec3> {
    (-40.0..40.0, -0.3..0.3, -40.0..40.0).prop_map(|(x, y, z): (f64, f64, f64)| dvec3(x, y, z))
}

fn some_track() -> impl Strategy<Value = (bool, bool, Vec<Path>)> {
    let path = (place(), place(), place(), place(), -8.0_f32..8.0).prop_map(|(start, control1, control2, end, roll)| Path {
        whole: Stretch {
            start,
            control1: control1 * 0.3,
            control2: control2 * 0.3,
            end,
            roll: [roll, 0.0],
            ..Stretch::default()
        },
        pieces: Vec::new(),
    });
    (any::<bool>(), any::<bool>(), proptest::collection::vec(path, 2)).prop_map(|(switch, nose, mut paths)| {
        if switch {
            paths[1].whole.start = paths[0].whole.start;
        } else {
            paths.truncate(1);
        }
        (switch, nose, paths)
    })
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
