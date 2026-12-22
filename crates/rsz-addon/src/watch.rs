// SPDX-License-Identifier: MPL-2.0
//! Telling how the work goes, and stopping it.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::Serialize;

use crate::error::{Error, Result};

/// What is being done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    /// Reading the archive to see what it has.
    Inspecting,
    /// Unpacking the files into a temporary folder.
    Unpacking,
    /// Making sure that everything is on the disk.
    Finishing,
    /// Reading the installed files again.
    Verifying,
}

/// How far the work is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Progress<'a> {
    /// What is being done.
    pub stage: Stage,
    /// How much is done, in bytes; for [`Stage::Finishing`] in files.
    pub done: u64,
    /// How much there is, in the same units.
    pub total: u64,
    /// The file it is at.
    pub file: &'a str,
}

/// Who watches the work and may stop it. `()` watches nothing, a [`Cancel`] only stops, a [`Reporter`] does both.
pub trait Watch {
    /// Called at every file, and every quarter of a megabyte within one. Showing it is up to the caller, who shouldn't do
    /// so each time.
    fn progress(&mut self, progress: &Progress<'_>);

    /// Whether to stop. What was begun is then undone.
    fn cancelled(&self) -> bool {
        false
    }
}

impl Watch for () {
    fn progress(&mut self, _: &Progress<'_>) {}
}

/// A switch which stops the work from another thread. Its clones are the same switch.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    /// Asks the work to stop.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    /// Whether it was asked to.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

impl Watch for Cancel {
    fn progress(&mut self, _: &Progress<'_>) {}

    fn cancelled(&self) -> bool {
        self.is_cancelled()
    }
}

/// Gives the progress to a closure, and stops when its switch is used.
#[derive(Debug)]
pub struct Reporter<F> {
    cancel: Cancel,
    report: F,
}

impl<F: FnMut(&Progress<'_>)> Reporter<F> {
    /// Made of a switch, whose clone the caller keeps, and what is to be done with the progress.
    pub fn new(cancel: Cancel, report: F) -> Self {
        Self { cancel, report }
    }
}

impl<F: FnMut(&Progress<'_>)> Watch for Reporter<F> {
    fn progress(&mut self, progress: &Progress<'_>) {
        (self.report)(progress);
    }

    fn cancelled(&self) -> bool {
        self.cancel.is_cancelled()
    }
}

/// Counts what is done in one stage.
pub(crate) struct Meter<'a> {
    watch: &'a mut dyn Watch,
    stage: Stage,
    done: u64,
    total: u64,
}

impl<'a> Meter<'a> {
    pub fn new(watch: &'a mut dyn Watch, stage: Stage, total: u64) -> Self {
        Self {
            watch,
            stage,
            done: 0,
            total,
        }
    }

    /// Adds to what is done; an error when the work is to stop.
    pub fn advance(&mut self, by: u64, file: &str) -> Result<()> {
        self.done = self.done.saturating_add(by).min(self.total);
        self.watch.progress(&Progress {
            stage: self.stage,
            done: self.done,
            total: self.total,
            file,
        });
        if self.watch.cancelled() {
            return Err(Error::Cancelled);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_meter_reports_and_stops() {
        let cancel = Cancel::default();
        let mut seen = Vec::new();
        let mut reporter = Reporter::new(cancel.clone(), |p: &Progress<'_>| {
            seen.push((p.done, p.total, p.file.to_owned()));
        });
        let mut meter = Meter::new(&mut reporter, Stage::Unpacking, 10);
        meter.advance(4, "a").unwrap();
        meter.advance(9, "b").unwrap();
        cancel.cancel();
        assert!(matches!(meter.advance(0, "c"), Err(Error::Cancelled)));
        assert_eq!(
            seen,
            [(4, 10, "a".into()), (10, 10, "b".into()), (10, 10, "c".into())]
        );
    }
}
