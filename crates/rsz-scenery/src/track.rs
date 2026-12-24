// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp, world/Segment.cpp
//! Tracks, roads and rivers: `node ... track`.

use rsz_core::glam::{DVec3, Vec3};
use rsz_text::{Breaks, Case, Location};
use serde::{Deserialize, Serialize};

use crate::input::{Input, shown, some_name};
use crate::place::Place;
use crate::track_attributes::{Buckle, Uneven, WeldedRail};
use crate::{Name, Node};

/// Separates words by blanks only: the values of some options are lists with `;` between them.
const BLANKS: Breaks = Breaks::new(b"\n\r\t ");
/// The most pieces a path is taken apart into; more than a scenery has kilometres.
const MOST_PIECES: i32 = 100_000;

/// What runs on it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Way {
    /// Rail vehicles.
    #[default]
    Rail,
    /// Road vehicles.
    Road,
    /// Ships.
    Water,
}

/// The shape of a track.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TrackKind {
    /// One path.
    #[default]
    Plain,
    /// Two paths from the same end, one of them set at a time.
    Switch,
    /// One path which an animated model carries: a turntable or a traverser.
    Table,
    /// Two paths which cross, of roads.
    Cross,
}

/// What a track runs through, for its sounds and for the wind.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(missing_docs)]
pub enum Surroundings {
    #[default]
    Unknown,
    Flat,
    Mountains,
    Canyon,
    Tunnel,
    Bridge,
    Bank,
}

/// The textures and the profile of a visible track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackLook {
    /// The rails of a track, the surface of a road or a river. None: not drawn.
    pub texture: Option<Name>,
    /// Metres of the track one length of the texture covers.
    pub texture_length: f32,
    /// The trackbed of a track, the shoulders of a road, the banks of a river.
    pub side_texture: Option<Name>,
    /// Height of the trackbed, metres; negative for a river, whose banks go down.
    pub height: f32,
    /// Width of the shoulder, metres.
    pub width: f32,
    /// Width of the slope, metres.
    pub slope: f32,
}

/// A stretch of a path: a straight, or a cubic Bezier curve.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stretch {
    /// Where it starts, in the world.
    pub start: DVec3,
    /// The first control point, from `start`.
    pub control1: DVec3,
    /// The second control point, from `end`.
    pub control2: DVec3,
    /// Where it ends, in the world.
    pub end: DVec3,
    /// The cant at both ends, as the scenery gives it.
    pub roll: [f32; 2],
    /// The radius the author gives, metres; 0 for a straight.
    pub radius: f32,
}

/// A path of a track.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Path {
    /// The whole of it as one stretch.
    pub whole: Stretch,
    /// The same path in consecutive parts, where one curve isn't enough. Takes the place of `whole` when there are any.
    pub pieces: Vec<Stretch>,
}

/// The events a track sets off, by name.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrackEvents {
    /// `event0`, `event1`, `event2`: only for a vehicle with a driver. Of a standing one, one leaving towards the start,
    /// and one leaving towards the end.
    pub driven: [Vec<Name>; 3],
    /// `eventall0`, `eventall1`, `eventall2`: the same for any vehicle.
    pub any: [Vec<Name>; 3],
}

/// What only a switch has.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SwitchOptions {
    /// `velocitystraight`: the limit of the main path, km/h.
    pub straight_velocity: Option<f32>,
    /// `trackbed`: the texture of the trackbed made for the switch.
    pub trackbed: Option<Name>,
    /// `frogs`: the frog and the check rails are made from the rails.
    pub frogs: bool,
    /// `movablenose`: the nose of the frog moves.
    pub movable_nose: bool,
    /// `blades`: where the moving blades end, metres from the tips, and how far the tips move. 0: from the shape of the switch.
    pub blades: Option<[f64; 2]>,
}

/// Models of sleepers put along the track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sleepers {
    /// Metres from one to the next.
    pub spacing: f32,
    /// The model.
    pub model: Name,
    /// The skin of the model.
    pub skin: Option<Name>,
    /// Moves each: to the side, forward, up.
    pub offset: Vec3,
    /// Moves the trackbed up.
    pub trackbed_height: f32,
}

/// A track, a switch, a road, a crossing of roads or a river.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Track {
    /// The name and the range it is visible in.
    pub node: Node,
    /// What runs on it.
    pub way: Way,
    /// Its shape.
    pub kind: TrackKind,
    /// The distance between the rails or the width of the road, metres.
    pub width: f32,
    /// The coefficient of friction.
    pub friction: f32,
    /// Metres between the knocks of the wheels at the joints; 0 for welded rail.
    pub joint_distance: f32,
    /// The state of the track, as the author numbers it.
    pub quality: i32,
    /// The flags of damage; 128 derails.
    pub damage: i32,
    /// What it runs through.
    pub surroundings: Surroundings,
    /// How it is drawn; nothing for one which can't be seen.
    pub look: Option<TrackLook>,
    /// One path, or two of a switch, a crossing and a tributary. Of a tributary only the first is used.
    pub paths: Vec<Path>,
    /// The events it sets off.
    pub events: TrackEvents,
    /// The insulated sections it belongs to.
    pub sections: Vec<Name>,
    /// The speed limit, km/h. Negative: none. Of a switch, one below -1 is only for the branch.
    pub velocity: Option<f64>,
    /// 0: no current to take here. Above 0: pantographs down, and this speed at most.
    pub overhead: Option<f64>,
    /// The options of a switch.
    pub switch: SwitchOptions,
    /// The profile of the rails.
    pub rail_profile: Option<Name>,
    /// The model and the skin of the timbers under a switch or a crossing.
    pub timbers: Option<(Name, Option<Name>)>,
    /// How far the rails blend into those of the track joined at each end, metres: at the start, the end and the end of the
    /// branch.
    pub blend_rails: [Option<f32>; 3],
    /// The same of the trackbed.
    pub blend_trackbed: [Option<f32>; 3],
    /// How uneven it is.
    pub uneven: Option<Uneven>,
    /// Where the heat has bent it.
    pub buckle: Option<Buckle>,
    /// The state of the welded rail.
    pub welded: Option<WeldedRail>,
    /// Buffer stops at the start and at the end, as the scenery describes them: `<kind>[;<a>[;<b>[;<setback>]]]`.
    pub buffer_stops: [Option<Name>; 2],
    /// The memory cell which changes the friction.
    pub friction_cell: Option<Name>,
    /// Models of sleepers.
    pub sleepers: Option<Sleepers>,
}

impl Track {
    /// Reads what follows the head of the node. `None`: a track of an unknown kind, which is left out.
    pub(crate) fn read(node: Node, place: &Place, input: &mut Input<'_>) -> Option<Self> {
        let start = input.location();
        let mut track = Self {
            node,
            ..Self::default()
        };
        let known = track.read_kind(input);
        let _length: f32 = input.value("the length of the track");
        track.width = input.value("the width of the track");
        track.friction = input.value("the friction of the track");
        track.joint_distance = input.value("the distance between the joints of the track");
        if track.kind == TrackKind::Switch {
            track.joint_distance = 10.0;
        }
        track.quality = input.value("the quality of the track");
        track.damage = input.value("the damage of the track");
        track.read_surroundings(input);
        track.read_look(input);
        let tributary = known == Some(true);
        let paths = 1 + usize::from(tributary || matches!(track.kind, TrackKind::Switch | TrackKind::Cross));
        for _ in 0..paths {
            track.paths.push(Path {
                whole: Stretch::read(place, input),
                pieces: Vec::new(),
            });
        }
        loop {
            if !input.next() {
                input.missing_end(start, "endtrack");
                break;
            }
            if input.is("endtrack") {
                break;
            }
            track.read_option(place, input);
        }
        track.split_name();
        known.map(|_| track)
    }

    /// The word for the kind. `None` for an unknown one, `Some(true)` for a tributary.
    fn read_kind(&mut self, input: &mut Input<'_>) -> Option<bool> {
        input.next();
        (self.kind, self.way) = match input.word.as_str() {
            "normal" => (TrackKind::Plain, Way::Rail),
            "switch" => (TrackKind::Switch, Way::Rail),
            "turn" | "table" => (TrackKind::Table, Way::Rail),
            "road" => (TrackKind::Plain, Way::Road),
            "cross" => (TrackKind::Cross, Way::Road),
            "river" => (TrackKind::Plain, Way::Water),
            "tributary" => {
                input.warning("a tributary is taken for a river along its first path");
                self.way = Way::Water;
                return Some(true);
            }
            other => {
                let other = shown(other);
                input.error(format!(
                    "unknown kind of a track \"{other}\", the track is left out"
                ));
                return None;
            }
        };
        Some(false)
    }

    fn read_surroundings(&mut self, input: &mut Input<'_>) {
        input.next();
        self.surroundings = match input.word.as_str() {
            "flat" => Surroundings::Flat,
            "mountains" | "mountain" => Surroundings::Mountains,
            "canyon" => Surroundings::Canyon,
            "tunnel" => Surroundings::Tunnel,
            "bridge" => Surroundings::Bridge,
            "bank" => Surroundings::Bank,
            other => {
                let other = shown(other);
                input.warning(format!("unknown surroundings of a track \"{other}\""));
                Surroundings::Unknown
            }
        };
    }

    fn read_look(&mut self, input: &mut Input<'_>) {
        input.next();
        // anything else stands for a track which can't be seen: "unvis" as a rule
        if !input.is("vis") {
            return;
        }
        let texture = some_name(input.file_name("the texture of the track", Case::Lower));
        let mut texture_length: f32 = input.value("the length of the texture");
        if texture_length < 0.01 {
            texture_length = 4.0;
        }
        let side_texture = some_name(input.file_name("the side texture of the track", Case::Lower));
        let [height, width, slope] = input.floats("the profile of the track");
        self.look = Some(TrackLook {
            texture,
            texture_length,
            side_texture,
            height: if self.way == Way::Water { -height } else { height },
            width,
            slope,
        });
    }

    /// The option the word read last begins.
    fn read_option(&mut self, place: &Place, input: &mut Input<'_>) {
        let switch = self.kind == TrackKind::Switch;
        let rail = self.way == Way::Rail;
        let plain_rail = rail && self.kind == TrackKind::Plain;
        match input.word.as_str() {
            word @ ("event0" | "event1" | "event2" | "eventall0" | "eventall1" | "eventall2") => {
                let which = usize::from(word.ends_with('1')) + 2 * usize::from(word.ends_with('2'));
                let events = match word.starts_with("eventall") {
                    true => &mut self.events.any,
                    false => &mut self.events.driven,
                };
                let name = input.name("the name of an event");
                if let Some(events) = events.get_mut(which) {
                    events.push(name);
                }
            }
            "velocity" => self.velocity = Some(input.value("the speed limit")),
            "velocitystraight" => {
                let limit: f32 = input.value("the speed limit of the main path");
                if switch {
                    self.switch.straight_velocity = (limit >= 1.0).then_some(limit);
                } else {
                    input.warning("\"velocitystraight\" is only for a switch");
                }
            }
            "isolated" => {
                let name = input.name("the name of an insulated section");
                self.sections.push(name);
            }
            // never put to use by the original either
            "angle1" | "angle2" | "fouling1" | "fouling2" | "vradius" => {
                input.next();
            }
            "overhead" => self.overhead = Some(input.value("the state of the overhead line")),
            "trackbed" => {
                let texture = input.file_name("the texture of the trackbed", Case::Lower);
                if switch {
                    self.switch.trackbed = some_name(texture);
                }
            }
            "railprofile" => {
                let profile = input.name("the profile of the rails");
                if rail {
                    self.rail_profile = Some(profile);
                }
            }
            "frogs" => self.switch.frogs = switch,
            "movablenose" => self.switch.movable_nose = switch,
            "blades" => {
                let blades = [(); 2].map(|()| input.value::<f64>("the blades of a switch").max(0.0));
                if switch {
                    self.switch.blades = Some(blades);
                }
            }
            "timbermodel" => {
                let model = input.file_name("the model of the timbers", Case::Kept);
                let skin = some_name(input.cased_name("the skin of the timbers"));
                self.timbers = Some((model, skin));
            }
            word @ ("blendrails" | "blendballast" | "blend") => {
                let (rails, trackbed) = (word != "blendballast", word != "blendrails");
                self.read_blend(rails, trackbed, input);
            }
            "uneven" => {
                input.next_with(&BLANKS, Case::Kept);
                if rail && matches!(self.kind, TrackKind::Plain | TrackKind::Switch) {
                    self.uneven = Some(Uneven::from_attribute(&input.word, switch));
                }
            }
            "buckle" => {
                input.next_with(&BLANKS, Case::Kept);
                if plain_rail {
                    self.buckle = Buckle::from_attribute(&input.word);
                }
            }
            "cwr" => {
                input.next_with(&BLANKS, Case::Kept);
                if plain_rail {
                    self.welded = Some(WeldedRail::from_attribute(&input.word));
                }
            }
            word @ ("bufferstop1" | "bufferstop2") => {
                let end = usize::from(word.ends_with('2'));
                input.next_with(&BLANKS, Case::Kept);
                let value = input.name_of_word("a buffer stop");
                if let Some(stop) = self.buffer_stops.get_mut(end) {
                    // `none` is kept: it says that a model of a stop at this end is only a model
                    *stop = Some(value).filter(|value| !value.is_empty());
                }
            }
            "friction" => self.friction_cell = Some(input.name("the memory cell of the friction")),
            "sleepermodel" => self.read_sleepers(input),
            word @ ("pieces1" | "pieces2") => {
                let path = usize::from(word.ends_with('2'));
                self.read_pieces(path, place, input);
            }
            other => {
                let other = shown(other);
                input.error(format!("unknown property of a track \"{other}\""));
            }
        }
    }

    fn read_blend(&mut self, rails: bool, trackbed: bool, input: &mut Input<'_>) {
        let end: i32 = input.value("the end of the track to blend");
        let length = input.value::<f64>("the length of the blend").max(0.0) as f32;
        let Some(index) = usize::try_from(end - 1).ok().filter(|index| *index < 3) else {
            input.error(format!("a track has no end {end} to blend, they are 1, 2 and 3"));
            return;
        };
        if rails {
            self.blend_rails[index] = Some(length);
        }
        if trackbed {
            self.blend_trackbed[index] = Some(length);
        }
    }

    fn read_sleepers(&mut self, input: &mut Input<'_>) {
        let spacing: f32 = input.value("the distance between the sleepers");
        let model = input.file_name("the model of the sleepers", Case::Kept);
        let skin = some_name(input.cased_name("the skin of the sleepers"));
        let offset = Vec3::from(input.floats("the offset of the sleepers"));
        let trackbed_height = input.value("the height of the trackbed under the sleepers");
        if spacing <= 0.01 {
            input.error(format!("sleepers can't be {spacing} m apart, they are left out"));
            return;
        }
        self.sleepers = Some(Sleepers {
            spacing,
            model,
            skin,
            offset,
            trackbed_height,
        });
    }

    fn read_pieces(&mut self, path: usize, place: &Place, input: &mut Input<'_>) {
        let count: i32 = input.value("the number of the parts of the path");
        if count > MOST_PIECES {
            input.error(format!("a path can't have {count} parts"));
            return;
        }
        let mut pieces = Vec::new();
        for _ in 0..count {
            pieces.push(Stretch::read(place, input));
            if input.at_end() {
                break;
            }
        }
        match self.paths.get_mut(path) {
            Some(path) => path.pieces = pieces,
            None => input.error(format!("the track has no path {} to give parts of", path + 1)),
        }
    }

    /// The other way to name an insulated section: after the "@" in the name of the track.
    fn split_name(&mut self) {
        let Some(name) = &self.node.name else { return };
        let Some((track, section)) = name.split_once('@') else {
            return;
        };
        self.sections.push(section.into());
        // the character before the "@" goes too, a space or "_" as a rule: other entries know the track by that name
        let mut before = track.chars();
        if before.next_back().is_some() {
            self.node.name = some_name(before.as_str().into());
        }
    }

    /// Whether the scenery gives the track a flag which derails what runs on it.
    pub fn derails(&self) -> bool {
        self.damage & 128 != 0
    }
}

impl Stretch {
    fn read(place: &Place, input: &mut Input<'_>) -> Self {
        let start = place.moved(input.point("the start of a path"));
        let roll1 = input.value("the cant at the start of a path");
        let control1 = input.point("a control point of a path");
        let control2 = input.point("a control point of a path");
        let end = place.moved(input.point("the end of a path"));
        let roll2 = input.value("the cant at the end of a path");
        Self {
            start,
            control1,
            control2,
            end,
            roll: [roll1, roll2],
            radius: input.value("the radius of a path"),
        }
    }
}

/// An insulated section and the tracks which belong to it: `isolated <name> <tracks> endisolated`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Section {
    /// The name of the section.
    pub name: Name,
    /// The names of its tracks, or for an `area` the names of the sections inside of it.
    pub members: Vec<Name>,
}

impl Section {
    pub(crate) fn read(end: &str, start: Location, input: &mut Input<'_>) -> Self {
        let name = input.name("the name of a section");
        let mut members = Vec::new();
        loop {
            if !input.next() {
                input.missing_end(start, end);
                break;
            }
            if input.is(end) {
                break;
            }
            members.push(input.name_of_word("a member of a section"));
        }
        Self { name, members }
    }
}
