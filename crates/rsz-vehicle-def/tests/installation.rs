// SPDX-License-Identifier: MPL-2.0
//! The readers on every vehicle of a real installation, with the faults counted by their kinds. Run it so:
//! `cargo test -p rsz-vehicle-def --test installation -- --ignored --nocapture --test-threads 1`

mod common;

use common::{Disk, Report, files, folder};
use rsz_text::Severity;
use rsz_vehicle_def::fiz::read_fiz;

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_fiz() {
    let Some(root) = folder("RSZ_MASZYNA_DIR") else { return };
    let found = files(&root, ".fiz");
    let disk = Disk(root);
    let report = Report::of(&found, |(folder, name), diagnostics| {
        if let Err(error) = read_fiz(&disk, folder, name, diagnostics) {
            diagnostics.report(Severity::Error, rsz_text::Location::new(name.as_str(), 0), error.to_string());
        }
    });
    report.print(".fiz");
    assert_eq!(report.files[0], found.len());
}
