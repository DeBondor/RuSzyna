// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackCheck.h, world/TrackCheck.cpp, world/Track.cpp
//! The check of the geometry of the rail tracks of a scenery (`physics.trackcheck` of the original): what the criteria of derailment
//! and the plain rules of the track find suspicious, so that a faulty scenery can be told from a faulty simulation.
//!
//! The flags of damage are only counted, as sceneries set them for the jolts of a worn track. A curve without a speed limit is no
//! defect: drivers go by the signals and the timetable there.

use std::collections::BTreeMap;

use rsz_core::{TrackId, math};
use rsz_dynamics::derailment::{
    self, TrackState, VehicleClass, VehicleState, climbing_speed, overturning_speed,
};
use rsz_scenery::{TrackKind, Uneven, Way};

use crate::network::Network;
use crate::num::clamp;
use crate::words::general;

const KMH: f64 = 3.6;

/// A rail track as the check sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckedTrack {
    /// Its name.
    pub name: String,
    /// The speed limit, km/h. None: the track gives none.
    pub velocity: Option<f64>,
    /// The tightest radius of its curve, metres. 0: a straight one.
    pub radius: f64,
    /// The cant at its ends, millimetres, positive raising the right rail.
    pub cant: [f64; 2],
    /// Metres.
    pub gauge: f64,
    /// The flags of damage.
    pub damage: i32,
    /// A plain track. Of a switch only the unevenness, the most cant and the damage are looked at.
    pub plain: bool,
    /// How uneven it is.
    pub uneven: Uneven,
}

impl Default for CheckedTrack {
    fn default() -> Self {
        Self {
            name: String::new(),
            velocity: None,
            radius: 0.0,
            cant: [0.0; 2],
            gauge: 1.435,
            damage: 0,
            plain: true,
            uneven: Uneven::default(),
        }
    }
}

/// A vehicle the speed limits of curves are checked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Reference {
    /// Its name, for the messages.
    pub name: String,
    /// The vehicle, alone.
    pub vehicle: VehicleState,
}

impl Reference {
    /// The vehicles of the original: an EU07 (80 t, 15.9 m, bogies of 3 m) and a coach (40 t, 24.5 m, bogies of 2.5 m).
    pub fn defaults() -> Vec<Self> {
        let make = |name: &str, mass, length, axle_base, height, class| Self {
            name: name.to_owned(),
            vehicle: VehicleState {
                mass,
                axles: 4,
                length,
                axle_base,
                centre_of_gravity: derailment::default_centre_of_gravity(height, class),
                ..VehicleState::default()
            },
        };
        vec![
            make("EU07", 80_000.0, 15.915, 3.0, 4.348, VehicleClass::Powered),
            make("coach", 40_000.0, 24.5, 2.5, 4.05, VehicleClass::Unpowered),
        ]
    }
}

/// What counts as suspicious.
#[derive(Clone, Debug, PartialEq)]
pub struct Criteria {
    /// The vehicles.
    pub references: Vec<Reference>,
    /// A curve without a speed limit is told of when it takes the vehicles slower than this, km/h: the top speed of the EU07.
    pub unlimited_velocity: f64,
    /// Millimetres: 150 is the most of the Polish rules (Id-1), and a margin.
    pub most_cant: f64,
    /// The cant both ends of a straight track have, past which it is a cant without a curve, millimetres.
    pub straight_cant: f64,
    /// A curve tighter than this, metres,
    pub tight_radius: f64,
    /// with a speed limit over this, km/h.
    pub tight_velocity: f64,
    /// Of the unevenness, millimetres: Id-14 lets the poorest track have 28 mm.
    pub most_uneven: f64,
    /// Of one rail against the other, millimetres: 20 mm in class C of Id-14.
    pub most_cross: f64,
}

impl Default for Criteria {
    fn default() -> Self {
        Self {
            references: Reference::defaults(),
            unlimited_velocity: 125.0,
            most_cant: 160.0,
            straight_cant: 5.0,
            tight_radius: 40.0,
            tight_velocity: 40.0,
            most_uneven: 30.0,
            most_cross: 25.0,
        }
    }
}

/// What the check finds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Finding {
    /// The speed limit is over the speed a vehicle overturns at.
    Overturning,
    /// It is over the speed the flange of a vehicle climbs the rail at.
    Climbing,
    /// Both ends of a straight track have the same cant.
    CantOnStraight,
    /// Over the most cant.
    CantExcess,
    /// A very tight curve with a high speed limit.
    TightCurve,
    /// The unevenness is out of the plausible range.
    Uneven,
    /// No defect: a curve without a speed limit, which takes the vehicles slower than they go elsewhere.
    UnlimitedCurve,
}

impl Finding {
    /// Those which are defects.
    pub const DEFECTS: [Self; 6] = [
        Self::Overturning,
        Self::Climbing,
        Self::CantOnStraight,
        Self::CantExcess,
        Self::TightCurve,
        Self::Uneven,
    ];

    /// What the messages call it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Overturning => "overturning",
            Self::Climbing => "flange climbing",
            Self::CantOnStraight => "cant on a straight",
            Self::CantExcess => "cant too high",
            Self::TightCurve => "tight curve too fast",
            Self::Uneven => "uneven out of range",
            Self::UnlimitedCurve => "curve without a speed limit",
        }
    }

    /// Whether it is a defect of the scenery, rather than a note.
    pub fn is_defect(self) -> bool {
        self != Self::UnlimitedCurve
    }
}

/// What was found on a track.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Findings {
    /// The kinds, each once.
    pub kinds: Vec<Finding>,
    /// All of it in words. Empty for nothing.
    pub text: String,
    /// How fast a curve without a speed limit takes the vehicles, km/h, if it is told of.
    pub unlimited_speed: Option<f64>,
}

impl Findings {
    /// Whether there are none.
    pub fn is_empty(&self) -> bool {
        self.kinds.is_empty()
    }

    /// Whether one of them is a defect.
    pub fn is_defective(&self) -> bool {
        self.kinds.iter().any(|kind| kind.is_defect())
    }

    fn add(&mut self, kind: Finding, text: &str) {
        if !self.kinds.contains(&kind) {
            self.kinds.push(kind);
        }
        if !self.text.is_empty() {
            self.text += "; ";
        }
        self.text += text;
    }
}

impl CheckedTrack {
    fn curve(&self) -> TrackState {
        // with the cant both ends have at the least
        let cant = self.cant[0].abs().min(self.cant[1].abs());
        let share = cant / (1000.0 * derailment::contact_spacing(self.gauge));
        TrackState {
            radius: self.radius,
            cant: math::asin(clamp(share, 0.0, 1.0)),
            gauge: self.gauge,
            ..TrackState::default()
        }
    }

    /// The speeds, km/h, a vehicle overturns at in the curve and climbs the rail at.
    fn critical(&self, reference: &Reference) -> (Option<f64>, Option<f64>) {
        let curve = self.curve();
        let centre = reference.vehicle.centre_of_gravity;
        let overturning = overturning_speed(curve.radius, curve.cant, centre, curve.gauge) * KMH;
        let climbing = climbing_speed(&reference.vehicle, &curve).map(|speed| speed * KMH);
        (Some(overturning).filter(|speed| *speed > 0.0), climbing)
    }

    fn check_limit(&self, limit: f64, criteria: &Criteria, found: &mut Findings) {
        for reference in &criteria.references {
            let (overturning, climbing) = self.critical(reference);
            for (kind, what, speed) in [
                (Finding::Overturning, "overturning", overturning),
                (Finding::Climbing, "flange climbing", climbing),
            ] {
                if let Some(speed) = speed.filter(|speed| limit > *speed) {
                    let name = &reference.name;
                    let text = format!(
                        "speed limit {limit:.0} km/h over the {what} speed of {name} {speed:.0} km/h"
                    );
                    found.add(kind, &text);
                }
            }
        }
    }

    fn check_unlimited(&self, criteria: &Criteria, found: &mut Findings) {
        let mut slowest = criteria.unlimited_velocity;
        let mut what = None;
        for reference in &criteria.references {
            let (overturning, climbing) = self.critical(reference);
            for (kind, speed) in [("overturning", overturning), ("flange climbing", climbing)] {
                if let Some(speed) = speed.filter(|speed| *speed < slowest) {
                    slowest = speed;
                    what = Some(format!("the {kind} speed of {}", reference.name));
                }
            }
        }
        if let Some(what) = what {
            found.unlimited_speed = Some(slowest);
            let text = format!(
                "no speed limit set (not a defect): the curve takes at most {slowest:.0} km/h, {what}"
            );
            found.add(Finding::UnlimitedCurve, &text);
        }
    }

    /// The values of the unevenness past the range.
    fn uneven_excess(&self, criteria: &Criteria) -> Vec<String> {
        let uneven = &self.uneven;
        let most = criteria.most_uneven;
        [
            ("value", Some(uneven.value), most),
            ("up", uneven.up, most),
            ("side", uneven.side, most),
            ("cross", uneven.cross, criteria.most_cross),
            ("dip", uneven.dip, most),
            ("branch", uneven.branch, most),
            ("branch up", uneven.branch_up, most),
            ("branch side", uneven.branch_side, most),
        ]
        .into_iter()
        .filter_map(|(name, value, most)| {
            let value = f64::from(value?);
            (value > most).then(|| format!("{name} {}", general(value)))
        })
        .collect()
    }

    /// Checks the track.
    pub fn check(&self, criteria: &Criteria) -> Findings {
        let mut found = Findings::default();
        let curved = self.radius > 0.0;
        let [first, last] = self.cant;
        if self.plain {
            match self.velocity {
                // a closed track isn't gone along
                Some(limit) if curved && limit > 0.0 => self.check_limit(limit, criteria, &mut found),
                None if curved => self.check_unlimited(criteria, &mut found),
                _ => {}
            }
            // held over the whole of a straight track: a transition has it at one end only
            let over = |cant: f64| cant.abs() > criteria.straight_cant;
            if !curved && over(first) && over(last) && first * last > 0.0 {
                let text = format!("cant {first:.0} / {last:.0} mm on a straight track");
                found.add(Finding::CantOnStraight, &text);
            }
            if let Some(limit) = self.velocity
                && curved
                && limit > criteria.tight_velocity
                && self.radius < criteria.tight_radius
            {
                let text = format!(
                    "radius {:.0} m with a speed limit of {limit:.0} km/h",
                    self.radius
                );
                found.add(Finding::TightCurve, &text);
            }
        }
        let most = first.abs().max(last.abs());
        if most > criteria.most_cant {
            found.add(
                Finding::CantExcess,
                &format!("cant {most:.0} mm over {:.0} mm", criteria.most_cant),
            );
        }
        let excess = self.uneven_excess(criteria);
        if !excess.is_empty() {
            found.add(
                Finding::Uneven,
                &format!("uneven {} mm out of range", excess.join(", ")),
            );
        }
        if !found.is_empty() {
            let limit = self
                .velocity
                .map_or("none".to_owned(), |limit| format!("{limit:.0} km/h"));
            found.text += &format!(
                " (radius {:.0} m, cant {first:.0} / {last:.0} mm, speed limit {limit}, damage {})",
                self.radius, self.damage
            );
        }
        found
    }
}

/// What the check of a scenery found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    /// The tracks checked.
    pub tracks: usize,
    /// Those with a defect.
    pub suspicious: usize,
    /// The curves without a speed limit told of.
    pub unlimited: usize,
    /// The lowest speed one of them takes the vehicles at, km/h.
    pub slowest: Option<f64>,
    /// The tracks with each finding.
    pub counts: BTreeMap<Finding, usize>,
    /// The tracks with each value of the flags of damage, but for 0.
    pub damage: BTreeMap<i32, usize>,
}

impl Summary {
    /// The tracks with a finding.
    pub fn count(&self, kind: Finding) -> usize {
        self.counts.get(&kind).copied().unwrap_or(0)
    }

    /// Takes a track in, and gives what was found on it.
    pub fn add(&mut self, track: &CheckedTrack, criteria: &Criteria) -> Findings {
        self.tracks += 1;
        if track.damage != 0 {
            *self.damage.entry(track.damage).or_default() += 1;
        }
        let found = track.check(criteria);
        self.suspicious += usize::from(found.is_defective());
        if let Some(speed) = found.unlimited_speed {
            self.unlimited += 1;
            self.slowest = Some(self.slowest.map_or(speed, |slowest| slowest.min(speed)));
        }
        for kind in &found.kinds {
            *self.counts.entry(*kind).or_default() += 1;
        }
        found
    }

    /// The summary in words, three lines.
    pub fn lines(&self, criteria: &Criteria) -> [String; 3] {
        let counts = Finding::DEFECTS.map(|kind| format!("{} {}", kind.name(), self.count(kind)));
        let slowest = self
            .slowest
            .map(|slowest| format!(", the slowest at {slowest:.0} km/h"));
        let damage: Vec<_> = self
            .damage
            .iter()
            .map(|(flags, count)| format!("{flags} on {count}"))
            .collect();
        [
            format!(
                "{} rail tracks checked, {} suspicious: {}",
                self.tracks,
                self.suspicious,
                counts.join("; ")
            ),
            format!(
                "curves without a speed limit: {} taking the reference vehicles under {:.0} km/h (not a defect){}",
                self.unlimited,
                criteria.unlimited_velocity,
                slowest.unwrap_or_default()
            ),
            format!(
                "damage flags: {}",
                if damage.is_empty() {
                    "none".to_owned()
                } else {
                    damage.join("; ")
                }
            ),
        ]
    }
}

impl Network {
    /// A track as the check sees it. None for one which isn't of a railway.
    pub fn checked(&self, track: TrackId) -> Option<CheckedTrack> {
        let owner = self
            .track(track)
            .filter(|owner| owner.way == Way::Rail && !owner.made)?;
        let plain = owner.kind == TrackKind::Plain;
        let path = owner.path(0);
        let gauge = f64::from(owner.width);
        let spacing = 1000.0 * derailment::contact_spacing(gauge);
        let velocity = self.velocity(track);
        Some(CheckedTrack {
            name: owner.name.as_deref().unwrap_or("(none)").to_owned(),
            velocity: (velocity >= 0.0).then_some(velocity),
            radius: if plain { path.tightest_radius() } else { 0.0 },
            cant: path.rolls().map(|roll| spacing * math::sin(f64::from(roll))),
            gauge,
            damage: self.state(track).damage,
            plain,
            uneven: owner.uneven.unwrap_or_default(),
        })
    }

    /// Checks all the rail tracks. `tell` gets those with findings.
    pub fn check_tracks(&self, criteria: &Criteria, mut tell: impl FnMut(TrackId, &Findings)) -> Summary {
        let mut summary = Summary::default();
        for track in (0..self.tracks().len()).map(TrackId::from) {
            if let Some(checked) = self.checked(track) {
                let found = summary.add(&checked, criteria);
                if !found.is_empty() {
                    tell(track, &found);
                }
            }
        }
        summary
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{Layout, at};
    use crate::{Settings, approx};

    fn curve(radius: f64, velocity: f64, cant: f64) -> CheckedTrack {
        CheckedTrack {
            name: "t1".into(),
            velocity: (velocity >= 0.0).then_some(velocity),
            radius,
            cant: [cant; 2],
            ..CheckedTrack::default()
        }
    }

    fn check(track: &CheckedTrack) -> Findings {
        track.check(&Criteria::default())
    }

    fn overturning(radius: f64) -> f64 {
        let eu07 = &Reference::defaults()[0].vehicle;
        overturning_speed(radius, 0.0, eu07.centre_of_gravity, 1.435) * KMH
    }

    #[test]
    fn the_vehicles_of_the_original() {
        let vehicles = Reference::defaults();
        assert_eq!(vehicles[0].name, "EU07");
        assert!(approx(vehicles[0].vehicle.centre_of_gravity, 1.65, 0.01));
        assert!(approx(vehicles[1].vehicle.centre_of_gravity, 1.42, 0.01));
        assert!(approx(overturning(300.0), 108.0, 0.02));
    }

    #[test]
    fn the_speed_limit_of_a_curve() {
        let critical = overturning(300.0);
        assert!(check(&curve(300.0, critical - 10.0, 0.0)).is_empty());
        let found = check(&curve(300.0, critical + 5.0, 0.0));
        assert!(found.kinds.contains(&Finding::Overturning) && found.is_defective());
        assert!(!found.kinds.contains(&Finding::UnlimitedCurve));
        assert!(found.text.contains("over the overturning speed of EU07"));
        assert!(found.text.contains("speed limit 113 km/h"));
        // the cant raises it, by as much as there is at the end with the less of it
        let mut track = curve(300.0, critical + 5.0, 100.0);
        assert!(check(&track).is_empty());
        track.cant[0] = 0.0;
        assert!(check(&track).kinds.contains(&Finding::Overturning));
        // a closed track, and a switch
        assert!(check(&curve(100.0, 0.0, 0.0)).is_empty());
        let mut switch = curve(150.0, 100.0, 0.0);
        switch.plain = false;
        assert!(check(&switch).is_empty());
    }

    #[test]
    fn a_curve_without_a_speed_limit() {
        let found = check(&curve(300.0, -1.0, 0.0));
        assert_eq!(found.kinds, [Finding::UnlimitedCurve]);
        assert!(!found.is_defective() && !Finding::UnlimitedCurve.is_defect());
        assert_eq!(found.unlimited_speed, Some(overturning(300.0)));
        let start = "no speed limit set (not a defect): the curve takes at most ";
        assert!(found.text.starts_with(start));
        assert!(found.text.contains(" km/h, the overturning speed of EU07"));
        assert!(found.text.contains("speed limit none"));
        assert!(check(&curve(600.0, -1.0, 0.0)).is_empty());
        // a loop of a tramway
        let found = check(&curve(30.0, -1.0, 0.0));
        assert_eq!(found.kinds, [Finding::UnlimitedCurve]);
        assert!(found.unlimited_speed.unwrap() < 40.0);
    }

    #[test]
    fn the_cant() {
        let found = check(&curve(0.0, 100.0, 60.0));
        assert_eq!(found.kinds, [Finding::CantOnStraight]);
        assert!(found.text.starts_with("cant 60 / 60 mm on a straight track"));
        let mut transition = curve(0.0, 100.0, 60.0);
        transition.cant[0] = 0.0;
        assert!(check(&transition).is_empty());
        assert!(check(&curve(0.0, 100.0, 4.0)).is_empty());
        assert_eq!(check(&curve(1000.0, 60.0, 170.0)).kinds, [Finding::CantExcess]);
        assert!(check(&curve(1000.0, 60.0, 150.0)).is_empty());
    }

    #[test]
    fn a_tight_curve_and_the_unevenness() {
        let tight = |radius, velocity| {
            check(&curve(radius, velocity, 0.0))
                .kinds
                .contains(&Finding::TightCurve)
        };
        assert_eq!(
            [tight(30.0, 50.0), tight(30.0, 30.0), tight(60.0, 50.0)],
            [true, false, false]
        );
        let mut track = curve(0.0, 100.0, 0.0);
        track.uneven = Uneven {
            value: 14.0,
            side: Some(20.0),
            cross: Some(20.0),
            ..Uneven::default()
        };
        assert!(check(&track).is_empty());
        (track.uneven.side, track.uneven.cross) = (Some(40.0), Some(26.0));
        let found = check(&track);
        assert_eq!(found.kinds, [Finding::Uneven]);
        assert!(found.text.starts_with("uneven side 40, cross 26 mm out of range"));
    }

    #[test]
    fn the_summary_of_a_scenery() {
        let mut tracks = [
            curve(300.0, 140.0, 0.0),
            curve(0.0, 100.0, 0.0),
            curve(0.0, 100.0, 50.0),
            curve(0.0, 100.0, 0.0),
            curve(30.0, -1.0, 0.0),
            curve(150.0, -1.0, 0.0),
        ];
        (tracks[1].damage, tracks[2].damage, tracks[3].damage) = (31, 31, 2);
        let criteria = Criteria::default();
        let mut summary = Summary::default();
        let texts: Vec<_> = tracks
            .iter()
            .map(|track| summary.add(track, &criteria).text)
            .collect();
        assert_eq!((summary.tracks, summary.suspicious, summary.unlimited), (6, 2, 2));
        assert_eq!(summary.slowest, Some(overturning(30.0)));
        assert_eq!(summary.count(Finding::Overturning), 1);
        assert_eq!(summary.count(Finding::TightCurve), 0);
        assert_eq!(summary.damage, BTreeMap::from([(2, 1), (31, 2)]));
        assert!(texts[0].starts_with("speed limit 140 km/h over the overturning speed of EU07"));
        assert!(texts[1].is_empty() && texts[3].is_empty());
        assert!(
            texts[2].starts_with("cant 50 / 50 mm on a straight track") && texts[2].ends_with("damage 31)")
        );
        let lines = summary.lines(&criteria);
        assert_eq!(
            lines[0],
            "6 rail tracks checked, 2 suspicious: overturning 1; flange climbing 0; cant on a straight 1; cant too high 0; \
             tight curve too fast 0; uneven out of range 0"
        );
        assert!(lines[1].starts_with(
            "curves without a speed limit: 2 taking the reference vehicles under 125 km/h (not a defect), the slowest at "
        ));
        assert_eq!(lines[2], "damage flags: 2 on 1; 31 on 2");
    }

    #[test]
    fn the_tracks_of_a_network() {
        let mut layout = Layout::default();
        let leaning = layout.plain("leaning", at(0.0, 0.0), at(0.0, 100.0));
        leaning.width = 1.435;
        // degrees: 1500 mm times its sine
        leaning.paths[0].whole.roll = [3.0; 2];
        layout.switch("sw", at(0.0, 100.0));
        let (network, _) = layout.build_with(Settings::default());
        let mut told = Vec::new();
        let summary = network.check_tracks(&Criteria::default(), |track, found| {
            told.push((track, found.clone()))
        });
        assert_eq!((summary.tracks, summary.suspicious), (2, 1));
        assert_eq!(told[0].0, TrackId(0));
        // the end joined to the switch has the mean of the two
        assert!(told[0].1.text.starts_with("cant 79 / "), "{}", told[0].1.text);
    }
}
