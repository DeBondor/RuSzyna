// SPDX-License-Identifier: MPL-2.0
//! Reads a scenery and makes its map, without a simulation: the trains stand where they begin. The tests use it as well.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_core::glam::Vec3;
use rsz_core::{EventId, InstanceId, MemCellId, VehicleId};
use rsz_events::{Events, Linker, Program};
use rsz_map::{Live, Map, Options, PlatformSurfaces, VehicleMark, train_label};
use rsz_model::{Aabb, LoadOptions, Model};
use rsz_scenery::{Entry, Item, Lines, Triangles, Visitor};
use rsz_text::Diagnostics;
use rsz_track::{Names, Network, Settings, Train, Wires};
use rsz_vfs::{Layer, LayerSource, Vfs};

/// How long a vehicle is taken for: its real length is in a file this program doesn't read.
const VEHICLE: f64 = 15.0;

/// A scenery with its map.
pub struct World {
    pub map: Map,
    pub network: Network,
    pub wires: Wires,
    pub events: Events,
    pub vehicles: Vec<VehicleMark>,
    /// What the vehicles with a driver are made of: the first one of each train and all of its vehicles.
    pub trains: Vec<(VehicleId, Vec<VehicleId>)>,
    pub times: Times,
    pub tracks: usize,
    pub entries: usize,
}

/// How long each part took.
#[derive(Clone, Copy, Debug, Default)]
pub struct Times {
    /// Reading the text.
    pub reading: Duration,
    /// Joining the tracks and the events.
    pub joining: Duration,
    /// Making the map.
    pub map: Duration,
}

/// The files of an installation.
pub fn files(folder: &Path) -> Result<Vfs, Box<dyn std::error::Error>> {
    let layer = Layer::scan(LayerSource::installation(folder))?;
    Ok(Vfs::new(vec![Arc::new(layer)])?)
}

#[derive(Default)]
struct Reader {
    entries: Vec<Entry>,
    surfaces: PlatformSurfaces,
}

impl Visitor for Reader {
    fn entry(&mut self, entry: Entry) {
        self.entries.push(entry);
    }
    fn triangles(&mut self, triangles: Triangles) {
        self.surfaces.add(&triangles);
    }
    fn lines(&mut self, _: Lines) {}
}

struct Known<'p> {
    program: &'p Program,
    models: HashMap<&'p str, InstanceId>,
}

impl Names for Known<'_> {
    fn event(&self, name: &str) -> Option<EventId> {
        self.program.event(name)
    }
    fn cell(&self, name: &str) -> Option<MemCellId> {
        self.program.cell(name)
    }
    fn model(&self, name: &str) -> Option<InstanceId> {
        self.models.get(name).copied()
    }
}

impl World {
    /// Reads a scenery. Without `ground` its triangles aren't read, which is much quicker, and only the platforms which are models
    /// are known.
    pub fn read(files: &Vfs, name: &str, ground: bool) -> Result<Self, rsz_scenery::Error> {
        let diagnostics = Diagnostics::default();
        let clock = Instant::now();
        let mut reader = Reader::default();
        let options = rsz_scenery::Options {
            geometry: ground,
            ..Default::default()
        };
        rsz_scenery::read(files, name, &options, &diagnostics, &mut reader)?;
        let Reader { entries, surfaces } = reader;
        let reading = clock.elapsed();

        let clock = Instant::now();
        let program = Linker::link(&entries, &Default::default(), &|_, _| true);
        let models = entries.iter().filter_map(|entry| match &entry.item {
            Item::Model(model) => Some(model.node.name.as_deref()),
            _ => None,
        });
        let models = (0..)
            .map(InstanceId)
            .zip(models)
            .filter_map(|(id, name)| Some((name?, id)))
            .collect();
        let known = Known {
            program: &program,
            models,
        };
        let mut network = Network::new(&entries, &known, Settings::default(), &diagnostics);
        let wires = Wires::new(&entries, &diagnostics);
        let events = Events::new(Arc::new(program), 1);
        let joining = clock.elapsed();

        let clock = Instant::now();
        let size_of = |name: &str| {
            let name = name.trim_start_matches(['/', '#']);
            let name = name.rsplit_once('.').map_or(name, |(name, _)| name);
            let model = Model::load(
                files,
                &format!("models/{name}"),
                &LoadOptions::scenery(),
                &diagnostics,
            )
            .ok()?;
            let parts = model.parts(|submodel| submodel.visible && submodel.drawn_at(0.0));
            let bounds = parts
                .iter()
                .filter_map(|part| part.bounds())
                .reduce(Aabb::union)?;
            Some([bounds.min, bounds.max] as [Vec3; 2])
        };
        let map = Map::new(
            &entries,
            &network,
            &wires,
            &events,
            &Options {
                size_of: Some(&size_of),
                surfaces: Some(&surfaces),
            },
        );
        let map_time = clock.elapsed();
        let (vehicles, trains) = place_vehicles(&entries, &mut network);
        Ok(Self {
            map,
            tracks: network.tracks().len(),
            network,
            wires,
            events,
            vehicles,
            trains,
            times: Times {
                reading,
                joining,
                map: map_time,
            },
            entries: entries.len(),
        })
    }

    /// How large it is and how long it took.
    pub fn summary(&self) -> String {
        let Times {
            reading,
            joining,
            map,
        } = self.times;
        format!(
            "{} entries, {} tracks; reading {reading:.1?}, joining {joining:.1?}, map {map:.1?}, about {:.1} MB",
            self.entries,
            self.tracks,
            self.map.memory() as f64 / 1e6
        )
    }

    /// The world as it is now.
    pub fn live(&self) -> Live<'_> {
        Live {
            network: &self.network,
            wires: &self.wires,
            events: &self.events,
            vehicles: &self.vehicles,
        }
    }
}

/// Puts the vehicles of the trainsets onto their tracks, one after another. A rough guess is enough for a picture: the first one
/// stands at the offset, and the others behind it.
fn place_vehicles(
    entries: &[Entry],
    network: &mut Network,
) -> (Vec<VehicleMark>, Vec<(VehicleId, Vec<VehicleId>)>) {
    let mut vehicles: Vec<VehicleMark> = Vec::new();
    let mut trains = Vec::new();
    for entry in entries {
        let Item::Trainset(set) = &entry.item else {
            continue;
        };
        let Some(mut track) = network.find(&set.track.to_lowercase()) else {
            continue;
        };
        let mut distance = f64::from(set.offset);
        // whether the train goes towards the end of the track it is on
        let mut forwards = !set.reversed;
        let mut own = Vec::new();
        let mut driver = None;
        for vehicle in &set.vehicles {
            // off the end of a track the next one goes on
            for _ in 0..100 {
                let Some(length) = network.track(track).map(|track| track.length) else {
                    break;
                };
                if (0.0..=length).contains(&distance) {
                    break;
                }
                let end = u8::from(distance > length);
                let Some((link, _)) = network.onward(track, network.state(track).set & 1, end) else {
                    break;
                };
                let over = if end == 1 { distance - length } else { -distance };
                let next = network.track(link.track).map_or(0.0, |track| track.length);
                forwards = forwards == ((end == 1) == (link.end == 0));
                distance = if link.end == 0 { over } else { next - over };
                track = link.track;
            }
            let Some(segment) = network.track(track).map(|track| track.path(0)) else {
                continue;
            };
            let place = segment.placement(distance.clamp(0.0, segment.length()));
            let ahead = segment.point_at((distance + 1.0).min(segment.length()))
                - segment.point_at((distance - 1.0).max(0.0));
            let way = ahead.normalize_or_zero() * if forwards { 1.0 } else { -1.0 };
            let id = VehicleId::from(vehicles.len());
            let is_driver = driver.is_none() && matches!(&*vehicle.driver, "headdriver" | "reardriver");
            let label = is_driver.then(|| {
                let name = set.name.rsplit(['/', '\\']).next().unwrap_or_default();
                train_label(name, vehicle.node.name.as_deref().unwrap_or_default())
            });
            if is_driver {
                driver = Some(id);
            }
            network.add_vehicle(track, id, &Train::default(), &mut Vec::new());
            own.push(id);
            vehicles.push(VehicleMark {
                id,
                position: place.position,
                front: way,
                length: VEHICLE,
                label,
                speed: f64::from(set.velocity) / 3.6,
            });
            distance += if forwards { -VEHICLE } else { VEHICLE };
        }
        if let Some(driver) = driver {
            trains.push((driver, own));
        }
    }
    (vehicles, trains)
}
