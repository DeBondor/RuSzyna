// SPDX-License-Identifier: MPL-2.0
//! The check of a real installation, only read. The numbers are printed: they are what the content is like.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use rsz_addon::Language;
use rsz_check::{Kind, Options, Report, Stage, Terrain, Watch, check};
use rsz_text::Severity;
use rsz_vfs::{Layer, LayerSource, Vfs};

fn installation() -> Option<Vfs> {
    let folder = PathBuf::from(std::env::var_os("RSZ_MASZYNA_DIR").filter(|folder| !folder.is_empty())?);
    let layer = Layer::scan(LayerSource::installation(folder)).unwrap();
    Some(Vfs::new(vec![Arc::new(layer)]).unwrap())
}

fn run(vfs: &Vfs, options: &Options) -> Report {
    let start = Instant::now();
    let report = check(vfs, options, &Watch::default()).unwrap();
    assert!(report.complete);
    assert_eq!(report.left_out, 0);
    let count = |severity| report.count(severity, None);
    println!(
        "{:?}: {} errors, {} warnings, {} notes in {} groups, {:.1} s",
        report.checked,
        count(Severity::Error),
        count(Severity::Warning),
        count(Severity::Info),
        report.groups().len(),
        start.elapsed().as_secs_f64()
    );
    report
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn vehicles_models_and_materials() {
    let Some(vfs) = installation() else { return };
    let options = Options {
        stages: vec![Stage::Vehicles, Stage::Models, Stage::Materials],
        ..Options::default()
    };
    let report = run(&vfs, &options);
    // far more things are right than wrong, or a parser or a search is broken
    let checked: usize = report.checked.values().sum();
    assert!(checked > 10_000, "{checked}");
    assert!(report.count(Severity::Error, None) * 20 < checked);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_share_of_the_sceneries() {
    let Some(vfs) = installation() else { return };
    let options = Options {
        stages: vec![Stage::Sceneries],
        terrain: Terrain::Sample,
        part: (1, 8),
        ..Options::default()
    };
    let report = run(&vfs, &options);
    assert!(report.checked[&Stage::Sceneries] > 0);
}

/// The shape of the tracks of all sceneries takes minutes, so `RSZ_PART` (as `1/8`) and `RSZ_SCENERY` choose some of them.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_tracks() {
    let Some(vfs) = installation() else { return };
    let variable = |name| std::env::var(name).ok();
    let part = variable("RSZ_PART").and_then(|part| {
        let (part, parts) = part.split_once('/')?;
        Some((part.parse().ok()?, parts.parse().ok()?))
    });
    let options = Options {
        stages: vec![Stage::Tracks],
        sceneries: variable("RSZ_SCENERY").into_iter().collect(),
        part: part.unwrap_or((1, 40)),
        threads: 2,
        ..Options::default()
    };
    let report = run(&vfs, &options);
    assert!(report.checked[&Stage::Tracks] > 0);
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for fault in &report.faults {
        *kinds.entry(fault.kind.key()).or_default() += 1;
    }
    println!("{kinds:#?}");
    // each fault can be said in Polish
    for fault in &report.faults {
        let polish = rsz_check::texts::detail_of(fault, Language::Polish);
        assert!(
            fault.detail.is_empty() || polish != fault.detail || fault.kind == Kind::TrackUneven,
            "{polish}"
        );
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn headers_of_the_textures() {
    let Some(vfs) = installation() else { return };
    let options = Options {
        stages: vec![Stage::Textures],
        ..Options::default()
    };
    let report = run(&vfs, &options);
    assert!(!report.has_errors(), "{:?}", report.faults.first());
}
