// SPDX-License-Identifier: MPL-2.0
//! What the server begins with, and begins with again when another state is loaded: the files, the simulation, the session.

use std::collections::HashMap;
use std::fs;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_core::{EventId, PlayerId};
use rsz_launcher_core::library::Scenery;
use rsz_launcher_core::sessions;
use rsz_launcher_core::train::Car;
use rsz_net::HOST;
use rsz_net::bounded::List;
use rsz_net::code::Invitation;
use rsz_net::content::{Manifest, PartKind};
use rsz_net::host::{HostConfig, HostSession};
use rsz_net::net::{Host, NetConfig};
use rsz_net::roles::Permission;
use rsz_scenery::{Action as Deed, Entry, Item, Lines, Options, Sources, Triangles, Visitor, Way};
use rsz_sim::load::{Content, Wish};
use rsz_sim::net::{HostBridge, Terms, channels};
use rsz_sim::{Action, Player, RestoreError, Rights, Saved, Simulation};
use rsz_text::Diagnostics;
use rsz_vfs::{Layer, LayerSource, Vfs};

use super::ServerError;
use crate::config::ServerConfig;
use crate::persistence::{PersistError, RunMarker, latest_valid_autosave, load_bans, load_saved};

/// The largest file with vehicles.
const MOST_VEHICLE_SET: u64 = 256 * 1024;
/// The person of the server is so far above the ground that nobody meets it \[m\]. Below the ground nobody is believed to be.
const ABOVE: f64 = 5000.0;

/// The files of the game with the add-ons over them, in their order.
pub fn build_vfs(content_dirs: &[PathBuf]) -> Result<Vfs, rsz_vfs::Error> {
    let mut layers = Vec::with_capacity(content_dirs.len());
    for (index, dir) in content_dirs.iter().enumerate() {
        let source = if index == 0 {
            LayerSource::installation(dir)
        } else {
            LayerSource::addon(format!("addon-{index}"), dir)
        };
        layers.push(Arc::new(Layer::scan(source)?));
    }
    Vfs::new(layers)
}

/// Where new players come into the world, as in the game: at the first camera of the scenery, beside the first train which is driven, or at
/// the first track.
fn start_point(content: &Content, simulation: &Simulation) -> (DVec3, f64) {
    let camera = content.cameras.values().next();
    if let Some(camera) = camera.filter(|camera| camera.position != DVec3::ZERO) {
        // its angles count from -z
        let yaw = f64::from(camera.angles.y).to_radians() + std::f64::consts::PI;
        return (camera.position, yaw.sin().atan2(yaw.cos()));
    }
    let vehicles = simulation.vehicles();
    let is_train = |id: &rsz_core::VehicleId| {
        let known = vehicles.vehicle(*id);
        known.is_some_and(|vehicle| vehicle.stock.definition.category_flag() == 1)
    };
    let ids = vehicles.ids();
    let driven = ids
        .iter()
        .find(|id| is_train(id) && simulation.driver(**id).is_some());
    let first = driven.or_else(|| ids.iter().find(|id| is_train(id)));
    if let Some(vehicle) = first.and_then(|id| vehicles.vehicle(*id)) {
        let pose = vehicle.state.frame.pose();
        let half = 0.5 * vehicle.stock.definition.length();
        let position = pose.to_parent(DVec3::new(4.1, 1.7, half + 3.0));
        let to = pose.position - position;
        return (position, to.x.atan2(to.z));
    }
    let rail = content
        .network
        .tracks()
        .iter()
        .find(|track| track.way == Way::Rail);
    let place = rail.map_or(DVec3::ZERO, |track| track.middle);
    (place + DVec3::new(4.0, 1.7, 0.0), 0.0)
}

/// The simulation the server begins with: from a save, from the newest autosave after a crash, or anew. And whether it was a crash.
pub(super) fn build_simulation(
    config: &ServerConfig,
    content: &Arc<Content>,
    wanted: Option<&Path>,
) -> Result<(Simulation, bool), ServerError> {
    let dir = &config.autosave.dir;
    if let Some(path) = wanted {
        let (simulation, _) = load_simulation(dir, content, path)?;
        tracing::info!(path = %path.display(), frame = simulation.frames(), "goes on from a save");
        return Ok((simulation, false));
    }
    if config.autosave.restore_after_crash && RunMarker::was_unclean(dir) {
        match latest_valid_autosave(dir).map(|(path, saved)| (path, go_on(content, &saved))) {
            Some((path, Ok((simulation, _)))) => {
                let frame = simulation.frames();
                tracing::warn!(path = %path.display(), frame, "the server broke down before: goes on from the newest autosave");
                return Ok((simulation, true));
            }
            Some((path, Err(error))) => {
                tracing::warn!(path = %path.display(), %error, "the newest autosave doesn't fit: begins anew");
            }
            None => tracing::warn!("the server broke down before and there is no autosave: begins anew"),
        }
    }
    Ok((fresh_simulation(config, content)?, false))
}

/// The scenery from its beginning, with the vehicles of the configuration.
pub(super) fn fresh_simulation(
    config: &ServerConfig,
    content: &Arc<Content>,
) -> Result<Simulation, ServerError> {
    let mut simulation = Simulation::new(content, config.rules());
    enter_server(&mut simulation, DVec3::ZERO);
    for path in &config.server.vehicle_set {
        let text = read_vehicle_set(path)?;
        simulation
            .act_from_afar(HOST, &Action::Spawn(text))
            .map_err(|why| ServerError::VehicleSet {
                path: path.clone(),
                reason: why.text()[0].to_owned(),
            })?;
        tracing::info!(path = %path.display(), "vehicles put on the tracks");
    }
    Ok(simulation)
}

/// Goes on from a save, or from the newest autosave with `latest`. With what is to be told of a scenery which has changed since; it is in
/// the log already.
pub(super) fn load_simulation(
    dir: &Path,
    content: &Arc<Content>,
    path: &Path,
) -> Result<(Simulation, Vec<String>), ServerError> {
    let saved = if path == Path::new("latest") {
        let newest = latest_valid_autosave(dir).ok_or_else(|| PersistError::Invalid {
            path: dir.to_path_buf(),
            reason: "there is no autosave which can be read".into(),
        })?;
        newest.1
    } else {
        load_saved(path)?
    };
    Ok(go_on(content, &saved)?)
}

/// A saved state in its scenery, without the people of then.
fn go_on(content: &Arc<Content>, saved: &Saved) -> Result<(Simulation, Vec<String>), RestoreError> {
    let (mut simulation, remarks) = Simulation::restore_told(content, saved)?;
    for remark in &remarks {
        tracing::warn!("{remark}");
    }
    tidy_up(&mut simulation);
    Ok((simulation, remarks))
}

/// The people of a save aren't there any more: players get new numbers in the new session. Their trains are braked.
fn tidy_up(simulation: &mut Simulation) {
    let people: Vec<PlayerId> = simulation.folk().players().map(|player| player.id).collect();
    for player in people {
        simulation.leave(player);
    }
}

/// The server itself is a player of the simulation, for all that is asked for goes by the rights of one. Its person is a remote one, which
/// stays where it's put, and nobody sees it.
fn enter_server(simulation: &mut Simulation, place: DVec3) {
    simulation.leave(HOST);
    let server = Player {
        id: HOST,
        name: "Server".into(),
        rights: Rights::ALL,
        outfit: 0,
        remote: true,
        keys: Default::default(),
    };
    simulation.enter(server, place + DVec3::new(0.0, ABOVE, 0.0), 0.0);
}

/// The text of a file with vehicles.
pub(super) fn read_vehicle_set(path: &Path) -> Result<String, ServerError> {
    let error = |reason: String| ServerError::VehicleSet {
        path: path.to_path_buf(),
        reason,
    };
    let size = fs::metadata(path).map_err(|why| error(why.to_string()))?.len();
    if size > MOST_VEHICLE_SET {
        return Err(error(format!("it is larger than {MOST_VEHICLE_SET} bytes")));
    }
    let bytes = fs::read(path).map_err(|why| error(why.to_string()))?;
    Ok(rsz_text::decode(&bytes).into_owned())
}

/// The session on the network, and what joins it to the simulation.
pub(super) struct Live {
    pub host: Host,
    pub bridge: HostBridge,
}

/// What others need to have for this scenery: it with all it includes, and the definitions of the vehicles which are on its tracks. By the
/// same rules as a game which leads a session, for the players answer by those.
fn needed(content: &Content, simulation: &Simulation) -> Manifest {
    let cars: Vec<Car> = simulation
        .vehicles()
        .vehicles()
        .map(|vehicle| &vehicle.stock)
        .map(|stock| Car {
            folder: stock
                .folder
                .trim_matches('/')
                .trim_start_matches("dynamic/")
                .to_owned(),
            model: stock.type_name.clone(),
            ..Car::default()
        })
        .collect();
    let scenery = Scenery {
        file: content.scenery.clone(),
        ..Scenery::default()
    };
    match sessions::offer(&content.files, &scenery, &cars, "", &[]) {
        Ok(mut manifest) => {
            // which game and which add-ons the files of the server come from isn't known here
            manifest.parts = List::first(
                manifest
                    .parts
                    .into_vec()
                    .into_iter()
                    .filter(|part| matches!(part.kind, PartKind::Scenery | PartKind::Vehicles))
                    .collect(),
            );
            manifest
        }
        Err(error) => {
            tracing::warn!(
                "the files of the players aren't compared with those here: {}",
                error.message.en
            );
            Manifest::default()
        }
    }
}

/// What every session of this server is opened with.
pub(super) struct Setup {
    pub content: Arc<Content>,
    wish: Wish,
    secret_key: [u8; 32],
    start: (DVec3, f64),
    /// Events which only throw one switch: a shunter may launch them.
    throwing: Vec<EventId>,
    /// The port of the first session, so that the links to it hold for the next one.
    port: Option<u16>,
}

impl Setup {
    pub fn new(
        config: &ServerConfig,
        content: Arc<Content>,
        wish: Wish,
        secret_key: [u8; 32],
        simulation: &Simulation,
    ) -> Self {
        Self {
            start: start_point(&content, simulation),
            throwing: throwing_events(&content),
            content,
            wish,
            secret_key,
            port: config.session.port,
        }
    }

    /// Opens a session with this simulation.
    pub fn open(&mut self, config: &ServerConfig, simulation: &mut Simulation) -> Result<Live, ServerError> {
        enter_server(simulation, self.start.0);
        // those of the simulation, which are those of the save if it is from one
        let terms = Terms::of(&self.wish, simulation.rules(), simulation.frames());
        let session = &config.session;
        let host_config = HostConfig {
            player: None,
            password: session.password.clone(),
            players: session.max_players,
            // the key of a player is told with this question only, and roles go by it: whoever needn't wait is let in by the server at once
            ask: true,
            role: session.default_role.into(),
            scenario: config.server.scenery.clone(),
            settings: terms.to_bytes(),
            content: if session.same_files {
                needed(&self.content, simulation)
            } else {
                Manifest::default()
            },
            kept_for: session.kept_for_seconds,
            crew: session.max_crew,
            player_rate: session.player_rate_kbps * 1024.0,
            upload_rate: session.upload_rate_kbps * 1024.0,
            state_rate: session.state_rate_kbps * 1024.0,
            bans: load_bans(&session.bans_file)?,
            channels: channels(),
            collisions: session.collisions,
            ..HostConfig::default()
        };
        let net_config = NetConfig {
            reach: session.reach.into(),
            port: self.port,
            key: Some(self.secret_key),
            directory: session.directory.clone(),
            ..NetConfig::default()
        };
        let host = Host::open(host_config, net_config)?;
        if self.port.is_none()
            && let Invitation::Direct { addresses, .. } = host.invitation()
        {
            let first = addresses.iter().find(|address| address.is_ipv4());
            self.port = first.map(|address| address.port());
        }
        if session.findable
            && let Err(error) = host.set_findable(true)
        {
            tracing::warn!(%error, "the server can't be found in the local network");
        }
        let bridge = {
            let mut session = host.lock();
            self.give_rights(&mut session);
            HostBridge::new(simulation, &mut session, terms, self.start)
        };
        Ok(Live { host, bridge })
    }

    /// Gives up the port of the first session, if it wasn't the owner who chose it. Returns whether there was one to give up.
    pub fn take_any_port(&mut self, config: &ServerConfig) -> bool {
        config.session.port.is_none() && self.port.take().is_some()
    }

    fn give_rights(&self, session: &mut HostSession) {
        for event in &self.throwing {
            session.set_event_right(*event, Some(Permission::Switches));
        }
    }
}

/// What the events of a scenery do, as far as a shunter is concerned.
#[derive(Default)]
struct Throwing {
    /// Whether all the events of a name throw one switch and do nothing else.
    by_name: HashMap<rsz_scenery::Name, bool>,
}

impl Visitor for Throwing {
    fn entry(&mut self, entry: Entry) {
        if let Item::Event(event) = entry.item {
            let throws =
                matches!(event.action, Deed::Switch { .. }) && event.targets.len() == 1 && !event.ignored;
            self.by_name
                .entry(event.name)
                .and_modify(|all| *all &= throws)
                .or_insert(throws);
        }
    }

    fn triangles(&mut self, _: Triangles) {}

    fn lines(&mut self, _: Lines) {}

    fn progress(&mut self, _: f64) -> ControlFlow<()> {
        ControlFlow::Continue(())
    }
}

/// The events which throw one switch and do nothing else. The program of the events doesn't tell what they do, so the scenery is read once
/// more, without its ground.
fn throwing_events(content: &Content) -> Vec<EventId> {
    let mut found = Throwing::default();
    let options = Options {
        geometry: false,
        overhead_line: false,
        ..Options::default()
    };
    let read = rsz_scenery::read_from(
        &Sources::of_vfs(&content.files),
        &content.scenery,
        &options,
        // its faults were told when it was read the first time
        &Diagnostics::default(),
        &mut found,
    );
    if let Err(error) = read {
        tracing::warn!(%error, "the events of the switches aren't known: shunters throw them by hand only");
        return Vec::new();
    }
    let throwing = found.by_name.iter().filter(|(_, throws)| **throws);
    let mut events: Vec<EventId> = throwing
        .filter_map(|(name, _)| content.program.event(name))
        .collect();
    events.sort_unstable();
    tracing::debug!(
        events = events.len(),
        "shunters may launch the events of switches"
    );
    events
}

#[cfg(test)]
mod tests {
    use rsz_sim::load::Watch;

    use super::*;

    /// An event which waits for its time, so a drive can't go on without it.
    const EVENT: &str = "event onstart_potem updatevalues 300 kom koniec 8 * endevent\n";

    fn track(name: &str, from: f64, to: f64) -> String {
        let length = to - from;
        format!(
            "node -1 0 {name} track normal {length} 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
             0 0 {from} 0  0 0 0  0 0 0  0 0 {to} 0  0 endtrack\n"
        )
    }

    /// A scenery made up here.
    fn world(text: &str) -> Arc<Content> {
        let folder = tempfile::tempdir().expect("a folder");
        fs::create_dir(folder.path().join("scenery")).expect("one in it");
        fs::write(folder.path().join("scenery/proba.scn"), text).expect("a file");
        let files = build_vfs(&[folder.path().to_path_buf()]).expect("one layer");
        let wish = Wish {
            scenery: "proba.scn".into(),
            ..Wish::default()
        };
        let content = Content::load(files, &wish, &Watch::default());
        content.unwrap_or_else(|_| panic!("it can be read"))
    }

    #[test]
    fn a_save_goes_on_in_a_changed_scenery_and_tells_what_has_changed() {
        let plain_track = track("tor", 0.0, 1000.0);
        let cell = "node -1 0 kom memcell 5 0 5 pusto 0 0 none endmemcell\n";
        let without = format!("{plain_track}{cell}FirstInit\n");
        let own = format!("{plain_track}{cell}{EVENT}FirstInit\n");
        let before = world(&own);
        let mut simulation = Simulation::new(&before, ServerConfig::default().rules());
        simulation.step();
        let folder = tempfile::tempdir().expect("a folder");
        let path = folder.path().join("a.sav");
        let saved = simulation.save().expect("it can be saved");
        crate::persistence::save_now(&saved, &path).expect("and written");
        let load = |text: &str| load_simulation(folder.path(), &world(text), &path);

        let (_, remarks) = load(&own).expect("the same scenery");
        assert!(remarks.is_empty(), "{remarks:?}");
        let (_, remarks) =
            load(&format!("{}{own}", track("nowy", -3000.0, -2000.0))).expect("it has one more");
        assert_eq!(remarks.len(), 1, "{remarks:?}");
        assert!(remarks[0].starts_with("the scenery isn't what it was"));
        let Err(why) = load(&without) else {
            panic!("its event is gone");
        };
        assert!(
            why.to_string()
                .contains("the event onstart_potem isn't in the scenery"),
            "{why}"
        );
    }
}
