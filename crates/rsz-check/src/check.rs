// SPDX-License-Identifier: MPL-2.0
//! The check as a whole.

use std::collections::BTreeMap;
use std::num::NonZeroUsize;

use rsz_text::Location;
use rsz_vfs::{IssueKind, Vfs};

use crate::fault::{Fault, Kind};
use crate::find::Finder;
use crate::hints::add_hints;
use crate::report::{Collector, Report};
use crate::watch::{Stage, Watch};
use crate::work::Work;

/// The most threads used unless more are asked for: every scenery which is read at the same time needs its memory.
const THREADS: usize = 8;

/// Whether the shapes of the sceneries are read.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Terrain {
    /// No: the sceneries take a third of the time.
    #[default]
    Skip,
    /// The first three million triangles of each scenery.
    Sample,
    /// All of them.
    All,
}

/// What to check.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// The stages to do; the order doesn't matter.
    pub stages: Vec<Stage>,
    /// Only the files of the layer of this id, as an add-on: they still find what they need in all the others.
    pub layer: Option<String>,
    /// Only these sceneries, by the names of their files. Empty: all of them.
    pub sceneries: Vec<String>,
    /// The shapes of the sceneries.
    pub terrain: Terrain,
    /// Reads the textures whole, not only their headers.
    pub pixels: bool,
    /// The number of a part, from 1, and of how many: every so many-th file, for several programs side by side. The
    /// vehicles aren't shared: the first part has them all.
    pub part: (usize, usize),
    /// How many threads to use; 0 for as many as the processor has, up to eight.
    pub threads: usize,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            stages: Stage::ALL.to_vec(),
            layer: None,
            sceneries: Vec::new(),
            terrain: Terrain::default(),
            pixels: false,
            part: (1, 1),
            threads: 0,
        }
    }
}

/// Why nothing was checked.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    /// No layer has the id.
    #[error("there is no layer \"{0}\"")]
    NoLayer(String),
    /// There is no scenery of the name.
    #[error("there is no scenery \"{0}\"")]
    NoScenery(String),
    /// The part isn't one of the parts.
    #[error("there is no part {0} of {1}")]
    NoPart(usize, usize),
    /// The system gives no threads.
    #[error("can't start the threads: {0}")]
    Threads(#[from] rayon::ThreadPoolBuildError),
}

impl Work<'_> {
    /// Those of the items which belong to the part which is asked for.
    pub fn share<T>(&self, items: Vec<T>) -> Vec<T> {
        let (part, parts) = self.options.part;
        let items = items.into_iter().enumerate();
        items
            .filter(|(number, _)| number % parts.max(1) == part.saturating_sub(1))
            .map(|(_, item)| item)
            .collect()
    }

    /// Files and folders of the layers which the game can't see.
    fn check_layers(&self) {
        for (layer, issue) in self.finder.vfs.issues() {
            if self.options.layer.as_deref().is_some_and(|asked| asked != layer) {
                continue;
            }
            let what = match &issue.kind {
                IssueKind::Name(fault) => fault.to_string(),
                IssueKind::NotUnicode => "its name isn't Unicode".to_owned(),
                IssueKind::Unreadable(reason) => reason.clone(),
                IssueKind::Link => "a link".to_owned(),
                IssueKind::LinkLoop => "a link to a folder it is in".to_owned(),
                IssueKind::CaseTwin => "another file has the same name in another case".to_owned(),
            };
            let mut fault = Fault::new(Kind::HiddenFile, Location::new(issue.path.as_str(), 0), what);
            fault.layer = layer.into();
            self.faults.add(fault);
        }
    }
}

/// Checks the content of the layers. It is done on threads of its own; the call returns when all is done or the check was
/// stopped, and then the report has what was found by then.
pub fn check(vfs: &Vfs, options: &Options, watch: &Watch<'_>) -> Result<Report, Error> {
    if let Some(layer) = &options.layer
        && vfs.layer(layer).is_none()
    {
        return Err(Error::NoLayer(layer.clone()));
    }
    let (part, parts) = options.part;
    if part == 0 || part > parts {
        return Err(Error::NoPart(part, parts));
    }
    for name in &options.sceneries {
        let path = name.replace('\\', "/").to_lowercase();
        let path = path.trim_start_matches("scenery/").trim_end_matches(".scn");
        if vfs.find(&format!("scenery/{path}.scn")).is_none() {
            return Err(Error::NoScenery(name.clone()));
        }
    }
    let threads = match options.threads {
        0 => std::thread::available_parallelism()
            .map_or(1, NonZeroUsize::get)
            .min(THREADS),
        threads => threads,
    };
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        // includes and submodels lie deep in each other
        .stack_size(8 << 20)
        .build()?;
    Ok(pool.install(|| run(vfs, options, watch)))
}

fn run(vfs: &Vfs, options: &Options, watch: &Watch<'_>) -> Report {
    let work = Work::new(Finder::new(vfs.clone()), Collector::new(vfs), options, watch);
    if options.part.0 == 1 {
        work.check_layers();
    }
    let mut checked = BTreeMap::new();
    for stage in Stage::ALL {
        if !options.stages.contains(&stage) || watch.cancel.is_cancelled() {
            continue;
        }
        let count = match stage {
            Stage::Vehicles if options.part.0 != 1 => continue,
            Stage::Vehicles => work.check_vehicles(),
            Stage::Models => work.check_models(),
            // the same files, so they are read once for both
            Stage::Tracks if options.stages.contains(&Stage::Sceneries) => continue,
            Stage::Sceneries | Stage::Tracks => {
                let (count, tracks) = work.check_sceneries(stage);
                if options.stages.contains(&Stage::Tracks) {
                    checked.insert(Stage::Tracks, tracks);
                }
                count
            }
            Stage::Materials => work.check_materials(),
            Stage::Textures => work.check_texture_files(),
        };
        checked.entry(stage).or_insert(count);
    }
    let complete = !watch.cancel.is_cancelled();
    let mut report = work.faults.finish(checked, complete);
    if complete {
        add_hints(vfs, &mut report.faults);
    }
    report
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::testing::{Game, model};

    fn game() -> Game {
        let part = model(&[("a", "wall")]);
        let files = [
            ("models/one.t3d", &*part),
            ("models/two.t3d", &*part),
            ("scenery/a.scn", ""),
        ];
        Game::new(&files).with_addon(&[("models/three.t3d", &part), ("scenery/b.scn", "junk")])
    }

    #[test]
    fn an_addon_is_checked_apart_and_parts_make_the_whole() {
        let game = game();
        let vfs = game.vfs();
        let count = |options: Options| {
            let report = check(&vfs, &options, &Watch::default()).unwrap();
            assert!(report.complete);
            report.faults.len()
        };
        assert_eq!(count(Options::default()), 4);
        let layer = Some("addon".to_owned());
        assert_eq!(
            count(Options {
                layer,
                ..Options::default()
            }),
            2
        );
        let parts: usize = (1..=3)
            .map(|part| {
                count(Options {
                    part: (part, 3),
                    ..Options::default()
                })
            })
            .sum();
        assert_eq!(parts, 4);
    }

    #[test]
    fn what_isnt_there_cannot_be_checked() {
        let game = game();
        let vfs = game.vfs();
        let error = |options: Options| check(&vfs, &options, &Watch::default()).unwrap_err().to_string();
        let layer = Some("x".to_owned());
        assert!(
            error(Options {
                layer,
                ..Options::default()
            })
            .contains("layer")
        );
        assert!(
            error(Options {
                sceneries: vec!["x".into()],
                ..Options::default()
            })
            .contains("scenery")
        );
        for part in [(0, 1), (2, 1), (0, 0)] {
            assert!(
                error(Options {
                    part,
                    ..Options::default()
                })
                .contains("part")
            );
        }
    }

    #[test]
    fn a_check_tells_how_far_it_is_and_can_be_stopped() {
        let game = game();
        let vfs = game.vfs();
        let seen = Mutex::new(Vec::new());
        let mut watch = Watch::default();
        let cancel = watch.cancel.clone();
        let progress = |now: &crate::Progress<'_>| {
            seen.lock().unwrap().push((now.stage, now.done, now.total));
            cancel.cancel();
        };
        watch.progress = Some(&progress);
        let options = Options {
            threads: 1,
            ..Options::default()
        };
        let report = check(&vfs, &options, &watch).unwrap();
        assert!(!report.complete);
        assert_eq!(*seen.lock().unwrap(), [(Stage::Models, 1, 3)]);
        assert_eq!(report.checked[&Stage::Models], 1);
    }
}
