// SPDX-License-Identifier: MPL-2.0
//! What stays of a drive in the player's folders: the recording of the black box, the odometers of the vehicles, the entry in the
//! log of drives and, when it is asked for, the report.

use std::path::Path;

use rsz_core::{Frame, PlayerId, Pose};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::profile::{Drive as ProfileDrive, Drives, Vehicle as ProfileVehicle};
use rsz_launcher_core::text::Language;
use rsz_record::blackbox::{CameraMode, Keep, View};
use rsz_record::session::DriveSession;
use rsz_record::text::Language as RecordLanguage;
use rsz_sim::Simulation;
use rsz_sim::record::{Begin, Ended};
use rsz_vehicle::odometer::{Day, EXPIRY, file as odometer_file};
use rsz_vfs::UserDir;

use crate::content::vehicle::VehicleKind;
use crate::world::Me;

/// The odometers in the folder of the profile, in the format of the original.
const ODOMETERS: &str = "eu07_odometers.txt";
/// The folder of the reports among the player's data.
const REPORTS: &str = "reports";
/// Shorter drives leave no entry in the log of drives: somebody only looked in \[s\]. Nor does one in which nothing was driven.
const SHORTEST: f64 = 1.0;

/// A drive which is being kept.
pub(super) struct Drive {
    session: DriveSession,
    profile: Option<UserDir>,
    reports: Option<UserDir>,
    /// None: they couldn't be read, so they aren't written either, or those of all earlier drives would be lost.
    odometers: Option<Day>,
    /// So many days the state of a vehicle stays there with the vehicle not driven.
    expiry: i32,
    vehicle: Option<ProfileVehicle>,
}

/// Where the player looks from, for the recording. `frame` is the pose of what they stand in.
pub(super) fn view(me: &Me, frame: Pose) -> View {
    let ahead =
        frame.rotation * rsz_walk::person::look(me.state.yaw, me.state.pitch) * rsz_core::glam::DVec3::Z;
    let vehicle = match me.state.frame {
        Frame::Vehicle(vehicle) => Some(vehicle),
        Frame::World => None,
    };
    View {
        mode: if me.driving.is_some() {
            CameraMode::Cab
        } else {
            CameraMode::Free
        },
        view: 0,
        vehicle,
        position: frame.to_parent(me.state.position),
        heading: ahead.x.atan2(ahead.z) as f32,
        pitch: ahead.y.clamp(-1.0, 1.0).asin() as f32,
    }
}

impl Drive {
    /// Begins to keep the drive of a player. What can't be opened is told of in the log and left out; the game goes on. Without folders
    /// there is only the log of the drive while it lasts, and without `keep` no recording is written.
    pub fn start(
        simulation: &mut Simulation,
        player: PlayerId,
        folders: Option<&Folders>,
        keep: Option<Keep>,
        version: &str,
    ) -> Self {
        let opened = |what: &str, folder: Result<UserDir, String>| {
            folder
                .inspect_err(|error| tracing::warn!("the folder of the {what} can't be opened: {error}"))
                .ok()
        };
        let recordings = folders.filter(|_| keep.is_some()).and_then(|folders| {
            opened(
                "recordings",
                folders.recordings().map_err(|error| error.to_string()),
            )
        });
        let profile = folders
            .and_then(|folders| opened("profile", folders.profile().map_err(|error| error.to_string())));
        let reports = folders.and_then(|folders| {
            let folder = folders.data.subfolder(REPORTS);
            opened("reports", folder.map_err(|error| error.to_string()))
        });
        let session = DriveSession::start(
            recordings.map(|folder| folder.root().to_path_buf()),
            keep.unwrap_or_default(),
        );
        let local = session.local_time();
        let day = Day::of(local.year.into(), local.month.into(), local.day.into());
        let store = (profile.as_ref()).zip(day).and_then(|(profile, day)| {
            let path = profile.disk_path(ODOMETERS).ok()?;
            odometer_file::load(&path, day)
                .inspect_err(|error| tracing::warn!("{error}"))
                .ok()
        });
        let odometers = day.filter(|_| store.is_some());
        let mut begin = Begin {
            player,
            folder: session.folder().map(Path::to_owned),
            local,
            version: version.to_owned(),
            odometers: store,
        };
        if let Err(error) = simulation.begin_recording(&begin) {
            tracing::warn!("the recording can't be written: {error}");
            // the log of the drive and the odometers don't need the file
            begin.folder = None;
            if let Err(error) = simulation.begin_recording(&begin) {
                tracing::warn!("nothing of the drive is kept: {error}");
            }
        }
        Self {
            session,
            profile,
            reports,
            odometers,
            expiry: EXPIRY,
            vehicle: None,
        }
    }

    /// So many days the states of the odometers stay with the vehicle not driven, 0 for ever.
    pub fn keep_odometers(&mut self, days: i32) {
        self.expiry = days;
    }

    /// Notes what is driven. The last vehicle counts.
    pub fn note_vehicle(&mut self, kind: &VehicleKind) {
        self.vehicle = Some(ProfileVehicle {
            folder: (kind.folder.trim_start_matches("dynamic/"))
                .trim_end_matches('/')
                .to_owned(),
            model: kind.type_name.clone(),
            skin: kind.skin.clone(),
            // as the library of the launcher names what it has no class for
            series: kind.type_name.to_uppercase(),
        });
    }

    /// Writes the report of the drive up to now. Gives the name of its file.
    pub fn export_report(&self, simulation: &mut Simulation, language: Language) -> Result<String, String> {
        let log = simulation.records_mut().log().ok_or("nothing is recorded")?;
        let folder = self.reports.as_ref().ok_or("there is no folder for it")?;
        let name = self.session.default_report_name(&log.scenery);
        let path = folder.disk_path(&name).map_err(|error| error.to_string())?;
        let language = match language {
            Language::Polish => RecordLanguage::Polish,
            Language::English => RecordLanguage::English,
        };
        self.session
            .write_report(&log, &path, language, true)
            .map_err(|error| error.to_string())?;
        Ok(name)
    }

    /// Ends the recording and writes down what stays. Gives the drive as it was.
    pub fn finish(self, simulation: &mut Simulation) -> Option<Ended> {
        let mut ended = simulation.end_recording()?;
        if let Some(profile) = &self.profile {
            if let Some(day) = self.odometers {
                let saved = profile
                    .disk_path(ODOMETERS)
                    .map_err(|error| error.to_string())
                    .and_then(|path| {
                        odometer_file::save(&mut ended.odometers, &path, day, self.expiry)
                            .map_err(|error| error.to_string())
                    });
                if let Err(error) = saved {
                    tracing::warn!("the odometers can't be kept: {error}");
                }
            }
            if ended.log.duration >= SHORTEST && self.vehicle.is_some() {
                let mut entry = ProfileDrive::of_log(&ended.log, self.session.began_unix(), self.vehicle);
                entry.recording = (ended.path.as_deref())
                    .and_then(Path::file_name)
                    .map(|name| name.to_string_lossy().into_owned());
                if let Err(error) = Drives::open(profile.clone()).add_watched(&entry, &ended.log) {
                    tracing::warn!("the drive can't be noted: {error}");
                }
            }
        }
        if let Err(error) = self.session.finish() {
            tracing::warn!("old recordings can't be cleared away: {error}");
        }
        Some(ended)
    }
}
