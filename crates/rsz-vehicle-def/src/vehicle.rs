// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/lifecycle.cpp, vehicle/dynamic/mmd.cpp
//! A vehicle of a scenery, with both of its files.

use std::io;

use rsz_text::{Diagnostics, Files, Location, RandomSource, Severity};

use crate::fiz::{FizDef, read_fiz};
use crate::macros::data;
use crate::mmd::{Mmd, Vehicle, read_mmd};

/// Which vehicle to read: what a scenery says of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VehicleSource<'v> {
    /// Its folder, empty or with a `/` at the end.
    pub folder: &'v str,
    /// Its type, which is the name of its files.
    pub type_name: &'v str,
    /// Its name.
    pub name: &'v str,
    /// Its skin, `none` for none.
    pub skin: &'v str,
}

data! {
    /// All that the files say of a vehicle.
    pub struct VehicleDef {
        /// Its folder, empty or with a `/` at the end.
        pub folder: String,
        /// Its type, which is the name of its files.
        pub type_name: String,
        /// How it drives.
        pub fiz: FizDef,
        /// How it looks and sounds, with its cabs. Without an `.mmd` it is the default, which has no models, and a fault.
        pub mmd: Mmd,
    }
}

/// Reads the `.fiz` and the `.mmd` of a vehicle. Only a missing `.fiz` is an error: a vehicle without an `.mmd` drives, but can't
/// be seen. The files may include one of a few others, drawn with `random` for each vehicle, or the one with its name or skin, so
/// two vehicles of a type may differ; without `random` the first of the others is taken.
pub fn read_vehicle(
    files: &dyn Files,
    source: VehicleSource,
    random: Option<&mut dyn RandomSource>,
    diagnostics: &Diagnostics,
) -> io::Result<VehicleDef> {
    let VehicleSource {
        folder,
        type_name,
        name,
        skin,
    } = source;
    let fiz = read_fiz(files, folder, &format!("{type_name}.fiz"), diagnostics)?;
    let vehicle = Vehicle {
        name,
        type_name,
        skin,
        fiz: &fiz,
    };
    let mmd = read_mmd(files, folder, &vehicle, random, diagnostics).unwrap_or_else(|error| {
        let at = Location::new(format!("{folder}{type_name}.mmd"), 0);
        diagnostics.report(Severity::Error, at, format!("{error}; the vehicle has no models"));
        Mmd {
            folder: folder.to_owned(),
            ..Mmd::default()
        }
    });
    Ok(VehicleDef {
        folder: folder.to_owned(),
        type_name: type_name.to_owned(),
        fiz,
        mmd,
    })
}

#[cfg(test)]
mod tests {
    use rsz_text::MemoryFiles;

    use super::*;

    const SOURCE: VehicleSource = VehicleSource {
        folder: "dynamic/fox/",
        type_name: "fox",
        name: "engine",
        skin: "red",
    };

    #[test]
    fn a_vehicle_has_both_files() {
        let mut files = MemoryFiles::default();
        assert!(read_vehicle(&files, SOURCE, None, &Diagnostics::default()).is_err());

        files.insert("dynamic/fox/fox.fiz", "Param. Category=train M=42200 Vmax=120\n");
        let diagnostics = Diagnostics::default();
        let blind = read_vehicle(&files, SOURCE, None, &diagnostics).unwrap();
        assert!(blind.mmd.models.main.is_empty());
        assert!(diagnostics.has_errors());

        files.insert(
            "dynamic/fox/fox.mmd",
            "models: fox_(p3).t3d endmodels locations: endlocations",
        );
        let fox = read_vehicle(&files, SOURCE, None, &Diagnostics::default()).unwrap();
        assert!((fox.fiz.body.empty_mass - 42200.0).abs() < 1e-9);
        assert_eq!(fox.mmd.models.main, "fox_red.t3d");
    }
}
