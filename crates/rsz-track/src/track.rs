// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp, world/switchspeed.h, world/switchside.cpp
//! A track as it is made of what the scenery says of it. Nothing here changes while the simulation runs, but for the path
//! of a turntable and of a track the heat has bent.

use std::collections::HashSet;
use std::f64::consts::PI;

use rsz_core::glam::DVec3;
use rsz_core::{EventId, InstanceId, MemCellId, math};
use rsz_scenery::{Buckle, Name, Path, Stretch, Surroundings, SwitchOptions, TrackKind, TrackLook, Uneven};
use rsz_scenery::{Sleepers, Way, WeldedRail};
use rsz_text::Location;
use serde::{Deserialize, Serialize};

use crate::buckle::Lobes;
use crate::num::{clamp, cos32, sin32};
use crate::parted::Kept;
use crate::section::SectionId;
use crate::segment::{Division, Fault, Segment, Shape};
use crate::settings::Settings;
use crate::state::Turn;
use crate::uneven::{Amounts, DIP_SHARE};

/// The top of a rail over the line of the scenery, metres.
const RAIL_HEIGHT: f64 = 0.18;
/// Paths whose controls are nearer than that to the thirds are straight, metres.
const STRAIGHT_WITHIN: f64 = 0.02;
/// Between the joints of a switch which has none of its own in the picture \[m\].
const PLAIN_SWITCH_JOINTS: f32 = 10.0;

/// The speed limits of a switch, km/h, as the scenery gives them.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpeedEntries {
    /// Of both paths; below -1 only of the branch. -1: none.
    pub velocity: f32,
    /// Of the main path, over what `velocity` says of it. -1: none.
    pub straight: f32,
}

impl Default for SpeedEntries {
    fn default() -> Self {
        Self {
            velocity: -1.0,
            straight: -1.0,
        }
    }
}

impl SpeedEntries {
    /// The limit of a path as the switch is thrown to it. -1: none.
    pub fn path_limit(&self, path: u8) -> f32 {
        if path == 0 && self.straight != -1.0 {
            self.straight
        } else if self.velocity <= -2.0 {
            if path == 0 { -1.0 } else { -self.velocity }
        } else {
            self.velocity
        }
    }

    /// The limit an event can't raise on a path. -1: none.
    pub fn event_cap(&self, path: u8) -> f32 {
        if path == 0 && self.straight != -1.0 {
            self.straight
        } else if self.velocity == -1.0 {
            -1.0
        } else if self.velocity > 0.0 {
            self.velocity
        } else if path == 0 {
            -1.0
        } else {
            -self.velocity
        }
    }

    pub(crate) fn any(&self) -> bool {
        self.velocity != -1.0 || self.straight != -1.0
    }
}

/// The events a track sets off, each list in its order: of a vehicle standing on it, one leaving towards the start, and one
/// leaving towards the end.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Events {
    /// Only by a vehicle with a driver.
    pub driven: [Vec<EventId>; 3],
    /// By any vehicle.
    pub any: [Vec<EventId>; 3],
    /// Those of the ends which a vehicle standing on the track sets off as well, only with a driver.
    pub standing_driven: Vec<EventId>,
    /// The same of any vehicle.
    pub standing_any: Vec<EventId>,
}

impl Events {
    /// Whether there are any.
    pub fn is_empty(&self) -> bool {
        self.driven.iter().chain(&self.any).all(Vec::is_empty)
    }
}

/// What only a turntable or a traverser has.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Table {
    /// The model which carries it. None: it doesn't turn, and derails.
    pub model: Option<InstanceId>,
    /// Set off when the track is joined after a turn.
    pub joined: Option<EventId>,
    /// Set off by the model when it has turned.
    pub done: Option<EventId>,
}

/// A track, a switch, a crossing of roads, a turntable, a road or a river.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Track {
    /// Its name, in lower case.
    pub name: Option<Name>,
    /// Where the scenery describes it.
    #[serde(with = "located")]
    pub at: Option<Location>,
    /// What runs on it.
    pub way: Way,
    /// Its shape.
    pub kind: TrackKind,
    /// The distance between the rails or the width of the road, metres.
    pub width: f32,
    /// The coefficient of friction, before the memory cell.
    pub friction: f32,
    /// The memory cell whose first value multiplies the friction and whose second one is added to it.
    pub friction_cell: Option<MemCellId>,
    /// Metres between the joints of the rails, 0 for welded ones.
    pub joint_distance: f32,
    /// The state of the track as the author numbers it.
    pub quality: i32,
    /// What it runs through.
    pub surroundings: Surroundings,
    /// 0: no current to take here. Above 0: pantographs down, and this speed at most. Below 0: nothing special.
    pub overhead: f32,
    /// How it is drawn; nothing for one which can't be seen.
    pub look: Option<TrackLook>,
    /// The profile of the rails.
    pub rail_profile: Option<Name>,
    /// The models of sleepers put along it.
    pub sleepers: Option<Sleepers>,
    /// What only a switch has.
    pub switch: SwitchOptions,
    /// The limits of a switch, a crossing or a turntable.
    pub speeds: SpeedEntries,
    /// What only a turntable has.
    pub table: Option<Table>,
    /// The paths as they are now: one, two of a switch (the main one first), three or six of a crossing.
    pub paths: Vec<Segment>,
    /// The radius the scenery gives the paths, metres. 0: not given.
    pub radii: [f64; 2],
    /// The middle of the track.
    pub middle: DVec3,
    /// The length of the first path as the scenery gives it, metres.
    pub length: f64,
    /// A switch whose branch turns to the right.
    pub turns_right: bool,
    /// The events it sets off.
    pub events: Events,
    /// Of a switch: set off when it is run through to the main path, and to the branch.
    pub forced: [Option<EventId>; 2],
    /// The insulated sections it belongs to.
    pub sections: Vec<SectionId>,
    /// Vehicles which come here leave the simulation.
    pub portal: bool,
    /// Made while the simulation runs, for a vehicle which ran off the end of a track.
    pub made: bool,
    /// A path of a road or a junction of newer sceneries: gone along one way, from its start to its end, and a vehicle keeps to its
    /// middle.
    pub lane: bool,
    /// How readily the drivers take each way over a crossing: to the left, to the right, straight on. All 0: as readily as any other.
    pub route_weights: [f32; 3],
    /// Of a lane beside a bay for the buses: its second way leads into the bay, and only the buses take it.
    pub bus_fork: bool,
    /// It is drawn with another profile at its end: that of the next track.
    pub widens: bool,
    /// The state of the welded rail.
    pub welded: WeldedRail,
    /// The scenery says so (`cwr`), and it has no joints whatever its distance between them.
    pub(crate) is_welded: bool,
    pub(crate) uneven: Option<Uneven>,
    /// The paths as the scenery gives them.
    pub(crate) design: Vec<Path>,
    /// How far the ballast is raised with the track on a cant, metres.
    pub(crate) raised: f32,
    /// The velocity and the damage at the start.
    pub(crate) velocity: f64,
    pub(crate) damage: i32,
}

/// The place in a file as plain values.
mod located {
    use rsz_text::Location;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub(super) fn serialize<S: Serializer>(at: &Option<Location>, to: S) -> Result<S::Ok, S::Error> {
        at.as_ref().map(|at| (&*at.file, at.line)).serialize(to)
    }

    pub(super) fn deserialize<'de, D: Deserializer<'de>>(from: D) -> Result<Option<Location>, D::Error> {
        let at = Option::<(String, u32)>::deserialize(from)?;
        Ok(at.map(|(file, line)| Location::new(file, line)))
    }
}

impl Kept for Track {
    /// The names of files and of textures are the same ones over and over.
    fn share(things: &mut [Self]) {
        let mut known: HashSet<Name> = HashSet::new();
        let mut share = |name: &mut Name| match known.get(name) {
            Some(same) => *name = same.clone(),
            None => {
                known.insert(name.clone());
            }
        };
        for track in things {
            let look = track.look.iter_mut();
            let of_look = look.flat_map(|look| [&mut look.texture, &mut look.side_texture]);
            let others = [&mut track.switch.trackbed, &mut track.rail_profile];
            of_look.chain(others).flatten().for_each(&mut share);
            if let Some(at) = &mut track.at {
                share(&mut at.file);
            }
            if let Some(sleepers) = &mut track.sleepers {
                share(&mut sleepers.model);
                sleepers.skin.iter_mut().for_each(&mut share);
            }
        }
    }
}

impl Track {
    /// A track of what the scenery says. The names are bound later.
    pub(crate) fn new(
        source: &rsz_scenery::Track,
        at: Option<Location>,
        settings: &Settings,
        fault: &mut dyn FnMut(Fault),
    ) -> Self {
        let plain = source.kind == TrackKind::Plain;
        let velocity = source.velocity.unwrap_or(-1.0);
        let given = if !plain && velocity.abs() >= 1.0 {
            // so that a zero doesn't limit it for good
            velocity as f32
        } else {
            -1.0
        };
        let speeds = SpeedEntries {
            velocity: given,
            straight: source.switch.straight_velocity.unwrap_or(-1.0),
        };
        let mut track = Self {
            name: source.node.name.clone(),
            at,
            way: source.way,
            kind: source.kind,
            width: source.width,
            friction: source.friction,
            friction_cell: None,
            // with the joints of the rails in place a switch clatters by its entry, otherwise by what it always had
            joint_distance: if source.kind == TrackKind::Switch && !settings.rail_joints {
                PLAIN_SWITCH_JOINTS
            } else {
                source.joint_distance
            },
            quality: source.quality,
            surroundings: source.surroundings,
            overhead: source.overhead.map_or(-1.0, |overhead| overhead as f32),
            look: source.look.clone(),
            rail_profile: source.rail_profile.clone(),
            sleepers: source.sleepers.clone(),
            switch: source.switch.clone(),
            speeds,
            table: None,
            paths: Vec::new(),
            radii: [0, 1]
                .map(|path| (source.paths.get(path)).map_or(0.0, |path| f64::from(path.whole.radius).abs())),
            middle: DVec3::ZERO,
            length: 0.0,
            turns_right: false,
            events: Events::default(),
            forced: [None; 2],
            sections: Vec::new(),
            portal: false,
            made: false,
            lane: false,
            route_weights: [0.0; 3],
            bus_fork: false,
            widens: false,
            welded: source.welded.unwrap_or_default(),
            is_welded: source.welded.is_some(),
            uneven: source.uneven,
            design: source.paths.clone(),
            raised: 0.0,
            // the original sets a switch straight whenever it looks for its neighbours, and the limit of the path with it
            velocity: if source.kind == TrackKind::Switch {
                f64::from(speeds.path_limit(0))
            } else {
                velocity
            },
            damage: source.damage,
        };
        track.lay(settings, false, fault);
        let path = &track.paths[0];
        (track.middle, track.length) = ((path.end(0) + path.point(0.5) + path.end(1)) / 3.0, path.length());
        track.turns_right = match &track.paths[..] {
            [main, branch, ..] if track.kind == TrackKind::Switch => {
                turns_right(main.end(1) - main.end(0), branch.end(1) - branch.end(0))
            }
            _ => false,
        };
        track
    }

    /// A track on its own with one path, for a vehicle which ran off the end of another one.
    pub(crate) fn beyond(way: Way, path: Segment, name: Option<Name>) -> Self {
        let rail = way == Way::Rail;
        Self {
            name,
            at: None,
            way,
            kind: TrackKind::Plain,
            width: 1.435,
            friction: 0.15,
            friction_cell: None,
            joint_distance: -1.0,
            quality: 20,
            surroundings: Surroundings::Flat,
            overhead: -1.0,
            look: None,
            rail_profile: None,
            sleepers: None,
            switch: SwitchOptions::default(),
            speeds: SpeedEntries::default(),
            table: None,
            middle: 0.5 * (path.end(0) + path.end(1)),
            length: path.length(),
            paths: vec![path],
            radii: [if rail { 0.0 } else { 20.0 }, 0.0],
            turns_right: false,
            events: Events::default(),
            forced: [None; 2],
            sections: Vec::new(),
            portal: false,
            made: true,
            lane: false,
            route_weights: [0.0; 3],
            bus_fork: false,
            widens: false,
            welded: WeldedRail::default(),
            is_welded: false,
            uneven: None,
            design: Vec::new(),
            raised: 0.0,
            velocity: if rail { 0.0 } else { 20.0 },
            damage: if rail { 128 } else { 0 },
        }
    }

    /// Makes the paths of the design.
    pub(crate) fn lay(&mut self, settings: &Settings, buckled: bool, fault: &mut dyn FnMut(Fault)) {
        let division = Division {
            switch: self.kind == TrackKind::Switch,
            uneven: self.is_uneven(),
            buckled,
            raise_cant: settings.raise_cant,
            fidelity: settings.fidelity,
        };
        let raise = if self.way == Way::Rail { RAIL_HEIGHT } else { 0.0 };
        let fidelity = settings.fidelity;
        let mut paths = Vec::with_capacity(2);
        let mut raised = 0.0;
        let mut make = |shape: &Shape, fault: &mut dyn FnMut(Fault)| {
            let path = Segment::new(shape, &division, fault);
            raised += path.raised();
            path
        };
        let none = Path::default();
        let (first, second) = (
            self.design.first().unwrap_or(&none),
            self.design.get(1).unwrap_or(&none),
        );
        match self.kind {
            TrackKind::Plain => paths.push(make(&shape_of(&first.whole, raise, fidelity, true), fault)),
            TrackKind::Table => {
                paths.push(make(&shape_of(&first.whole, raise, fidelity, true), fault));
                // the original makes the path of a turntable twice, and raises its ballast twice
                raised += raised;
            }
            TrackKind::Switch => {
                for path in [first, second] {
                    let whole = make(&shape_of(&path.whole, raise, fidelity, true), fault);
                    let mut piece = |piece: &Stretch| {
                        Segment::new(&piece_shape(piece, raise, fidelity), &division, fault)
                    };
                    let chained = joins(path)
                        .then(|| Segment::chain(path.pieces.iter().map(&mut piece).collect()))
                        .flatten();
                    paths.push(chained.unwrap_or(whole));
                }
            }
            TrackKind::Cross => {
                let mut one = shape_of(&first.whole, raise, fidelity, false);
                let mut two = shape_of(&second.whole, raise, fidelity, false);
                let step = two.step;
                paths.push(make(&one, fault));
                // the other way round, for the edges of the surface. The original doesn't turn a straight one round, though
                // the numbers of the ends count on it, and its vehicles jump from road to road there
                paths.push(make(&reversed(&two), fault));
                one.step = step;
                two.step = step;
                // from point 2 to 4
                paths.push(make(&between(&one, 1, &two, 1), fault));
                if (two.start - one.start).length_squared() >= 0.01 {
                    // four roads: 4 to 1, 1 to 3 and 3 to 2
                    paths.push(make(&between(&two, 1, &one, 0), fault));
                    paths.push(make(&between(&one, 0, &two, 0), fault));
                    paths.push(make(&between(&two, 0, &one, 1), fault));
                }
            }
        }
        self.paths = paths;
        self.raised = raised;
    }

    /// Makes the path of a turntable as it stands: a straight, level across.
    pub(crate) fn turn(&mut self, turn: &Turn) {
        let half = 0.5 * self.length;
        let angle = turn.angle * 0.017_453_292;
        let ahead = DVec3::new(
            -half * f64::from(sin32(angle)),
            0.0,
            -half * f64::from(cos32(angle)),
        );
        let middle = self.middle + turn.shift;
        let shape = Shape {
            start: middle + ahead,
            end: middle - ahead,
            step: 10.0,
            ..Shape::default()
        };
        self.paths = vec![Segment::new(&shape, &Division::default(), &mut |_| ())];
    }

    /// Whether the pieces given for a path of a switch can't be used, as they don't join its ends or one another.
    pub(crate) fn unjoined_pieces(&self) -> Option<usize> {
        (self.kind == TrackKind::Switch)
            .then(|| (self.design.iter()).position(|path| !path.pieces.is_empty() && !joins(path)))
            .flatten()
    }

    /// The path a vehicle goes along: of a switch 0 or 1, of a crossing 0 to 5, of any other track 0.
    pub fn path(&self, path: u8) -> &Segment {
        self.paths.get(usize::from(path)).unwrap_or(&self.paths[0])
    }

    /// Where a place on a way of a [`Track::bus_fork`] is the way the traffic goes: from the start of the fork, the length of that way, both
    /// in metres, and whether its path is laid against the traffic (`PlaceOnFork`).
    pub fn on_fork(&self, path: u8, distance: f64) -> (f64, f64, bool) {
        let way = self.path(path);
        let (start, length) = (self.path(0).end(0), way.length());
        let against = way.end(0).distance(start) > way.end(1).distance(start);
        (
            if against { length - distance } else { distance },
            length,
            against,
        )
    }

    /// How many roads meet at a crossing: 4, or 3.
    pub fn roads(&self) -> usize {
        if self.paths.len() > 3 { 4 } else { 3 }
    }

    /// The height of the ballast or of the shoulder of the road over the ground, metres, with what the cant raises it by.
    pub fn bed_height(&self) -> f32 {
        self.look.as_ref().map_or(0.6, |look| look.height) + self.raised
    }

    /// The width with the shoulders of a road, metres.
    pub fn total_width(&self) -> f64 {
        let width = 0.5 * f64::from(self.width).abs();
        if self.way == Way::Road && self.bed_height() >= 0.0 {
            let shoulder = self.look.as_ref().map_or(0.9, |look| look.width);
            return 2.0 * f64::from(shoulder.abs()) + width;
        }
        width
    }

    /// The gauge as the unevenness takes it, never zero.
    pub(crate) fn gauge(&self) -> f64 {
        f64::from(self.width.abs().max(0.1))
    }

    /// How uneven the scenery has a path.
    pub(crate) fn declared(&self, path: usize) -> Amounts {
        (self.uneven.as_ref())
            .map(|uneven| Amounts::from(uneven.path(self.kind == TrackKind::Plain, path)))
            .unwrap_or_default()
    }

    /// The depth of the dips at the joints of the rails, millimetres.
    pub(crate) fn joint_depth(&self) -> f64 {
        if self.kind != TrackKind::Plain {
            return 0.0;
        }
        match self.uneven.as_ref().and_then(|uneven| uneven.dip) {
            Some(dip) => f64::from(dip),
            None => DIP_SHARE * self.declared(0).up,
        }
    }

    /// Whether the scenery has it uneven.
    pub fn is_uneven(&self) -> bool {
        self.declared(0).any() || self.declared(1).any() || self.joint_depth() > 0.0
    }

    /// A part of a double slip: a switch with a name which ends with `_a` to `_d`.
    pub fn double_slip(&self) -> bool {
        self.way == Way::Rail
            && self.kind == TrackKind::Switch
            && self.name.as_deref().is_some_and(|name| {
                name.len() > 2 && matches!(name.as_bytes().last(), Some(b'a'..=b'd')) && name.contains('_')
            })
    }

    /// The tightest radius of a path in the plan, metres; 0 for a straight one.
    pub fn tightest_radius(&self, path: u8) -> f64 {
        self.path(path).tightest_radius()
    }

    /// The radius of the track in the plan at a distance, metres, and the side away from its centre. 0: straight.
    pub fn plan_radius(&self, distance: f64) -> (f64, Option<rsz_scenery::Side>) {
        if self.kind != TrackKind::Plain {
            return (0.0, None);
        }
        let path = &self.paths[0];
        let reach = (0.25 * path.length()).min(5.0);
        let at = clamp(distance, reach, path.length() - reach);
        let (behind, _) = path.plan_frame(at - reach);
        let (ahead, _) = path.plan_frame(at + reach);
        let (middle, across) = path.plan_frame(at);
        let mut bend = (behind + ahead - 2.0 * middle) / (reach * reach);
        bend.y = 0.0;
        let curvature = bend.length();
        // straighter than the curves tracks are laid with
        if curvature.is_nan() || curvature < 1.0 / 20_000.0 {
            return (0.0, None);
        }
        // away from the centre, which the bend points to
        let outward = if bend.dot(across) > 0.0 {
            rsz_scenery::Side::Left
        } else {
            rsz_scenery::Side::Right
        };
        (1.0 / curvature, Some(outward))
    }

    /// The buckle the values give this track. None: it can't buckle, or is too short.
    pub(crate) fn resolve_buckle(&self, values: &Buckle, seed: u32) -> Option<Lobes> {
        use crate::buckle::{Purpose, draw};
        if self.kind != TrackKind::Plain || self.way != Way::Rail || self.made {
            return None;
        }
        let length = self.paths[0].length();
        let key = self.buckle_key();
        let centre = values.centre.map_or(0.5 * length, f64::from);
        let (radius, outward) = self.plan_radius(centre);
        let place = draw(key, seed, Purpose::Place, 0);
        let way = draw(key, seed, Purpose::Way, 0);
        Lobes::resolve(values, length, outward, radius, place, way)
    }

    /// The key of what is drawn by lot for this track: by its name, or by its place.
    pub(crate) fn buckle_key(&self) -> u64 {
        use crate::buckle::name_hash;
        match self.name.as_deref() {
            Some(name) if !name.is_empty() && name != "none" => name_hash(name),
            _ => {
                let at = self.middle;
                name_hash(&format!("{:.1};{:.1};{:.1}", at.x, at.y, at.z))
            }
        }
    }

    /// The points other tracks can be joined to, with the numbers the original has for them: 0 and 1 of a plain track, 2 to 5
    /// of the ends of the two paths of a switch or a crossing.
    pub(crate) fn ends(&self) -> Vec<DVec3> {
        let count = if self.two_paths() { 2 } else { 1 };
        (self.paths.iter().take(count))
            .flat_map(|path| [path.end(0), path.end(1)])
            .collect()
    }

    pub(crate) fn two_paths(&self) -> bool {
        matches!(self.kind, TrackKind::Switch | TrackKind::Cross)
    }
}

/// Whether a path is a straight, told by its first control vector alone, whatever the second one does: the sceneries are made
/// for that.
fn straightened(start: DVec3, control: DVec3, end: DVec3) -> bool {
    ((start + start + end) / 3.0 - start - control).length_squared() < STRAIGHT_WITHIN * STRAIGHT_WITHIN
        || ((start + end + end) / 3.0 - end + control).length_squared() < STRAIGHT_WITHIN * STRAIGHT_WITHIN
}

/// The length of the intervals of a path.
fn step_of(radius: f32, straight: bool, chord: f64, fidelity: f32) -> f64 {
    let fidelity = f64::from(fidelity);
    let (low, high) = (2.0 / fidelity, 10.0 / fidelity);
    if radius != 0.0 {
        clamp(f64::from(radius).abs() * (0.02 / fidelity), low, high)
    } else if straight {
        10.0
    } else {
        clamp(chord * 0.1, low, high)
    }
}

fn shape_with(piece: &Stretch, start: DVec3, end: DVec3, straight: bool, fidelity: f32) -> Shape {
    let straight = straight || (piece.control1 == DVec3::ZERO && piece.control2 == DVec3::ZERO);
    Shape {
        start,
        controls: (!straight).then(|| [piece.control1 + start, piece.control2 + end]),
        end,
        cant: piece.roll.map(f64::from),
        step: step_of(piece.radius, straight, (start - end).length(), fidelity),
    }
}

/// A whole path. `straighten`: a path which is almost a straight becomes one; not of the crossings, which need their controls.
fn shape_of(whole: &Stretch, raise: f64, fidelity: f32, straighten: bool) -> Shape {
    let up = DVec3::new(0.0, raise, 0.0);
    let (start, end) = (whole.start + up, whole.end + up);
    let straight = straighten && straightened(start, whole.control1, end);
    shape_with(whole, start, end, straight, fidelity)
}

/// A piece of a path. One with its radius given is a curve however gently it bends.
fn piece_shape(piece: &Stretch, raise: f64, fidelity: f32) -> Shape {
    let up = DVec3::new(0.0, raise, 0.0);
    let (start, end) = (piece.start + up, piece.end + up);
    let near =
        |third: DVec3, control: DVec3| (third - control).length_squared() < STRAIGHT_WITHIN * STRAIGHT_WITHIN;
    let straight = piece.radius == 0.0
        && (near((start + start + end) / 3.0 - start, piece.control1)
            || near((start + end + end) / 3.0 - end, piece.control2));
    shape_with(piece, start, end, straight, fidelity)
}

/// Whether the pieces of a path join its ends and one another.
fn joins(path: &Path) -> bool {
    const REACH: f64 = 0.02;
    let (Some(first), Some(last)) = (path.pieces.first(), path.pieces.last()) else {
        return false;
    };
    first.start.distance(path.whole.start) < REACH
        && last.end.distance(path.whole.end) < REACH
        && (path.pieces.windows(2)).all(|pair| pair[0].end.distance(pair[1].start) < REACH)
}

fn reversed(shape: &Shape) -> Shape {
    Shape {
        start: shape.end,
        controls: shape.controls.map(|[out, back]| [back, out]),
        end: shape.start,
        cant: [shape.cant[1], shape.cant[0]],
        step: shape.step,
    }
}

/// The way over a crossing from an end of one path to an end of another.
fn between(from: &Shape, from_end: usize, to: &Shape, to_end: usize) -> Shape {
    let end = |shape: &Shape, end: usize| {
        let point = if end == 0 { shape.start } else { shape.end };
        (
            point,
            shape.controls.map_or(point, |controls| controls[end]),
            shape.cant[end],
        )
    };
    let (start, out, first) = end(from, from_end);
    let (finish, back, second) = end(to, to_end);
    Shape {
        start,
        controls: Some([out, back]),
        end: finish,
        cant: [first, second],
        step: from.step,
    }
}

/// Whether the branch of a switch turns to the right of its main path.
pub(crate) fn turns_right(main: DVec3, branch: DVec3) -> bool {
    let mut turn = math::atan2(branch.x, branch.z) - math::atan2(main.x, main.z);
    while turn > PI {
        turn -= 2.0 * PI;
    }
    while turn < -PI {
        turn += 2.0 * PI;
    }
    turn < 0.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_side_of_the_branch() {
        let main = DVec3::new(0.0, 0.0, 34.0);
        let left = DVec3::new(1.924_595, 0.0, 33.927);
        let right = DVec3::new(-1.924_595, 0.0, 33.927);
        assert!(!turns_right(main, left) && turns_right(main, right));
        // along -z, where the headings go over from pi to -pi
        assert!(!turns_right(-main, -left) && turns_right(-main, -right));
    }

    #[test]
    fn the_limits_of_a_switch() {
        let limits = |velocity, straight| {
            let speeds = SpeedEntries { velocity, straight };
            [
                speeds.path_limit(0),
                speeds.path_limit(1),
                speeds.event_cap(0),
                speeds.event_cap(1),
            ]
        };
        assert_eq!(limits(-1.0, -1.0), [-1.0; 4]);
        assert_eq!(limits(60.0, -1.0), [60.0; 4]);
        assert_eq!(limits(-40.0, -1.0), [-1.0, 40.0, -1.0, 40.0]);
        assert_eq!(limits(-40.0, 100.0), [100.0, 40.0, 100.0, 40.0]);
        assert_eq!(limits(-1.0, 80.0), [80.0, -1.0, 80.0, -1.0]);
    }

    fn road(start: DVec3, end: DVec3, control: f64) -> Path {
        let along = (end - start).normalize() * control;
        Path {
            whole: Stretch {
                start,
                control1: along,
                control2: -along,
                end,
                ..Stretch::default()
            },
            pieces: Vec::new(),
        }
    }

    fn crossing(third: DVec3) -> Track {
        let source = rsz_scenery::Track {
            way: Way::Road,
            kind: TrackKind::Cross,
            paths: vec![
                road(DVec3::new(0.0, 0.0, -10.0), DVec3::new(0.0, 0.0, 10.0), 6.0),
                road(third, DVec3::new(10.0, 0.0, 0.0), 6.0),
            ],
            ..rsz_scenery::Track::default()
        };
        Track::new(&source, None, &Settings::default(), &mut |fault| {
            panic!("{fault:?}")
        })
    }

    #[test]
    fn the_ways_over_a_crossing() {
        let points = [
            DVec3::new(0.0, 0.0, -10.0),
            DVec3::new(0.0, 0.0, 10.0),
            DVec3::new(-10.0, 0.0, 0.0),
            DVec3::new(10.0, 0.0, 0.0),
        ];
        let track = crossing(points[2]);
        let ways: Vec<[usize; 2]> = (track.paths.iter())
            .map(|path| {
                [0, 1].map(|end| {
                    let at = |point: &DVec3| point.distance(path.end(end)) < 1e-9;
                    points.iter().position(at).unwrap() + 1
                })
            })
            .collect();
        assert_eq!(ways, [[1, 2], [4, 3], [2, 4], [4, 1], [1, 3], [3, 2]]);
        assert_eq!((track.roads(), track.ends().len()), (4, 4));
        // the third point at the first one: three roads
        let track = crossing(points[0]);
        assert_eq!((track.roads(), track.paths.len()), (3, 3));
    }

    #[test]
    fn a_path_almost_straight_becomes_one() {
        let (start, end) = (DVec3::ZERO, DVec3::new(0.0, 0.0, 30.0));
        assert!(straightened(start, DVec3::new(0.01, 0.0, 10.0), end));
        assert!(!straightened(start, DVec3::new(0.03, 0.0, 10.0), end));
        // intervals: 10 m on a straight, 2% of the radius, a tenth of the chord
        assert_eq!(step_of(0.0, true, 200.0, 1.0), 10.0);
        assert_eq!(step_of(-300.0, false, 200.0, 1.0), 6.0);
        assert_eq!(step_of(0.0, false, 50.0, 1.0), 5.0);
        assert_eq!(step_of(50.0, false, 50.0, 1.0), 2.0);
    }
}
