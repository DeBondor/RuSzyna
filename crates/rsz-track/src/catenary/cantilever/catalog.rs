// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_cantilever.h
//! The catalogue: parts, sets of steady arms, cards, poles, mounts, the structures of portals and the ways of assembly.

use std::collections::BTreeMap;

use super::steps::Step;

/// A member of a set of arms made of separate models.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Member {
    /// The part.
    pub part: String,
    /// From the zero of the set: X along the track, Y to the support, Z up, metres.
    pub position: [f64; 3],
    /// About the vertical, degrees.
    pub yaw: f64,
}

/// The sizes of a part which the assembly needs, metres.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The number of the catalogue, and the file of the model.
    pub name: String,
    /// strut, stay, clamp, insulator, cord...
    pub kind: String,
    /// From the main joint to the end or to the second joint.
    pub length: f64,
    /// Of an insulator: how much more of the tube a clamp can't take.
    pub clearance: f64,
    /// Of a tube: from the axis of the pin to the end.
    pub pin: f64,
    /// Of a tube.
    pub radius: f64,
    /// Of a clamp: from the axis of the tube to the eye.
    pub eye: f64,
    /// Where it hangs.
    pub hook: [f64; 2],
    /// Where the cord is tied.
    pub end: [f64; 2],
    /// The holes of the end of a stay, from its eye.
    pub holes: Vec<f64>,
    /// The named points of the model, Y and Z.
    pub points: BTreeMap<String, [f64; 2]>,
    /// The X of those which have one.
    pub points_x: BTreeMap<String, f64>,
    /// The parts put in its place.
    pub members: Vec<Member>,
    /// Another file of the model.
    pub model: String,
    /// How much thicker a stretched part is than its model.
    pub girth: f64,
    /// The radius of a cord made in code in place of the model.
    pub solid: f64,
    /// Such a cord is of steel.
    pub steel: bool,
    /// The atlas of its own, in place of `siec` in the name of the texture of the bracket.
    pub skin: String,
    /// The same when the bracket has the plain texture.
    pub skin_default: String,
}

impl Default for Part {
    fn default() -> Self {
        Self {
            name: String::new(),
            kind: String::new(),
            length: 0.0,
            clearance: 0.0,
            pin: 0.0,
            radius: 0.019,
            eye: 0.0,
            hook: [0.0; 2],
            end: [0.0; 2],
            holes: Vec::new(),
            points: BTreeMap::new(),
            points_x: BTreeMap::new(),
            members: Vec::new(),
            model: String::new(),
            girth: 1.0,
            solid: 0.0,
            steel: false,
            skin: String::new(),
            skin_default: String::new(),
        }
    }
}

/// A part which stands still over the contact wires.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    /// The part.
    pub part: String,
    /// Where.
    pub position: [f64; 3],
    /// By rows.
    pub rotation: [f64; 9],
}

/// A set of steady arms.
#[derive(Clone, Debug, PartialEq)]
pub struct Registration {
    /// The axis of the registration tube over the contact wire, metres.
    pub tube: f64,
    /// Where the clamp of the cord sits on the tube.
    pub clamp: f64,
    /// Its parts.
    pub items: Vec<Item>,
}

impl Default for Registration {
    fn default() -> Self {
        Self {
            tube: 0.22,
            clamp: 0.17,
            items: Vec::new(),
        }
    }
}

/// A card of the catalogue in one execution.
#[derive(Clone, Debug, PartialEq)]
pub struct Scheme {
    /// The number of the card.
    pub card: i32,
    /// The number of the execution.
    pub execution: i32,
    /// From the axis of the wires to the face of the support, metres.
    pub reach: [f64; 2],
    /// The height of the messenger over the contact wires.
    pub height: f64,
    /// The nominal heights of the insulators over the contact wire.
    pub mount_stay: f64,
    /// Of the strut.
    pub mount_strut: f64,
    /// Of the registration tube.
    pub mount_steady: f64,
    /// The tube has an insulator of its own at the support.
    pub steady_mounted: bool,
    /// A pull-off: its lower mount goes under the wire by [`Rules::pulloff_drop_at`].
    pub pulloff: bool,
    /// The second mount of a double pull-off.
    pub mount_upper: f64,
    /// It has one.
    pub upper_mounted: bool,
    /// The set of arms.
    pub registration: String,
    /// The way of assembly.
    pub assembly: String,
    /// How high the tube may be lifted.
    pub tube_steps: Vec<f64>,
    /// The lift tried first.
    pub tube_prefer: f64,
    /// Role to part.
    pub roles: BTreeMap<String, String>,
}

impl Default for Scheme {
    fn default() -> Self {
        Self {
            card: 0,
            execution: 0,
            reach: [0.0; 2],
            height: 1.7,
            mount_stay: 0.0,
            mount_strut: 0.0,
            mount_steady: 0.0,
            steady_mounted: false,
            pulloff: false,
            mount_upper: 0.0,
            upper_mounted: false,
            registration: String::new(),
            assembly: String::new(),
            tube_steps: Vec::new(),
            tube_prefer: 0.0,
            roles: BTreeMap::new(),
        }
    }
}

/// What holds for every card, metres.
#[derive(Clone, Debug, PartialEq)]
pub struct Rules {
    /// From the main clamp to that of the stay: the least, the best and the most.
    pub stay_gap: [f64; 3],
    /// How much of a tube stays beyond a clamp.
    pub clamp_margin: f64,
    /// The least from the clamp of the cord to the end of its tube.
    pub cord_clamp_inset: f64,
    /// The most between the mounts of an umbrella which still get one in common.
    pub umbrella_spread: f64,
    /// How far under the wire a pull-off is held, by its distance from the track.
    pub pulloff_drop: Vec<[f64; 2]>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            stay_gap: [0.1, 0.15, 0.3],
            clamp_margin: 0.03,
            cord_clamp_inset: 0.0,
            umbrella_spread: 0.1,
            pulloff_drop: Vec::new(),
        }
    }
}

impl Rules {
    /// How far under the wire the mount of a pull-off is at a distance from the track.
    pub fn pulloff_drop_at(&self, at: f64) -> f64 {
        let (Some(first), Some(last)) = (self.pulloff_drop.first(), self.pulloff_drop.last()) else {
            return 0.17;
        };
        if at <= first[0] {
            return first[1];
        }
        let pairs = self.pulloff_drop.windows(2);
        let within = pairs.filter_map(|pair| {
            let ([low, from], [high, to]) = (pair[0], pair[1]);
            (at <= high).then(|| from + (to - from) * (at - low) / (high - low).max(1e-9))
        });
        if at >= last[0] {
            last[1]
        } else {
            within.into_iter().next().unwrap_or(last[1])
        }
    }
}

/// A pole: where its face is at any height, and the mounts on it. Heights are over the rail head, metres.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pole {
    /// Its type.
    pub name: String,
    /// The model, from the folder of the models.
    pub model: String,
    /// The foundation at the same place; empty for none.
    pub foundation: String,
    /// The texture of that.
    pub foundation_skin: String,
    /// The usual texture.
    pub skin: String,
    /// Its top.
    pub top: f64,
    /// How far down from the top it tapers.
    pub length: f64,
    /// Across the track, at the top.
    pub depth_top: f64,
    /// The same at the end of the taper.
    pub depth_base: f64,
    /// Along the track; 0 for unknown.
    pub width: f64,
    /// The highest axis of the screws of a mount; 0 for no limit.
    pub mount_max: f64,
    /// The lowest, where there is one.
    pub mount_min: Option<f64>,
    /// The model turned about the vertical, degrees.
    pub turn: f64,
    /// Of what hangs under a portal: its family.
    pub drop: String,
    /// The mount of the strut.
    pub strut: String,
    /// Of the stay.
    pub stay: String,
    /// Of the registration tube.
    pub steady: String,
    /// The console of brackets set apart.
    pub console: String,
    /// The same of registration tubes alone.
    pub steady_console: String,
    /// The holder of the earthing wire on its top, and the back of that.
    pub earthing: [String; 2],
    /// The arm of the earthing wire.
    pub earthing_arm: String,
    /// The horn arrester.
    pub arrester: String,
    /// Its arrester may be tied to the earthing wire.
    pub arrester_earth: bool,
    /// It takes the arms of a feeder.
    pub feeder: bool,
    /// The leg of a portal, which puts the model itself.
    pub gantry: bool,
    /// The bottom of the beam on the lower and on the upper mount.
    pub mast: [f64; 2],
    /// From the beam down to the highest mount.
    pub below_beam: f64,
    /// Where guys are tied to the model.
    pub guys: Vec<[f64; 3]>,
    /// How much higher it stands.
    pub lift: f64,
}

impl Pole {
    /// Its size across the track at a height.
    pub fn depth(&self, height: f64) -> f64 {
        let below = (self.top - height).max(0.0);
        self.depth_top + (self.depth_base - self.depth_top) * below / self.length
    }

    /// The same one standing higher.
    #[must_use]
    pub fn lifted(mut self, lift: f64) -> Self {
        if lift == 0.0 || self.gantry || !self.drop.is_empty() {
            return self;
        }
        self.lift = lift;
        self.top += lift;
        if self.mount_max != 0.0 {
            self.mount_max += lift;
        }
        self.mount_min = self.mount_min.map(|lowest| lowest + lift);
        self
    }
}

/// A mount on a pole.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mount {
    /// The part.
    pub name: String,
    /// Its back, on the other side of the pole.
    pub back: String,
    /// The hinge at its point.
    pub hinge: String,
    /// The rod with an eye at its point.
    pub rod: String,
    /// The half with the nuts of a mount for both sides.
    pub twin: String,
    /// A console for two brackets: its places along the track and how far it stands out.
    pub console: Option<([f64; 2], f64)>,
    /// Y and Z of its point.
    pub point: [f64; 2],
    /// The eye of the hinge from its zero.
    pub hinge_eye: [f64; 2],
}

impl Mount {
    /// Where the insulator is held, from its zero.
    pub fn attach(&self) -> [f64; 2] {
        [
            self.point[0] + self.hinge_eye[0],
            self.point[1] + self.hinge_eye[1],
        ]
    }
}

/// A horn arrester, or the arm of an earthing wire.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Arm {
    /// A longer one.
    pub longer: String,
    /// A model of its own on the mount.
    pub body: String,
    /// The back of the mount.
    pub back: String,
    /// The wire from the zero of the mount.
    pub wire: [f64; 3],
    /// Half the height of its plate.
    pub plate: f64,
    /// The model turned about the vertical, degrees.
    pub turn: f64,
    /// The back alone.
    pub back_turn: f64,
    /// Where the cord leaves the terminal to.
    pub wire_end: Option<[f64; 3]>,
    /// The earthing terminal, and where its cord goes first.
    pub earth: Option<[f64; 3]>,
    /// See there.
    pub earth_end: [f64; 3],
    /// The texture put in place of the one of the fittings.
    pub skin: String,
    /// The same when the fittings have the plain one.
    pub skin_default: String,
    /// The mounts with the deepest pole each goes round.
    pub mounts: Vec<(String, f64)>,
    /// The mounts by the width of the channels of the pole.
    pub profiles: Vec<(String, f64)>,
}

impl Arm {
    /// The mount for a pole of a depth and a width.
    pub fn mount_for(&self, depth: f64, width: f64) -> Option<&str> {
        let found = if self.profiles.is_empty() {
            self.mounts.iter().find(|(_, most)| depth <= most + 1e-6)
        } else {
            self.profiles.iter().find(|(_, of)| (width - of).abs() < 0.005)
        };
        found.map(|(name, _)| name.as_str())
    }
}

/// The leg of a portal.
#[derive(Clone, Debug, PartialEq)]
pub struct Mast {
    /// The model: its zero on the axis at the rail head, Y along the beam.
    pub model: String,
    /// Along the track, metres.
    pub width: f64,
    /// Along the beam.
    pub length: f64,
    /// Over the rail head.
    pub height: f64,
    /// The bottom of the beam on the lower and on the upper mount.
    pub mounts: [f64; 2],
    /// From its axis to the end of the beam.
    pub offset: f64,
    /// It has beams on both sides.
    pub through: bool,
    /// The mounts of a bracket: strut, stay, steady.
    pub brackets: [String; 3],
    /// The consoles of brackets set apart.
    pub consoles: [String; 2],
    /// From the beam down to the highest mount.
    pub below_beam: f64,
    /// The length of the beam in the model itself.
    pub semi: f64,
    /// It has that on both sides.
    pub both: bool,
    /// The model turned about the vertical, degrees.
    pub turn: f64,
    /// What hangs under the beam in the model.
    pub drop: String,
}

impl Default for Mast {
    fn default() -> Self {
        Self {
            model: String::new(),
            width: 0.0,
            length: 0.0,
            height: 0.0,
            mounts: [0.0; 2],
            offset: 0.0,
            through: false,
            brackets: Default::default(),
            consoles: Default::default(),
            below_beam: 0.15,
            semi: 0.0,
            both: false,
            turn: 0.0,
            drop: String::new(),
        }
    }
}

/// The beam of a portal.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Beam {
    /// The model: its zero on the axis of the first leg at the bottom of the beam, X along it.
    pub model: String,
    /// Between the axes of the legs, metres; of a single one its length.
    pub span: f64,
    /// The families of what may hang under it, with commas.
    pub drop: String,
    /// It stands on one leg.
    pub single: bool,
    /// It is in the model of its leg.
    pub semi: bool,
    /// The model turned about the vertical, degrees.
    pub turn: f64,
}

impl Beam {
    /// Whether a family of drops may hang under it.
    pub(in super::super) fn takes(&self, drop: &str) -> bool {
        !drop.is_empty() && self.drop.split(',').any(|family| family == drop)
    }
}

/// The whole of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Catalogue {
    /// The folder of the parts from that of the models, with a slash at its end.
    pub models: String,
    /// The rules of the assembly.
    pub rules: Rules,
    /// By the number.
    pub parts: BTreeMap<String, Part>,
    /// By the name.
    pub registrations: BTreeMap<String, Registration>,
    /// By the card and the execution.
    pub schemes: BTreeMap<(i32, i32), Scheme>,
    /// By the type.
    pub poles: BTreeMap<String, Pole>,
    /// By the name.
    pub mounts: BTreeMap<String, Mount>,
    /// Horn arresters by the name.
    pub arresters: BTreeMap<String, Arm>,
    /// Arms of the earthing wire by the name.
    pub earthing_arms: BTreeMap<String, Arm>,
    /// By the name.
    pub assemblies: BTreeMap<String, Vec<Step>>,
    /// By the type.
    pub masts: BTreeMap<String, Mast>,
    /// By the type.
    pub beams: BTreeMap<String, Beam>,
}

impl Default for Catalogue {
    fn default() -> Self {
        Self {
            models: "siec_trakcyjna/components/".to_owned(),
            rules: Rules::default(),
            parts: BTreeMap::new(),
            registrations: BTreeMap::new(),
            schemes: BTreeMap::new(),
            poles: BTreeMap::new(),
            mounts: BTreeMap::new(),
            arresters: BTreeMap::new(),
            earthing_arms: BTreeMap::new(),
            assemblies: BTreeMap::new(),
            masts: BTreeMap::new(),
            beams: BTreeMap::new(),
        }
    }
}

impl Catalogue {
    /// There is nothing to put brackets together from.
    pub fn is_empty(&self) -> bool {
        self.schemes.is_empty() || self.parts.is_empty()
    }

    /// Two families of what hangs under portals may stand for each other.
    pub fn same_drop(&self, a: &str, b: &str) -> bool {
        if a == b {
            return !a.is_empty();
        }
        self.beams.values().any(|beam| beam.takes(a) && beam.takes(b))
    }
}
