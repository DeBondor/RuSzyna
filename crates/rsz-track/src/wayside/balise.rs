// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/EtcsBalise.h, world/EtcsBalise.cpp
//! What a balise group of the ETCS transmits, in the data of its [`TrackPoint`], after the packets of UNISIG SUBSET-026
//! chapter 7 a scenery needs:
//!
//! ```text
//! kind signal, or a signal the point belongs to   the authority of the route the signal opens (packets 12, 21, 27), "stop if
//!                                                 in staff responsible" at a signal at stop (137)
//! release <km/h>, overlap <m>                     the release speed and the overlap of that authority (20 km/h, 50 m)
//! level 0|1|2|shp[,...], distance <m>,            a level transition order (41), the session with the radio block centre (42),
//! rbc <id>, ack <m>                               how far before the border it is to be acknowledged. More levels are in their
//!                                                 priority: a train takes the first one it is fitted for
//! condition <kind>:<from>:<length>[:<value>]      a track condition (39, 40, 67, 68)
//! tsr <km/h>:<from>:<length>[:<id>]               a temporary speed restriction (65)
//! tsrrevoke <id>                                  that restriction revoked (66)
//! mode os|sh|ls:<from>:<length>[:<km/h>]          a mode profile (80): on sight, shunting, limited supervision
//! text "<text>", textclass 1, textconfirm 1|2|3,  a text (72); an important one; to be acknowledged, with the service or the
//! textlength <m>                                  emergency brake; shown over the length
//! lx <id>:<from>:<length>:<km/h>[:<stop area>]    a level crossing not protected (88)
//! lxprotected <id>                                the same one protected
//! crossing disc[:<from>:<length>]                 a level crossing as the crossing warning disc of the group shows it
//! shunting signal|stop                            danger for shunting (132): by the signal of the group, or always
//! ```
//!
//! Distances are metres from the group, the way the trains it faces go. A key with a variant, `tsr@works 40:500:300`, is sent
//! only while the memory cell of the point has the text `works`; one with `route:<track>` only while the route set ahead goes
//! over that track.

use rsz_protection::AtpSystem;
use rsz_protection::etcs::{
    AreaMode, EtcsLevel, LevelCrossing, ModeArea, SpeedRestriction, TextConfirm, TrackCondition,
    TrackConditionKind, TrackText, curves::values,
};

use super::point::TrackPoint;
use crate::words::{atof, atoi, general};

/// The kind of a point of the ETCS which is a stop marker (W ETCS 10, W ETCS 11 of Ie-1), not a balise group: the radio block
/// centre ends the authority at the last one before an occupied block.
pub const MARKER: &str = "marker";
/// Between the balises of a group, metres.
pub const SPACING: f64 = 3.0;
/// Before a track, in the name of a variant sent by the route.
const ROUTE: &str = "route:";
/// The keys of the ETCS; others a point may have are kept as they are.
const KEYS: [&str; 19] = [
    "release",
    "overlap",
    "level",
    "distance",
    "rbc",
    "ack",
    "condition",
    "tsr",
    "mode",
    "text",
    "authority",
    "tsrrevoke",
    "textclass",
    "textconfirm",
    "textlength",
    "lx",
    "lxprotected",
    "shunting",
    "crossing",
];
/// The keys of the authority, which a variant doesn't change: the signal does.
const COMMON: [&str; 3] = ["release", "overlap", "authority"];

const CONDITIONS: [(TrackConditionKind, &str); 14] = [
    (TrackConditionKind::NonStoppingArea, "non_stopping"),
    (TrackConditionKind::TunnelStoppingArea, "tunnel_stopping"),
    (TrackConditionKind::SoundHorn, "sound_horn"),
    (TrackConditionKind::LowerPantograph, "lower_pantograph"),
    (TrackConditionKind::MainSwitchOff, "main_switch_off"),
    (TrackConditionKind::RadioHole, "radio_hole"),
    (TrackConditionKind::AirTightness, "air_tightness"),
    (TrackConditionKind::RegenerativeBrakeOff, "regenerative_brake_off"),
    (TrackConditionKind::EddyCurrentBrakeOff, "eddy_current_brake_off"),
    (
        TrackConditionKind::MagneticShoeBrakeOff,
        "magnetic_shoe_brake_off",
    ),
    (TrackConditionKind::BigMetalMasses, "big_metal_masses"),
    (TrackConditionKind::TractionSystem, "traction_system"),
    (TrackConditionKind::CurrentLimit, "current_limit"),
    (TrackConditionKind::StationPlatform, "platform"),
];

/// The names of the modes an area can have, and the speed of one which gives none, km/h.
const MODES: [(AreaMode, &str, f64); 3] = [
    (AreaMode::OnSight, "os", values::ON_SIGHT_SPEED),
    (AreaMode::Shunting, "sh", values::SHUNTING_SPEED),
    (
        AreaMode::LimitedSupervision,
        "ls",
        values::LIMITED_SUPERVISION_SPEED,
    ),
];

/// The name of a track condition in a scenery.
pub fn condition_name(kind: TrackConditionKind) -> &'static str {
    CONDITIONS
        .iter()
        .find(|(known, _)| *known == kind)
        .map_or("", |(_, name)| name)
}

/// The track condition of a name.
pub fn condition_named(name: &str) -> Option<TrackConditionKind> {
    CONDITIONS
        .iter()
        .find(|(_, known)| *known == name)
        .map(|(kind, _)| *kind)
}

/// Whether a condition takes a value: the traction system, the current, the side of a platform.
fn takes_value(kind: TrackConditionKind) -> bool {
    use TrackConditionKind::{CurrentLimit, StationPlatform, TractionSystem};
    matches!(kind, TractionSystem | CurrentLimit | StationPlatform)
}

/// An order to change the level.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelOrder {
    /// Of the highest priority.
    pub level: EtcsLevel,
    /// To the border, metres.
    pub distance: f64,
    /// The radio block centre, of level 2.
    pub rbc: i32,
    /// How far before the border the driver is asked to acknowledge, metres. None: as the order comes.
    pub acknowledge: Option<f64>,
    /// The levels of lower priority, in their order.
    pub alternatives: Vec<EtcsLevel>,
}

impl Default for LevelOrder {
    fn default() -> Self {
        Self {
            level: EtcsLevel::Level1,
            distance: 300.0,
            rbc: 1,
            acknowledge: None,
            alternatives: Vec::new(),
        }
    }
}

impl LevelOrder {
    /// Whether the level is one of those ordered.
    pub fn orders(&self, level: EtcsLevel) -> bool {
        self.level == level || self.alternatives.contains(&level)
    }
}

/// What a group tells a train in shunting.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shunting {
    /// Nothing.
    #[default]
    None,
    /// What its signal shows.
    Signal,
    /// To stop, always: the border of a shunting area.
    Stop,
}

/// What a balise group transmits. The distances are from the group.
#[derive(Clone, Debug, PartialEq)]
pub struct BaliseContent {
    /// The authority of the route ahead: a group at a signal.
    pub authority: bool,
    /// Of that authority, km/h.
    pub release_speed: f64,
    /// Of that authority, metres.
    pub overlap: f64,
    /// The change of the level.
    pub level_order: Option<LevelOrder>,
    /// The track conditions.
    pub conditions: Vec<TrackCondition>,
    /// The temporary speed restrictions.
    pub restrictions: Vec<SpeedRestriction>,
    /// The numbers of those revoked.
    pub revoked_restrictions: Vec<i32>,
    /// The mode profile.
    pub mode_areas: Vec<ModeArea>,
    /// The level crossings.
    pub level_crossings: Vec<LevelCrossing>,
    /// The text.
    pub text: TrackText,
    /// What it tells a train in shunting.
    pub shunting: Shunting,
    /// It tells the level crossing of its crossing warning disc.
    pub crossing_disc: bool,
    /// Where that crossing starts and how long it is, metres. None: where the memory cell of the disc says.
    pub crossing_place: Option<[f64; 2]>,
}

impl Default for BaliseContent {
    fn default() -> Self {
        Self {
            authority: false,
            release_speed: values::RELEASE_SPEED,
            overlap: 50.0,
            level_order: None,
            conditions: Vec::new(),
            restrictions: Vec::new(),
            revoked_restrictions: Vec::new(),
            mode_areas: Vec::new(),
            level_crossings: Vec::new(),
            text: TrackText::default(),
            shunting: Shunting::None,
            crossing_disc: false,
            crossing_place: None,
        }
    }
}

/// The name of a key and its variant, empty for what is always sent.
fn split_key(key: &str) -> (&str, &str) {
    key.split_once('@').unwrap_or((key, ""))
}

/// The parts of a value.
struct Parts<'a>(Vec<&'a str>);

impl<'a> Parts<'a> {
    fn new(value: &'a str) -> Self {
        Self(value.split(':').collect())
    }

    fn given(&self, index: usize) -> Option<f64> {
        let part = self.0.get(index).filter(|part| !part.is_empty())?;
        Some(atof(part))
    }

    fn number(&self, index: usize) -> f64 {
        self.given(index).unwrap_or(0.0)
    }

    fn whole(&self, index: usize) -> i32 {
        self.number(index) as i32
    }

    /// The original has a negative number for none.
    fn positive(&self, index: usize) -> Option<f64> {
        self.given(index).filter(|number| *number >= 0.0)
    }
}

impl BaliseContent {
    /// What a group sends with these variants in force: those of its memory cell and of the route.
    pub fn read<'a>(point: &TrackPoint, variants: impl IntoIterator<Item = &'a str>) -> Self {
        let mut content = Self {
            authority: point.signal.is_some() || point.kind == "signal",
            ..Self::default()
        };
        let mut level_given = content.take_variant(point, "");
        // each variant adds its lists to those always sent, and gives its level order and text instead of theirs
        for name in variants.into_iter().filter(|name| !name.is_empty()) {
            let mut variant = Self::default();
            if variant.take_variant(point, name) {
                content.level_order = variant.level_order;
                level_given = true;
            }
            content.conditions.append(&mut variant.conditions);
            content.restrictions.append(&mut variant.restrictions);
            content.mode_areas.append(&mut variant.mode_areas);
            content
                .revoked_restrictions
                .append(&mut variant.revoked_restrictions);
            content.level_crossings.append(&mut variant.level_crossings);
            if !variant.text.text.is_empty() {
                content.text = variant.text;
            }
        }
        // a distance without a level is no order
        content.level_order = content.level_order.filter(|_| level_given);
        content
    }

    /// The entries of one variant alone, for who edits them. An empty name: what is always sent.
    pub fn read_variant(point: &TrackPoint, variant: &str) -> Self {
        if variant.is_empty() {
            return Self::read(point, []);
        }
        let mut content = Self::default();
        let level_given = content.take_variant(point, variant);
        content.level_order = content.level_order.filter(|_| level_given);
        content
    }

    /// Whether one of the entries gives a level.
    fn take_variant(&mut self, point: &TrackPoint, variant: &str) -> bool {
        let mut level_given = false;
        for (key, value) in &point.data {
            let (name, of) = split_key(key);
            if of == variant && (variant.is_empty() || !COMMON.contains(&name)) {
                self.take(name, value);
                level_given |= name == "level";
            }
        }
        level_given
    }

    fn take(&mut self, key: &str, value: &str) {
        let parts = Parts::new(value);
        match key {
            "release" => self.release_speed = atof(value),
            "overlap" => self.overlap = atof(value),
            "authority" => self.authority = value != "0",
            "level" => self.take_levels(value),
            "distance" => self.order().distance = atof(value),
            "rbc" => self.order().rbc = atoi(value),
            "ack" => self.order().acknowledge = Some(atof(value)).filter(|distance| *distance >= 0.0),
            "condition" => {
                if let Some(kind) = condition_named(parts.0[0]) {
                    self.conditions.push(TrackCondition {
                        kind,
                        start: parts.number(1),
                        length: parts.number(2),
                        value: parts.whole(3),
                    });
                }
            }
            "tsr" => self.restrictions.push(SpeedRestriction {
                speed: parts.number(0),
                start: parts.number(1),
                length: parts.number(2),
                id: parts.whole(3),
            }),
            "tsrrevoke" => self.revoked_restrictions.push(atoi(value)),
            "mode" => {
                if let Some((mode, _, speed)) = MODES.iter().find(|(_, name, _)| *name == parts.0[0]) {
                    self.mode_areas.push(ModeArea {
                        mode: *mode,
                        start: parts.number(1),
                        length: parts.number(2),
                        speed: parts.given(3).unwrap_or(*speed),
                    });
                }
            }
            "lx" => self.level_crossings.push(LevelCrossing {
                id: parts.whole(0),
                start: parts.number(1),
                length: parts.number(2),
                protected: false,
                speed: parts.number(3),
                stop_area: parts.positive(4),
            }),
            "lxprotected" => self.level_crossings.push(LevelCrossing {
                id: parts.whole(0),
                protected: true,
                ..LevelCrossing::default()
            }),
            "shunting" => {
                self.shunting = match value {
                    "signal" => Shunting::Signal,
                    "stop" => Shunting::Stop,
                    _ => Shunting::None,
                }
            }
            "crossing" => {
                self.crossing_disc = parts.0[0] == "disc";
                if parts.0.len() > 1 {
                    /// The road over the track, metres, where only the start is given.
                    const LENGTH: f64 = 10.0;
                    let start = parts.positive(1);
                    self.crossing_place = start.map(|start| [start, parts.given(2).unwrap_or(LENGTH)]);
                }
            }
            "text" => value.clone_into(&mut self.text.text),
            "textclass" => self.text.important = atoi(value) != 0,
            "textconfirm" => {
                self.text.confirm = match atoi(value) {
                    ..=0 => TextConfirm::No,
                    1 => TextConfirm::Acknowledge,
                    2 => TextConfirm::ServiceBrake,
                    3.. => TextConfirm::EmergencyBrake,
                }
            }
            "textlength" => self.text.length = Some(atof(value)).filter(|length| *length >= 0.0),
            _ => {}
        }
    }

    fn order(&mut self) -> &mut LevelOrder {
        self.level_order.get_or_insert_default()
    }

    /// The levels in their priority, with commas between them; those not known, and those named twice, are left out.
    fn take_levels(&mut self, value: &str) {
        let mut levels: Vec<EtcsLevel> = Vec::new();
        for name in value.split(',') {
            let level = if name == "shp" {
                Some(EtcsLevel::Ntc)
            } else {
                EtcsLevel::named(name)
            };
            if let Some(level) = level.filter(|level| !levels.contains(level)) {
                levels.push(level);
            }
        }
        if let Some((first, others)) = levels.split_first() {
            let order = self.order();
            order.level = *first;
            order.alternatives = others.to_vec();
        }
    }

    /// Writes the content into a point: as what is always sent, with the kind of the point, or as one of its variants. Data of
    /// other keys and of the other variants stays.
    pub fn write(&self, point: &mut TrackPoint, variant: &str) {
        point.data.retain(|(key, _)| {
            let (name, of) = split_key(key);
            of != variant || !KEYS.contains(&name)
        });
        if variant.is_empty() {
            point.kind = if self.authority { "signal" } else { "info" }.into();
        }
        let mut add = |name: &str, value: String| {
            let key = if variant.is_empty() {
                name.to_owned()
            } else {
                format!("{name}@{variant}")
            };
            point.data.push((key, value));
        };
        if variant.is_empty() {
            if self.authority {
                add("release", general(self.release_speed));
                add("overlap", general(self.overlap));
            } else if point.signal.is_some() {
                // a group at a signal gives the authority unless told not to
                add("authority", "0".into());
            }
        }
        if let Some(order) = &self.level_order {
            let name = |level: EtcsLevel| {
                if level == EtcsLevel::Ntc {
                    "shp"
                } else {
                    level.name()
                }
            };
            let levels: Vec<_> = std::iter::once(order.level)
                .chain(order.alternatives.iter().copied())
                .map(name)
                .collect();
            add("level", levels.join(","));
            add("distance", general(order.distance));
            if order.orders(EtcsLevel::Level2) {
                add("rbc", order.rbc.to_string());
            }
            if let Some(acknowledge) = order.acknowledge {
                add("ack", general(acknowledge));
            }
        }
        let joined = |numbers: &[f64]| {
            numbers
                .iter()
                .map(|number| general(*number))
                .collect::<Vec<_>>()
                .join(":")
        };
        for condition in &self.conditions {
            let mut value = format!(
                "{}:{}",
                condition_name(condition.kind),
                joined(&[condition.start, condition.length])
            );
            if takes_value(condition.kind) {
                value += &format!(":{}", condition.value);
            }
            add("condition", value);
        }
        for restriction in &self.restrictions {
            let mut value = joined(&[restriction.speed, restriction.start, restriction.length]);
            if restriction.id != 0 {
                value += &format!(":{}", restriction.id);
            }
            add("tsr", value);
        }
        for id in &self.revoked_restrictions {
            add("tsrrevoke", id.to_string());
        }
        for crossing in &self.level_crossings {
            if crossing.protected {
                add("lxprotected", crossing.id.to_string());
                continue;
            }
            let mut value = format!(
                "{}:{}",
                crossing.id,
                joined(&[crossing.start, crossing.length, crossing.speed])
            );
            if let Some(area) = crossing.stop_area {
                value += &format!(":{}", general(area));
            }
            add("lx", value);
        }
        for area in &self.mode_areas {
            let name = MODES
                .iter()
                .find(|(mode, ..)| *mode == area.mode)
                .map_or("os", |(_, name, _)| name);
            add(
                "mode",
                format!("{name}:{}", joined(&[area.start, area.length, area.speed])),
            );
        }
        if !self.text.text.is_empty() {
            add("text", self.text.text.clone());
            if self.text.important {
                add("textclass", "1".into());
            }
            if self.text.confirm > TextConfirm::No {
                add("textconfirm", (self.text.confirm as i32).to_string());
            }
            if let Some(length) = self.text.length {
                add("textlength", general(length));
            }
        }
        match self.shunting {
            Shunting::None => {}
            Shunting::Signal => add("shunting", "signal".into()),
            Shunting::Stop => add("shunting", "stop".into()),
        }
        if self.crossing_disc {
            add(
                "crossing",
                self.crossing_place
                    .map_or("disc".into(), |place| format!("disc:{}", joined(&place))),
            );
        }
    }

    /// The bits of the packets it makes, about.
    fn bits(&self) -> usize {
        let mut bits = 0;
        if self.authority {
            // the authority, the speed profile, the gradients, stop if in staff responsible
            bits += 450;
        }
        if let Some(order) = &self.level_order {
            bits += if order.orders(EtcsLevel::Level2) { 175 } else { 60 };
        }
        if !self.conditions.is_empty() {
            bits += 50 + 35 * self.conditions.len();
        }
        bits += 70 * self.restrictions.len();
        bits += 30 * self.revoked_restrictions.len() + 75 * self.level_crossings.len();
        if !self.mode_areas.is_empty() {
            bits += 50 + 45 * self.mode_areas.len();
        }
        if !self.text.text.is_empty() {
            bits += 100 + 8 * self.text.text.len();
        }
        if self.shunting != Shunting::None {
            bits += 24;
        }
        if self.crossing_disc {
            bits += 75;
        }
        bits
    }

    fn is_critical(&self) -> bool {
        self.level_order.is_some() || !self.restrictions.is_empty() || !self.revoked_restrictions.is_empty()
    }
}

/// The track a variant of the route is sent for. None: a variant of the memory cell.
pub fn route_variant_track(variant: &str) -> Option<&str> {
    variant.strip_prefix(ROUTE).filter(|track| !track.is_empty())
}

/// The name of the variant sent as the route goes over a track.
pub fn route_variant(track: &str) -> String {
    format!("{ROUTE}{}", track.to_ascii_lowercase())
}

/// The names of the variants a point has, in the order they come first.
pub fn variants(point: &TrackPoint) -> Vec<&str> {
    let mut variants = Vec::new();
    for (key, _) in &point.data {
        let (name, variant) = split_key(key);
        if !variant.is_empty() && KEYS.contains(&name) && !variants.contains(&variant) {
            variants.push(variant);
        }
    }
    variants
}

/// Takes all the entries of a variant out of a point.
pub fn remove_variant(point: &mut TrackPoint, variant: &str) {
    if !variant.is_empty() {
        point.data.retain(|(key, _)| split_key(key).1 != variant);
    }
}

/// How many balises a group has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroupSize {
    /// The balises.
    pub count: usize,
    /// To miss it could be dangerous: a temporary restriction, a level transition (SUBSET-091 ETCS_TR07).
    pub critical: bool,
    /// It has an encoder of a signal or variants: a fixed and a switched balise.
    pub switchable: bool,
    /// Its content takes about so many bits, the largest of its variants with what is always sent.
    pub bits: usize,
}

/// The balises of a group: two where SUBSET-091 ETCS_TR07 asks for them or the group is switched, and as many as its content takes
/// at the 830 bits of the user data of a long telegram (SUBSET-036), eight at most (SUBSET-026 3.4.1). One for a point which isn't
/// of the ETCS.
pub fn group_size(point: &TrackPoint) -> GroupSize {
    const TELEGRAM: usize = 830;
    const MOST: usize = 8;
    if point.system != AtpSystem::Etcs {
        return GroupSize {
            count: 1,
            critical: false,
            switchable: false,
            bits: 0,
        };
    }
    let always = BaliseContent::read(point, []);
    let variants: Vec<_> = variants(point)
        .into_iter()
        .map(|variant| BaliseContent::read_variant(point, variant))
        .collect();
    let critical = always.is_critical() || variants.iter().any(BaliseContent::is_critical);
    let switchable = always.authority || !variants.is_empty();
    let bits = always.bits() + variants.iter().map(BaliseContent::bits).max().unwrap_or(0);
    let least = if critical || switchable { 2 } else { 1 };
    GroupSize {
        count: least.max(bits.div_ceil(TELEGRAM)).min(MOST),
        critical,
        switchable,
        bits,
    }
}

#[cfg(test)]
#[path = "balise_tests.rs"]
mod tests;
