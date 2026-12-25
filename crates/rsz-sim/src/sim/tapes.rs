// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): utilities/physicslog.cpp (begin, append, stop), vehicle/ai/physicslog.cpp in the line, simulation/blackboxrecorder.cpp in a log of one vehicle
//! The physics of single vehicles written down as somebody asks for it, whether they have a driver or not. The logs of the drivers
//! are [`Simulation::log_physics`].

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};

use rsz_ai::physics_log::physics_line;
use rsz_core::VehicleId;
use rsz_record::tape::{Tapes, tape_file_name};

use super::{FRAME, Simulation};

/// Between two lines \[s\], as the drivers write them.
const LINE_EVERY: f64 = 0.05;
/// What has come goes to the disk once in so many frames: every two seconds.
const WRITTEN_EVERY: u64 = 100;

/// A log which came to its end.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EndedLog {
    /// The vehicle.
    pub vehicle: VehicleId,
    /// Its name.
    pub name: String,
    /// The file.
    pub path: PathBuf,
    /// What went wrong with it.
    pub fault: Option<String>,
}

struct Open {
    name: String,
    path: PathBuf,
    tapes: Tapes,
    timer: f64,
}

impl Open {
    fn close(self, vehicle: VehicleId, fault: Option<String>) -> EndedLog {
        let faults = self.tapes.close();
        EndedLog {
            vehicle,
            name: self.name,
            path: self.path,
            fault: fault.or_else(|| faults.into_iter().next().map(|(_, why)| why)),
        }
    }
}

/// The logs which are being written.
#[derive(Default)]
pub(crate) struct VehicleLogs {
    open: BTreeMap<VehicleId, Open>,
    ended: Vec<EndedLog>,
}

impl Drop for VehicleLogs {
    /// Their last lines are written, however the simulation ends.
    fn drop(&mut self) {
        for (vehicle, log) in std::mem::take(&mut self.open) {
            if let Some(fault) = log.close(vehicle, None).fault {
                tracing::warn!("the physics log of a vehicle: {fault}");
            }
        }
    }
}

impl Simulation {
    /// The line of now of the log of a vehicle. A driver has his own time and knows whose motors he works.
    fn line_of(&self, vehicle: VehicleId) -> Option<String> {
        let vehicles = &self.rail.vehicles;
        match self.rail.drivers.get(vehicle) {
            Some(driver) => driver.physics_line(vehicles),
            None => physics_line(vehicles, vehicle, vehicles.find_powered(vehicle), self.time()),
        }
    }

    /// Writes the physics of a vehicle into `<name>.dat` in a folder from now on, by the columns of the original; a log of that name is
    /// begun anew. Gives the file. Only for a vehicle this machine moves: of another one it doesn't know the forces.
    pub fn log_vehicle(&mut self, vehicle: VehicleId, folder: &Path) -> io::Result<PathBuf> {
        if let Some(log) = self.logs.open.get(&vehicle) {
            return Ok(log.path.clone());
        }
        let known = self.rail.vehicles.vehicle(vehicle);
        let known = known.filter(|known| !known.is_replica());
        let line = self.line_of(vehicle);
        let (Some(known), Some(line)) = (known, line) else {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                "the vehicle doesn't move here",
            ));
        };
        let name = known.name().to_owned();
        let mut tapes = Tapes::new(folder)?;
        // the file is there at once, or the reason why not
        tapes.add(&name, &line)?;
        tapes.hand_over();
        let path = folder.join(tape_file_name(&name));
        let log = Open {
            name,
            path: path.clone(),
            tapes,
            timer: 0.0,
        };
        self.logs.open.insert(vehicle, log);
        Ok(path)
    }

    /// Ends the log of a vehicle, and writes what is left of it. None: there is none.
    pub fn end_vehicle_log(&mut self, vehicle: VehicleId) -> Option<EndedLog> {
        Some(self.logs.open.remove(&vehicle)?.close(vehicle, None))
    }

    /// Where the physics of a vehicle is written to by now.
    pub fn vehicle_log(&self, vehicle: VehicleId) -> Option<&Path> {
        self.logs.open.get(&vehicle).map(|log| &*log.path)
    }

    /// The logs which ended by themselves since this was asked last: the vehicle is gone, or moved by another machine, or the disk
    /// fails.
    pub fn take_ended_logs(&mut self) -> Vec<EndedLog> {
        std::mem::take(&mut self.logs.ended)
    }

    /// The lines of a frame.
    pub(super) fn write_logs(&mut self) {
        if self.logs.open.is_empty() {
            return;
        }
        let writes = self.frame.is_multiple_of(WRITTEN_EVERY);
        for id in self.logs.open.keys().copied().collect::<Vec<_>>() {
            let moves_here = self
                .rail
                .vehicles
                .vehicle(id)
                .is_some_and(|own| !own.is_replica());
            let Some(log) = self.logs.open.get_mut(&id).filter(|_| moves_here) else {
                if let Some(log) = self.logs.open.remove(&id) {
                    self.logs.ended.push(log.close(id, None));
                }
                continue;
            };
            log.timer += FRAME;
            let is_due = log.timer > LINE_EVERY;
            if is_due {
                log.timer -= LINE_EVERY;
            }
            let line = if is_due { self.line_of(id) } else { None };
            let Some(log) = self.logs.open.get_mut(&id) else {
                continue;
            };
            let written = line.map_or(Ok(()), |line| log.tapes.add(&log.name, &line));
            if writes {
                log.tapes.hand_over();
            }
            if let Err(error) = written
                && let Some(log) = self.logs.open.remove(&id)
            {
                self.logs.ended.push(log.close(id, Some(error.to_string())));
            }
        }
    }
}
