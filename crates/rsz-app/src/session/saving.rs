// SPDX-License-Identifier: MPL-2.0
//! Writing a drive down and going on with it. What is saved is the whole state of the simulation, with what it was read by, where the
//! player was, and the trains the machines of others had. `rsz_launcher_core::saves` keeps it with a header a list can be made of.
//!
//! The state is taken between two frames, which is a copy in memory. Packing and writing it goes on beside the game.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};

use rsz_core::VehicleId;
use rsz_launcher_core::date::Date;
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::play::ClockTime;
use rsz_launcher_core::profile::Vehicle;
use rsz_launcher_core::saves::{SaveHeader, SaveKind, Saves};
use rsz_launcher_core::text::Message;
use rsz_sim::net::{Elsewhere, Terms};
use rsz_sim::{Saved, Simulation};
use rsz_walk::WalkState;
use serde::{Deserialize, Serialize};

use super::party::Party;
use crate::content::Wish;
use crate::text::{say, say_with};
use crate::world::News;

/// The first bytes of a drive of the game, and the version of what follows them.
const MAGIC: &[u8; 8] = b"RSZGAME\x02";
/// Unpacked it isn't larger than this. What a file says of its size is believed no further.
const MOST: usize = 600 << 20;
/// Quick rather than small: a state shrinks to a fifth or so, and nobody waits for it.
const LEVEL: u8 = 2;

/// What a drive is gone on with.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedGame {
    /// What the scenery was read by.
    pub terms: Terms,
    /// How the player's person was.
    pub me: Option<WalkState>,
    /// Metres the player has driven.
    pub driven: f64,
    /// The trains which moved on the machines of others.
    pub elsewhere: Elsewhere,
    /// The simulation: [`Saved`] as bytes.
    pub state: Vec<u8>,
}

impl SavedGame {
    /// As the bytes of a file.
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        let plain = postcard::to_stdvec(self).map_err(|error| error.to_string())?;
        let mut bytes = MAGIC.to_vec();
        bytes.extend(miniz_oxide::deflate::compress_to_vec(&plain, LEVEL));
        Ok(bytes)
    }

    /// From a file, wherever it is from.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Message> {
        let damaged = |reason: String| say_with("save.damaged", &[("reason", &reason)]);
        let packed = bytes
            .strip_prefix(MAGIC)
            .ok_or_else(|| say("save.other_version"))?;
        let plain = miniz_oxide::inflate::decompress_to_vec_with_limit(packed, MOST)
            .map_err(|error| damaged(format!("{:?}", error.status)))?;
        postcard::from_bytes(&plain).map_err(|error| damaged(error.to_string()))
    }

    /// The state of the simulation.
    pub fn simulation(&self) -> Result<Saved, Message> {
        Saved::from_bytes(&self.state)
            .map_err(|error| say_with("save.damaged", &[("reason", &error.to_string())]))
    }

    /// What to load for it. The rest is as the player has it now.
    pub fn wish(&self, own: Wish) -> Wish {
        Wish {
            scenery: self.terms.scenery.clone(),
            time: self.terms.time,
            date: self.terms.date,
            weather: self.terms.weather.clone(),
            temperature: self.terms.temperature,
            seed: self.terms.seed,
            buckling: Some(self.terms.buckling),
            ..own
        }
    }
}

/// How a drive is to be saved.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveWish {
    /// What the player calls it.
    pub name: String,
    /// By hand, or by itself.
    pub kind: SaveKind,
    /// What was seen then. It is made a PNG on the thread which writes, as that takes a while.
    pub picture: Option<Arc<rsz_texture::Image>>,
    /// How many of those saved by themselves are kept.
    pub keep: usize,
}

/// Where the drives of a player go.
#[derive(Clone, Debug)]
pub struct Shelf {
    /// The folder.
    pub saves: Saves,
    /// What the launcher has changed of the scenario.
    pub overlay: Option<PathBuf>,
}

impl Shelf {
    /// That of a player.
    pub fn of(folders: Option<&Folders>, overlay: Option<PathBuf>) -> Option<Self> {
        let dir = folders?.saves();
        let dir = dir.inspect_err(|failure| tracing::warn!("drives can't be saved: {failure}"));
        Some(Self {
            saves: Saves::open(dir.ok()?),
            overlay,
        })
    }
}

/// Saves the drives of a running world.
pub struct Saver {
    shelf: Option<Shelf>,
    terms: Terms,
    told: (Sender<News>, Receiver<News>),
    /// One is being written.
    busy: Arc<()>,
}

impl Saver {
    /// For a scenery read by these terms.
    pub fn new(shelf: Option<Shelf>, terms: Terms) -> Self {
        Self {
            shelf,
            terms,
            told: channel(),
            busy: Arc::default(),
        }
    }

    /// What became of the last ones.
    pub fn take_news(&self) -> Vec<News> {
        self.told.1.try_iter().collect()
    }

    /// Whether one is being written.
    pub fn is_busy(&self) -> bool {
        Arc::strong_count(&self.busy) > 1
    }

    /// Takes the state now and writes it beside the game.
    pub fn save(&self, party: &mut Party, me: &Me<'_>, wish: SaveWish) -> Result<(), Message> {
        let Some(shelf) = self.shelf.clone() else {
            return Err(say("save.no_folder"));
        };
        if party.is_visit() {
            return Err(say("save.not_ours"));
        }
        if self.is_busy() {
            // the one before it is as good
            return if wish.kind == SaveKind::Automatic {
                Ok(())
            } else {
                Err(say("save.busy"))
            };
        }
        let start = std::time::Instant::now();
        let failed = |reason: String| say_with("save.failed", &[("reason", &reason)]);
        let elsewhere = party.elsewhere();
        let header = SaveHeader {
            hosted: party.is_shared(),
            ..header(party, me, &wish, &self.terms)
        };
        let state = party.save().map_err(|error| failed(error.to_string()))?;
        let taken = start.elapsed();
        let mut game = SavedGame {
            terms: Terms {
                rules: party.rules().clone(),
                ..self.terms.clone()
            },
            me: me.state,
            driven: me.driven,
            elsewhere,
            state: Vec::new(),
        };
        let (told, busy) = (self.told.0.clone(), Arc::clone(&self.busy));
        let work = move || {
            let _busy = busy;
            let start = std::time::Instant::now();
            let written = state
                .to_bytes()
                .map_err(|error| error.to_string())
                .and_then(|bytes| {
                    game.state = bytes;
                    game.to_bytes()
                })
                .and_then(|bytes| {
                    // a drive without its picture is still a drive
                    let picture = wish.picture.as_deref().and_then(|image| {
                        let png = image.to_png();
                        png.inspect_err(|error| tracing::warn!("no picture of the drive: {error}"))
                            .ok()
                    });
                    let overlay = shelf.overlay.as_deref();
                    let id = shelf.saves.write(header, &bytes, picture.as_deref(), overlay);
                    let id = id.map_err(|failure| failure.message.en)?;
                    if wish.kind == SaveKind::Automatic
                        && let Err(failure) = shelf.saves.prune(wish.keep)
                    {
                        tracing::warn!("old drives can't be deleted: {failure}");
                    }
                    Ok((id, bytes.len()))
                });
            // the game may be over by then
            let _ = told.send(News::Say(match written {
                Ok((id, bytes)) => {
                    tracing::info!(
                        "the drive is saved as {id}: {} KiB, taken in {:.1} ms, written in {:.0} ms",
                        bytes >> 10,
                        taken.as_secs_f64() * 1000.0,
                        start.elapsed().as_secs_f64() * 1000.0
                    );
                    say(if wish.kind == SaveKind::Automatic {
                        "save.done_by_itself"
                    } else {
                        "save.done"
                    })
                }
                Err(reason) => {
                    tracing::warn!("the drive isn't saved: {reason}");
                    failed(reason)
                }
            }));
        };
        std::thread::Builder::new()
            .name("rsz-saving".into())
            .spawn(work)
            .map(drop)
            .map_err(|error| failed(error.to_string()))
    }
}

/// What of the player goes into a saved drive.
pub struct Me<'w> {
    /// Their person.
    pub state: Option<WalkState>,
    /// The vehicle they are in, with the files of it.
    pub vehicle: Option<(VehicleId, &'w crate::content::vehicle::VehicleKind)>,
    /// Metres they have driven.
    pub driven: f64,
}

/// The timetable or the number of the train a vehicle is in.
fn train_name(simulation: &Simulation, vehicle: VehicleId) -> String {
    let driver = simulation.driver(vehicle);
    driver.map_or_else(String::new, |driver| driver.service.run.timetable.train.clone())
}

fn header(simulation: &Simulation, me: &Me<'_>, wish: &SaveWish, terms: &Terms) -> SaveHeader {
    let clock = simulation.sky().world().clock();
    let (date, seconds) = (clock.date(), clock.seconds());
    let minutes = (seconds / 60.0) as u32;
    SaveHeader {
        name: wish.name.clone(),
        kind: wish.kind,
        version: env!("CARGO_PKG_VERSION").to_owned(),
        scenery: terms.scenery.clone(),
        train: me
            .vehicle
            .map(|(id, _)| train_name(simulation, id))
            .unwrap_or_default(),
        vehicle: me.vehicle.map(|(_, kind)| Vehicle {
            folder: kind
                .folder
                .trim_matches('/')
                .trim_start_matches("dynamic/")
                .to_owned(),
            model: kind.type_name.clone(),
            skin: kind.skin.clone(),
            series: kind.type_name.to_uppercase(),
        }),
        vehicle_name: me
            .vehicle
            .and_then(|(id, _)| Some(simulation.vehicles().vehicle(id)?.name().to_owned())),
        time: Some(ClockTime {
            hour: (minutes / 60 % 24) as u8,
            minute: (minutes % 60) as u8,
        }),
        date: Some(Date {
            year: date.year,
            month: date.month,
            day: date.day,
        }),
        seconds: simulation.time() as u64,
        kilometres: (me.driven / 10.0).round() / 100.0,
        ..SaveHeader::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn game() -> SavedGame {
        SavedGame {
            terms: Terms::of(
                &rsz_sim::load::Wish::default(),
                &rsz_sim::Rules {
                    threads: None,
                    ..rsz_sim::Rules::default()
                },
                7,
            ),
            me: None,
            driven: 1234.5,
            elsewhere: Elsewhere::default(),
            state: vec![5; 100_000],
        }
    }

    #[test]
    fn a_drive_comes_back_as_it_was() {
        let bytes = game().to_bytes().expect("it can be written");
        assert!(bytes.len() < 10_000, "it is packed: {}", bytes.len());
        assert_eq!(SavedGame::from_bytes(&bytes), Ok(game()));
        let cut = SavedGame::from_bytes(&bytes[..bytes.len() - 9]);
        assert_eq!(cut.expect_err("it is cut off").key, "save.damaged");
        assert_eq!(
            SavedGame::from_bytes(b"RSZGAME\x09...")
                .expect_err("another version")
                .key,
            "save.other_version"
        );
    }

    proptest! {
        #[test]
        fn garbage_is_refused(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            let mut all = MAGIC.to_vec();
            all.extend(bytes);
            let _ = SavedGame::from_bytes(&all);
        }
    }
}
