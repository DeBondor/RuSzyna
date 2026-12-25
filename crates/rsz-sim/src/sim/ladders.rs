// SPDX-License-Identifier: MPL-2.0
//! The ladder programs of vehicles, whose `.mmd` names their files: `ladderprogram:`.

use rsz_core::VehicleId;
use rsz_script::ladder::vehicle::{Ladders, VehicleLadder};
use rsz_vehicle::world::VehicleWorld;
use rsz_vfs::Vfs;

/// A program is at most so long, bytes.
const LONGEST: u64 = 256 << 10;

/// Gives those vehicles which have a program theirs, at its beginning. One which already runs isn't touched. A fault is told, and the
/// vehicle drives without its program.
pub(crate) fn put(
    ladders: &mut Ladders,
    vehicles: &VehicleWorld,
    files: &Vfs,
    ids: impl IntoIterator<Item = VehicleId>,
) {
    for id in ids {
        let Some(vehicle) = vehicles.vehicle(id).filter(|_| ladders.get(id).is_none()) else {
            continue;
        };
        let Some(path) = &vehicle.stock.mmd.internal.ladder else {
            continue;
        };
        let read = files.file(path).and_then(|file| file.read_limited(LONGEST));
        let text = match read {
            Ok(bytes) => String::from_utf8_lossy(&bytes).into_owned(),
            Err(error) => {
                tracing::warn!("{}: its ladder program can't be read: {error}", vehicle.name());
                continue;
            }
        };
        match VehicleLadder::new(&text) {
            Ok((ladder, faults)) => {
                for fault in faults {
                    tracing::warn!("{path}: {fault:?}");
                }
                ladders.put(id, ladder);
            }
            Err(error) => tracing::warn!("{path}: {error}"),
        }
    }
}
