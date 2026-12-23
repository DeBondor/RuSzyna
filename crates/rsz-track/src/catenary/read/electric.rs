// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_suspension.cpp
//! Reads the disconnectors and the substations.

use std::collections::HashSet;

use rsz_core::glam::DVec3;

use super::{Reader, number, point};
use crate::catenary::entry::{Chain, Condition, Connection, Disconnector, Head, Outlet, SectionInsulator, Substation, Suspension, Switch, Wreck};

impl Reader<'_, '_> {
    pub(super) fn disconnector(&mut self, head: Head) -> Disconnector {
        let mut entry = Disconnector {
            head,
            ..Disconnector::default()
        };
        while let Some(key) = self.key() {
            match key {
                "number" => self.next().unwrap_or_default().clone_into(&mut entry.number),
                "card" => self.next().unwrap_or_default().clone_into(&mut entry.card),
                "on" => self.next().unwrap_or_default().clone_into(&mut entry.on),
                "height" => entry.height = self.next().and_then(number).unwrap_or(entry.height),
                "other_side" => entry.other_side = true,
                "state" => match self.next() {
                    Some("closed") => entry.state = Switch::Closed,
                    Some("open") => entry.state = Switch::Open,
                    Some("earthed") => entry.state = Switch::Earthed,
                    Some(word) => {
                        let word = shown(word);
                        self.fail(&format!(
                            "unknown state \"{word}\" of a disconnector (closed, open or earthed)"
                        ));
                    }
                    None => {}
                },
                "from_at" | "to_at" => {
                    let at = self.next().and_then(number).filter(|at| at.abs() <= 200.0);
                    match at {
                        Some(at) => entry.leads[usize::from(key == "to_at")] = at,
                        None => self.fail(&format!(
                            "\"{key}\" needs a number of metres from the pole, up to a span either way"
                        )),
                    }
                }
                "from" | "to" => {
                    let place = [self.next(), self.next()].map(|word| word.unwrap_or_default().to_owned());
                    if key == "from" {
                        entry.from = place;
                    } else {
                        entry.to = place;
                    }
                }
                _ => self.unexpected("a disconnector"),
            }
        }
        if entry.head.name.is_empty() {
            self.fail("a disconnector needs a name (events switch it by the name)");
        }
        if entry.from[0].is_empty() || entry.to[0].is_empty() {
            self.fail(
                "a disconnector needs \"from <chain> <suspension>\" and \"to <chain> <suspension>\"",
            );
        }
        entry
    }

    pub(super) fn substation(&mut self, head: Head) -> Substation {
        let mut entry = Substation {
            head,
            ..Substation::default()
        };
        let mut placed = false;
        while let Some(key) = self.key() {
            match key {
                "cabin" => entry.cabin = true,
                "recuperation" => entry.recuperation = true,
                "at" => {
                    let place = [self.next(), self.next(), self.next()].map(|word| word.unwrap_or_default());
                    placed = point(&place).is_some();
                    match point(&place) {
                        Some(place) => entry.at = place,
                        None => self.fail("\"at\" needs three numbers"),
                    }
                }
                "voltage" => match self.next().and_then(number) {
                    Some(voltage) => entry.voltage = voltage,
                    None => self.fail("bad \"voltage\""),
                },
                "internal" => match self.next().and_then(number).filter(|ohms| *ohms > 0.0) {
                    Some(ohms) => entry.internal = ohms,
                    None => self.fail("bad \"internal\""),
                },
                "outlet" => {
                    let outlet = self.outlet();
                    entry.outlets.push(outlet);
                }
                _ => self.unexpected("a substation"),
            }
        }
        if entry.head.name.is_empty() {
            self.fail("a substation needs a name (the chains name it as their power source)");
        }
        if !placed {
            self.fail("a substation needs \"at <x> <y> <z>\"");
        }
        entry
    }

    pub(super) fn outlet(&mut self) -> Outlet {
        let mut outlet = Outlet {
            name: self.next().unwrap_or_default().to_owned(),
            disconnector: String::new(),
            trip: 0.0,
            reclose: 1.0,
            repeat: 3,
            lockout: 60.0,
            partner: String::new(),
        };
        while let Some(item) = self.source.peek() {
            if !["disconnector", "partner", "trip", "reclose", "lockout", "repeat"].contains(&item) {
                break;
            }
            self.source.next += 1;
            let word = self.next().unwrap_or_default();
            match (item, number(word)) {
                ("disconnector", _) => word.clone_into(&mut outlet.disconnector),
                ("partner", _) => word.clone_into(&mut outlet.partner),
                ("trip", Some(value)) => outlet.trip = value,
                ("reclose", Some(value)) => outlet.reclose = value,
                ("lockout", Some(value)) => outlet.lockout = value,
                (_, Some(value)) => outlet.repeat = value as i32,
                (_, None) => {
                    let reason = format!("bad \"{item}\" of outlet {}", outlet.name);
                    self.fail(&reason);
                    break;
                }
            }
        }
        outlet
    }
}
