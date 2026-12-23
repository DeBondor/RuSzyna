// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RailLayout.h
//! What the rails of a track are laid by: where they are cut, what of their heads is left there, and what lies beside them.

use rsz_core::glam::{DVec2, dvec2};

use super::carve::CarveRail;
use super::knots::{self, Line};
use super::rules::{GUARD_FLARE, WING_FORGED, WING_LOW};

/// A value for each rail of a track: by the path, then the left and the right one.
pub(super) type Sides<T> = [[T; 2]; 2];

/// A check rail beside a rail.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct CheckRail {
    pub from: f64,
    pub to: f64,
    /// How far its ends are bent away from the running rail.
    pub flares: [f64; 2],
    /// How far its ends lean along.
    pub bends: [f64; 2],
}

impl CheckRail {
    /// How long the bent ends are.
    pub fn flare(&self) -> f64 {
        GUARD_FLARE.min(0.4 * (self.to - self.from))
    }
}

pub(super) type CheckSet = Sides<Vec<CheckRail>>;

/// How the end of a part of a rail planed by the rails around it is made.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum End {
    #[default]
    Square,
    /// Where the head is planed down to nothing: a wing rail.
    Point,
    /// Where it is wide enough for the wheels which run at it: a leg of the nose.
    Blunt,
    /// Where it is put, as it gets wider: a leg of a movable nose.
    Sharp,
    /// Against the end of the other rail: an obtuse crossing.
    Mitre,
}

/// One of the two parts of a rail at a cut.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct CutPart {
    /// How far out the rail is laid.
    pub offsets: Line,
    /// How far out from the gauge face its profile reaches, and from how far in.
    pub extents: Line,
    pub inner: Line,
    /// How far out from the gauge face the wheels roll on the head.
    pub rolled: Line,
    /// From how far out the wheels of a rail beside roll on it, and how bright those keep it.
    pub worn: Line,
    pub worn_by: f64,
    /// Of a mitred end: where it crosses the gauge line, and how far along it goes for each metre out.
    pub miter: DVec2,
    pub bend: f64,
    pub cap: bool,
    pub kind: End,
    /// From where on a part planed down to its point can end.
    pub anchor: f64,
    /// How far past its end a wing rail can go on to be planed down to its point.
    pub runon: f64,
    /// The offsets it is carved with, where they aren't those it is laid with: a leg of a movable nose.
    pub carve: Line,
    /// How far the leg of a movable nose is pushed over when the other path is set.
    pub pushed: Line,
}

impl Default for CutPart {
    fn default() -> Self {
        Self {
            offsets: Line::new(),
            extents: Line::new(),
            inner: Line::new(),
            rolled: Line::new(),
            worn: Line::new(),
            worn_by: 0.0,
            miter: DVec2::ZERO,
            bend: 0.0,
            cap: true,
            kind: End::Square,
            anchor: 0.0,
            runon: 0.0,
            carve: Line::new(),
            pushed: Line::new(),
        }
    }
}

/// A rail broken where another one crosses it: the part coming from below ends at `end`, the part going on starts at `start`.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Cut {
    pub at: f64,
    pub end: f64,
    pub start: f64,
    pub ending: CutPart,
    pub starting: CutPart,
    /// The lines of the parts are left to carving.
    pub carved: bool,
    /// The part going on moves with the switch: a leg of a movable nose.
    pub throwable: bool,
    /// Where the rails cross, in plan.
    pub mark: DVec2,
    pub obtuse: bool,
}

pub(super) fn sort_cuts(cuts: &mut [Cut]) {
    cuts.sort_by(|a, b| a.at.total_cmp(&b.at));
}

/// What the wheels of a rail crossing this one polish on it.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Tread {
    pub from: f64,
    pub to: f64,
    /// How bright.
    pub polish: f64,
    /// Above zero: only on a part which ends within it; below: on one which starts there.
    pub anchor: i8,
    /// The edge of the band the wheels roll on and the gauge line of the other rail, out from the gauge line of this one. None: all
    /// of the head.
    pub edge: Line,
    pub gauge: Line,
    pub fade: f64,
}

/// A guard rail of a crossing at a wide angle: the profile of the rail laid across the flangeway.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Guard {
    pub from: f64,
    pub to: f64,
    pub cuts: Vec<Cut>,
    pub flares: [bool; 2],
    pub miters: [DVec2; 2],
    /// Its blocks lie over those of the other track.
    pub through: bool,
    pub treads: Vec<Tread>,
    pub castings: Line,
}

/// A block between two rails.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fill {
    pub from: f64,
    pub to: f64,
    /// Out from the gauge face.
    pub inner: f64,
    pub outer: f64,
    /// So that two in one place don't flicker.
    pub lift: f64,
}

/// How the rails of a track are laid.
#[derive(Clone, Debug, Default)]
pub(super) struct Layout {
    pub plans: Sides<Vec<Cut>>,
    pub fills: Sides<Vec<Fill>>,
    pub treads: Sides<Vec<Tread>>,
    pub guards: Sides<Vec<Guard>>,
    /// Where the wing rails of other rails running along each rail end, and which way they run there.
    pub wing_ends: Sides<Line>,
    pub checks: CheckSet,
}

/// The layout before carving, with the rails as they are carved.
#[derive(Debug)]
pub(super) struct Design {
    pub layout: Layout,
    pub rails: Vec<CarveRail>,
}

/// How far out a part between two cuts is laid. Where both are carved, each has all of it.
pub(super) fn part_offsets(before: Option<&Cut>, after: Option<&Cut>) -> Line {
    let mut line = before.map(|cut| cut.starting.offsets.clone()).unwrap_or_default();
    if let Some(after) = after.filter(|after| !(after.carved && before.is_some_and(|cut| cut.carved))) {
        line.extend(&after.ending.offsets);
    }
    knots::sort(&mut line);
    line
}

/// How far the foot of a part is raised, as a share of the slide plates: a wing rail about the throat, but not along `stock`, where the
/// rail is the stock rail of a blade; and what goes on from a blade, down from its heel.
pub(super) fn part_rises(before: Option<&Cut>, after: Option<&Cut>, stock: Option<DVec2>, heel: f64) -> Line {
    let going = before.filter(|cut| cut.starting.kind == End::Point);
    let coming = after.filter(|cut| cut.ending.kind == End::Point);
    let low_to = going.map(|cut| cut.starting.anchor + WING_LOW);
    let low_from = coming.map(|cut| cut.ending.anchor - WING_LOW);
    let share = |x: f64| x.clamp(0.0, 1.0);
    let at = |distance: f64| {
        let low = match (low_to, low_from) {
            (Some(to), Some(from)) if to + 2.0 * WING_FORGED >= from => 1.0,
            _ => low_to
                .map_or(0.0, |to| share((to + WING_FORGED - distance) / WING_FORGED))
                .max(low_from.map_or(0.0, |from| share((distance - from + WING_FORGED) / WING_FORGED))),
        };
        let whole = stock.map_or(1.0, |stock| {
            share((stock.x - distance).max(distance - stock.y) / WING_FORGED)
        });
        let behind = if heel > 0.0 && distance >= heel {
            share((heel + WING_FORGED - distance) / WING_FORGED)
        } else {
            0.0
        };
        low.min(whole).max(behind)
    };
    let mut places = Vec::new();
    places.extend(low_to.into_iter().flat_map(|to| [to, to + WING_FORGED]));
    places.extend(low_from.into_iter().flat_map(|from| [from - WING_FORGED, from]));
    if let Some(stock) = stock.filter(|_| !places.is_empty()) {
        places.extend([stock.x - WING_FORGED, stock.x, stock.y, stock.y + WING_FORGED]);
    }
    if heel > 0.0 {
        places.extend([heel - 1e-3, heel, heel + WING_FORGED]);
    }
    places.sort_by(f64::total_cmp);
    places.dedup_by(|next, last| *next - *last <= 1e-6);
    places
        .into_iter()
        .map(|distance| dvec2(distance, at(distance)))
        .collect()
}
