// SPDX-License-Identifier: MPL-2.0
//! What becomes of a game which was started: the mark of a run and what a run leaves behind, the logs, and texts without
//! personal data. The game itself uses these, too.

mod crash;
mod guard;
mod log;
mod mark;
mod report;
mod scrub;

pub use crash::{CrashNote, install_crash_hook, last_crash};
pub use guard::{DriverGuard, Outcome, effect_label, effect_name, effects_message};
pub use log::{LastLog, LogFile, last_classic_log, last_log};
pub use mark::{
    FailedRun, Phase, RunMark, SafeMode, failed_runs, forget_failures, is_playing, last_renderer, review,
    safe_mode,
};
pub use report::{CrashReport, crash_report, crash_reports, remove_crash_reports};
pub use scrub::Scrubber;
