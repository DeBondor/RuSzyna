// SPDX-License-Identifier: MPL-2.0
//! Black box recording, persistent odometers and training report export for one running drive.

use std::io;
use std::path::Path;

use rsz_core::PlayerId;
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::profile::{Drive as ProfileDrive, Drives, Vehicle as ProfileVehicle};
use rsz_launcher_core::text::Language;
use rsz_record::blackbox::{Keep, LocalTime};
use rsz_record::session::DriveSession;
use rsz_record::text::Language as RecordLanguage;
use rsz_sim::Simulation;
use rsz_sim::record::Begin;
use rsz_vehicle::odometer::{Day as OdometerDay, EXPIRY, Store as OdometerStore, file as odometer_file};
use rsz_vfs::UserDir;

/// File name for persisted vehicle odometers inside the player's profile folder.
const ODOMETERS_FILE: &str = "eu07_odometers.txt";

/// Keeps what a drive writes into the player's folder: the black box session, persistent odometers,
/// the drive log entry and exported HTML training reports.
pub(super) struct Drive {
    session: DriveSession,
    profile: Option<UserDir>,
    reports: Option<UserDir>,
    day: OdometerDay,
    vehicle: Option<ProfileVehicle>,
    finished: bool,
}

impl Drive {
    /// Starts recording the drive and loads persisted vehicle odometers from the player's profile folder.
    pub fn start(
        simulation: &mut Simulation,
        player: PlayerId,
        folders: Option<&Folders>,
        record_to_disk: bool,
        keep: Keep,
        version: &str,
    ) -> Self {
        let local = LocalTime::now();
        let day = OdometerDay::of(
            i32::from(local.year),
            u32::from(local.month),
            u32::from(local.day),
        )
        .unwrap_or_else(|| OdometerDay::of_unix_time(0));

        let recordings = folders
            .filter(|_| record_to_disk)
            .and_then(|folders| {
                folders
                    .recordings()
                    .inspect_err(|err| tracing::warn!("the recordings folder can't be opened: {err}"))
                    .ok()
            })
            .map(|dir| dir.root().to_path_buf());
        let profile = folders.and_then(|folders| {
            folders
                .profile()
                .inspect_err(|err| tracing::warn!("the profile folder can't be opened: {err}"))
                .ok()
        });
        let reports = folders.and_then(|folders| {
            folders
                .data
                .subfolder("reports")
                .inspect_err(|err| tracing::warn!("the reports folder can't be opened: {err}"))
                .ok()
        });

        let odometers = profile.as_ref().map(|dir| load_odometers(dir, day));
        let session = DriveSession::start(recordings, keep);
        let begin = Begin {
            player,
            folder: session.folder().map(Path::to_owned),
            local: session.local_time(),
            version: version.to_owned(),
            odometers,
        };
        if let Err(error) = simulation.begin_recording(&begin) {
            tracing::warn!("the black box can't be started: {error}");
        }

        Self {
            session,
            profile,
            reports,
            day,
            vehicle: None,
            finished: false,
        }
    }

    /// Remembers the last vehicle the player took controls of, for the profile drive log.
    pub fn note_vehicle(&mut self, vehicle: ProfileVehicle) {
        self.vehicle = Some(vehicle);
    }

    /// Exports the current drive's standalone HTML training report into the player's `reports/` folder.
    /// Returns the saved file name on success.
    pub fn export_report(&self, simulation: &mut Simulation, language: Language) -> Result<String, String> {
        let log = simulation
            .records_mut()
            .log()
            .ok_or_else(|| "no active recording".to_owned())?;
        let dir = self
            .reports
            .as_ref()
            .ok_or_else(|| "no player reports folder".to_owned())?;
        let name = self.session.default_report_name(&log.scenery);
        let path = dir.disk_path(&name).map_err(|err| err.to_string())?;
        let record_lang = match language {
            Language::Polish => RecordLanguage::Polish,
            Language::English => RecordLanguage::English,
        };
        self.session
            .write_report(&log, &path, record_lang, true)
            .map_err(|err| err.to_string())?;
        Ok(name)
    }

    /// Ends the recording, saves updated odometers, prunes old recordings and appends the drive to the profile log.
    pub fn finish(&mut self, simulation: &mut Simulation) {
        if self.finished {
            return;
        }
        self.finished = true;
        let Some(mut ended) = simulation.end_recording() else {
            return;
        };
        if let Some(profile) = &self.profile {
            save_odometers(profile, &mut ended.odometers, self.day);
            if ended.path.is_some() || ended.log.seconds >= 1.0 {
                let mut entry =
                    ProfileDrive::of_log(&ended.log, self.session.began_unix(), self.vehicle.clone());
                entry.recording = ended
                    .path
                    .as_deref()
                    .and_then(Path::file_name)
                    .map(|name| name.to_string_lossy().into_owned());
                if let Err(error) = Drives::open(profile.clone()).add_watched(&entry, &ended.log) {
                    tracing::warn!("the drive log can't be saved: {error}");
                }
            }
        }
        if let Err(error) = self.session.finish() {
            tracing::warn!("old recordings can't be pruned: {error}");
        }
    }
}

fn load_odometers(profile: &UserDir, day: OdometerDay) -> OdometerStore {
    let Ok(path) = profile.disk_path(ODOMETERS_FILE) else {
        return OdometerStore::default();
    };
    match odometer_file::load(&path, day) {
        Ok(store) => store,
        Err(error) if error.kind() == io::ErrorKind::NotFound => OdometerStore::default(),
        Err(error) => {
            tracing::warn!("the odometers can't be read: {error}");
            OdometerStore::default()
        }
    }
}

fn save_odometers(profile: &UserDir, store: &mut OdometerStore, day: OdometerDay) {
    let Ok(path) = profile.disk_path(ODOMETERS_FILE) else {
        return;
    };
    if let Err(error) = odometer_file::save(store, &path, day, EXPIRY) {
        tracing::warn!("the odometers can't be saved: {error}");
    }
}
