// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/scenarios/run.py (BLACKBOX_CHECKS)
//! The checks of the black box.

use std::collections::{BTreeMap, HashSet};
use std::f64::consts::{FRAC_PI_2, PI};

use super::{Check, Direction, Found, WantedDriver, map};
use crate::blackbox::{
    Coupling, CouplingFlags, DerailCause, DerailPhase, Derailment, Driver, Recording, VehicleNo, VehicleState,
};

pub(super) fn judge(check: &Check, black_box: &Recording, tested: &str) -> Found {
    let named = |name: &str| name.replace("{{vehicle}}", tested);
    let box_ = Judged { recording: black_box };
    let found = match check {
        Check::LeavesTrack { vehicle, .. } => box_.leaves_track(&named(vehicle), check),
        Check::DerailsAt {
            vehicle,
            point,
            max_distance,
        } => box_.derails_at(&named(vehicle), *point, *max_distance),
        Check::ConsistFolds { vehicles, .. } => box_.consist_folds(&named(vehicles), check),
        Check::Couples { vehicle, other } => box_.couples(&named(vehicle), &named(other)),
        Check::Parts {
            vehicle,
            other,
            before,
        } => box_.parts(&named(vehicle), &named(other), *before),
        Check::DriverChanges {
            vehicle,
            to,
            after,
            before,
        } => box_.driver_changes(&named(vehicle), *to, *after, *before),
        Check::StopsDriverless { vehicle, .. } => box_.stops_driverless(&named(vehicle), check),
        Check::Moves {
            vehicle,
            min_speed,
            direction,
        } => box_.moves(&named(vehicle), *min_speed, *direction),
        Check::OnTrack {
            vehicles,
            max_offset,
            max_detour,
            exclude,
        } => {
            let exclude = exclude
                .as_deref()
                .map(named)
                .filter(|exclude| !exclude.is_empty());
            map::on_track(
                black_box,
                &named(vehicles),
                exclude.as_deref(),
                *max_offset,
                *max_detour,
            )
        }
        Check::NoJumps { vehicle, max_jump } => box_.no_jumps(&named(vehicle), *max_jump),
        _ => Err("not a check of the black box".to_owned()),
    };
    found.unwrap_or_else(|fault| (false, fault))
}

type Result<T> = std::result::Result<T, String>;

struct Judged<'a> {
    recording: &'a Recording,
}

fn cause_name(cause: DerailCause) -> String {
    match cause {
        DerailCause::FlangeClimbed => "flange climbed".to_owned(),
        DerailCause::Overturned => "overturned".to_owned(),
        DerailCause::EndOfTrack => "end of track".to_owned(),
        DerailCause::PulledOff => "pulled off".to_owned(),
        DerailCause::Collision => "collision".to_owned(),
        DerailCause::Other(code) => code.to_string(),
    }
}

fn driver_name(driver: Driver) -> &'static str {
    match driver {
        Driver::None => "none",
        Driver::Human => "user",
        Driver::Computer => "ai",
        Driver::Other(_) => "unknown",
    }
}

fn end_name(side: u8) -> &'static str {
    if side == 0 { "front" } else { "rear" }
}

fn joined(detail: String, faults: Vec<String>) -> Found {
    if faults.is_empty() {
        (true, detail)
    } else {
        (false, format!("{detail}: {}", faults.join("; ")))
    }
}

type States = [(f64, VehicleState)];

/// The first state with this driver after one with another.
fn driver_change(states: &States, driver: Driver) -> Option<&(f64, VehicleState)> {
    let change = states
        .windows(2)
        .position(|pair| matches!(pair, [(_, was), (_, is)] if is.driver == driver && was.driver != driver));
    states.get(change? + 1)
}

fn way(from: &VehicleState, to: &VehicleState) -> f64 {
    from.position.as_dvec3().distance(to.position.as_dvec3())
}

fn speed(state: &VehicleState) -> f64 {
    f64::from(state.speed_kmh.abs())
}

impl Judged<'_> {
    fn number(&self, vehicle: &str) -> Result<VehicleNo> {
        self.recording
            .vehicle_named(vehicle)
            .ok_or_else(|| format!("the black box has no vehicle {vehicle}"))
    }

    fn name(&self, vehicle: Option<VehicleNo>) -> &str {
        vehicle
            .and_then(|vehicle| self.recording.vehicles.get(&vehicle))
            .map_or("", |vehicle| &vehicle.name)
    }

    fn states(&self, vehicle: &str) -> Result<&States> {
        let states = self.recording.states.get(&self.number(vehicle)?);
        states
            .map(Vec::as_slice)
            .ok_or_else(|| format!("the black box has no state of {vehicle}"))
    }

    fn no_jumps(&self, vehicle: &str, most: f64) -> Result<Found> {
        let states = self.states(vehicle)?;
        let jump = |pair: &[(f64, VehicleState)]| {
            let [(before, was), (after, is)] = pair else {
                return None;
            };
            let run = speed(was).max(speed(is)) / 3.6 * (after - before);
            Some((way(was, is) - run, *before, *after))
        };
        let worst = states.windows(2).filter_map(jump);
        let (jump, start, end) = worst
            .max_by(|one, other| one.0.total_cmp(&other.0))
            .ok_or_else(|| format!("the black box has a single state of {vehicle}"))?;
        let detail = format!(
            "{vehicle} moves at most {jump:.1} m more than its speed takes it, t={start:.1}-{end:.1}s"
        );
        Ok(if jump <= most {
            (true, detail)
        } else {
            (false, format!("{detail}: over {most} m"))
        })
    }

    fn derailment(&self, vehicle: VehicleNo, phase: DerailPhase, after: f64) -> Option<&Derailment> {
        let mut records = self.recording.derailments.iter();
        records.find(|record| record.vehicle == vehicle && record.phase == phase && record.time >= after)
    }

    fn couples(&self, vehicle: &str, other: &str) -> Result<Found> {
        let pair = (self.number(vehicle)?, self.number(other)?);
        let is_pair =
            |one, two: Option<VehicleNo>| two.is_some_and(|two| pair == (one, two) || pair == (two, one));
        // a coupling is always told by the same coupler: the record which coupled them, for as long as they stay so
        let mut made: BTreeMap<(VehicleNo, u8), &Coupling> = BTreeMap::new();
        let mut parted = None;
        for record in &self.recording.couplings {
            let coupler = (record.vehicle, record.side);
            if is_pair(record.vehicle, record.other) && record.flags.has(CouplingFlags::COUPLER) {
                made.entry(coupler).or_insert(record);
            } else if let Some(before) = made.remove(&coupler) {
                parted = Some((before.time, record.time));
            }
        }
        let Some(first) = made.values().min_by(|one, other| one.time.total_cmp(&other.time)) else {
            return Err(match parted {
                Some((made, parted)) => {
                    format!("{vehicle} and {other} coupled at t={made:.1}s but came apart at t={parted:.1}s")
                }
                None => format!(
                    "none of the {} coupling record(s) of the black box couples {vehicle} and {other}",
                    self.recording.couplings.len()
                ),
            });
        };
        if first.time <= 0.0 {
            return Err(format!(
                "{vehicle} and {other} were coupled when the recording started"
            ));
        }
        let detail = format!(
            "at t={:.1}s the {} coupler of {} coupled to the {} one of {}, coupling 0x{:02X}",
            first.time,
            end_name(first.side),
            self.name(Some(first.vehicle)),
            end_name(first.other_side),
            self.name(first.other),
            first.flags.0
        );
        Ok((true, detail))
    }

    fn parts(&self, vehicle: &str, other: &str, before: Option<f64>) -> Result<Found> {
        let pair = (self.number(vehicle)?, self.number(other)?);
        let let_go = |record: &&Coupling| {
            let two = record.previous_other;
            two.is_some_and(|two| pair == (record.vehicle, two) || pair == (two, record.vehicle))
                && record.previous_flags.has(CouplingFlags::COUPLER)
                && !record.flags.has(CouplingFlags::COUPLER)
        };
        let record = self.recording.couplings.iter().find(let_go);
        let record = record.ok_or_else(|| {
            let count = self.recording.couplings.len();
            format!("none of the {count} coupling record(s) of the black box parts {vehicle} and {other}")
        })?;
        if let Some(before) = before.filter(|before| record.time > *before) {
            return Err(format!(
                "{vehicle} and {other} came apart at t={:.1}s, after {before}s",
                record.time
            ));
        }
        let detail = format!(
            "at t={:.1}s the {} coupler of {} let go of {}, coupling 0x{:02X} before",
            record.time,
            end_name(record.side),
            self.name(Some(record.vehicle)),
            self.name(record.previous_other),
            record.previous_flags.0
        );
        Ok((true, detail))
    }

    fn driver_changes(
        &self,
        vehicle: &str,
        to: WantedDriver,
        after: f64,
        before: Option<f64>,
    ) -> Result<Found> {
        let states = self.states(vehicle)?;
        let wanted = to.driver();
        let to = driver_name(wanted);
        let (time, _) = driver_change(states, wanted).ok_or_else(|| {
            let first = states.first().map_or(Driver::None, |(_, state)| state.driver);
            format!(
                "{vehicle} starts with driver {} and never changes to {to}",
                driver_name(first)
            )
        })?;
        if *time < after || before.is_some_and(|before| *time > before) {
            let end = before.map_or_else(|| "end".to_owned(), |before| before.to_string());
            return Err(format!(
                "{vehicle} got driver {to} at t={time:.1}s, outside {after}..{end}"
            ));
        }
        if let Some((later, state)) = states
            .iter()
            .find(|(later, state)| later > time && state.driver != wanted)
        {
            let name = driver_name(state.driver);
            return Err(format!(
                "{vehicle} got driver {to} at t={time:.1}s but {name} at t={later:.1}s"
            ));
        }
        Ok((
            true,
            format!(
                "{vehicle} has driver {to} from t={time:.1}s to the end (t={:.1}s)",
                self.recording.last_look
            ),
        ))
    }

    fn stops_driverless(&self, vehicle: &str, check: &Check) -> Result<Found> {
        let Check::StopsDriverless {
            min_speed,
            within,
            stop_speed,
            max_creep,
            hold,
            min_deceleration,
            max_deceleration,
            ..
        } = check
        else {
            return Err("not this check".to_owned());
        };
        let states = self.states(vehicle)?;
        let left =
            driver_change(states, Driver::None).ok_or_else(|| format!("{vehicle} never loses its driver"))?;
        let from = speed(&left.1);
        let lost = format!("{vehicle} lost its driver at t={:.1}s at {from:.1} km/h", left.0);
        if from < *min_speed {
            return Err(format!("{lost}, below {min_speed}"));
        }
        let after = states
            .get(states.partition_point(|(time, _)| *time < left.0)..)
            .unwrap_or_default();
        let stop = after.iter().find(|(_, state)| speed(state) <= *stop_speed);
        let stop = match stop {
            Some(stop) if stop.0 - left.0 <= *within => stop,
            Some(stop) => {
                return Err(format!(
                    "{lost} and stood after {:.0}s (limit {within}s)",
                    stop.0 - left.0
                ));
            }
            None => return Err(format!("{lost} and stood never (limit {within}s)")),
        };
        // left alone until the recording ends, or a driver comes again
        let crewed = after
            .iter()
            .find(|(time, state)| *time > stop.0 && state.driver != Driver::None);
        let until = crewed.map_or(self.recording.last_look, |(time, _)| *time);
        let alone = if crewed.is_some() {
            "until a driver came"
        } else {
            "to the end"
        };
        if until - stop.0 < *hold {
            let more = until - stop.0;
            return Err(format!(
                "{vehicle} stood at t={:.1}s, with no driver for {more:.0}s more {alone} (hold {hold}s)",
                stop.0
            ));
        }
        let standing = || {
            after
                .iter()
                .filter(|(time, _)| (stop.0..=until).contains(time))
                .map(|(_, state)| state)
        };
        let fastest = standing().map(speed).fold(0.0, f64::max);
        let creep = standing().map(|state| way(state, &stop.1)).fold(0.0, f64::max);
        if fastest > *stop_speed || creep > *max_creep {
            return Err(format!(
                "{vehicle} stood at t={:.1}s, then moved {creep:.1} m at up to {fastest:.1} km/h with no driver",
                stop.0
            ));
        }
        let pairs = after.windows(2).filter_map(|pair| {
            if let [one, two] = pair {
                Some((one, two))
            } else {
                None
            }
        });
        let braked: f64 = pairs
            .filter(|(_, to)| to.0 <= stop.0)
            .map(|(from, to)| way(&from.1, &to.1))
            .sum();
        let stopped = format!("{lost}, stood {:.0}s and {braked:.0} m later", stop.0 - left.0);
        // a vehicle is listed once in a second, so the way is closer to the truth than the time
        let deceleration = if braked > 0.0 {
            (from / 3.6).powi(2) / (2.0 * braked)
        } else {
            f64::INFINITY
        };
        if min_deceleration.is_some_and(|least| deceleration < least)
            || max_deceleration.is_some_and(|most| deceleration > most)
        {
            let most = max_deceleration.map_or_else(|| "any".to_owned(), |most| most.to_string());
            let least = min_deceleration.unwrap_or(0.0);
            return Err(format!(
                "{stopped}: a mean deceleration of {deceleration:.2} m/s², outside {least}..{most}"
            ));
        }
        let more = until - stop.0;
        Ok((
            true,
            format!("{stopped} ({deceleration:.2} m/s²), moved {creep:.2} m in the {more:.0}s {alone}"),
        ))
    }

    fn moves(&self, vehicle: &str, least: f64, direction: Direction) -> Result<Found> {
        let states = self.states(vehicle)?;
        let (sign, name) = match direction {
            Direction::Front => (1.0, "front"),
            Direction::Rear => (-1.0, "rear"),
        };
        let speeds = || {
            states
                .iter()
                .map(|(time, state)| (*time, sign * f64::from(state.speed_kmh)))
        };
        let fastest = speeds().map(|(_, speed)| speed).fold(f64::NEG_INFINITY, f64::max);
        let (time, _) = speeds().find(|(_, speed)| *speed >= least).ok_or_else(|| {
            format!("{vehicle} never reaches {least} km/h {name} end leading, at most {fastest:.1}")
        })?;
        Ok((
            true,
            format!(
                "{vehicle} runs {name} end leading: {least} km/h at t={time:.1}s, up to {fastest:.1} km/h"
            ),
        ))
    }

    fn leaves_track(&self, vehicle: &str, check: &Check) -> Result<Found> {
        let Check::LeavesTrack {
            cause,
            min_offset,
            max_offset,
            min_distance,
            max_distance,
            lying,
            ..
        } = check
        else {
            return Err("not this check".to_owned());
        };
        let number = self.number(vehicle)?;
        let left = self
            .derailment(number, DerailPhase::LeftTrack, 0.0)
            .ok_or_else(|| {
                let others = self.recording.derailments.len();
                format!("{vehicle} never left the track ({others} derailment record(s))")
            })?;
        let name = cause_name(left.cause);
        let detail = format!(
            "{vehicle} left the track at t={:.1}s at {:.0} km/h ({name})",
            left.time,
            left.speed_kmh.abs()
        );
        let rest = self.derailment(number, DerailPhase::AtRest, left.time);
        let rest = rest.ok_or_else(|| format!("{detail}, and never came to rest"))?;
        let detail = format!(
            "{detail}, came to rest at t={:.1}s {:.1} m on, {:+.1} m from the axis of the track, roll {:+.0} deg{}",
            rest.time,
            rest.travelled,
            rest.offset,
            rest.roll.to_degrees(),
            if rest.lying { ", on its side" } else { "" }
        );
        let mut faults = Vec::new();
        if let Some(wanted) = cause.as_ref().filter(|cause| **cause != name) {
            faults.push(format!("derailed by {name}, wanted {wanted}"));
        }
        let (offset, travelled) = (f64::from(rest.offset.abs()), f64::from(rest.travelled));
        faults.extend(
            min_offset
                .filter(|least| offset < *least)
                .map(|least| format!("offset under {least} m")),
        );
        faults.extend(
            max_offset
                .filter(|most| offset > *most)
                .map(|most| format!("offset over {most} m")),
        );
        faults.extend(
            min_distance
                .filter(|least| travelled < *least)
                .map(|least| format!("went under {least} m")),
        );
        faults.extend(
            max_distance
                .filter(|most| travelled > *most)
                .map(|most| format!("went over {most} m")),
        );
        if lying.is_some_and(|lying| lying != rest.lying) {
            faults.push(
                if rest.lying {
                    "lying on its side"
                } else {
                    "upright"
                }
                .to_owned(),
            );
        }
        Ok(joined(detail, faults))
    }

    fn derails_at(&self, vehicle: &str, [x, z]: [f64; 2], most: f64) -> Result<Found> {
        let derailed = self.derailment(self.number(vehicle)?, DerailPhase::Derailed, 0.0);
        let derailed = derailed.ok_or_else(|| format!("{vehicle} never derailed"))?;
        let place = derailed.position;
        let apart = (place.x - x).hypot(place.z - z);
        let detail = format!(
            "{vehicle} derailed at t={:.1}s at {:.0} km/h with its middle at ({:.1}, {:.1}), {apart:.1} m from ({x}, {z})",
            derailed.time,
            derailed.speed_kmh.abs(),
            place.x,
            place.z
        );
        Ok(if apart <= most {
            (true, detail)
        } else {
            (false, format!("{detail}: over {most} m"))
        })
    }

    fn consist_folds(&self, vehicles: &str, check: &Check) -> Result<Found> {
        let Check::ConsistFolds {
            min_bend,
            min_folds,
            alternate,
            both_sides,
            ..
        } = check
        else {
            return Err("not this check".to_owned());
        };
        let names: Vec<_> = vehicles
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .collect();
        let rest =
            |name: &&str| self.derailment(self.recording.vehicle_named(name)?, DerailPhase::AtRest, 0.0);
        let rests: Vec<_> = names.iter().map(rest).collect();
        if rests.iter().all(Option::is_none) {
            return Err(format!("none of {} came to rest off the track", names.join(", ")));
        }
        // either way along: a vehicle may stand turned about in the train
        let bend = |first: &Derailment, second: &Derailment| {
            let turn = f64::from(second.heading) - f64::from(first.heading);
            ((turn + FRAC_PI_2).rem_euclid(PI) - FRAC_PI_2).to_degrees()
        };
        let bends: Vec<Option<f64>> = rests
            .windows(2)
            .map(|pair| {
                if let [Some(first), Some(second)] = pair {
                    Some(bend(first, second))
                } else {
                    None
                }
            })
            .collect();
        let folded = |bend: &Option<f64>| bend.filter(|bend| bend.abs() >= *min_bend);
        let folds = bends.iter().filter_map(folded).count();
        let sides: HashSet<bool> = rests
            .iter()
            .flatten()
            .filter(|rest| rest.offset.abs() > 0.5)
            .map(|rest| rest.offset > 0.0)
            .collect();
        let places: Vec<_> = names
            .iter()
            .zip(&rests)
            .map(|(name, rest)| match rest {
                None => format!("{name} on the track"),
                Some(rest) => {
                    let heading = rest.heading.to_degrees();
                    format!(
                        "{name} {:.0} m on, {:+.1} m, heading {heading:+.0} deg",
                        rest.travelled, rest.offset
                    )
                }
            })
            .collect();
        let shown: Vec<_> = bends
            .iter()
            .map(|bend| bend.map_or_else(|| "-".to_owned(), |bend| format!("{bend:+.0}")))
            .collect();
        let detail = format!("at rest: {}; bends {} deg", places.join("; "), shown.join(", "));
        let mut faults = Vec::new();
        if folds < *min_folds {
            faults.push(format!(
                "{folds} bend(s) of {min_bend} deg or more, wanted {min_folds}"
            ));
        }
        if *alternate {
            let pairs: Vec<_> = bends
                .windows(2)
                .filter_map(|pair| {
                    if let [one, two] = pair {
                        folded(one).zip(folded(two))
                    } else {
                        None
                    }
                })
                .collect();
            if pairs.is_empty() || pairs.iter().any(|(one, two)| one * two > 0.0) {
                faults.push("the bends don't alternate".to_owned());
            }
        }
        if *both_sides && sides.len() < 2 {
            faults.push("all on one side of the track".to_owned());
        }
        Ok(joined(detail, faults))
    }
}
