// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp, world/Event.cpp,
// world/Track.cpp, world/mtable.cpp, vehicle/ai/orders.cpp
//! Checks the sceneries: what they include, place and name.

use std::collections::HashSet;
use std::ops::ControlFlow;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use rsz_scenery::timetable::{self, Timetable};
use rsz_scenery::world::{Packages, When};
use rsz_scenery::{Error, Lines, Options as ReadOptions, Triangles, Visitor, read_header, read_packaged};
use rsz_text::{Diagnostics, Location};

use crate::check::Terrain;
use crate::entries::Look;
use crate::fault::{By, Fault, Kind};
use crate::find::TEXTURES;
use crate::tracks::Tracks;
use crate::watch::Stage;
use crate::work::Work;

/// The folder of the sceneries.
const ROOT: &str = "scenery/";
/// How many triangles are a sample of the terrain of a scenery.
const SAMPLE: usize = 3_000_000;

/// Looks at the materials of the terrain only.
struct TerrainLook<'l, 'w> {
    work: &'l Work<'w>,
    user: &'l str,
    seen: HashSet<Arc<str>>,
    triangles: usize,
    limit: usize,
}

impl TerrainLook<'_, '_> {
    fn look(&mut self, triangles: &Triangles) {
        self.triangles += triangles.vertices.len() / 3;
        if let Some(name) = &triangles.surface.material
            && self.seen.insert(name.clone())
        {
            let at = triangles.at.clone();
            let kind = Kind::MissingTexture;
            self.work.check_material(name, TEXTURES, at, self.user, kind);
        }
    }
}

impl Visitor for TerrainLook<'_, '_> {
    fn entry(&mut self, _: rsz_scenery::Entry) {}

    fn triangles(&mut self, triangles: Triangles) {
        self.look(&triangles);
    }

    fn lines(&mut self, _: Lines) {}

    fn progress(&mut self, _: f64) -> ControlFlow<()> {
        if self.triangles > self.limit || self.work.watch.cancel.is_cancelled() {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    }
}

/// Everything of a scenery, and its terrain with it if it is read.
struct Whole<'l, 'w> {
    /// Nothing when only the tracks are asked for.
    look: Option<Look<'l, 'w>>,
    tracks: Option<Tracks>,
    terrain: TerrainLook<'l, 'w>,
}

impl Visitor for Whole<'_, '_> {
    fn entry(&mut self, entry: rsz_scenery::Entry) {
        if let Some(look) = &mut self.look {
            look.entry(&entry);
        }
        if let Some(tracks) = &mut self.tracks {
            tracks.entry(&entry);
        }
    }

    fn triangles(&mut self, triangles: Triangles) {
        self.terrain.look(&triangles);
    }

    fn lines(&mut self, _: Lines) {}

    fn progress(&mut self, done: f64) -> ControlFlow<()> {
        self.terrain.progress(done)
    }
}

impl Work<'_> {
    /// Checks the sceneries, or with [`Stage::Tracks`] only their tracks. Gives how many were checked, and how many tracks
    /// they have.
    pub fn check_sceneries(&self, stage: Stage) -> (usize, usize) {
        let asked = &self.options.sceneries;
        let files = self.finder.vfs.walk("scenery").into_iter().flatten();
        let names: Vec<String> = files
            .filter(|file| {
                let path = file.path();
                if path.extension() != Some("scn") {
                    return false;
                }
                if !asked.is_empty() {
                    let stem = path.key().trim_start_matches(ROOT).trim_end_matches(".scn");
                    return asked.iter().any(|name| {
                        let name = name.to_lowercase().replace('\\', "/");
                        name.trim_start_matches(ROOT).trim_end_matches(".scn") == stem
                    });
                }
                // what the launcher writes when a scenery is started with other trains
                !path.file_name().starts_with('$') && self.in_scope(file)
            })
            .filter_map(|file| Some(file.path().as_str().get(ROOT.len()..)?.to_owned()))
            .collect();
        let names = self.share(names);
        let tracks = AtomicUsize::new(0);
        let count = self.each(
            stage,
            &names,
            |name| name,
            |name| {
                let own = self.check_scenery(name, stage == Stage::Sceneries);
                tracks.fetch_add(own, Ordering::Relaxed);
            },
        );
        (count, tracks.into_inner())
    }

    /// Gives how many tracks were checked.
    fn check_scenery(&self, name: &str, is_whole: bool) -> usize {
        // a map which is only there as a package isn't missing
        let packages = Packages {
            listing: &self.finder.vfs,
            when: When::Gone,
        };
        let read = |options: &ReadOptions, diagnostics: &Diagnostics, visitor: &mut dyn Visitor| {
            read_packaged(&self.finder.vfs, name, options, &packages, diagnostics, visitor)
        };
        let options = |geometry| ReadOptions {
            geometry,
            parallel: false,
            ..ReadOptions::default()
        };
        let terrain = |limit| TerrainLook {
            work: self,
            user: name,
            seen: HashSet::new(),
            triangles: 0,
            limit,
        };
        let diagnostics = Diagnostics::default();
        let mut whole = Whole {
            look: is_whole.then(|| Look::new(self, name)),
            tracks: self
                .options
                .stages
                .contains(&Stage::Tracks)
                .then(Tracks::default),
            terrain: terrain(usize::MAX),
        };
        let is_all = is_whole && self.options.terrain == Terrain::All;
        let result = read(&options(is_all), &diagnostics, &mut whole);
        if is_whole {
            self.faults.add_text(diagnostics.take(), name);
        }
        match result {
            Ok(_) => {}
            Err(Error::Open { file, source }) => {
                self.unreadable(&file, source);
                return 0;
            }
            // without the rest of the scenery most names would seem to be missing, and most tracks to end in nothing
            Err(Error::Stopped) => return 0,
        }
        let tracks = whole.tracks.take().map(|tracks| self.check_tracks(tracks, name));
        let tracks = tracks.unwrap_or_default();
        let Some(look) = whole.look.take() else {
            return tracks;
        };
        look.finish();
        if self.options.terrain == Terrain::Sample {
            let diagnostics = Diagnostics::default();
            let mut sample = terrain(SAMPLE);
            // that it is stopped is the way a sample ends
            let _ = read(&options(true), &diagnostics, &mut sample);
            self.faults.add_text(diagnostics.take(), name);
        }
        self.check_header(name);
        tracks
    }

    /// What only the launcher shows: the picture and the documents.
    fn check_header(&self, name: &str) {
        let path = format!("{ROOT}{name}");
        let Ok(bytes) = self.finder.vfs.read(&path) else {
            return;
        };
        // its faults were told when the whole was read
        let header = read_header(&bytes, &path, &Diagnostics::default());
        let line = |letter: char, text: &str| {
            let mut marks = header.marks.iter();
            let mark = marks.find(|mark| mark.letter == letter && mark.text.contains(text));
            Location::new(path.as_str(), mark.map_or(0, |mark| mark.line))
        };
        if let Some(image) = &header.image
            && self
                .finder
                .file(&format!("{ROOT}images/{}", image.trim()))
                .is_none()
        {
            let at = line('i', image);
            self.faults.add(Fault::new(Kind::MissingPicture, at, image));
        }
        for link in &header.links {
            let file = link.file.trim();
            if !file.is_empty() && !file.contains("://") && self.finder.file(file).is_none() {
                self.faults
                    .add(Fault::new(Kind::MissingDocument, line('f', file), file));
            }
        }
    }

    /// Checks a timetable by the name a trainset or a command of an event gives, once for each name.
    pub fn check_timetable(&self, name: &str, at: &Location, by: By<'_>) {
        // a number is a speed limit, or stands for nothing
        if name.is_empty() || name.eq_ignore_ascii_case("none") || name.parse::<f64>().is_ok() {
            return;
        }
        let diagnostics = Diagnostics::default();
        let missing = match Timetable::load(&self.finder.vfs, name, &diagnostics) {
            Ok(_) => None,
            Err(unread) if unread.fault == timetable::Fault::Missing => {
                Some(Fault::new(Kind::MissingTimetable, at.clone(), name))
            }
            Err(unread) => {
                let at = Location::new(format!("{ROOT}{name}.txt"), 0);
                let what = unread.fault.to_string();
                Some(Fault::new(Kind::BrokenTimetable, at, what))
            }
        };
        self.faults.add_text(diagnostics.take(), by.name);
        if let Some(fault) = missing {
            self.faults.add(fault.by(by));
        }
    }

    pub fn check_script_of_scenery(&self, file: &str, at: &Location, by: By<'_>) {
        if self.finder.file(&format!("{ROOT}{file}")).is_none() {
            let fault = Fault::new(Kind::MissingScript, at.clone(), file);
            self.faults.add(fault.by(by));
        }
    }

    /// The file of an overhead line, whose skins and models aren't read further here.
    pub fn check_file_of_scenery(&self, file: &str, at: &Location, by: By<'_>) {
        let path = format!("{ROOT}{file}");
        let is_there = self.finder.file(&path).is_some() || self.finder.vfs.is_folder(&path);
        if !is_there {
            let fault = Fault::new(Kind::MissingTerrain, at.clone(), file);
            self.faults.add(fault.by(by));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Game, faults_of, model};

    const TRACK: &str = "node -1 0 t1 track normal 100 1.435 0.25 25 20 0 flat vis
        rail 4 bed 0.2 0.5 1.1  0 0 0 0  0 0 0  0 0 0  0 0 100 0  0 endtrack\n";

    fn told(scenery: &str, more: &[(&str, &str)]) -> Vec<(Kind, String, u32)> {
        let part = model(&[("lamp", "wall")]);
        let mut files = vec![
            ("scenery/a.scn", scenery),
            ("scenery/$a.scn", "include no.inc end"),
            ("models/house.t3d", part.as_str()),
            ("textures/wall.dds", ""),
            ("textures/rail.dds", ""),
            ("textures/bed.dds", ""),
            (
                "dynamic/car/x.fiz",
                "Param. Category=train\nLoad: LoadAccepted=coal\n",
            ),
            ("dynamic/car/x.mmd", ""),
            ("dynamic/car/red.dds", ""),
        ];
        files.extend(more);
        let faults = faults_of(&Game::new(&files), &[Stage::Sceneries]);
        let faults = faults.into_iter();
        faults
            .map(|fault| (fault.kind, fault.target, fault.at.line))
            .collect()
    }

    #[test]
    fn a_good_scenery_has_no_faults() {
        let scenery = format!(
            "{TRACK}node -1 0 h model 0 0 0 0 house none endmodel
            node -1 0 v dynamic car red x t1 10 nobody 0 0 enddynamic
            event e animation 0 h rotate lamp 0 0 0 1 endevent"
        );
        assert_eq!(told(&scenery, &[]), []);
    }

    #[test]
    fn what_a_scenery_names_is_looked_for() {
        let scenery = format!(
            "{TRACK}node -1 0 h model 0 0 0 0 hous wal endmodel
node -1 0 v dynamic car blue x t2 10 nobody 0 5 gravel enddynamic
node -1 0 w dynamic car red y t1 10 nobody 0 0 enddynamic
event e multiple 0 none f endevent
node -1 0 s sound 0 0 0 horn.wav endsound node -1 0 s sound 9 0 0 none endsound
trainset plan t1 0 0 node -1 0 u dynamic car red x 0 nobody 0 0 enddynamic endtrainset
include lost.inc end
"
        );
        let mut expected = vec![
            (Kind::MissingModel, "hous".into(), 3),
            (Kind::MissingTexture, "wal".into(), 3),
            (Kind::MissingSkin, "blue".into(), 4),
            (Kind::MissingTrack, "t2".into(), 4),
            (Kind::LoadNotTaken, "gravel".into(), 4),
            (Kind::MissingVehicle, "car/y".into(), 5),
            (Kind::MissingEvent, "f".into(), 6),
            (Kind::MissingSound, "horn.wav".into(), 7),
            (Kind::RepeatedName, "s".into(), 7),
            (Kind::MissingTimetable, "plan".into(), 8),
            (Kind::MissingInclude, "lost.inc".into(), 9),
        ];
        let mut told = told(&scenery, &[]);
        told.retain(|(kind, _, _)| *kind != Kind::Text);
        expected.sort();
        told.sort();
        assert_eq!(told, expected);
    }

    #[test]
    fn events_repeated_on_purpose_are_no_fault() {
        let events = "event e lights 0 h 1 endevent event e lights 1 h 0 endevent";
        let scenery = format!("node -1 0 h model 0 0 0 0 house none endmodel {events}");
        assert_eq!(told(&scenery, &[]), [(Kind::RepeatedEvent, "e".into(), 1)]);
        let scenery = format!("config joinduplicatedevents yes endconfig {scenery}");
        assert_eq!(told(&scenery, &[]), []);
    }

    #[test]
    fn terrain_is_only_read_when_asked_for() {
        let scenery = "node -1 0 none triangles gravel
            0 0 0 0 1 0 0 0 end 1 0 0 0 1 0 0 0 end 0 0 1 0 1 0 0 0 endtri";
        assert_eq!(told(scenery, &[]), []);
        let game = Game::new(&[("scenery/a.scn", scenery)]);
        for terrain in [Terrain::Sample, Terrain::All] {
            let options = crate::Options {
                stages: vec![Stage::Sceneries],
                terrain,
                ..crate::Options::default()
            };
            let report = crate::check(&game.vfs(), &options, &crate::Watch::default()).unwrap();
            assert_eq!(report.faults.len(), 1, "{:?}", report.faults);
            assert_eq!(report.faults[0].target, "gravel");
        }
    }

    #[test]
    fn pictures_and_documents_are_looked_for() {
        let scenery = "//$i a.jpg\n//$f pl map.pdf A map\n";
        assert_eq!(
            told(scenery, &[]),
            [
                (Kind::MissingPicture, "a.jpg".into(), 1),
                (Kind::MissingDocument, "map.pdf".into(), 2),
            ]
        );
        assert_eq!(
            told(scenery, &[("scenery/images/a.jpg", ""), ("map.pdf", "")]),
            []
        );
    }
}
