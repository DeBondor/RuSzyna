// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/doors.cpp
//! The doors, the passengers and the departure. What is said to the passengers is here; the rest is still to be written.

use rsz_vehicle::destination::Announcement;

use crate::driver::Driver;
use crate::scene::Scene;
use crate::told::Told;
use crate::unported::unported;

unported! {
    /// Closes the doors of a train which moves.
    "ai/doors.cpp: control_doors" fn control_doors() -> () = ();
    /// The conductor holds a door open for himself until the departure.
    "ai/doors.cpp: GuardOpenDoor" fn guard_opens_door() -> () = ();
    /// Sets off by himself after a long wait, or past a signal of the automatic block. Called by `pick_optimal_speed`.
    "ai/doors.cpp: check_departure" fn check_departure() -> () = ();
    /// How long the exchange of the passengers still takes, and the doors for it. Called by `adjust_speed_for_limits`.
    "ai/doors.cpp: check_load_exchange" fn check_load_exchange() -> () = ();
}

impl Driver {
    /// Says something to the passengers (`announce`).
    pub(crate) fn announce(&mut self, scene: &mut Scene<'_, '_>, what: Announcement) {
        self.service.announced = Some(what);
        if self.train.cargo {
            // nobody would hear it
            return;
        }
        let run = &self.service.run;
        let name = |what| run.station_said(what).unwrap_or_default().to_owned();
        let (station, destination) = (name(what), name(Announcement::Destination));
        scene.tell(
            self.vehicle,
            Told::Announcement {
                what,
                station,
                destination,
            },
        );
    }
}
