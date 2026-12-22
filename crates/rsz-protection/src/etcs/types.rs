// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/etcs/etcstypes.h, physics/etcs/etcstypes.cpp
//! The vocabulary of the ETCS on board: its levels and modes, the data of the train the driver enters, and what the track
//! tells it, as the system requirements (UNISIG SUBSET-026) name them.
//!
//! On board the distances are kept on the odometer of the train: metres its head ran, growing the way the cab driven from
//! faces. In a message of the track they are metres ahead of the head of the train as the message comes.

use serde::{Deserialize, Serialize};

/// The levels of the application of the ETCS. A level not entered yet is `None` where one is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EtcsLevel {
    /// A line without ETCS: the system supervises the ceiling speed of the train only.
    Level0,
    /// A line of a national system, run by its specific transmission module: SHP.
    Ntc,
    /// Balises at the signals give the movement authority.
    Level1,
    /// The radio block centre gives the movement authority.
    Level2,
}

impl EtcsLevel {
    /// The name in the scenery files and on the screens: `0`, `ntc`, `1`, `2`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Level0 => "0",
            Self::Ntc => "ntc",
            Self::Level1 => "1",
            Self::Level2 => "2",
        }
    }

    /// The level of the name, in any case.
    pub fn named(name: &str) -> Option<Self> {
        [Self::Level0, Self::Ntc, Self::Level1, Self::Level2]
            .into_iter()
            .find(|level| level.name().eq_ignore_ascii_case(name))
    }
}

/// The modes of the ETCS on board (SUBSET-026 4.4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum EtcsMode {
    /// NP: no power.
    #[default]
    NoPower,
    /// SB: powered, no mission started.
    StandBy,
    /// SR: no movement authority, the driver runs the train on sight of the signals.
    StaffResponsible,
    /// FS.
    FullSupervision,
    /// OS.
    OnSight,
    /// SH.
    Shunting,
    /// TR: the end of the authority passed, the emergency brake.
    Trip,
    /// PT: after a trip, acknowledged.
    PostTrip,
    /// SN: the national system (SHP) runs the train.
    NationalSystem,
    /// UN: level 0.
    Unfitted,
    /// IS: the system cut off by its switch.
    Isolation,
    /// SF.
    SystemFailure,
    /// NL: a locomotive in the train, not leading.
    NonLeading,
    /// LS: the driver obeys the signals, the system supervises the speeds only.
    LimitedSupervision,
}

impl EtcsMode {
    /// The abbreviation of the mode, as the display shows it: FS, SR, SN...
    pub fn name(self) -> &'static str {
        match self {
            Self::NoPower => "NP",
            Self::StandBy => "SB",
            Self::StaffResponsible => "SR",
            Self::FullSupervision => "FS",
            Self::OnSight => "OS",
            Self::Shunting => "SH",
            Self::Trip => "TR",
            Self::PostTrip => "PT",
            Self::NationalSystem => "SN",
            Self::Unfitted => "UN",
            Self::Isolation => "IS",
            Self::SystemFailure => "SF",
            Self::NonLeading => "NL",
            Self::LimitedSupervision => "LS",
        }
    }
}

/// The categories of the train the driver enters, as the Vectron offers them. Their order is that of the numbers of the
/// screens.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrainCategory {
    /// PASS 1.
    Passenger1,
    /// PASS 2.
    #[default]
    Passenger2,
    /// PASS 3.
    Passenger3,
    /// FP: freight, brake position P.
    FreightP,
    /// FG: freight, brake position G.
    FreightG,
}

impl TrainCategory {
    /// All of them, in the order of their numbers.
    pub const ALL: [Self; 5] = [
        Self::Passenger1,
        Self::Passenger2,
        Self::Passenger3,
        Self::FreightP,
        Self::FreightG,
    ];

    /// `PASS1`, `FP`...
    pub fn name(self) -> &'static str {
        match self {
            Self::Passenger1 => "PASS1",
            Self::Passenger2 => "PASS2",
            Self::Passenger3 => "PASS3",
            Self::FreightP => "FP",
            Self::FreightG => "FG",
        }
    }
}

/// The brake regime the driver enters.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BrakeRegime {
    /// Goods: slow acting.
    G,
    /// Passenger: quick acting.
    #[default]
    P,
}

/// The data of the train the driver enters at the start of a mission (SUBSET-026 3.18.3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrainData {
    /// What kind of a train it is, which its braking follows.
    pub category: TrainCategory,
    /// \[m\]
    pub length: f64,
    /// \[%\] lambda, the braked weight of the train against its weight.
    pub brake_percentage: f64,
    /// \[km/h\]
    pub max_speed: f64,
    /// The axle load category.
    pub axle_load: String,
    /// The air conditioning can be closed.
    pub airtight: bool,
    /// The loading gauge.
    pub loading_gauge: String,
}

impl Default for TrainData {
    fn default() -> Self {
        Self {
            category: TrainCategory::default(),
            length: 0.0,
            brake_percentage: 0.0,
            max_speed: 0.0,
            axle_load: "D4".into(),
            airtight: false,
            loading_gauge: "G1".into(),
        }
    }
}

impl TrainData {
    /// The length, the brake percentage and the speed are all entered.
    pub fn is_valid(&self) -> bool {
        self.length > 0.0 && self.brake_percentage > 0.0 && self.max_speed > 0.0
    }
}

/// A speed in force from a place on: of a static speed profile, of a temporary restriction, of a mode profile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpeedStep {
    /// \[m\]
    pub start: f64,
    /// \[km/h\], the speed in force from there on.
    pub speed: f64,
}

/// A gradient in force from a place on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GradientStep {
    /// \[m\]
    pub start: f64,
    /// Per mille, positive uphill.
    pub gradient: f64,
}

/// The modes the track may give an area of (packet 80).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AreaMode {
    #[default]
    /// The train runs on sight.
    OnSight,
    /// The train shunts, without an authority.
    Shunting,
    /// The driver obeys the signals.
    LimitedSupervision,
}

impl From<AreaMode> for EtcsMode {
    fn from(mode: AreaMode) -> Self {
        match mode {
            AreaMode::OnSight => Self::OnSight,
            AreaMode::Shunting => Self::Shunting,
            AreaMode::LimitedSupervision => Self::LimitedSupervision,
        }
    }
}

/// An area of a mode the track gives ahead (packet 80).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModeArea {
    /// The mode in the area.
    pub mode: AreaMode,
    /// \[m\]
    pub start: f64,
    /// \[m\]
    pub length: f64,
    /// \[km/h\] in the area.
    pub speed: f64,
}

impl Default for ModeArea {
    /// On sight at 40 km/h, as the PKP PLK has it (Ir-1b 2.26).
    fn default() -> Self {
        Self {
            mode: AreaMode::OnSight,
            start: 0.0,
            length: 0.0,
            speed: 40.0,
        }
    }
}

/// The track conditions (SUBSET-026 3.12.1, packets 39, 40, 67, 68): what the train is to do over a stretch of the track.
/// Their order is that of the numbers of the screens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum TrackConditionKind {
    /// The train is not to stop in it (a bridge, a tunnel).
    NonStoppingArea,
    /// The place to stop in a tunnel.
    TunnelStoppingArea,
    /// The horn is to be sounded.
    SoundHorn,
    /// A powerless section: the pantographs down.
    LowerPantograph,
    /// A powerless section: the main circuit breaker open (a neutral section).
    MainSwitchOff,
    /// No radio: the session isn't supervised.
    RadioHole,
    /// The air conditioning closed.
    AirTightness,
    /// The regenerative brake is not to be used.
    RegenerativeBrakeOff,
    /// The eddy current brake is not to be used.
    EddyCurrentBrakeOff,
    /// The magnetic shoe brake is not to be used.
    MagneticShoeBrakeOff,
    /// The balises can't be read reliably.
    BigMetalMasses,
    /// A change of the traction system, at its start; the value: 0 not fitted, 1 AC 25 kV, 2 AC 15 kV, 3 DC 3 kV, 4 DC
    /// 1.5 kV, 5 DC 600/750 V.
    TractionSystem,
    /// The current the train may draw, from its start; the value \[A\].
    CurrentLimit,
    /// The value: the side, 1 left, 2 right, 3 both.
    StationPlatform,
}

/// A track condition over a stretch of the track.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TrackCondition {
    /// What the train is to do.
    pub kind: TrackConditionKind,
    /// \[m\]
    pub start: f64,
    /// \[m\]; 0 for a change at a place (the traction system, the current).
    pub length: f64,
    /// What it means is said at the kind; 0 for the others.
    pub value: i32,
}

/// A temporary speed restriction (packet 65).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SpeedRestriction {
    /// \[m\]
    pub start: f64,
    /// \[m\]
    pub length: f64,
    /// \[km/h\]
    pub speed: f64,
    /// NID_TSR: a restriction of the same one replaces it, packet 66 revokes it; 0 for none: it replaces a restriction it
    /// overlaps.
    pub id: i32,
}

/// A level crossing (packet 88): one not protected is passed at its speed, after the train stopped before it where that's
/// asked for (SUBSET-026 3.12.5, 5.16).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LevelCrossing {
    /// NID_LX: a crossing of the same one replaces it.
    pub id: i32,
    /// \[m\]
    pub start: f64,
    /// \[m\]
    pub length: f64,
    /// Its warning devices work: it is passed as the line.
    pub protected: bool,
    /// \[km/h\] V_LX, of one not protected.
    pub speed: f64,
    /// \[m\] L_STOPLX in rear of its start the train stops in; `None`: no stop asked for.
    pub stop_area: Option<f64>,
}

/// Q_TEXTCONFIRM: what a text of the track asks for till it is acknowledged, once the train ran the length it is shown over.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum TextConfirm {
    /// Not to be acknowledged.
    #[default]
    No,
    /// To be acknowledged, without a brake.
    Acknowledge,
    /// The service brake till it is.
    ServiceBrake,
    /// The emergency brake till it is.
    EmergencyBrake,
}

/// A text message of the track (packet 72).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrackText {
    /// As it is shown.
    pub text: String,
    /// Q_TEXTCLASS: shown in bold with the sound, not as an auxiliary one.
    pub important: bool,
    /// What it asks of the driver.
    pub confirm: TextConfirm,
    /// \[m\] L_TEXTDISPLAY: shown until the train ran so far; `None`: until acknowledged, or 30 s.
    pub length: Option<f64>,
}

/// A level the track orders the train to change to, at a place.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LevelTransition {
    /// The level of the highest priority.
    pub level: EtcsLevel,
    /// \[m\] where the border lies.
    pub at: f64,
    /// The radio block centre to call, for level 2; `None`: the one the train has.
    pub rbc: Option<i32>,
    /// \[m\] in rear of the border the driver is asked to acknowledge a transition which needs it from (L_ACKLEVELTR);
    /// `None`: as the order comes.
    pub acknowledge_window: Option<f64>,
    /// The levels of lower priority than the level, in their order (the table of packet 41): a train not fitted for the
    /// level takes the first of them it is fitted for.
    pub alternatives: Vec<EtcsLevel>,
}

impl Default for LevelTransition {
    fn default() -> Self {
        Self {
            level: EtcsLevel::Level1,
            at: 0.0,
            rbc: None,
            acknowledge_window: None,
            alternatives: Vec::new(),
        }
    }
}

/// The movement authority: how far the train may go, at what speed it may reach that end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MovementAuthority {
    /// \[m\] EoA.
    pub end_of_authority: f64,
    /// \[km/h\] at the end: 0, or the speed of the limit of the authority (LoA).
    pub target_speed: f64,
    /// \[km/h\] the train may approach the end at, 0 for one worked out on board.
    pub release_speed: f64,
    /// \[m\] beyond the end, the overlap the release speed is worked out from.
    pub danger_point: f64,
}

/// What the track tells the train at a balise group (level 1) or by the radio (level 2), the distances ahead of the head of
/// the train as it comes. Only what is given replaces what the train has.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EtcsMessage {
    /// The balise group or the radio block centre, for the log.
    pub source: String,
    /// It came by the radio, not of a balise group.
    pub from_radio: bool,
    /// The movement authority.
    pub authority: Option<MovementAuthority>,
    /// The static speed profile from the place on, to the end of the authority.
    pub speed_profile: Vec<SpeedStep>,
    /// The gradients from the place on.
    pub gradients: Vec<GradientStep>,
    /// The areas of the mode profile (packet 80).
    pub mode_areas: Vec<ModeArea>,
    /// The track conditions.
    pub conditions: Vec<TrackCondition>,
    /// The temporary speed restrictions (packet 65).
    pub restrictions: Vec<SpeedRestriction>,
    /// NID_TSR of the restrictions revoked (packet 66).
    pub revoked_restrictions: Vec<i32>,
    /// The level crossings (packet 88).
    pub level_crossings: Vec<LevelCrossing>,
    /// A change of the level ahead (packet 41).
    pub level_transition: Option<LevelTransition>,
    /// A balise group at a signal at stop: a train in SR passing it trips.
    pub stop_if_in_staff_responsible: bool,
    /// A balise group of a shunting signal at stop, or of the border of a shunting area (packet 132).
    pub stop_if_in_shunting: bool,
    /// A text message for the driver, none for an empty text.
    pub text: TrackText,
    /// The radio block centre: an unconditional emergency stop (message 16); its next message without it revokes it
    /// (message 18).
    pub emergency_stop: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_are_named_in_any_case() {
        assert_eq!(EtcsLevel::named("NTC"), Some(EtcsLevel::Ntc));
        assert_eq!(EtcsLevel::named("2"), Some(EtcsLevel::Level2));
        assert_eq!(EtcsLevel::named("3"), None);
    }

    #[test]
    fn train_data_needs_all_three_figures() {
        let mut train = TrainData {
            length: 300.0,
            brake_percentage: 100.0,
            ..TrainData::default()
        };
        assert!(!train.is_valid());
        train.max_speed = 160.0;
        assert!(train.is_valid());
    }
}
