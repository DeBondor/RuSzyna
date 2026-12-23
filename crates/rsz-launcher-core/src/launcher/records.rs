// SPDX-License-Identifier: MPL-2.0
//! What stays of drives and of crashes: the log of a drive with its report, the recordings, the reports of crashes.
//!
//! These have requests of their own beside [`Request`](super::Request), asked by [`Launcher::records`] in the same way.

use std::path::PathBuf;

use rsz_record::drive::DriveLog;
use serde::{Deserialize, Serialize};

use super::{Asker, DriveRow, Launcher, Response, lock};
use crate::play::Ended;
use crate::profile::{self, Drive, DriveDetails, Drives, Program, ReportForm, drive_report};
use crate::recordings::{self, RecordingsView};
use crate::run::{self, CrashReport, FailedRun, RunMark};
use crate::text::{Level, Message, Notice, Result, say};

/// Something to be done with what is kept of drives and crashes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum RecordRequest {
    /// A drive of the log with all its details. Gives [`RecordResponse::Drive`].
    Drive {
        /// Its id.
        id: String,
    },
    /// What the mark of a drive is made by. Gives [`RecordResponse::Rules`].
    Rules {},
    /// Writes the report of a drive into a file, without anybody's name. Gives [`RecordResponse::File`].
    DriveReport {
        /// The drive of the log.
        #[serde(default)]
        id: Option<String>,
        /// Or a recording, by the name of its file.
        #[serde(default)]
        recording: Option<String>,
        /// The file. One which is there is replaced.
        to: PathBuf,
        /// What it is to be.
        #[serde(default)]
        form: ReportForm,
        /// Leaves lines for names and remarks, to be filled in by hand.
        #[serde(default)]
        signature_lines: bool,
    },
    /// The recordings of the black box. Gives [`RecordResponse::Recordings`], as all changes of them do.
    Recordings {},
    /// Removes the oldest recordings until the rest is within the limits of the settings.
    PruneRecordings {},
    /// Removes a recording.
    RemoveRecording {
        /// The name of its file.
        name: String,
    },
    /// What the player did in a recording. Of a long one this takes some seconds. Gives [`RecordResponse::Drive`].
    Recording {
        /// The name of its file.
        name: String,
    },
    /// The reports of crashes, the newest first. Gives [`RecordResponse::Crashes`], as all changes of them do.
    Crashes {},
    /// The whole text of a report, as it would be given on. Gives [`RecordResponse::Text`].
    Crash {
        /// Its id.
        id: String,
    },
    /// Writes the text of a report into a file. Nothing is sent anywhere. Gives [`RecordResponse::File`].
    SaveCrash {
        /// Its id.
        id: String,
        /// The file. One which is there is replaced.
        to: PathBuf,
    },
    /// Deletes a report, or without an id all of them.
    RemoveCrash {
        /// Its id.
        #[serde(default)]
        id: Option<String>,
    },
}

/// A drive with its details.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DriveView {
    /// Its line in the log. Nothing for a recording which belongs to none.
    pub row: Option<DriveRow>,
    /// The details.
    pub details: DriveDetails,
}

/// The outcome of a [`RecordRequest`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", content = "data", rename_all = "snake_case")]
#[allow(missing_docs)] // the requests say what each of them is
pub enum RecordResponse {
    Drive(Box<DriveView>),
    Rules(Vec<Message>),
    File(PathBuf),
    Recordings(RecordingsView),
    Crashes(Vec<CrashReport>),
    Text(String),
}

fn row(drive: Drive) -> DriveRow {
    DriveRow {
        score: drive.score(),
        drive,
    }
}

impl Launcher {
    /// Does what is asked about drives, recordings and crashes, as [`Launcher::handle`] does the rest.
    pub fn records(&self, request: RecordRequest, asker: Asker<'_>) -> Result<RecordResponse> {
        use RecordRequest as R;
        let logs = || self.folders.logs();
        match request {
            R::Drive { id } => {
                let (drive, log) = self.drive_log(&id)?;
                Ok(RecordResponse::Drive(Box::new(DriveView {
                    row: Some(row(drive)),
                    details: DriveDetails::new(log),
                })))
            }
            R::Rules {} => Ok(RecordResponse::Rules(profile::rules())),
            R::DriveReport {
                id,
                recording,
                to,
                form,
                signature_lines,
            } => {
                let (log, recording) = match (id, recording) {
                    (Some(id), None) => {
                        let (drive, log) = self.drive_log(&id)?;
                        (log, drive.recording)
                    }
                    (None, Some(name)) => {
                        asker.pace().progress(say!("work.recording"), 0, 0, &name);
                        (recordings::read(&self.folders.recordings()?, &name)?, Some(name))
                    }
                    _ => {
                        let reason = "a drive or a recording was expected, and not both";
                        return Err(say!("error.bad_request", reason = reason).into());
                    }
                };
                // only the name of a recording has the day by the clock of the player
                let day = recording.as_deref().and_then(recordings::read_name);
                let day = day.map(|(_, time)| time);
                let text = drive_report(&log, form, self.language(), day, signature_lines);
                self.file(&to, &text)
            }
            R::Recordings {} => self.recordings(),
            R::PruneRecordings {} => {
                recordings::prune(&self.folders.recordings()?, recordings::keep(&self.settings()?))?;
                self.recordings()
            }
            R::RemoveRecording { name } => {
                recordings::remove(&self.folders.recordings()?, &name)?;
                self.recordings()
            }
            R::Recording { name } => {
                asker.pace().progress(say!("work.recording"), 0, 0, &name);
                let log = recordings::read(&self.folders.recordings()?, &name)?;
                let drives = Drives::open(self.folders.profile()?).list()?;
                let own = drives
                    .into_iter()
                    .find(|drive| drive.recording.as_deref() == Some(&*name));
                Ok(RecordResponse::Drive(Box::new(DriveView {
                    row: own.map(row),
                    details: DriveDetails::new(log),
                })))
            }
            R::Crashes {} => Ok(RecordResponse::Crashes(run::crash_reports(&logs()?)?)),
            R::Crash { id } => Ok(RecordResponse::Text(run::crash_report(&logs()?, &id)?.text())),
            R::SaveCrash { id, to } => self.file(&to, &run::crash_report(&logs()?, &id)?.text()),
            R::RemoveCrash { id } => {
                run::remove_crash_reports(&logs()?, id.as_deref())?;
                Ok(RecordResponse::Crashes(run::crash_reports(&logs()?)?))
            }
        }
    }

    fn file(&self, to: &std::path::Path, text: &str) -> Result<RecordResponse> {
        match self.write_for_player(to, text.as_bytes())? {
            Response::File(path) => Ok(RecordResponse::File(path)),
            // it gives nothing else
            _ => Ok(RecordResponse::File(to.to_owned())),
        }
    }

    /// A drive with its whole log: the one which was kept, else what its recording says.
    fn drive_log(&self, id: &str) -> Result<(Drive, DriveLog)> {
        let drives = Drives::open(self.folders.profile()?);
        let drive = drives.list()?.into_iter().find(|drive| drive.id == id);
        let drive = drive.ok_or_else(|| say!("profile.no_drive", id = id))?;
        if let Some(log) = drives.log(id).unwrap_or_default() {
            return Ok((drive, log));
        }
        let recording = drive.recording.as_deref();
        let log = recording.and_then(|name| recordings::read(&self.folders.recordings().ok()?, name).ok());
        Ok((drive, log.ok_or_else(|| say!("profile.no_log", id = id))?))
    }

    fn recordings(&self) -> Result<RecordResponse> {
        let mut found = recordings::list(&self.folders.recordings()?)?;
        let drives = Drives::open(self.folders.profile()?).list()?;
        for one in &mut found {
            let own = drives
                .iter()
                .find(|drive| drive.recording.as_deref() == Some(&*one.name));
            one.drive = own.map(|drive| drive.id.clone());
        }
        let settings = self.settings()?;
        let keep = recordings::keep(&settings);
        Ok(RecordResponse::Recordings(RecordingsView {
            bytes: found.iter().map(|one| one.bytes).sum(),
            recordings: found,
            most: keep.files,
            most_bytes: keep.bytes,
            enabled: settings.general.recordings,
        }))
    }

    /// After a drive: the game does it too, but may have died before.
    pub(super) fn tidy_recordings(&self) {
        // a recording too many is no reason to call a drive a failure
        let _ = (self.folders.recordings())
            .and_then(|dir| recordings::prune(&dir, recordings::keep(&self.settings()?)));
    }

    /// Keeps a report of a game which didn't end as it should, and says so.
    pub(super) fn report_ended(&self, program: Program, ended: &mut Ended) -> Result<()> {
        if !ended.failed {
            return Ok(());
        }
        let logs = self.folders.logs()?;
        let since = ended.began.saturating_sub(2);
        let mark = match program {
            Program::Ruszyna => run::failed_runs(&logs)
                .pop()
                .map(|failed| failed.mark)
                .filter(|mark| mark.started >= since),
            // the original marks its runs in its own way
            Program::Classic => None,
        };
        let meaning = ended.notices.first().map(|notice| notice.message.en.clone());
        let report = CrashReport {
            seconds: Some(ended.seconds),
            code: ended.code,
            meaning: meaning.unwrap_or_default(),
            note: ended.crash.clone(),
            mark: mark.unwrap_or_else(|| RunMark {
                started: ended.began,
                ..RunMark::default()
            }),
            program,
            ..CrashReport::default()
        };
        let notice = self.keep_report(report)?;
        // behind what went wrong, and before what to do about it
        ended.notices.insert(ended.notices.len().min(1), notice);
        Ok(())
    }

    /// The same of a game which died while no launcher was there. Only its mark tells of it.
    pub(super) fn report_found(&self, died: &FailedRun) -> Result<Notice> {
        let logs = self.folders.logs()?;
        let since = died.mark.started.saturating_sub(2);
        self.keep_report(CrashReport {
            note: run::last_crash(&logs, None, since)?,
            mark: died.mark.clone(),
            ..CrashReport::default()
        })
    }

    fn keep_report(&self, report: CrashReport) -> Result<Notice> {
        let logs = self.folders.logs()?;
        let log = match report.program {
            Program::Ruszyna => run::last_log(&logs),
            Program::Classic => self.found()?.and_then(|found| run::last_classic_log(&found.root)),
        };
        // one of a run before this one would only mislead
        let log = log
            .filter(|log| log.at >= report.mark.started.saturating_sub(2))
            .unwrap_or_default();
        let (player, _) = profile::load(&self.folders.profile()?)?;
        let report = CrashReport {
            at: crate::date::now(),
            hardware: self.hardware().lines(),
            settings: match report.program {
                Program::Ruszyna => self.settings()?.to_toml(),
                Program::Classic => String::new(),
            },
            errors: log.errors,
            log: log.lines,
            ..report
        };
        let _one_at_a_time = lock(&self.changing);
        let report = report.keep(&logs, &player.name)?;
        Ok(Notice {
            level: Level::Note,
            message: say!("crash.kept", id = &report.id),
        })
    }
}
