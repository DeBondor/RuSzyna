// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/movement.cpp
//! The antennas of the train protection of a vehicle, one at each end, going along the tracks with it.

use rsz_core::{ByEnd, End};
use rsz_protection::etcs::EtcsMessage;
use serde::{Deserialize, Serialize};

use super::table::{Pass, TrackPoints};
use super::walk::RoutePlace;
use crate::follower::{Follower, Passage, Run};
use crate::network::Network;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Antenna {
    follower: Follower,
    /// How far it is past the end of the tracks, metres, positive to the front of the vehicle: it waits at the end until the
    /// vehicle has come back by as much.
    beyond: f64,
}

impl Antenna {
    fn go(&mut self, network: &Network, by: f64, run: &mut Run<'_>, passages: &mut Vec<Passage>) {
        let by = self.beyond + by;
        let left = self.follower.probe(network, by, run, passages);
        self.beyond = left.copysign(by);
    }
}

/// The antennas of a vehicle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Antennas(Option<ByEnd<Antenna>>);

impl Antennas {
    /// Forgets where they are: the vehicle was put somewhere else, or it has nothing to read points with. The next
    /// [`Antennas::follow`] places them anew.
    pub fn lift(&mut self) {
        self.0 = None;
    }

    /// Takes the antennas along with the vehicle, after its axles have moved by `moved` metres (positive to the front). What the one
    /// of the cab driven from (`cab`) passed over is returned; the other one only goes along.
    ///
    /// `front` is the front axle, `axles` the distance between the axles and `reach` how far an antenna is from the middle of the
    /// vehicle, metres: half its length less the place of the antenna behind the head.
    #[allow(clippy::too_many_arguments)]
    pub fn follow(
        &mut self,
        network: &Network,
        points: &TrackPoints,
        front: &Follower,
        axles: f64,
        reach: f64,
        moved: f64,
        cab: Option<End>,
        run: &mut Run<'_>,
    ) -> Vec<Pass> {
        if points.is_empty() || front.track().is_none() {
            self.lift();
            return Vec::new();
        }
        let Some(antennas) = &mut self.0 else {
            // where the axles are now. The way to the place isn't gone over
            let mut place = |end: End| {
                let mut antenna = Antenna {
                    follower: front.clone(),
                    beyond: 0.0,
                };
                let by = end.sign() * reach.max(0.0) - 0.5 * axles;
                antenna.go(network, by, run, &mut Vec::new());
                antenna
            };
            self.0 = Some(ByEnd::new(place(End::Front), place(End::Rear)));
            return Vec::new();
        };
        let mut passed = Vec::new();
        for end in End::BOTH {
            let mut passages = Vec::new();
            antennas[end].go(network, moved, run, &mut passages);
            if cab == Some(end) {
                passed = points.passed(&passages);
            }
        }
        passed
    }

    /// Where the antenna of a cab is, looking the way the cab does: from here the route ahead is asked for.
    pub fn place(&self, cab: End) -> Option<RoutePlace> {
        let follower = &self.0.as_ref()?[cab].follower;
        Some(RoutePlace {
            track: follower.track()?,
            path: Some(follower.path()),
            distance: follower.distance(),
            forwards: follower.forwards() == (cab == End::Front),
        })
    }
}

/// The time of the messages of the radio block centre of a train.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Radio {
    next: f64,
}

/// What the radio block centre does at a moment.
#[derive(Clone, Debug, PartialEq)]
pub enum Broadcast {
    /// It sends the authority of the route ahead: [`super::Trackside::radio_message`].
    Authority,
    /// It sends this.
    Message(Box<EtcsMessage>),
}

impl Radio {
    /// What the radio block centre with a number sends at a time of the simulation, seconds, each 2 s of a session. None: nothing now.
    ///
    /// `centre` gives the text of the memory cell `etcs_rbc_<number>`, if the scenery has one: `off` for a centre out of order,
    /// which leaves the train to lose the contact, `stop` for the emergency stop of all its trains (Ir-1b 18, 20).
    pub fn poll(&mut self, session: bool, now: f64, centre: Option<&str>) -> Option<Broadcast> {
        /// Between the messages, seconds.
        const PERIOD: f64 = 2.0;
        if !session {
            self.next = 0.0;
            return None;
        }
        // a time far ahead is one from before the clock was set back
        if now < self.next && self.next - now <= PERIOD {
            return None;
        }
        self.next = now + PERIOD;
        match centre.map(str::to_ascii_lowercase).as_deref() {
            Some("off") => None,
            Some("stop") => Some(Broadcast::Message(Box::new(EtcsMessage {
                from_radio: true,
                emergency_stop: true,
                ..EtcsMessage::default()
            }))),
            _ => Some(Broadcast::Authority),
        }
    }

    /// The name of the memory cell of a radio block centre.
    pub fn cell_name(centre: i32) -> String {
        format!("etcs_rbc_{centre}")
    }
}
