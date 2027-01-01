// SPDX-License-Identifier: MPL-2.0
//! Requests about what there is to drive, and about trains.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use rsz_scenery::timetable::Timetable;
use rsz_text::Diagnostics;
use rsz_vfs::{LayerSource, Vfs, VfsPath};

use super::{
    Asker, Content, DocumentView, KindRow, Launcher, LibraryState, Request, Response, SceneryRow,
    SceneryView, TrainRow, TrainView, lock,
};
use crate::library::{Library, Scenery, VehicleKind, picture};
use crate::portraits::postcards;
use crate::text::{Level, Message, Notice, Result, plain, say};
use crate::train::{self, Car, Compositions, Crew};

/// The largest text shown.
const LARGEST_TEXT: u64 = 4 << 20;
/// Texts the launcher shows itself.
const TEXTS: [&str; 5] = ["txt", "md", "nfo", "diz", "ini"];
/// Documents the system may open: none of these is a program.
const DOCUMENTS: [&str; 18] = [
    "pdf", "htm", "html", "rtf", "odt", "doc", "docx", "jpg", "jpeg", "png", "gif", "bmp", "webp", "csv",
    "xls", "xlsx", "ods", "djvu",
];
/// The most troubles with names of files which are told.
const ISSUES: usize = 50;
/// The most vehicles in a train which is worked on.
const MOST_CARS: usize = 2000;

impl Launcher {
    /// The files and the lists. They are made again when the game or the add-ons are others by now.
    pub(super) fn content(&self, reload: bool) -> Result<Arc<Content>> {
        let root = self.usable_game()?;
        let addons = rsz_addon::read_layers(&self.folders.addons()?)?;
        let of = (root, format!("{addons:?}"));
        let mut held = lock(&self.content);
        if let Some(content) = held.as_ref().filter(|content| !reload && content.of == of) {
            return Ok(content.clone());
        }
        let began = Instant::now();
        let base = match held.as_ref().filter(|content| !reload && content.of.0 == of.0) {
            Some(content) => content.base.clone(),
            None => {
                let (layer, _) = rsz_vfs::open_cached(LayerSource::installation(&of.0), &self.folders.cache)?;
                Vfs::new(vec![Arc::new(layer)])?
            }
        };
        let vfs = match base.layers().first() {
            Some(game) => rsz_addon::mount(game.clone(), addons)?,
            None => base.clone(),
        };
        let library = Library::load(&vfs, &self.folders.cache);
        let content = Arc::new(Content {
            of,
            base,
            vfs,
            library,
            duties: Mutex::default(),
            rooms: Mutex::default(),
            took: began.elapsed(),
        });
        *held = Some(content.clone());
        Ok(content)
    }

    pub(super) fn library(&self, reload: bool, asker: Asker<'_>) -> Result<Response> {
        asker.pace().progress(say!("work.library"), 0, 0, "");
        let content = self.content(reload)?;
        let library = &content.library;
        let mut kinds: BTreeMap<VehicleKind, usize> = BTreeMap::new();
        for vehicle in library.vehicles().values() {
            *kinds.entry(vehicle.kind).or_default() += 1;
        }
        let issues = content.vfs.issues().take(ISSUES).map(|(layer, issue)| Notice {
            level: Level::Warning,
            message: say!(
                "library.issue",
                layer = layer.to_string(),
                file = issue.path.to_string(),
                what = issue_name(&issue.kind)
            ),
        });
        Ok(Response::Library(LibraryState {
            sceneries: library.sceneries.len(),
            drivable: library
                .sceneries
                .iter()
                .map(|scenery| scenery.drivable().count())
                .sum(),
            vehicles: library.vehicles().len(),
            skins: library
                .vehicles()
                .values()
                .map(|vehicle| vehicle.skins.len())
                .sum(),
            groups: library.groups().into_iter().collect(),
            kinds: kinds
                .into_iter()
                .map(|(kind, count)| KindRow {
                    kind,
                    name: kind_name(kind),
                    count,
                })
                .collect(),
            read: library.work.read,
            milliseconds: content.took.as_millis() as u64,
            notices: issues.collect(),
        }))
    }

    pub(super) fn sceneries(&self, search: &str, drivable: bool) -> Result<Response> {
        let content = self.content(false)?;
        let words: Vec<String> = plain(search).split_whitespace().map(str::to_owned).collect();
        let rows = content
            .library
            .sceneries
            .iter()
            .filter(|scenery| fits(scenery, &words))
            .map(|scenery| SceneryRow {
                file: scenery.file.clone(),
                title: scenery.title.clone(),
                category: scenery.category.clone(),
                picture: scenery.picture.clone(),
                postcard: postcards::find(&self.folders.cache, &scenery.file),
                old: scenery.old,
                addon: scenery.addon.clone(),
                drivable: scenery.drivable().count(),
                trains: scenery.trains.len(),
            });
        Ok(Response::Sceneries(
            rows.filter(|row| !drivable || row.drivable > 0).collect(),
        ))
    }

    pub(super) fn scenery(&self, file: &str) -> Result<Response> {
        let content = self.content(false)?;
        let scenery = content
            .library
            .scenery(file)
            .ok_or_else(|| say!("play.no_scenery", file = file))?;
        let row = |train: &crate::library::Train| {
            let report = train::check(&train.cars, &content.library);
            TrainRow {
                mass: report.mass,
                load: report.load,
                length: report.length,
                unknown: report.cars.iter().filter(|car| !car.known).count(),
                train: train.clone(),
            }
        };
        let mut trains: Vec<TrainRow> = scenery.trains.iter().map(row).collect();
        trains.sort_by_key(|row| !row.train.drivable);
        Ok(Response::Scenery(Box::new(SceneryView {
            postcard: postcards::find(&self.folders.cache, &scenery.file),
            ..SceneryView::new(scenery, trains)
        })))
    }

    pub(super) fn timetable(&self, name: &str) -> Result<Response> {
        let content = self.content(false)?;
        match Timetable::load(&content.vfs, name, &Diagnostics::default()) {
            Ok(timetable) => Ok(Response::Timetable(Box::new(timetable))),
            // what could be read of a damaged one is still of use
            Err(unread) if !unread.read.stops.is_empty() => Ok(Response::Timetable(Box::new(unread.read))),
            Err(unread) => Err(say!(
                "library.no_timetable",
                name = name,
                reason = unread.fault.to_string()
            )
            .into()),
        }
    }

    pub(super) fn document(&self, path: &str, addon: Option<&str>) -> Result<Response> {
        // a scenario may name a page of the web instead of a file (MaSzyna #1382)
        if addon.is_none() && is_web_address(path) {
            return Ok(Response::Document(DocumentView {
                text: None,
                file: PathBuf::from(path),
            }));
        }
        let none = || say!("library.no_document", file = path);
        let file: PathBuf = match addon {
            Some(id) => {
                let folder = self.with_store(|store| Ok(store.documents(id)?))?;
                // only one of those in the list, so that no path leads out of the folder
                let known = crate::store::files_below(&folder)
                    .into_iter()
                    .find(|known| known == path);
                folder.join(known.ok_or_else(none)?)
            }
            None => self.content(false)?.vfs.find(path).ok_or_else(none)?.disk_path(),
        };
        let extension = VfsPath::parse(path)
            .ok()
            .and_then(|path| path.extension().map(str::to_lowercase))
            .unwrap_or_default();
        if TEXTS.contains(&extension.as_str()) {
            use std::io::Read;
            let mut bytes = Vec::new();
            let opened = std::fs::File::open(&file).map_err(crate::text::io_failure(&file))?;
            opened
                .take(LARGEST_TEXT)
                .read_to_end(&mut bytes)
                .map_err(crate::text::io_failure(&file))?;
            return Ok(Response::Document(DocumentView {
                text: Some(rsz_text::decode(&bytes).into_owned()),
                file,
            }));
        }
        if !DOCUMENTS.contains(&extension.as_str()) {
            return Err(say!("library.not_a_document", file = path).into());
        }
        Ok(Response::Document(DocumentView { text: None, file }))
    }

    pub(super) fn vehicle(&self, id: &str) -> Result<Response> {
        let content = self.content(false)?;
        let vehicle = content.library.vehicles().get(&id.to_lowercase());
        Ok(Response::Vehicle(Box::new(
            vehicle
                .ok_or_else(|| say!("library.no_vehicle", id = id))?
                .clone(),
        )))
    }

    pub(super) fn picture(&self, path: &str, side: Option<u32>) -> Result<Response> {
        let content = self.content(false)?;
        Ok(Response::File(picture(
            &content.vfs,
            &self.folders.cache,
            path,
            side.unwrap_or(256),
        )?))
    }

    pub(super) fn train(&self, request: Request) -> Result<Response> {
        let content = self.content(false)?;
        let library = &content.library;
        let cars = match request {
            Request::AddCar {
                mut cars,
                vehicle,
                skin,
                rest,
                place,
            } => {
                if cars.len() + rest.len() >= MOST_CARS {
                    return Err(say!("train.too_many_cars", most = MOST_CARS).into());
                }
                let mut taken: HashSet<String> = cars.iter().map(|car| car.name.to_lowercase()).collect();
                let place = place.unwrap_or(cars.len()).min(cars.len());
                let rest = rest.into_iter().map(|section| (section.id, section.skin));
                for (behind, (vehicle, skin)) in std::iter::once((vehicle, skin)).chain(rest).enumerate() {
                    let found = library.vehicles().get(&vehicle.to_lowercase());
                    let found = found.ok_or_else(|| say!("library.no_vehicle", id = &vehicle))?;
                    let known = found
                        .skins
                        .iter()
                        .find(|known| known.name.eq_ignore_ascii_case(&skin));
                    let known = known.ok_or_else(|| say!("library.no_skin", skin = &skin, id = &vehicle))?;
                    let mut car = Car::new(found, known, &taken);
                    // whoever puts a train together wants to drive it: the driver goes into the first vehicle which has a place for one
                    if found.is_drivable()
                        && cars
                            .iter()
                            .all(|car| !matches!(car.crew, Crew::Front | Crew::Rear))
                    {
                        car.crew = Crew::Front;
                    }
                    taken.insert(car.name.to_lowercase());
                    cars.insert(place + behind, car);
                }
                train::couple(&mut cars, library, true);
                cars
            }
            Request::CoupleTrain { mut cars, keep } => {
                train::couple(&mut cars, library, keep);
                cars
            }
            Request::TurnTrain {
                mut cars,
                first,
                last,
            } => {
                if first > last || last >= cars.len() {
                    return Err(say!(
                        "train.no_such_car",
                        first = first,
                        last = last,
                        count = cars.len()
                    )
                    .into());
                }
                train::turn(&mut cars, first..last + 1, library);
                cars
            }
            Request::CheckTrain { cars } => cars,
            // the only caller sends no other
            _ => Vec::new(),
        };
        let report = train::check(&cars, library);
        Ok(Response::Train(Box::new(TrainView { cars, report })))
    }

    pub(super) fn saved_trains(&self, request: Request) -> Result<Response> {
        let trains = Compositions::open(self.folders.trains()?);
        let _one_at_a_time = lock(&self.changing);
        match request {
            Request::SaveTrain { name, cars } => {
                trains.save(&name, &cars)?;
            }
            Request::RemoveTrain { id } => trains.remove(&id)?,
            _ => {}
        }
        Ok(Response::SavedTrains(trains.list()))
    }
}

/// Whether a link is an address of a web page, and nothing else.
pub fn is_web_address(link: &str) -> bool {
    let lower = link.to_ascii_lowercase();
    let host = lower.strip_prefix("https://").or(lower.strip_prefix("http://"));
    host.is_some_and(|host| !host.is_empty() && !host.starts_with('/'))
        && lower
            .bytes()
            .all(|byte| byte.is_ascii_graphic() && byte != b'"' && byte != b'\\')
}

/// Whether all words are somewhere in the scenery.
fn fits(scenery: &Scenery, words: &[String]) -> bool {
    if words.is_empty() {
        return true;
    }
    let of_trains = scenery.trains.iter().flat_map(|train| {
        let texts = train
            .description
            .0
            .values()
            .chain(train.task.0.values())
            .chain(&train.timetable);
        texts.chain(train.cars.iter().flat_map(|car| [&car.name, &car.model]))
    });
    let own = [&scenery.title, &scenery.description, &scenery.category]
        .into_iter()
        .flat_map(|text| text.0.values());
    let texts: Vec<String> = own
        .chain([&scenery.file])
        .chain(of_trains)
        .map(|text| plain(text))
        .collect();
    words
        .iter()
        .all(|word| texts.iter().any(|text| text.contains(word.as_str())))
}

fn issue_name(kind: &rsz_vfs::IssueKind) -> Message {
    use rsz_vfs::IssueKind as I;
    match kind {
        I::Name(fault) => say!("issue.name", reason = fault.to_string()),
        I::NotUnicode => say!("issue.not_unicode"),
        I::Unreadable(reason) => say!("issue.unreadable", reason = reason),
        I::Link | I::LinkLoop => say!("issue.link"),
        I::CaseTwin => say!("issue.case_twin"),
    }
}

fn kind_name(kind: VehicleKind) -> Message {
    use VehicleKind as K;
    match kind {
        K::ElectricLocomotive => say!("kind.electric_locomotive"),
        K::DieselLocomotive => say!("kind.diesel_locomotive"),
        K::SteamLocomotive => say!("kind.steam_locomotive"),
        K::Railcar => say!("kind.railcar"),
        K::ElectricMultipleUnit => say!("kind.electric_multiple_unit"),
        K::Utility => say!("kind.utility"),
        K::Draisine => say!("kind.draisine"),
        K::Tram => say!("kind.tram"),
        K::Coach => say!("kind.coach"),
        K::Carriage => say!("kind.carriage"),
        K::Truck => say!("kind.truck"),
        K::Bus => say!("kind.bus"),
        K::Car => say!("kind.car"),
        K::Human => say!("kind.human"),
        K::Animal => say!("kind.animal"),
        K::Unknown => say!("kind.unknown"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Of `tests/unit/test_scenery_link.cpp` of MaSzyna.
    #[test]
    fn an_address_of_a_web_page_is_told_from_anything_else() {
        for address in ["https://eu07.pl/Opis?a=1&b=2", "HTTP://eu07.pl", "http://a"] {
            assert!(is_web_address(address), "{address}");
        }
        for other in [
            "",
            "https://",
            "http://",
            "https:///x",
            "https://eu07.pl/\"x",
            "https://eu07.pl/a b",
            "https://eu07.pl/a\\b",
            "https://eu07.pl/ż",
            "file:///c:/x.pdf",
            "mailto:x.pdf",
            "ftp://eu07.pl/x.pdf",
            "inne/opis.pdf",
            "//eu07-unit-test.invalid/share/x.pdf",
        ] {
            assert!(!is_web_address(other), "{other}");
        }
    }
}
