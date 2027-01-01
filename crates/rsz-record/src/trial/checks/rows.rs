// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/scenarios/run.py (CHECKS)
//! The checks of the log of a vehicle.

use super::{Check, Found};
use crate::tape::TapeRow;

/// The check, or nothing if it isn't one of this log.
pub(super) fn judge(check: &Check, rows: &[TapeRow]) -> Option<Found> {
    let tape = Tape(rows);
    let found = match check {
        Check::Starts {
            min_speed,
            within,
            after,
        } => tape.starts(*min_speed, *within, *after),
        Check::MaxSpeed {
            limit,
            tolerance,
            from_distance,
            until_distance,
        } => tape.max_speed(*limit, *tolerance, *from_distance, *until_distance),
        Check::SecurityLight {
            min_distance,
            max_distance,
            after,
        } => tape.security_light(*min_distance, *max_distance, *after),
        Check::Brakes {
            min_pressure,
            moving_speed,
        } => tape.brakes(*min_pressure, *moving_speed),
        Check::TrainBrakeAlone {
            min_applications,
            moving_speed,
        } => tape.train_brake_alone(*min_applications, *moving_speed),
        Check::Stops { .. } => tape.stops(check),
        Check::StaysStopped {
            moving_speed,
            stop_speed,
        } => tape.stays_stopped(*moving_speed, *stop_speed),
        Check::Distance { min, max } => tape.distance(*min, *max),
        Check::Slips { within } => tape.slips(*within),
        Check::HoldsStill {
            moving_speed,
            stop_speed,
            max_distance,
        } => tape.holds_still(*moving_speed, *stop_speed, *max_distance),
        Check::EndsMoving { min_speed } => tape.ends_moving(*min_speed),
        Check::KeepsMoving {
            moving_speed,
            min_speed,
            until_distance,
            from_distance,
        } => tape.keeps_moving(*moving_speed, *min_speed, *from_distance, *until_distance),
        Check::StartsAgain {
            after,
            min_speed,
            within,
            max_rollback,
        } => tape.starts_again(*after, *min_speed, *within, *max_rollback),
        Check::SlipClears {
            moving_speed,
            stop_speed,
            within,
        } => tape.slip_clears(*moving_speed, *stop_speed, *within),
        Check::Traction {
            from_distance,
            to_distance,
            reaches,
            at_most,
            at_least,
        } => tape.traction((*from_distance, *to_distance), *reaches, *at_most, *at_least),
        Check::MasterController {
            from_distance,
            to_distance,
            at_most,
        } => tape.master_controller((*from_distance, *to_distance), *at_most),
        Check::TractionPower { max_kw, min_peak_kw } => tape.traction_power(*max_kw, *min_peak_kw),
        _ => return None,
    };
    Some(if rows.is_empty() {
        (false, "the physics log is missing or empty".to_owned())
    } else {
        found.unwrap_or_else(|fault| (false, fault))
    })
}

const OLD: &str = "the physics log has no speed of the vehicle, it is of an old version";

struct Tape<'a>(&'a [TapeRow]);

/// An `Err` is a check which failed for want of something.
type Judged = Result<Found, String>;

/// The largest by a number, the first of equal ones.
fn most<T>(items: impl Iterator<Item = T>, number: impl Fn(&T) -> f64) -> Option<T> {
    items.reduce(|best, one| if number(&one) > number(&best) { one } else { best })
}

impl<'a> Tape<'a> {
    fn moved_off(&self, speed: f64) -> Result<&'a [TapeRow], String> {
        let start = self.0.iter().position(|row| row.wheel_speed_kmh >= speed);
        let start = start.ok_or_else(|| format!("never reached {speed} km/h"))?;
        Ok(self.0.get(start..).unwrap_or_default())
    }

    /// The speed of the vehicle without its sign.
    fn speeds(&self) -> Result<Vec<f64>, String> {
        let speed = |row: &TapeRow| row.vehicle_speed_kmh.map(f64::abs);
        if self.0.first().and_then(speed).is_none() {
            return Err(OLD.to_owned());
        }
        Ok(self
            .0
            .iter()
            .map(|row| speed(row).unwrap_or(row.wheel_speed_kmh))
            .collect())
    }

    /// The way up to each row \[m\], from the speed of the vehicle: that of the wheels has their slipping in it, and a skid not.
    /// An old log has only the wheels.
    fn ways(&self) -> Vec<f64> {
        let speeds = self
            .speeds()
            .unwrap_or_else(|_| self.0.iter().map(|row| row.wheel_speed_kmh).collect());
        let mut way = 0.0;
        let mut ways = vec![0.0; self.0.len().min(1)];
        for (rows, speeds) in self.0.windows(2).zip(speeds.windows(2)) {
            if let ([before, now], [from, to]) = (rows, speeds) {
                way += (from + to) / 2.0 / 3.6 * (now.time - before.time);
                ways.push(way);
            }
        }
        ways
    }

    fn starts(&self, speed: f64, within: f64, after: Option<f64>) -> Judged {
        let early = || self.0.iter().take_while(|row| row.time <= within);
        if let Some(row) = early().find(|row| row.wheel_speed_kmh >= speed) {
            let detail = format!("reached {speed} km/h at t={:.1}s", row.time);
            return Ok(match after.filter(|after| row.time < *after) {
                Some(after) => (false, format!("{detail}, before {after}s")),
                None => (true, detail),
            });
        }
        let top = early().map(|row| row.wheel_speed_kmh).fold(0.0, f64::max);
        Err(format!(
            "top speed in the first {within}s was {top:.1} km/h, wanted {speed}"
        ))
    }

    /// Of the whole run, or of the part of it between two places of its way.
    fn max_speed(&self, limit: f64, tolerance: f64, from: Option<f64>, until: Option<f64>) -> Judged {
        let mut place = String::new();
        let mut rows: Vec<&TapeRow> = self.0.iter().collect();
        if from.is_some() || until.is_some() {
            let (first, last) = (from.unwrap_or_default(), until.unwrap_or(f64::INFINITY));
            let ways = self.ways();
            let run = ways.last().copied().unwrap_or_default();
            let here = self.0.iter().zip(&ways);
            rows = here
                .filter(|(_, way)| (first..=last).contains(*way))
                .map(|(row, _)| row)
                .collect();
            if rows.is_empty() || until.is_some_and(|until| run < until) {
                let wanted = until.unwrap_or(first);
                return Err(format!("travelled {run:.0} m only, wanted {wanted:.0} m"));
            }
            place = format!(" between {first:.0} and {last:.0} m");
        }
        let worst = most(rows.into_iter(), |row| row.wheel_speed_kmh).ok_or(OLD)?;
        let speed = worst.wheel_speed_kmh;
        let detail = format!(
            "top speed {speed:.1} km/h at t={:.1}s{place} (limit {limit} +{tolerance})",
            worst.time
        );
        Ok((speed <= limit + tolerance, detail))
    }

    /// The first metres don't count: the system tests itself as the cab is taken.
    fn security_light(&self, least: f64, most: f64, after: f64) -> Judged {
        let ways = self.ways();
        let came_on = self
            .0
            .windows(2)
            .zip(ways.iter().skip(1))
            .find(|(pair, way)| !pair[0].security && pair[1].security && **way > after);
        let (_, way) = came_on.ok_or("the light never came on")?;
        let detail = format!("the light came on after {way:.0} m (wanted {least} to {most})");
        Ok(((least..=most).contains(way), detail))
    }

    fn brakes(&self, pressure: f64, moving: f64) -> Judged {
        let rows = self.moved_off(moving)?;
        let braked = rows.iter().find(|row| row.brake_cylinder >= pressure);
        let row = braked
            .ok_or_else(|| format!("the brake cylinder never reached {pressure} bar after moving off"))?;
        let detail = format!(
            "brake cylinder {:.2} bar at t={:.1}s, v={:.1} km/h",
            row.brake_cylinder, row.time, row.wheel_speed_kmh
        );
        Ok((true, detail))
    }

    fn train_brake_alone(&self, wanted: usize, moving: f64) -> Judged {
        let mut applications = 0;
        for pair in self.0.windows(2) {
            let [before, now] = pair else { continue };
            if now.train_brake < 0.5 || now.wheel_speed_kmh <= moving {
                continue;
            }
            if before.train_brake < 0.5 {
                applications += 1;
            } else if now.local_brake > before.local_brake {
                return Err(format!(
                    "the local brake went from {:.1} to {:.1} at t={:.1}s, v={:.1} km/h, the train brake applied",
                    before.local_brake, now.local_brake, now.time, now.wheel_speed_kmh
                ));
            }
        }
        let detail = format!("{applications} application(s) of the train brake, wanted at least {wanted}");
        Ok((applications >= wanted, detail))
    }

    fn stops(&self, check: &Check) -> Judged {
        let Check::Stops {
            moving_speed,
            stop_speed,
            hold,
            min_distance,
            max_distance,
            max_time,
            nth,
        } = check
        else {
            return Err(OLD.to_owned());
        };
        let rows = self.moved_off(*moving_speed)?;
        let ways = self.ways();
        let ways = ways.get(ways.len() - rows.len()..).unwrap_or_default();
        let mut stopped: Option<(&TapeRow, f64)> = None;
        let (mut held, mut moving) = (0, true);
        for (row, way) in rows.iter().zip(ways) {
            if !moving {
                moving = row.wheel_speed_kmh >= *moving_speed;
                continue;
            }
            if row.wheel_speed_kmh > *stop_speed {
                stopped = None;
                continue;
            }
            let (at, place) = *stopped.get_or_insert((row, *way));
            if row.time - at.time < *hold {
                continue;
            }
            held += 1;
            if held < *nth {
                stopped = None;
                moving = false;
                continue;
            }
            let detail = format!("came to a stop at t={:.1}s after {place:.0} m", at.time);
            if min_distance.is_some_and(|least| place < least)
                || max_distance.is_some_and(|most| place > most)
            {
                let bound =
                    |bound: &Option<f64>| bound.map_or_else(|| "any".to_owned(), |bound| bound.to_string());
                return Err(format!(
                    "{detail}, wanted between {} and {} m",
                    bound(min_distance),
                    bound(max_distance)
                ));
            }
            if let Some(latest) = max_time.filter(|latest| at.time > *latest) {
                return Err(format!("{detail}, wanted by t={latest}s"));
            }
            return Ok((true, detail));
        }
        Err(if held > 0 {
            format!("stopped {held} times for {hold}s after moving off, wanted stop {nth}")
        } else {
            format!("did not stay below {stop_speed} km/h for {hold}s after moving off")
        })
    }

    fn stays_stopped(&self, moving: f64, still: f64) -> Judged {
        let rows = self.moved_off(moving)?;
        let stop = rows.iter().position(|row| row.wheel_speed_kmh <= still);
        let rows = stop
            .and_then(|stop| rows.get(stop..))
            .ok_or_else(|| format!("never came down to {still} km/h"))?;
        let (Some(stop), Some(last)) = (rows.first(), rows.last()) else {
            return Err(OLD.to_owned());
        };
        if let Some(row) = rows.iter().find(|row| row.wheel_speed_kmh > still) {
            return Err(format!(
                "stopped at t={:.1}s but moved again at t={:.1}s, v={:.1} km/h",
                stop.time, row.time, row.wheel_speed_kmh
            ));
        }
        Ok((
            true,
            format!(
                "stopped at t={:.1}s and stayed until t={:.1}s",
                stop.time, last.time
            ),
        ))
    }

    fn distance(&self, min: Option<f64>, max: Option<f64>) -> Judged {
        let way = self.ways().last().copied().unwrap_or(0.0);
        let fits = max.is_none_or(|max| way <= max) && min.is_none_or(|min| way >= min);
        let bounds = [
            min.map(|min| format!(">= {min}")),
            max.map(|max| format!("<= {max}")),
        ];
        let bounds: Vec<_> = bounds.into_iter().flatten().collect();
        Ok((
            fits,
            format!("travelled {way:.0} m (wanted {})", bounds.join(" ")),
        ))
    }

    fn slips(&self, within: Option<f64>) -> Judged {
        let mut rows = self
            .0
            .iter()
            .take_while(|row| within.is_none_or(|within| row.time <= within));
        let row = rows
            .find(|row| row.wheel_slip)
            .ok_or("the wheels never slipped")?;
        Ok((
            true,
            format!(
                "wheels slipping at t={:.1}s, v={:.1} km/h",
                row.time, row.wheel_speed_kmh
            ),
        ))
    }

    /// The place of the first row of the stop after moving off, by the speed of the vehicle.
    fn vehicle_stop(&self, speeds: &[f64], moving: f64, still: f64) -> Result<usize, String> {
        let start = speeds
            .iter()
            .position(|speed| *speed >= moving)
            .ok_or_else(|| format!("never reached {moving} km/h"))?;
        let stop = speeds.iter().skip(start).position(|speed| *speed <= still);
        stop.map(|stop| start + stop)
            .ok_or_else(|| format!("never came down to {still} km/h"))
    }

    fn holds_still(&self, moving: f64, still: f64, most_way: f64) -> Judged {
        let speeds = self.speeds()?;
        let stop = self.vehicle_stop(&speeds, moving, still)?;
        let ways = self.ways();
        let at = |index: usize| ways.get(index).copied().unwrap_or(0.0);
        let way = at(ways.len() - 1) - at(stop);
        let (Some(first), Some(last)) = (self.0.get(stop), self.0.last()) else {
            return Err(OLD.to_owned());
        };
        let after = self.0.iter().zip(&speeds).skip(stop + 1);
        let (top, when) =
            most(after, |(_, speed)| **speed).map_or((0.0, first.time), |(row, speed)| (*speed, row.time));
        let detail = format!(
            "stopped at t={:.1}s, then moved {way:.3} m in {:.0}s, top {top:.4} km/h at t={when:.1}s",
            first.time,
            last.time - first.time
        );
        Ok((way <= most_way, detail))
    }

    fn ends_moving(&self, speed: f64) -> Judged {
        let last = self.0.last().ok_or(OLD)?;
        let detail = format!(
            "last row t={:.1}s, v={:.1} km/h (wanted >= {speed})",
            last.time, last.wheel_speed_kmh
        );
        Ok((last.wheel_speed_kmh >= speed, detail))
    }

    fn keeps_moving(&self, moving: f64, least: f64, from: f64, until: f64) -> Judged {
        let speeds = self.speeds()?;
        let start = speeds
            .iter()
            .position(|speed| *speed >= moving)
            .ok_or_else(|| format!("never reached {moving} km/h"))?;
        let ways = self.ways();
        let travelled = ways.last().copied().unwrap_or(0.0);
        let span = self.0.iter().zip(speeds).zip(&ways).skip(start);
        let span = span.filter(|(_, way)| (from..=until).contains(*way));
        let low = most(span, |((_, speed), _)| -speed).filter(|_| travelled >= until);
        let ((row, speed), way) =
            low.ok_or_else(|| format!("travelled {travelled:.0} m only, wanted {until} m"))?;
        let detail = format!(
            "lowest speed {speed:.1} km/h at t={:.1}s after {way:.0} m (brake cylinder {:.2} bar), wanted >= {least} between \
             {from:.0} and {until} m",
            row.time, row.brake_cylinder
        );
        Ok((speed >= least, detail))
    }

    fn starts_again(&self, after: f64, speed: f64, within: f64, most_rollback: Option<f64>) -> Judged {
        let first = self.0.iter().position(|row| row.time >= after);
        let rows = first
            .and_then(|first| self.0.get(first..))
            .ok_or_else(|| format!("the physics log ends before t={after}s"))?;
        if let Some(row) = rows.first().filter(|row| row.wheel_speed_kmh > 1.0) {
            return Err(format!(
                "moving at {:.1} km/h at t={after}s, wanted standing",
                row.wheel_speed_kmh
            ));
        }
        let moved = rows
            .iter()
            .find(|row| row.wheel_speed_kmh > 1.0)
            .map(|row| row.time);
        let reached = rows
            .iter()
            .find(|row| row.wheel_speed_kmh >= speed)
            .map(|row| row.time);
        let mut detail = match moved {
            Some(moved) => format!("moved off (1 km/h) {:.1}s after t={after}s", moved - after),
            None => format!("didn't move off after t={after}s"),
        };
        detail += &match reached {
            Some(reached) => format!(", {speed} km/h after {:.1}s", reached - after),
            None => format!(", never reached {speed} km/h"),
        };
        let mut fits = reached.is_some_and(|reached| reached - after <= within);
        if let Some(most) = most_rollback {
            self.speeds()?;
            let end = reached.unwrap_or(after + within);
            let (mut way, mut back) = (0.0, 0.0_f64);
            for pair in rows.windows(2) {
                let [before, now] = pair else { continue };
                if now.time > end {
                    break;
                }
                let speeds = before.vehicle_speed_kmh.unwrap_or(0.0) + now.vehicle_speed_kmh.unwrap_or(0.0);
                way += speeds / 2.0 / 3.6 * (now.time - before.time);
                back = back.max(-way);
            }
            detail += &format!(", rolled back {back:.2} m (wanted <= {most})");
            fits &= back <= most;
        }
        Ok((fits, format!("{detail} (wanted {speed} km/h within {within}s)")))
    }

    fn slip_clears(&self, moving: f64, still: f64, within: f64) -> Judged {
        let speeds = self.speeds()?;
        let stop = self.vehicle_stop(&speeds, moving, still)?;
        let rows = self.0.get(stop..).unwrap_or_default();
        let stopped = rows.first().map_or(0.0, |row| row.time);
        let deadline = stopped + within;
        let mut late = rows.iter().filter(|row| row.time > deadline && row.wheel_slip);
        if let Some(row) = late.next() {
            return Err(format!(
                "stopped at t={stopped:.1}s, wheels still slipping at t={:.1}s ({} rows after the {within}s grace)",
                row.time,
                late.count() + 1
            ));
        }
        Ok((
            true,
            format!("stopped at t={stopped:.1}s, no slipping after t={deadline:.1}s"),
        ))
    }

    /// The rows between two places of the way, each with its place.
    fn between(&self, (from, to): (f64, f64)) -> Result<Vec<(f64, &'a TapeRow)>, String> {
        let ways = self.ways();
        let travelled = ways.last().copied().unwrap_or(0.0);
        let rows: Vec<_> = ways
            .into_iter()
            .zip(self.0)
            .filter(|(way, _)| (from..=to).contains(way))
            .collect();
        if rows.is_empty() {
            return Err(format!(
                "never got between {from} and {to} m (travelled {travelled:.0} m)"
            ));
        }
        Ok(rows)
    }

    fn traction(
        &self,
        span: (f64, f64),
        reaches: Option<f64>,
        at_most: Option<f64>,
        at_least: Option<f64>,
    ) -> Judged {
        let rows = self.between(span)?;
        let kilonewtons = |row: &TapeRow| row.traction_force / 1000.0;
        let top = most(rows.iter(), |(_, row)| kilonewtons(row)).ok_or(OLD)?;
        let low = most(rows.iter(), |(_, row)| -kilonewtons(row)).ok_or(OLD)?;
        let describe = |(way, row): &(f64, &TapeRow)| {
            format!(
                "{:.1} kN at {way:.0} m, t={:.1}s, v={:.1} km/h",
                kilonewtons(row),
                row.time,
                row.wheel_speed_kmh
            )
        };
        let detail = format!(
            "between {} and {} m the traction was {} at its lowest, {} at its highest",
            span.0,
            span.1,
            describe(low),
            describe(top)
        );
        let (top, low) = (kilonewtons(top.1), kilonewtons(low.1));
        let faults = [
            reaches
                .filter(|force| top < *force)
                .map(|force| format!("wanted it to reach {force} kN")),
            at_most
                .filter(|force| top > *force)
                .map(|force| format!("wanted at most {force} kN")),
            at_least
                .filter(|force| low < *force)
                .map(|force| format!("wanted at least {force} kN")),
        ];
        Ok(match faults.into_iter().flatten().next() {
            Some(fault) => (false, format!("{detail}; {fault}")),
            None => (true, detail),
        })
    }

    fn master_controller(&self, span: (f64, f64), at_most: i32) -> Judged {
        let rows = self.between(span)?;
        let (way, row) = most(rows.iter(), |(_, row)| f64::from(row.main_controller)).ok_or(OLD)?;
        let detail = format!(
            "between {} and {} m the master controller was at {} at most, at {way:.0} m, t={:.1}s (wanted at most {at_most})",
            span.0, span.1, row.main_controller, row.time
        );
        Ok((row.main_controller <= at_most, detail))
    }

    fn traction_power(&self, highest: f64, peak: Option<f64>) -> Judged {
        let speeds = self.speeds()?;
        let power = |(row, speed): &(&TapeRow, f64)| row.traction_force.abs() * speed / 3.6 / 1000.0;
        let top = most(self.0.iter().zip(speeds), power).ok_or(OLD)?;
        let kilowatts = power(&top);
        let detail = format!(
            "peak {kilowatts:.0} kW at t={:.1}s, v={:.1} km/h, {:.1} kN",
            top.0.time,
            top.1,
            top.0.traction_force / 1000.0
        );
        if kilowatts > highest {
            return Err(format!("{detail}, above {highest} kW"));
        }
        if let Some(least) = peak.filter(|least| kilowatts < *least) {
            return Err(format!("{detail}, below {least} kW"));
        }
        Ok((true, detail))
    }
}
