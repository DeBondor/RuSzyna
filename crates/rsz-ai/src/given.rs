// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/orders.cpp (PutTimetableText)
//! A timetable given as a text and not by the name of a file: by a script of the scenery.

use rsz_core::VehicleId;
use rsz_scenery::timetable::{Timetable, Unread};

use crate::crews::Drivers;
use crate::scene::{Around, DepartureCall, Timetables};
use crate::state::StopReason;

/// The name of the timetable for a driver, where the train has none it could go by.
const NAMELESS: &str = "timetable";

/// The one timetable there is now, whatever it is asked for by.
struct Given<'a> {
    timetable: &'a Timetable,
    others: &'a dyn Timetables,
}

impl Timetables for Given<'_> {
    fn timetable(&self, _: &str) -> Result<Timetable, Box<Unread>> {
        Ok(self.timetable.clone())
    }

    fn departure_call(&self, name: &str) -> Option<DepartureCall> {
        self.others.departure_call(name)
    }
}

impl Drivers {
    /// The driver in a vehicle goes by this timetable from now on, at this speed at first \[km/h\], 0 to wait. The computer goes on the way
    /// it drives, or the way of the cab it sits in, and takes its seat in the cab of that way. The recording of the departure is looked for
    /// by the name of the train. Returns false when nobody drives there.
    pub fn give_timetable(
        &mut self,
        around: &mut Around<'_>,
        vehicle: VehicleId,
        timetable: &Timetable,
        speed: f64,
    ) -> bool {
        let given = Given {
            timetable,
            others: around.timetables,
        };
        let mut around = Around {
            vehicles: &mut *around.vehicles,
            network: around.network,
            signs: &mut *around.signs,
            timetables: &given,
            settings: around.settings,
            clock: around.clock,
            brightness: around.brightness,
            grip: around.grip,
        };
        let name = match timetable.train.as_str() {
            "" | "none" => NAMELESS,
            name => name,
        };
        let given = self.with(&mut around, vehicle, |driver, scene| {
            if !driver.person {
                let sits = scene.body(driver.vehicle).map_or(0, |own| own.state.cab.occupied);
                driver.assignment.wanted_direction = match driver.assignment.direction {
                    0 => sits.signum() as i8,
                    direction => direction,
                };
                if driver.assignment.wanted_direction != 0 {
                    driver.activation(scene);
                }
            }
            let command = format!("Timetable:{name}");
            driver.put_command(scene, &command, [speed, 0.0], None, StopReason::Command)
        });
        given.unwrap_or(false)
    }
}
