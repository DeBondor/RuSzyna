// SPDX-License-Identifier: MPL-2.0
//! How a running world begins: a drive from its start, one which was saved, or the session of somebody else.

use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rsz_core::glam::DVec3;
use rsz_core::{Frame, PlayerId, VehicleId};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::saves::Saves;
use rsz_launcher_core::text::Message;
use rsz_record::blackbox::{Keep, LocalTime};
use rsz_sim::net::{Terms, settle};
use rsz_sim::save::in_polish;
use rsz_sim::{Leaving, RestoreError, Saved, Simulation, walker_of};
use rsz_vfs::UserDir;

use super::RunningWorld;
use super::drive::Drive;
use super::facts::rules::RulesFacts;
use super::kinds::Kinds;
use super::noises;
use crate::content::{Content, LoadFailure, Stage, Watch, Wish};
use crate::session::Party;
use crate::session::lead::{Lead, LeadWish};
use crate::session::saving::{SavedGame, Saver, Shelf};
use crate::session::visit::{Arrival, VisitWish, knock};
use crate::text::{say, say_with, say_with_message};
use crate::world::looks::{self, Stand};
use crate::world::{Made, News, Start, WorldMaker};

/// The player alone, or who leads the session.
const FIRST: PlayerId = PlayerId(0);
/// Guests come in so far beside the train of the host \[m\]: clear of it, and of a train on the next track.
const BESIDE: f64 = 0.9;
/// A place of the scenery is near to the host within this \[m\].
const NEAR: f64 = 80.0;
/// The folder of the player's data the scripts of sceneries may keep files in.
const SCRIPTS: &str = "scripts";

/// Makes a [`RunningWorld`].
#[derive(Default)]
pub struct RunningMaker {
    /// The vehicle to begin in, by its name.
    pub vehicle: Option<String>,
    /// Begin beside the track although somebody drives a train.
    pub on_foot: bool,
    /// The name others see.
    pub player: Option<String>,
    /// Where the forms people walk in are kept.
    pub cache: Option<UserDir>,
    /// The difficulty the player chose.
    pub rules: rsz_launcher_core::settings::Rules,
    /// Lets others in.
    pub lead: Option<LeadWish>,
    /// Goes to somebody else.
    pub visit: Option<VisitWish>,
    /// The player's folders, for what stays of the drive: the black box, the log and the odometers. None: nothing stays.
    pub folders: Option<Folders>,
    /// How many recordings of the black box stay there.
    pub keep: Keep,
    /// The player wants no recordings. There is a driving log all the same.
    pub without_recording: bool,
    /// Goes on with this saved drive.
    pub saved: Option<(Saves, String)>,
    /// Where drives are saved.
    pub shelf: Option<Shelf>,
    /// Told the scenery once it is known, for whoever looks for its files.
    pub scenery: Arc<OnceLock<String>>,
    /// What [`WorldMaker::prepare`] found out.
    pub prepared: Prepared,
}

/// What is known before the scenery is read.
#[derive(Default)]
pub struct Prepared {
    /// The clock the scenery was begun by, for one which plays today or now: that of who leads, or of the saved drive.
    now: Option<(rsz_weather::Date, f64)>,
    arrival: Option<Arrival>,
    saved: Option<SavedGame>,
}

impl WorldMaker for RunningMaker {
    fn prepare(&mut self, wish: Wish, watch: &Watch) -> Result<Wish, LoadFailure> {
        let mut wish = if let Some(visit) = self.visit.take() {
            let arrival = knock(visit, watch)?;
            let wish = arrival.wish(wish);
            self.prepared.now = arrival.now();
            self.prepared.arrival = Some(arrival);
            wish
        } else if let Some((saves, id)) = self.saved.take() {
            let failed = LoadFailure::Failed;
            let found = saves.read(&id).map_err(|failure| failed(failure.message))?;
            let saved = SavedGame::from_bytes(&found.state).map_err(failed)?;
            let wish = saved.wish(wish);
            self.prepared.now = saved.terms.now;
            self.prepared.saved = Some(saved);
            wish
        } else {
            self.prepared.now = Some(clock());
            wish
        };
        // the simulation reads the scenery at the same time as the picture, so it has to know all of this before
        wish.now = self.prepared.now;
        if self.prepared.arrival.is_none() {
            // in the session of somebody else the scripts run on their machine
            let folder = self
                .folders
                .as_ref()
                .map(|folders| folders.data.subfolder(SCRIPTS));
            wish.script_data = folder.and_then(|folder| Some(folder.ok()?.root().to_owned()));
        }
        let _ = self.scenery.set(wish.scenery.clone());
        Ok(wish)
    }

    fn make(mut self: Box<Self>, content: &Arc<Content>, watch: &Watch) -> Result<Made, Message> {
        let clock = std::time::Instant::now();
        let took = |what: &str| tracing::debug!("{what}: {:.2} s", clock.elapsed().as_secs_f64());
        let begun = content.simulated_wish.clone();
        let simulated = read(content, watch)?;
        took("the simulation has read the scenery");
        if self.prepared.arrival.is_some() || self.lead.is_some() {
            // somebody else may set a route before this player opens the map, and the world mustn't wait for the signals then
            let known = Arc::clone(&simulated);
            let looks = std::thread::Builder::new().name("rsz-signals".into());
            let begun = looks.spawn(move || known.signals().all().len());
            if let Err(error) = begun {
                tracing::warn!(%error, "the signals are looked for once they are needed");
            }
        }
        let kinds = Kinds::new(content);
        let (me, party, start, saver, driven);
        // a drive which goes on, and that of a host, have the rules they were begun with
        let begins = self.prepared.arrival.is_none() && self.prepared.saved.is_none();
        // what there is to be told of a scenery which isn't what it was
        let mut remarks = Vec::new();
        if let Some(arrival) = self.prepared.arrival.take() {
            let (simulation, visit) = arrival.enter(content, simulated, watch)?;
            let terms = Terms::of(&begun, simulation.rules(), 0);
            party = Party::visiting(simulation, visit);
            me = party.me();
            let place = party.folk().walker(walker_of(me)).map(|walker| walker.state());
            start = Start::As(place.ok_or_else(|| say("session.no_answer"))?);
            // the drive is that of the host: only they can save it
            saver = Saver::new(None, terms);
            driven = 0.0;
        } else {
            me = FIRST;
            let saved = self.prepared.saved.take();
            let name = self.player.as_deref().unwrap_or("Player");
            let mut simulation = match &saved {
                Some(saved) => {
                    let mut simulation;
                    (simulation, remarks) = go_on(&simulated, &saved.simulation()?)?;
                    settle(&mut simulation, me, &saved.elsewhere, Leaving::ToComputer);
                    simulation
                }
                None => {
                    let rules = crate::session::rules::of(&self.rules);
                    Simulation::new(
                        &simulated,
                        if self.lead.is_some() {
                            rules.for_session()
                        } else {
                            rules
                        },
                    )
                }
            };
            driven = saved.as_ref().map_or(0.0, |saved| saved.driven);
            start = match saved.and_then(|saved| saved.me) {
                Some(state) if simulation.folk().player(me).is_some() => Start::As(state),
                _ => {
                    let start = first_start(content, &simulation, &kinds, &self);
                    let (position, yaw) = place_of(&simulation, &kinds, &start);
                    simulation.enter_alone(name, position, yaw);
                    start
                }
            };
            if let Some(player) = simulation.player_mut(me) {
                name.clone_into(&mut player.name);
            }
            let terms = Terms::of(&begun, simulation.rules(), 0);
            party = match &self.lead {
                Some(wish) => {
                    let door = door_of(content, &simulation, &kinds, &start);
                    let lead = Lead::open(&mut simulation, content, wish, &begun, door)?;
                    Party::leading(simulation, lead)
                }
                None => Party::alone(simulation),
            };
            saver = Saver::new(self.shelf.take(), terms);
        }
        let in_force = RulesFacts {
            chosen: if begins {
                self.rules.clone()
            } else {
                crate::session::rules::told(party.rules())
            },
            locked: party.is_visit(),
            debug: party.rules().physics.debug,
        };
        let ears = Arc::new(noises::Ears::default());
        let mut world = RunningWorld::new(content, party, kinds, saver, &ears, in_force);
        world.simulation.set_blade_lengths(content.look.blade_lengths());
        world.driven = driven;
        world.news.extend(remarks.into_iter().map(News::Say));
        world.data = self.folders.as_ref().map(|folders| folders.data.clone());
        world.prepare_forms(self.cache.as_ref());
        took("somebody is in it and can walk in the vehicles");
        world.drive = Some(Drive::start(
            &mut world.simulation,
            me,
            self.folders.as_ref(),
            (!self.without_recording).then_some(self.keep),
            env!("CARGO_PKG_VERSION"),
        ));
        watch.at(Stage::World, 1.0);
        Ok(Made {
            world: Box::new(world),
            sound: Some(Box::new(crate::sound::running::RunningSound::new(content, ears))),
            start,
        })
    }
}

/// A saved drive in its scenery, and what the player is to be told of a scenery which has changed since.
fn go_on(
    content: &Arc<rsz_sim::load::Content>,
    state: &Saved,
) -> Result<(Simulation, Vec<Message>), Message> {
    let both = |texts: &[String], key: &str| Message {
        key: key.to_owned(),
        pl: texts
            .iter()
            .map(|text| in_polish(text).unwrap_or_else(|| text.clone()))
            .collect::<Vec<_>>()
            .join("; "),
        en: texts.join("; "),
    };
    match Simulation::restore_told(content, state) {
        Ok((simulation, remarks)) => {
            remarks.iter().for_each(|remark| tracing::warn!("{remark}"));
            let told = remarks
                .iter()
                .map(|remark| both(std::slice::from_ref(remark), "remark"));
            Ok((simulation, told.collect()))
        }
        Err(RestoreError::Changed { reasons, .. }) => {
            let reasons = both(&reasons, "");
            Err(say_with_message("save.changed", "reasons", &reasons))
        }
        Err(error) => Err(say_with("save.damaged", &[("reason", &error.to_string())])),
    }
}

/// The day and the seconds since midnight on the clock of the player.
fn clock() -> (rsz_weather::Date, f64) {
    let now = LocalTime::now();
    let date = rsz_weather::Date {
        year: now.year.into(),
        month: now.month,
        day: now.day,
    };
    let minutes = f64::from(now.hour) * 60.0 + f64::from(now.minute);
    (date, minutes * 60.0 + f64::from(now.second))
}

/// Where the player of a new drive begins.
fn first_start(content: &Content, simulation: &Simulation, kinds: &Kinds, maker: &RunningMaker) -> Start {
    let view = simulation.view();
    let stands: Vec<_> = view
        .vehicles()
        .filter_map(|seen| {
            let kind = kinds.known(seen.vehicle())?;
            let driven = simulation.driver(seen.id()).is_some();
            let cab = simulation.vehicles().fleet().vehicle(seen.id());
            let cab = cab.map_or(1, |body| body.state.cab.occupied);
            Some((seen.id(), seen.name(), kind, seen.pose, driven, cab))
        })
        .collect();
    let stands: Vec<_> = stands
        .iter()
        .map(|(id, name, kind, pose, driven, cab)| Stand {
            id: *id,
            name,
            kind,
            pose: *pose,
            driver: driven.then_some(if *cab < 0 { 2 } else { 1 }),
        })
        .collect();
    looks::start(content, &stands, maker.vehicle.as_deref(), maker.on_foot)
}

/// Beside a vehicle, looking at it.
fn beside(simulation: &Simulation, kinds: &Kinds, vehicle: VehicleId, away: f64) -> (DVec3, f64) {
    let view = simulation.view();
    let Some(seen) = view.vehicle(vehicle) else {
        return (DVec3::ZERO, 0.0);
    };
    let width = kinds.known(seen.vehicle()).map_or(3.0, |kind| kind.cross().0);
    let place = seen.pose.to_parent(DVec3::new(width * 0.5 + away, 1.0, 0.0));
    let way = seen.pose.position - place;
    (place, way.x.atan2(way.z))
}

/// The place in the world a person begins at.
fn place_of(simulation: &Simulation, kinds: &Kinds, start: &Start) -> (DVec3, f64) {
    match start {
        Start::OnFoot { position, yaw } => (*position, *yaw),
        Start::Cab(vehicle, _) => beside(simulation, kinds, *vehicle, 2.5),
        Start::As(state) => match state.frame {
            Frame::World => (state.position, state.yaw),
            Frame::Vehicle(vehicle) => beside(simulation, kinds, vehicle, 2.5),
        },
    }
}

/// Where the others come in: near the host, and not in front of a train. Where the scenery has a camera for walkers it is better than any
/// place beside a train: there is a platform mostly.
fn door_of(content: &Content, simulation: &Simulation, kinds: &Kinds, start: &Start) -> (DVec3, f64) {
    let host = place_of(simulation, kinds, start).0;
    let cameras = content.cameras().into_values();
    let views = cameras.map(|camera| crate::content::places::camera_view(&camera));
    let near = views
        .filter(|(place, ..)| *place != DVec3::ZERO && place.distance(host) < NEAR)
        .min_by(|one, other| one.0.distance(host).total_cmp(&other.0.distance(host)));
    if let Some((place, yaw, _)) = near
        && !matches!(start, Start::OnFoot { .. })
    {
        return (place, yaw);
    }
    match start {
        Start::Cab(vehicle, _) => beside(simulation, kinds, *vehicle, BESIDE),
        Start::As(state) => match state.frame {
            Frame::Vehicle(vehicle) => beside(simulation, kinds, vehicle, BESIDE),
            Frame::World => (state.position + DVec3::Y, state.yaw),
        },
        Start::OnFoot { position, yaw } => (*position, *yaw),
    }
}

/// Reads the scenery for the simulation, which keeps other things of it than the picture does.
pub(super) fn read(content: &Arc<Content>, watch: &Watch) -> Result<Arc<rsz_sim::load::Content>, Message> {
    let wish = content.simulated_wish.clone();
    // it was begun when the texts were read, unless somebody else asked for it before
    let loading = content.take_simulated().unwrap_or_else(|| {
        let inner = Arc::new(rsz_sim::load::Watch::new());
        let (files, own) = (content.files.clone(), Arc::clone(&inner));
        crate::content::Simulated {
            watch: inner,
            thread: std::thread::spawn(move || rsz_sim::load::Content::load(files, &wish, &own)),
        }
    });
    while !loading.thread.is_finished() {
        if watch.is_stopped() {
            loading.watch.stop();
        }
        watch.at(Stage::World, loading.watch.progress() * 0.8);
        std::thread::sleep(Duration::from_millis(5));
    }
    let Ok(read) = loading.thread.join() else {
        return Err(say("fault.world_stopped"));
    };
    let mut read = read.map_err(|error| say_with("fault.scenery", &[("reason", &error.to_string())]))?;
    if let Some(read) = Arc::get_mut(&mut read) {
        // what the player asked of the day and the weather is worked out once, for the picture
        read.weather = content.weather.clone();
        // the picture works out how long the blades are, and the joints behind them are heard where they are seen
        read.network.set_blade_lengths(content.look.blade_lengths());
    }
    Ok(read)
}

#[cfg(test)]
mod tests {
    use rsz_vfs::{Layer, LayerSource, Vfs};

    use super::*;
    use crate::content::files::{mount, own_world};

    #[test]
    fn the_joints_behind_the_blades_are_heard_where_they_are_seen() {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::create_dir_all(folder.path().join("scenery")).expect("a folder in it");
        // the blades of a short curve are far from 65 % of a switch as long as this
        let switch = "node -1 0 points track switch 66 1.435 0.15 25 20 0 flat vis\nrail 4 none 0.2 0.5 0.5\n\
                      0 0.2 0 0\n0 0 0\n0 0 0\n0 0.2 66 0\n0\n\
                      0 0.2 0 0\n0 0 22\n-3.6 0 -22\n7.2 0.2 65.6 0\n300\nendtrack\nFirstInit\n";
        std::fs::write(folder.path().join("scenery/made.scn"), switch).expect("a scenery");
        let world = own_world().expect("our own world");
        let files = mount(&world, Some(folder.path()), None, false).expect("its files");
        let wish = Wish {
            scenery: "made.scn".into(),
            ..Wish::default()
        };
        let content = Arc::new(Content::load(files, &wish, &Watch::default()).expect("it can be read"));
        let simulated = read(&content, &Watch::default()).expect("the simulation can read it");
        let points = simulated.network.find("points").expect("the switch");
        let seen = content.look.blade_lengths().find(|(track, _)| *track == points);
        let [heel, _] = seen.expect("it has joints").1;
        assert!((heel - 0.65 * 66.0).abs() > 1.0, "{heel}");
        for path in [0, 1] {
            let heard = simulated.network.joint_of_switch(points, path, heel + 0.5);
            let heard = heard.expect("a joint");
            assert!((heard.at - 0.5).abs() < 1.5, "{path}: {heard:?}");
        }
        let past = simulated.network.joint_phase(points, heel + 0.5);
        assert!(past.is_some_and(|past| (past - 0.5).abs() < 1e-3), "{past:?}");
    }

    /// An event which waits for its time, so a drive can't go on without it.
    const EVENT: &str = "event onstart_potem updatevalues 300 kom koniec 8 * endevent\n";

    fn track(name: &str, from: f64, to: f64) -> String {
        let length = to - from;
        format!(
            "node -1 0 {name} track normal {length} 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
             0 0 {from} 0  0 0 0  0 0 0  0 0 {to} 0  0 endtrack\n"
        )
    }

    /// A scenery made up here, as the picture and the simulation read it.
    fn world(text: &str) -> (tempfile::TempDir, Arc<Content>) {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::create_dir(folder.path().join("scenery")).expect("one in it");
        std::fs::write(folder.path().join("scenery/proba.scn"), text).expect("a file");
        let layer = Layer::scan(LayerSource::installation(folder.path())).expect("it was just written");
        let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer");
        let wish = Wish {
            scenery: "proba.scn".into(),
            ..Wish::default()
        };
        let content = Content::load(files, &wish, &Watch::default());
        let content = content.unwrap_or_else(|_| panic!("it can be read"));
        (folder, Arc::new(content))
    }

    fn made(content: &Arc<Content>, saved: Option<SavedGame>) -> Result<Made, Message> {
        let maker = RunningMaker {
            prepared: Prepared {
                saved,
                ..Prepared::default()
            },
            ..RunningMaker::default()
        };
        Box::new(maker).make(content, &Watch::default())
    }

    #[test]
    fn who_goes_on_in_a_changed_scenery_is_told_so_and_who_cannot_is_told_why() {
        let plain_track = track("tor", 0.0, 1000.0);
        let cell = "node -1 0 kom memcell 5 0 5 pusto 0 0 none endmemcell\n";
        let without = format!("{plain_track}{cell}FirstInit\n");
        let own = format!("{plain_track}{cell}{EVENT}FirstInit\n");
        let (_folder, plain) = world(&own);
        let simulated = read(&plain, &Watch::default()).expect("it is read");
        let mut simulation = Simulation::new(&simulated, crate::session::rules::of(&Default::default()));
        simulation.step();
        let state = simulation.save().expect("it can be saved");
        let saved = || SavedGame {
            terms: Terms::of(&plain.simulated_wish, simulation.rules(), 0),
            me: None,
            driven: 0.0,
            elsewhere: Default::default(),
            state: state.to_bytes().expect("and written"),
        };
        let told = |made: Made| {
            let mut world = made.world;
            let said = world.take_news().into_iter().filter_map(|news| match news {
                News::Say(message) if message.key == "remark" => Some(message),
                _ => None,
            });
            said.collect::<Vec<_>>()
        };
        let (_folder, same) = world(&own);
        let same = told(made(&same, Some(saved())).expect("it goes on"));
        assert!(same.is_empty(), "{same:?}");

        let (_folder, longer) = world(&format!("{}{own}", track("nowy", -3000.0, -2000.0)));
        let remarks = told(made(&longer, Some(saved())).expect("it goes on"));
        assert_eq!(remarks.len(), 1, "{remarks:?}");
        assert!(remarks[0].en.starts_with("the scenery isn't what it was"));
        assert!(remarks[0].pl.starts_with("sceneria zmieniła się"));

        let (_folder, gone) = world(&without);
        let Err(why) = made(&gone, Some(saved())) else {
            panic!("its event is gone");
        };
        assert_eq!(why.key, "save.changed");
        assert!(
            why.en.contains("the event onstart_potem isn't in the scenery"),
            "{}",
            why.en
        );
        assert!(
            why.pl.contains("w scenerii nie ma zdarzenia onstart_potem"),
            "{}",
            why.pl
        );
    }
}
