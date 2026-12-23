// SPDX-License-Identifier: MPL-2.0
//! The files of the vehicles as they are drawn, for the vehicles of the simulation, which knows them by other files.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

use rsz_scenery::{Node, Vehicle};
use rsz_sim::load::kind::KindKey;
use rsz_text::Diagnostics;
use rsz_vehicle::world::WorldVehicle;

use crate::content::Content;
use crate::content::vehicle::VehicleKind;

type Read = (KindKey, Option<Arc<VehicleKind>>);

/// The kinds of vehicles which are known.
pub struct Kinds {
    /// Those of the scenery, by the names of the vehicles: two of one skin may carry different loads.
    by_name: HashMap<String, Arc<VehicleKind>>,
    by_key: HashMap<KindKey, Arc<VehicleKind>>,
    asked: HashSet<KindKey>,
    done: (Sender<Read>, Mutex<Receiver<Read>>),
}

fn key_of(vehicle: &WorldVehicle) -> KindKey {
    KindKey::new(
        &vehicle.stock.folder,
        &vehicle.stock.type_name,
        vehicle.skin.as_deref(),
    )
}

impl Kinds {
    /// Those of a scenery.
    pub fn new(content: &Content) -> Self {
        let mut by_name = HashMap::new();
        let mut by_key = HashMap::new();
        for entry in content.trains.iter().flat_map(|train| &train.vehicles) {
            let Some(kind) = &entry.kind else { continue };
            by_key
                .entry(KindKey::of(&entry.vehicle))
                .or_insert_with(|| Arc::clone(kind));
            if let Some(name) = &entry.vehicle.node.name {
                by_name
                    .entry(name.to_lowercase())
                    .or_insert_with(|| Arc::clone(kind));
            }
        }
        let (sender, receiver) = channel();
        Self {
            by_name,
            by_key,
            asked: HashSet::new(),
            done: (sender, Mutex::new(receiver)),
        }
    }

    /// The kind of a vehicle, if it is known.
    pub fn known(&self, vehicle: &WorldVehicle) -> Option<Arc<VehicleKind>> {
        let key = key_of(vehicle);
        let named = self.by_name.get(&vehicle.name().to_lowercase());
        let fits = |kind: &&Arc<VehicleKind>| {
            KindKey::new(&kind.folder, &kind.type_name, kind.skin.as_deref()) == key
        };
        named.filter(fits).or_else(|| self.by_key.get(&key)).cloned()
    }

    /// The kind of a vehicle. One which came into the scenery later is read on another thread, and known some moments after.
    pub fn find(&mut self, content: &Arc<Content>, vehicle: &WorldVehicle) -> Option<Arc<VehicleKind>> {
        if let Some(known) = self.known(vehicle) {
            return Some(known);
        }
        let key = key_of(vehicle);
        if self.asked.insert(key.clone()) {
            let (content, done) = (Arc::clone(content), self.done.0.clone());
            let name = vehicle.name().to_owned();
            rayon::spawn(move || {
                let entry = Vehicle {
                    node: Node {
                        name: Some(name.as_str().into()),
                        ..Node::default()
                    },
                    folder: key.folder.trim_start_matches("dynamic/").into(),
                    skin: (key.skin != "none").then(|| key.skin.as_str().into()),
                    definition: key.type_name.as_str().into(),
                    own_track: None,
                    offset: 0.0,
                    turned: false,
                    driver: "nobody".into(),
                    coupling: 0,
                    parameters: None,
                    load: None,
                    destination: None,
                    at: ("".into(), 0),
                };
                let kind = VehicleKind::read(&content.files, &entry, &Diagnostics::default())
                    .inspect_err(|error| tracing::warn!("the vehicle {name} isn't drawn: {error}"));
                let _ = done.send((key, kind.ok().map(Arc::new)));
            });
        }
        None
    }

    /// Takes what was read meanwhile.
    pub fn receive(&mut self) {
        let Ok(receiver) = self.done.1.get_mut() else {
            return;
        };
        while let Ok((key, kind)) = receiver.try_recv() {
            if let Some(kind) = kind {
                self.by_key.insert(key, kind);
            }
        }
    }
}
