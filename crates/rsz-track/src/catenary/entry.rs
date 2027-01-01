// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_suspension.h
//! What a scenery says of a line made by types: where the brackets hold the wires, which of them make a chain, how the chains are
//! tensioned and joined, and what feeds them. Read by [`super::read`].

use rsz_core::glam::DVec3;
use serde::{Deserialize, Serialize};

/// The head of an entry.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Head {
    /// Its name; empty for `none`.
    pub name: String,
    /// Not seen from farther, metres. Negative: from any distance.
    pub range_max: f64,
    /// Not seen from nearer, metres.
    pub range_min: f64,
}

/// A stay of a pole to the ground.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Guy {
    /// Which way it goes in plan, degrees: 0 along +x, 90 along +z.
    pub heading: f64,
    /// From the eye on the pole to the foundation in plan, metres.
    pub distance: f64,
    /// The head of its foundation over the usual height, metres.
    pub height: f64,
    /// The heavier one of 35 kN; otherwise that of 22 kN.
    pub heavy: bool,
    /// It has an insulator.
    pub insulated: bool,
}

/// The number on the plate of a support (BN-69/9317-75): `number <km> <sequence> [manual]`, in NEW since #1050.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlateNumber {
    /// The kilometre of the line, 0 to 9999.
    pub km: u32,
    /// The number of the support in it, 1 to 999.
    pub sequence: u32,
    /// Given by hand: the editor of the original leaves it alone.
    pub manual: bool,
}

/// What is left of a line which is being taken down, or put up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Condition {
    /// It is whole.
    #[default]
    Whole,
    /// The wires are gone, the brackets are there.
    NoWires,
    /// The wires and a part of the brackets are gone.
    Looted,
    /// Only the poles stand.
    PolesOnly,
    /// It is being built: brackets without wires.
    Construction,
    /// Only the messenger is up, without the contact wires.
    MessengerOnly,
    /// Only the poles stand, without the mounts the brackets were on.
    Bare,
}

impl Condition {
    /// By the word of the scenery.
    pub fn named(word: &str) -> Option<Self> {
        Some(match word {
            "intact" => Self::Whole,
            "wires" => Self::NoWires,
            "looted" => Self::Looted,
            "poles" => Self::PolesOnly,
            "bare" => Self::Bare,
            "construction" => Self::Construction,
            "messenger_only" => Self::MessengerOnly,
            _ => return None,
        })
    }
}

/// What is left of a tensioning device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Wreck {
    /// It is whole, the wires are cut behind it.
    Whole,
    /// The wires are cut, the weights lie on the ground.
    Cut,
    /// Only what is bolted to the pole.
    Looted,
    /// Nothing.
    Gone,
    /// It is being built: no weights, no wires.
    Construction,
    /// It works though the chain is taken down.
    Working,
}

impl Wreck {
    /// By the word of the scenery.
    pub fn named(word: &str) -> Option<Self> {
        Some(match word {
            "intact" => Self::Whole,
            "cut" => Self::Cut,
            "looted" => Self::Looted,
            "gone" => Self::Gone,
            "construction" => Self::Construction,
            "working" => Self::Working,
            _ => return None,
        })
    }
}

/// Where the weights of a device are once the wires are cut.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Fallen {
    /// As low as their guide lets them.
    #[default]
    Guide,
    /// About the foot of the pole.
    Scattered,
    /// The same, and the steel is gone.
    Scrapped,
}

/// A pole named by its type.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Pole {
    /// Its type.
    pub kind: String,
    /// Its axis at the height of the rail head.
    pub at: DVec3,
}

/// How a bracket differs from its card where somebody has set it right by what stands there.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Trim {
    /// From the clamp of the messenger to the clamp of the stay along the strut, metres. 0: as the card has it.
    pub stay_gap: f64,
    /// Half the way between the arms of a set along the track, metres. 0: as the set has it.
    pub arms_spread: f64,
    /// The clamp of the cord moved along the steady tube towards the pole, metres.
    pub cord_shift: f64,
    /// The hole of the end of the stay the pin is in, from 1. 0: the one which fits.
    pub stay_hole: u32,
    /// The part on the strut the cord goes to, and how far from the clamp of the messenger it is, metres.
    pub cord_band: Option<(String, f64)>,
}

/// How a sign on a bracket is put.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignPlace {
    /// The number of its texture, from 1. 0: the first one.
    pub skin: u32,
    /// It faces the other way.
    pub back: bool,
    /// It is over the strut, not under it.
    pub above: bool,
}

/// What is left of the bracket of a line which is taken down.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Remains {
    /// The steady tube is gone, or hangs. None: as the state of the line has it.
    pub steady_off: Option<bool>,
    /// The insulators of the strut and of the stay hang on a pole without its bracket.
    pub insulators: [bool; 2],
    /// The bracket has turned so many degrees by itself. None: as it happened.
    pub turn: Option<f64>,
    /// How far from the upright the insulator of the strut hangs, degrees.
    pub tilt: f64,
}

impl Default for Remains {
    fn default() -> Self {
        Self {
            steady_off: None,
            insulators: [false; 2],
            turn: None,
            tilt: 30.0,
        }
    }
}

/// A sign a bracket can carry.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sign {
    /// Its name.
    pub name: &'static str,
    /// Its model.
    pub model: &'static str,
    /// Its textures.
    pub skins: &'static [&'static str],
    /// The size of the diamond, metres.
    pub diamond: f64,
    /// The height of all of it.
    pub height: f64,
    /// How far its back stands out.
    pub back: f64,
}

const fn sign(name: &'static str, model: &'static str, skins: &'static [&'static str], height: f64) -> Sign {
    let small = skins.len() == 1;
    Sign {
        name,
        model,
        skins,
        diamond: if small { 0.693 } else { 0.762 },
        height,
        back: if small { 0.0065 } else { 0.0 },
    }
}

const WE8: &[&str] = &["pkp/wskazniki/we8_1", "pkp/wskazniki/we8_2"];
const WE9: &[&str] = &[
    "pkp/wskazniki/we9_1",
    "pkp/wskazniki/we9_2",
    "pkp/wskazniki/we9_3",
];

/// All of them.
pub const SIGNS: [Sign; 11] = [
    sign("we1", "pkp/wskazniki/we1", &["pkp/wskazniki/we1"], 0.693),
    sign("we2a", "pkp/wskazniki/we2a", &["pkp/wskazniki/we2"], 0.693),
    sign("we3a", "pkp/wskazniki/we3a", &["pkp/wskazniki/we3"], 0.693),
    sign("we4a", "pkp/wskazniki/we4a", &["pkp/wskazniki/we4"], 0.693),
    sign("we4b", "pkp/wskazniki/we4b", &["pkp/wskazniki/we4"], 0.942),
    sign("we4c", "pkp/wskazniki/we4c", &["pkp/wskazniki/we4"], 0.942),
    sign("we8a", "pkp/wskazniki/we8a", WE8, 0.762),
    sign("we8b", "pkp/wskazniki/we8b", WE8, 0.916),
    sign("we8c", "pkp/wskazniki/we8c", WE8, 0.916),
    sign("we9a", "pkp/wskazniki/we9a", WE9, 0.762),
    sign("we9b", "pkp/wskazniki/we9b", WE9, 0.916),
];

/// `suspension`: a bracket, a drop of a portal or a pull-off, and the places it holds the wires at.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Suspension {
    /// Its head.
    pub head: Head,
    /// The number of the card of the catalogue. 0: not said.
    pub card: i32,
    /// The execution of the card.
    pub execution: i32,
    /// The axis of the contact wires.
    pub at: Option<DVec3>,
    /// The axis of the messenger. None: over the contact wires, by the system height.
    pub rope: Option<DVec3>,
    /// The upright through the eyes of the insulators, where no pole is named.
    pub attach: Option<DVec3>,
    /// The pole which carries it.
    pub pole: Option<Pole>,
    /// The model it hangs on, for one placed by names (`support`).
    pub support: String,
    /// The spans whose messenger, and those whose contact wires, it holds, for one placed by names.
    pub holds: [Vec<String>; 2],
    /// Two with the same one are on both sides of one pole.
    pub umbrella: String,
    /// The place of its plane on a console which spreads several of them along the track.
    pub spread: Option<DVec3>,
    /// Another one puts the pole up.
    pub shared_pole: bool,
    /// Its mounts may go over the top of the pole.
    pub above_pole: bool,
    /// No stitch wire here, though the type of the line has one.
    pub no_stitch: bool,
    /// The set of insulators; empty for the usual ones.
    pub insulators: String,
    /// The texture of the fittings.
    pub skin: String,
    /// The texture of the pole.
    pub pole_skin: String,
    /// The `skin` of the file, which only poles hanging under a portal take. Filled when the scenery is put together.
    pub file_skin: String,
    /// Parts put in by the scenery: the role and the part.
    pub overrides: Vec<(String, String)>,
    /// The upper mount moved up, metres.
    pub stay_shift: f64,
    /// The lower mount moved up, metres.
    pub strut_shift: f64,
    /// Turned on its hinges, degrees.
    pub turn: f64,
    /// The pole leans towards the track, degrees.
    pub lean: f64,
    /// The pole stands so much higher, metres.
    pub pole_lift: f64,
    /// The messenger moved along the bracket towards the pole, metres.
    pub rope_shift: f64,
    /// The pull-off on the next track this one goes on from.
    pub pull_from: String,
    /// The surge arrester on the pole, so much under its usual place, metres.
    pub arrester: Option<f64>,
    /// What is left of it. None: as the chain says.
    pub condition: Option<Condition>,
    /// The sign on it, as `we4a`.
    pub sign: String,
    /// The stays of the pole.
    pub guys: Vec<Guy>,
    /// The second sign on it.
    pub sign2: String,
    /// The foundation of the pole stands so much higher than the pole has it, metres.
    pub foundation_lift: f64,
    /// The number plate of the pole.
    pub number: Option<PlateNumber>,
    /// What the scenery sets right on it.
    pub trim: Trim,
    /// How the signs are put: the first one and the second.
    pub signs: [SignPlace; 2],
    /// What is left of it where the line is taken down.
    pub remains: Remains,
    /// The execution and the texture of a cast foundation, 1 to 4. 0: as the pole has it.
    pub foundation: [u32; 2],
}

/// A section insulator in a chain.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SectionInsulator {
    /// The suspension before it.
    pub after: String,
    /// Of ceramic, not of resin.
    pub ceramic: bool,
    /// What feeds the chain past it. Empty: the same.
    pub power: String,
    /// Metres from that suspension. None: in the middle of the span.
    pub at: Option<f64>,
    /// Its name.
    pub name: String,
}

/// A connector from a chain to another one, or to a feeder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Connection {
    /// The suspension before it.
    pub after: String,
    /// It goes to a feeder (cards 0650, 0652), not right to another chain (0642, 0648).
    pub feeder: bool,
    /// The other chain, or the feeder.
    pub other: String,
    /// Metres from that suspension. None: the usual 1.5 m.
    pub at: Option<f64>,
}

/// The end of a chain is the insulated half of an overlap.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Isolation {
    /// Metres of the insulators from the pole. None: the usual ones.
    pub at: Option<f64>,
    /// The insulators aren't drawn.
    pub hidden: bool,
}

/// `chain`: the wires from one suspension to the next, from one anchor to the other.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Chain {
    /// Its head.
    pub head: Head,
    /// What feeds it.
    pub power: String,
    /// The nominal voltage, volts.
    pub voltage: f64,
    /// The greatest current, amperes.
    pub current: f64,
    /// The resistance as the spans of a scenery have it, ohms for a kilometre.
    pub resistivity: f64,
    /// `cu` or `al`.
    pub material: String,
    /// The thickness of the wires where the type isn't known, millimetres.
    pub thickness: f64,
    /// 0 new, 2 worn, 4 black, 1 tarnished.
    pub state: i32,
    /// The symbol of the type of the line.
    pub kind: String,
    /// As in the span of a scenery: the least height of the messenger, the distance of the droppers, the number of wires and
    /// their offset.
    pub hangers: [f64; 4],
    /// The span beside all of its spans.
    pub parallel: String,
    /// The anchors before the first suspension and past the last one.
    pub anchors: [String; 2],
    /// The same of the contact wires where they are anchored apart.
    pub contact_anchors: [String; 2],
    /// The suspension at which the messenger is held fast in the middle.
    pub middle: String,
    /// The card of the way it is held: `0406` with insulators, `0408` without.
    pub middle_device: String,
    /// The heights of that rope on the poles before and after, over the rail head. 0: that of the messenger there.
    pub middle_heights: [f64; 2],
    /// Suspensions whose messenger another one holds: the one of the list and the one which holds it.
    pub messenger_from: Vec<(String, String)>,
    /// The suspensions of the list whose second net is that of this chain.
    pub second_net: Vec<String>,
    /// The section insulators.
    pub insulators: Vec<SectionInsulator>,
    /// The ends which are insulated from the chain beside.
    pub isolated: [Option<Isolation>; 2],
    /// Spans told to have, or not to have, another wire beside: the suspension before it or `start`.
    pub shared: Vec<(String, bool)>,
    /// The connectors.
    pub connections: Vec<Connection>,
    /// What is left of it.
    pub condition: Condition,
    /// The droppers of a messenger without contact wires.
    pub loose_hangers: bool,
    /// The suspensions, one after another.
    pub suspensions: Vec<String>,
}

impl Default for Chain {
    fn default() -> Self {
        Self {
            head: Head {
                range_max: -1.0,
                ..Head::default()
            },
            power: String::new(),
            voltage: 3000.0,
            current: 4500.0,
            resistivity: 0.01,
            material: "cu".to_owned(),
            thickness: 3.0,
            state: 0,
            kind: String::new(),
            hangers: [0.4, 4.0, 3.0, 0.04],
            parallel: String::new(),
            anchors: Default::default(),
            contact_anchors: Default::default(),
            middle: String::new(),
            middle_device: "0406".to_owned(),
            middle_heights: [0.0; 2],
            messenger_from: Vec::new(),
            second_net: Vec::new(),
            insulators: Vec::new(),
            isolated: [None; 2],
            shared: Vec::new(),
            connections: Vec::new(),
            condition: Condition::Whole,
            loose_hangers: true,
            suspensions: Vec::new(),
        }
    }
}

impl Chain {
    /// Too short for a span: without suspensions, or with one and no anchor.
    pub fn is_too_short(&self) -> bool {
        self.suspensions.is_empty()
            || (self.suspensions.len() < 2 && self.anchors.iter().all(String::is_empty))
    }

    /// The suspension which holds the messenger at one of the list.
    pub fn messenger_holder<'a>(&'a self, listed: &'a str) -> &'a str {
        let from = self.messenger_from.iter().find(|(of, _)| of == listed);
        from.map_or(listed, |(_, holder)| holder)
    }

    /// The number of the point of the first suspension: the anchor before it is one too.
    pub fn first(&self) -> usize {
        usize::from(!self.anchors[0].is_empty())
    }

    /// How many points it has, with its anchors.
    pub fn points(&self) -> usize {
        self.suspensions.len() + self.anchors.iter().filter(|name| !name.is_empty()).count()
    }

    /// The number of the point of a suspension.
    pub fn point_of(&self, suspension: &str) -> Option<usize> {
        let place = self.suspensions.iter().position(|name| name == suspension)?;
        Some(place + self.first())
    }

    /// The name of the suspension of a point, none for an anchor.
    pub fn suspension_at(&self, point: usize) -> Option<&str> {
        let place = point.checked_sub(self.first())?;
        self.suspensions.get(place).map(String::as_str)
    }

    /// Whether one of the list is held by the second clamps of its bracket.
    pub fn is_second_net(&self, suspension: &str) -> bool {
        self.second_net.iter().any(|name| name == suspension)
    }
}

/// `anchor`: the end of the wires at a pole, with weights or fixed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Anchor {
    /// Its head.
    pub head: Head,
    /// The card of the device, as `0461`; those which begin with `0403` and `0404` are fixed.
    pub device: String,
    /// The type of the line, where no chain ends on it.
    pub kind: String,
    /// Its own pole.
    pub pole: Pole,
    /// The suspension whose pole it is on instead.
    pub on: String,
    /// The portal and the leg of it, 0 or 1, it is on instead.
    pub portal: Option<(String, usize)>,
    /// The file that suspension or portal is in. Empty: the one of the anchor.
    pub file: String,
    /// Where the wires come from.
    pub toward: DVec3,
    /// Metres to the place the wires are held fast at.
    pub distance: f64,
    /// The colours of the weights and of the topmost one.
    pub colours: [String; 2],
    /// The lasting stretch of the wires since they were set, metres.
    pub elongation: f64,
    /// How many weights are gone.
    pub missing: u32,
    /// The least height of the bottom of the weights over the rail head, metres.
    pub ground: f64,
    /// The height of the pulleys over the rail head, metres. 0: the usual one.
    pub height: f64,
    /// The height of the messenger on a fixed one, metres. 0: that at the last pole.
    pub rope_height: f64,
    /// The whole device is so much higher on the pole, metres.
    pub shift: f64,
    /// What is left of it. None: as the chain says.
    pub wreck: Option<Wreck>,
    /// Where its weights are once the wires are cut.
    pub fallen: Fallen,
    /// What lies on the ground is so much higher, metres.
    pub fallen_lift: f64,
    /// The weights go along rods in rings and not along a tube.
    pub old_guide: bool,
    /// The arms which catch the pulley go up, for a stay on the side of the wires.
    pub safety_up: bool,
    /// The insulators to the wires: `new`, `old`, `messenger` or `contact` for old ones on that wire alone, or as they fit.
    pub insulators: String,
    /// The texture of the fittings.
    pub skin: String,
    /// Its own pole stands so much higher, metres.
    pub pole_lift: f64,
    /// The stays of its own pole.
    pub guys: Vec<Guy>,
    /// The foundation of its own pole stands so much higher than the pole has it, metres.
    pub foundation_lift: f64,
    /// Its number. The original draws no plate of it.
    pub number: Option<PlateNumber>,
    /// The execution and the texture of a cast foundation of its own pole, 1 to 4. 0: as the pole has it.
    pub foundation: [u32; 2],
}

impl Default for Anchor {
    fn default() -> Self {
        Self {
            head: Head {
                range_max: 1000.0,
                ..Head::default()
            },
            device: "0461".to_owned(),
            kind: String::new(),
            pole: Pole::default(),
            on: String::new(),
            portal: None,
            file: String::new(),
            toward: DVec3::ZERO,
            distance: 700.0,
            colours: Default::default(),
            elongation: 0.0,
            missing: 0,
            ground: -0.5,
            height: 0.0,
            rope_height: 0.0,
            shift: 0.0,
            wreck: None,
            fallen: Fallen::Guide,
            fallen_lift: 0.0,
            old_guide: false,
            safety_up: false,
            insulators: String::new(),
            skin: String::new(),
            pole_lift: 0.0,
            guys: Vec::new(),
            foundation_lift: 0.0,
            number: None,
            foundation: [0; 2],
        }
    }
}

/// `gantry`: a portal of two legs and a beam, or a beam on one leg.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Gantry {
    /// Its head.
    pub head: Head,
    /// The type of the beam.
    pub beam: String,
    /// The beam is on the upper mount.
    pub high: bool,
    /// The side of the legs the beam is on, 1 or -1.
    pub side: i32,
    /// The types of the legs. The second one is empty for a beam on one leg.
    pub masts: [String; 2],
    /// The axes of the legs at the height of the rail head; the second one is where the beam points without a second leg.
    pub points: [DVec3; 2],
    /// Its texture.
    pub skin: String,
    /// The stays of the legs.
    pub guys: [Vec<Guy>; 2],
    /// The beam lies the other way round. Both ends of it are the same here.
    pub reversed: bool,
    /// The number on the plates of its legs.
    pub number: Option<PlateNumber>,
}

/// The holder of an earthing rope on one pole, where it isn't the usual one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Holder {
    /// The suspension whose pole it is.
    pub pole: String,
    /// On an arm, and whether that is the longer one.
    pub arm: Option<bool>,
    /// Turned away from the track; for a feeder towards it.
    pub away: bool,
    /// Moved up, metres.
    pub raise: f64,
    /// Moved along the beam of a portal, metres.
    pub shift: f64,
    /// No holder: the rope passes by.
    pub bare: bool,
}

/// `earthing`: a rope along the poles: the common earthing, a feeder or a line of its own.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Earthing {
    /// Its head.
    pub head: Head,
    /// The first and the last pole; the ones between are found along the chains.
    pub ends: [String; 2],
    /// How it ends: `anchor`, `plain`, `split` or nothing.
    pub kinds: [String; 2],
    /// The poles, where they are told one by one.
    pub poles: Vec<String>,
    /// The kind of the rope. Empty: the common earthing.
    pub line: String,
    /// The holders which aren't the usual ones.
    pub holders: Vec<Holder>,
    /// The texture of the holders.
    pub skin: String,
    /// The state of the ropes: 0 new, 1 worn, 2 black, 3 tarnished.
    pub wires: Option<u8>,
}

impl Earthing {
    /// The holder on a pole.
    pub fn holder(&self, pole: &str) -> Holder {
        let found = self.holders.iter().find(|holder| holder.pole == pole);
        found.cloned().unwrap_or_else(|| Holder {
            pole: pole.to_owned(),
            ..Holder::default()
        })
    }
}

/// How a disconnector stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Switch {
    /// It joins the two places.
    #[default]
    Closed,
    /// It doesn't.
    Open,
    /// It doesn't, and the second place is joined to the rails.
    Earthed,
}

impl Switch {
    /// By the number an event gives.
    pub fn numbered(state: i32) -> Self {
        match state {
            1 => Self::Open,
            2 => Self::Earthed,
            _ => Self::Closed,
        }
    }
}

/// `disconnector`: joins two places of chains, or a chain to the cable of a feeder.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Disconnector {
    /// Its head. Events switch it by its name.
    pub head: Head,
    /// Its number on the plan.
    pub number: String,
    /// How it stands when the scenery starts.
    pub state: Switch,
    /// The chain and the suspension of the first place.
    pub from: [String; 2],
    /// Those of the second one, or `cable` and the disconnector the cable goes to, `-` for that of a feeder.
    pub to: [String; 2],
    /// The card of what is drawn of it. Empty: nothing.
    pub card: String,
    /// The suspension on whose pole it is. Empty: the first place.
    pub on: String,
    /// The height of its clamps over the rail head, metres. Negative: over the top of the pole.
    pub height: f64,
    /// Where its leads meet the wires, metres from the pole of each place.
    pub leads: [f64; 2],
    /// On the other side of the pole.
    pub other_side: bool,
}

impl Default for Disconnector {
    fn default() -> Self {
        Self {
            head: Head {
                range_max: -1.0,
                ..Head::default()
            },
            number: String::new(),
            state: Switch::Closed,
            from: Default::default(),
            to: Default::default(),
            card: String::new(),
            on: String::new(),
            height: -1.0,
            leads: [1.5; 2],
            other_side: false,
        }
    }
}

impl Disconnector {
    /// It leads to a cable: that of a feeder, or one to another disconnector.
    pub fn is_feeder(&self) -> bool {
        self.to[0] == "cable"
    }

    /// The disconnector its cable is written to go to. None: that of a feeder, or there is no cable.
    pub fn cable_to(&self) -> Option<&str> {
        (self.is_feeder() && self.to[1] != "-").then_some(&*self.to[1])
    }
}

/// An outlet of a substation with its fast breaker.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outlet {
    /// Its name.
    pub name: String,
    /// The disconnector its cable goes to. Empty: to the nearest end of a span.
    pub disconnector: String,
    /// Amperes at which the breaker opens. 0: the usual ones.
    pub trip: f64,
    /// Seconds until it tries to close.
    pub reclose: f64,
    /// How many times it tries.
    pub repeat: i32,
    /// Seconds it stays open after that.
    pub lockout: f64,
    /// The breaker which opens with it, `substation.outlet`.
    pub partner: String,
}

/// `substation`: a substation, or a sectioning cabin.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Substation {
    /// Its head. The chains name it as what feeds them.
    pub head: Head,
    /// A cabin: a bus without a source.
    pub cabin: bool,
    /// Where it is.
    pub at: DVec3,
    /// Volts on its bus without a load.
    pub voltage: f64,
    /// Its inner resistance, ohms.
    pub internal: f64,
    /// It takes energy back.
    pub recuperation: bool,
    /// Its outlets.
    pub outlets: Vec<Outlet>,
}

impl Default for Substation {
    fn default() -> Self {
        Self {
            head: Head {
                range_max: -1.0,
                ..Head::default()
            },
            cabin: false,
            at: DVec3::ZERO,
            voltage: 3300.0,
            internal: 0.2,
            recuperation: false,
            outlets: Vec::new(),
        }
    }
}

impl Substation {
    /// Amperes at which the breaker of an outlet opens.
    pub fn trip(&self, outlet: &Outlet) -> f64 {
        match (outlet.trip > 0.0, self.cabin) {
            (true, _) => outlet.trip,
            (false, true) => 2400.0,
            (false, false) => 3000.0,
        }
    }
}

/// All a file says of a line.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    /// The texture of the entries which have none.
    pub skin: String,
    /// The suspensions.
    pub suspensions: Vec<Suspension>,
    /// The chains.
    pub chains: Vec<Chain>,
    /// The portals.
    pub gantries: Vec<Gantry>,
    /// The anchors.
    pub anchors: Vec<Anchor>,
    /// The ropes along the poles.
    pub earthings: Vec<Earthing>,
    /// The disconnectors.
    pub disconnectors: Vec<Disconnector>,
    /// The substations.
    pub substations: Vec<Substation>,
}

impl Plan {
    /// Moves everything, as an `origin` block does.
    pub fn shift(&mut self, by: DVec3) {
        for entry in &mut self.suspensions {
            let points = [
                &mut entry.at,
                &mut entry.rope,
                &mut entry.attach,
                &mut entry.spread,
            ];
            for point in points.into_iter().flatten() {
                *point += by;
            }
            if let Some(pole) = &mut entry.pole {
                pole.at += by;
            }
        }
        for anchor in &mut self.anchors {
            anchor.pole.at += by;
            anchor.toward += by;
        }
        for point in self.gantries.iter_mut().flat_map(|gantry| &mut gantry.points) {
            *point += by;
        }
        for station in &mut self.substations {
            station.at += by;
        }
    }
}
