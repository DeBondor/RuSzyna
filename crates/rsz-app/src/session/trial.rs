// SPDX-License-Identifier: MPL-2.0
//! A game without a window, a card and sound, played by the lines of a script in real time. Several of them on one computer try a
//! session: `ruszyna-game --trial host.txt --host ...` and `ruszyna-game --trial guest.txt --join ...`. The tests of this crate play
//! the same lines.
//!
//! A line is a word with what belongs to it. One which waits for something fails when it doesn't come in time.
//!
//! | line | what |
//! | --- | --- |
//! | `wait 2` | plays on for so many seconds |
//! | `write FILE` | writes the link into the session to a file |
//! | `say WORDS`, `hear WORDS 20` | in writing, and waits for somebody else to write it |
//! | `people 2 20` | waits until so many others are seen |
//! | `walk 3`, `go VEHICLE front 20`, `ahead VEHICLE 12 20` | straight on, to the coupler of an end, onto the track before a vehicle |
//! | `at VEHICLE 1.8 6 20`, `climb VEHICLE 0 6 20` | to a place given from a vehicle: to its left and ahead; climbing up edges |
//! | `door VEHICLE 5`, `aboard VEHICLE 5` | opens the nearest door, waits until the player is in the vehicle |
//! | `sit`, `stand` | uses the seat |
//! | `become moderator 20` | asks to be one, and waits until it is granted |
//! | `grant 20` | lets somebody be what they ask to be |
//! | `form VEHICLE`, `where` | prints what there is to walk on, and where the player is |
//! | `over VEHICLE 1` | takes a train over from the list of trains, by its cab, without walking there |
//! | `cab VEHICLE 10`, `no cab 5` | waits until the player has its controls, or none |
//! | `drive 15 200` | does what the panel says until the train goes so fast, km/h |
//! | `press COMMAND`, `hold COMMAND 2` | a key |
//! | `together A B 10`, `apart A B 10` | waits until two vehicles are in one train, or in two |
//! | `offer NAME`, `take 10`, `open`, `couple NAME` | gives the train away, takes the one which is offered, lets others in, lets them couple |
//! | `pause`, `resume`, `hurt 20`, `save NAME`, `leave` | |
//! | `rules easy`, `follows easy 10` | chooses the difficulty, waits until the drive goes by it |
//! | `tend VEHICLE break`, `tend VEHICLE repair`, `panel VEHICLE broken 10`, `panel VEHICLE whole 10` | breaks its brake pipe or mends it, and waits until its panel says so |
//! | `log VEHICLE`, `log VEHICLE off` | writes its physics down |
//! | `moves VEHICLE 3 10` | waits until it goes faster than so many km/h |
//! | `report` | how the line was |

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_core::glam::DVec3;
use rsz_core::{Frame, VehicleId};
use rsz_input::{Command, InputEvent, Phase};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::saves::SaveKind;
use rsz_net::message::ChatScope;
use rsz_net::roles::{Permission, Role};
use rsz_vfs::UserDir;

use super::saving::SaveWish;
use super::{SessionAct, SessionScene};
use crate::content::footing::{ModelGrid, build, cell_of, chunk_id};
use crate::content::{Content, LoadFailure};
use crate::game::Begin;
use crate::loader::Loader;
use crate::shell::args::Args;
use crate::shell::start;
use crate::world::runner::{Happened, Order, Runner};
use crate::world::running::facts::Wanted;
use crate::world::running::facts::vehicle::PanelOf;
use crate::world::scene::{Scene, Usable, VehicleScene};
use crate::world::walking::Controls;
use crate::world::{Act, News};

/// The forms of vehicles this near to the player are worked out \[m\].
const FORMS: f64 = 90.0;
const PAUSE: Duration = Duration::from_millis(5);

/// The rules of a named difficulty.
fn difficulty(name: &str) -> Result<rsz_launcher_core::settings::Rules, String> {
    use rsz_launcher_core::settings::{Realism, Settings, set_realism};

    let set = match name {
        "easy" => Realism::Easy,
        "usual" => Realism::Usual,
        "full" => Realism::Full,
        _ => return Err("it is easy, usual or full".into()),
    };
    let mut settings = Settings::default();
    set_realism(&mut settings, set);
    Ok(settings.realism)
}

/// A player without eyes.
pub struct Trial {
    /// Who, for the lines printed.
    pub name: String,
    content: Arc<Content>,
    runner: Runner,
    grid: ModelGrid,
    ground: HashSet<(i32, i32)>,
    forms: Vec<usize>,
    cache: Option<UserDir>,
    controls: Controls,
    last: Instant,
    since: Instant,
    /// Every word to the player, by its key and in English.
    pub said: Vec<(String, String)>,
    /// How often the player was put somewhere else by the host.
    pub corrections: u32,
    /// How often the player had an accident.
    pub accidents: u32,
    /// The longest a step of the world took \[ms\].
    pub longest: f64,
    /// Why the session is over.
    pub over: Option<String>,
    traffic: Option<((u64, u64), Instant)>,
    pings: Vec<u16>,
    heard: u64,
}

impl Trial {
    /// Loads a game to its beginning.
    pub fn new(name: &str, begin: Begin, cache: Option<UserDir>) -> Result<Self, String> {
        let loader =
            Loader::start(begin.files, begin.wish, begin.maker).map_err(|error| error.to_string())?;
        let loaded = loader.wait().map_err(|failure| match failure {
            LoadFailure::Stopped => "stopped".to_owned(),
            LoadFailure::Failed(message) => format!("{}: {}", message.key, message.en),
        })?;
        let runner = Runner::new(loaded.made.world, loaded.made.start);
        let mut trial = Self {
            name: name.to_owned(),
            grid: ModelGrid::new(&loaded.content.places.models),
            content: loaded.content,
            runner,
            ground: HashSet::new(),
            forms: Vec::new(),
            cache,
            controls: Controls::default(),
            last: Instant::now(),
            since: Instant::now(),
            said: Vec::new(),
            corrections: 0,
            accidents: 0,
            longest: 0.0,
            over: None,
            traffic: None,
            pings: Vec::new(),
            heard: 0,
        };
        trial.surround();
        trial.last = Instant::now();
        // the feet come down
        trial.go(0.5);
        trial.corrections = 0;
        Ok(trial)
    }

    /// The last scene.
    pub fn scene(&self) -> &Arc<Scene> {
        self.runner.scene()
    }

    /// The session.
    pub fn session(&self) -> Option<&SessionScene> {
        self.scene().session.as_deref()
    }

    /// The feet of the player in the world.
    pub fn feet(&self) -> DVec3 {
        let scene = self.scene();
        let place = scene
            .player
            .and_then(|player| Some(scene.pose(player.frame)?.to_parent(player.feet)));
        place.unwrap_or(DVec3::ZERO)
    }

    /// Brings the ground and the vehicles around the player, as the stage of a game does.
    fn surround(&mut self) {
        let feet = self.feet();
        let middle = cell_of(feet);
        for x in -1..=1 {
            for z in -1..=1 {
                let cell = (middle.0 + x, middle.1 + z);
                if self.ground.insert(cell) {
                    let chunk = build(&self.content, &self.grid, cell).chunk;
                    self.runner.order(Order::Ground(chunk_id(cell), chunk));
                }
            }
        }
        let scene = Arc::clone(self.scene());
        for vehicle in &scene.vehicles {
            let address = Arc::as_ptr(&vehicle.kind) as usize;
            let near = vehicle.motion.pose.position.distance(feet) < FORMS;
            if near && !self.forms.contains(&address) {
                self.forms.push(address);
                let form = crate::stage::trains::form(&self.content, &vehicle.kind, self.cache.as_ref());
                self.runner
                    .order(Order::Form(Arc::clone(&vehicle.kind), Arc::new(form)));
            }
        }
    }

    /// Plays on for a moment.
    fn tick(&mut self) {
        std::thread::sleep(PAUSE);
        self.runner.order(Order::Controls(self.controls));
        let now = Instant::now();
        let mut scenes = Vec::new();
        self.runner.advance((now - self.last).as_secs_f64(), &mut scenes);
        self.last = now;
        let took = now.elapsed().as_secs_f64() * 1000.0;
        self.longest = self.longest.max(took / scenes.len().max(1) as f64);
        for happened in self.runner.take_happened() {
            match happened {
                Happened::News(News::Say(message)) => self.said.push((message.key, message.en)),
                Happened::News(News::Place { .. }) => self.corrections += 1,
                Happened::News(News::Over(message)) => self.over = Some(message.key),
                _ => {}
            }
        }
        if let Some(session) = self.session() {
            let (id, traffic) = (session.me, session.traffic);
            let pings: Vec<u16> = session
                .players
                .iter()
                .filter(|player| {
                    if session.leads {
                        player.id != id
                    } else {
                        player.id == id
                    }
                })
                .map(|player| player.ping)
                .collect();
            self.pings.extend(pings);
            if self.traffic.is_none() && traffic != (0, 0) {
                self.traffic = Some((traffic, now));
            }
        }
        self.surround();
    }

    /// Plays on for so many seconds.
    pub fn go(&mut self, seconds: f64) {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        while Instant::now() < until {
            self.tick();
        }
    }

    /// Plays on until something is so.
    pub fn until(&mut self, seconds: f64, what: &str, done: impl Fn(&Self) -> bool) -> Result<(), String> {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        while !done(self) {
            if Instant::now() > until {
                return Err(format!("{what}: not within {seconds} s"));
            }
            self.tick();
        }
        Ok(())
    }

    /// Does something to the world.
    pub fn act(&mut self, act: Act) {
        self.runner.order(Order::Act(act));
    }

    fn key(&mut self, command: Command, phase: Phase) {
        self.act(Act::Input(InputEvent::new(command, phase)));
    }

    /// A vehicle by its name.
    pub fn vehicle(&self, name: &str) -> Result<VehicleScene, String> {
        let mut vehicles = self.scene().vehicles.iter();
        let found = vehicles.find(|vehicle| vehicle.name.eq_ignore_ascii_case(name));
        found.cloned().ok_or_else(|| format!("there is no {name}"))
    }

    /// Walks to a place in the world, straight on.
    fn walk_to(
        &mut self,
        seconds: f64,
        place: impl Fn(&Self) -> Result<DVec3, String>,
    ) -> Result<(), String> {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        loop {
            let way = place(self)? - self.feet();
            let flat = DVec3::new(way.x, 0.0, way.z);
            if flat.length() < 0.4 {
                break;
            }
            if Instant::now() > until {
                return Err(format!("{:.1} m from there at {}", flat.length(), self.feet()));
            }
            let yaw = self.scene().player.map_or(0.0, |player| player.yaw);
            let turn = rsz_walk::person::wrap(flat.x.atan2(flat.z) - yaw);
            self.controls.turned.x += turn.clamp(-0.15, 0.15);
            self.controls.forward = if turn.abs() < 0.4 { 1.0 } else { 0.0 };
            self.tick();
        }
        self.controls.forward = 0.0;
        self.go(0.3);
        Ok(())
    }

    fn form(&self, name: &str) -> Result<rsz_walk::VehicleWalk, String> {
        let kind = self.vehicle(name)?.kind;
        Ok(crate::stage::trains::form(
            &self.content,
            &kind,
            self.cache.as_ref(),
        ))
    }

    /// Whether two vehicles are in one train.
    fn together(&self, one: &str, other: &str) -> bool {
        let (Ok(one), Ok(other)) = (self.vehicle(one), self.vehicle(other)) else {
            return false;
        };
        let scene = self.scene();
        let mut known = vec![one.id];
        let mut next = vec![one.id];
        while let Some(id) = next.pop() {
            let joined = scene.vehicle(id).map_or([None; 2], |vehicle| vehicle.coupled);
            for (id, _) in joined.into_iter().flatten() {
                if !known.contains(&id) {
                    known.push(id);
                    next.push(id);
                }
            }
        }
        known.contains(&other.id)
    }

    /// The vehicle the player has the controls of.
    pub fn cab(&self) -> Option<VehicleId> {
        let scene = self.scene();
        let player = scene.player?;
        match player.frame {
            Frame::Vehicle(id) if scene.drives => Some(id),
            _ => None,
        }
    }

    /// Does what the panel says until the train goes so fast.
    fn drive(&mut self, speed: f64, seconds: f64) -> Result<(), String> {
        let until = Instant::now() + Duration::from_secs_f64(seconds);
        let mut held: Option<Command> = None;
        loop {
            let panel = self.scene().driving.clone().ok_or("nobody drives here")?;
            let is_done = panel.speed >= speed;
            let command = panel.advice.as_ref().and_then(|advice| advice.command);
            let wanted = command
                .filter(|(_, hold)| *hold && !is_done)
                .map(|(command, _)| command);
            if held != wanted {
                if let Some(command) = held {
                    self.key(command, Phase::Release);
                }
                if let Some(command) = wanted {
                    self.key(command, Phase::Press);
                }
                held = wanted;
            }
            if is_done {
                return Ok(());
            }
            if Instant::now() > until {
                return Err(format!("too slow: {panel:?}"));
            }
            if let Some((command, false)) = command {
                self.key(command, Phase::Press);
                self.go(0.06);
                self.key(command, Phase::Release);
            }
            self.go(0.2);
        }
    }

    /// Prints how the line was, and gives the bytes a second sent and received.
    pub fn report(&self) -> (f64, f64) {
        let mut rates = (0.0, 0.0);
        if let (Some((first, since)), Some(session)) = (self.traffic, self.session()) {
            let seconds = since.elapsed().as_secs_f64().max(0.1);
            let now = session.traffic;
            rates = (
                now.0.saturating_sub(first.0) as f64 / seconds,
                now.1.saturating_sub(first.1) as f64 / seconds,
            );
        }
        let mut pings = self.pings.clone();
        pings.sort_unstable();
        self.print(&format!(
            "sent {:.1} KiB/s, received {:.1} KiB/s, there and back {} ms (most {}), corrections {}, accidents {}, longest step {:.1} ms",
            rates.0 / 1024.0,
            rates.1 / 1024.0,
            pings.get(pings.len() / 2).copied().unwrap_or_default(),
            pings.last().copied().unwrap_or_default(),
            self.corrections,
            self.accidents,
            self.longest
        ));
        rates
    }

    fn print(&self, words: &str) {
        println!(
            "[{:7.2} {}] {words}",
            self.since.elapsed().as_secs_f64(),
            self.name
        );
    }

    /// Plays a script. An error has the line which failed.
    pub fn play(&mut self, script: &str) -> Result<(), String> {
        for line in script.lines() {
            let line = line.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            self.line(line)
                .map_err(|reason| format!("[{}] `{line}`: {reason}; heard: {:?}", self.name, self.said))?;
            self.print(line);
        }
        Ok(())
    }

    fn line(&mut self, line: &str) -> Result<(), String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        let number = |at: usize| -> Result<f64, String> {
            let word = words.get(at).ok_or("a number is missing")?;
            word.parse().map_err(|_| format!("`{word}` is no number"))
        };
        let rest = line.split_once(' ').map_or("", |(_, rest)| rest);
        let session = |trial: &mut Self, act| trial.act(Act::Session(act));
        let named = |trial: &Self, name: &str| {
            let players = trial.session().map(|session| session.players.clone());
            let players = players.unwrap_or_default();
            let found = players.iter().find(|player| player.name == name);
            found
                .map(|player| player.id)
                .ok_or_else(|| format!("nobody is called {name}"))
        };
        match words[..] {
            ["wait", _] => self.go(number(1)?),
            ["write", file] => {
                let door = self.session().and_then(|session| session.door.clone());
                let link = door.ok_or("this isn't the host")?.link;
                std::fs::write(file, link).map_err(|error| error.to_string())?;
            }
            ["say", ..] => session(self, SessionAct::Say(ChatScope::Everybody, rest.to_owned())),
            ["hear", .., _] => {
                let wanted = words[1..words.len() - 1].join(" ");
                let after = self.heard;
                let hears = |trial: &Self| {
                    let session = trial.session()?;
                    let mut lines = session.chat.iter();
                    let line = lines.find(|line| {
                        let theirs = line.from.as_ref().is_some_and(|(from, _)| *from != session.me);
                        theirs && line.number > after && line.text.en == wanted
                    })?;
                    Some(line.number)
                };
                self.until(number(words.len() - 1)?, "nobody says it", |trial| {
                    hears(trial).is_some()
                })?;
                self.heard = hears(self).unwrap_or(self.heard);
            }
            ["people", _, _] => {
                let count = number(1)? as usize;
                self.until(number(2)?, "the others aren't seen", |trial| {
                    trial
                        .scene()
                        .people
                        .iter()
                        .filter(|person| person.name.is_some())
                        .count()
                        >= count
                })?;
            }
            ["walk", _] => {
                self.controls.forward = 1.0;
                self.go(number(1)?);
                self.controls.forward = 0.0;
                self.go(0.3);
            }
            ["go", name, end, _] => {
                let sign = if end == "front" { 1.0 } else { -1.0 };
                let name = name.to_owned();
                self.walk_to(number(3)?, move |trial| {
                    let vehicle = trial.vehicle(&name)?;
                    let half = 0.5 * vehicle.kind.length();
                    let width = 0.5 * vehicle.kind.cross().0;
                    // on the side where they are
                    let own = vehicle.motion.pose.to_local(trial.feet());
                    let aside = (width + 0.5).copysign(own.x);
                    Ok(vehicle.motion.pose.to_parent(DVec3::new(aside, 0.0, sign * half)))
                })?;
            }
            ["ahead", name, _, _] => {
                let (name, metres) = (name.to_owned(), number(2)?);
                // not through the vehicle: along it first
                self.line(&format!("go {name} front {}", words[3]))?;
                self.walk_to(number(3)?, move |trial| {
                    let vehicle = trial.vehicle(&name)?;
                    let half = 0.5 * vehicle.kind.length();
                    Ok(vehicle.motion.pose.to_parent(DVec3::new(0.0, 0.0, half + metres)))
                })?;
            }
            ["at" | "climb", name, _, _, _] => {
                let (name, x, z) = (name.to_owned(), number(2)?, number(3)?);
                self.controls.jump = words[0] == "climb";
                let done = self.walk_to(number(4)?, move |trial| {
                    Ok(trial.vehicle(&name)?.motion.pose.to_parent(DVec3::new(x, 0.0, z)))
                });
                self.controls.jump = false;
                done?;
            }
            ["door", name, _] => {
                // the nearest one: looks at it, uses it, and waits until it is open
                let (id, feet) = (self.vehicle(name)?.id, self.feet());
                let form = self.form(name)?;
                let pose = self.vehicle(name)?.motion.pose;
                let own = pose.to_local(feet);
                let nearest = (0..form.openings.len()).min_by(|one, other| {
                    let away = |number: usize| form.openings[number].distance(own);
                    away(*one).total_cmp(&away(*other))
                });
                let number_of = nearest.ok_or("it has no doors")?;
                let place = pose.to_parent(form.openings[number_of].center) - feet;
                let yaw = self.scene().player.map_or(0.0, |player| player.yaw);
                self.controls.turned.x += rsz_walk::person::wrap(place.x.atan2(place.z) - yaw);
                self.go(0.2);
                self.controls.uses += 1;
                let is_open = |trial: &Self| {
                    let vehicle = trial.scene().vehicle(id);
                    vehicle
                        .is_some_and(|vehicle| vehicle.doors.get(number_of).is_some_and(|open| *open > 0.9))
                };
                self.until(number(2)?, "the door stays shut", is_open)?;
            }
            ["aboard", name, _] => {
                let frame = Frame::Vehicle(self.vehicle(name)?.id);
                self.until(number(2)?, "they aren't in it", |trial| {
                    trial.scene().player.is_some_and(|player| player.frame == frame)
                })?;
            }
            ["form", name] => {
                let form = self.form(name)?;
                for opening in &form.openings {
                    println!("{:?} at {:.2}", opening.kind, opening.center);
                }
                for seat in &form.seats {
                    println!(
                        "seat {:?} at {:.2} yaw {:.2}, up at {:.2}",
                        seat.driver, seat.position, seat.yaw, seat.exit
                    );
                }
                for ladder in &form.ladders {
                    println!("{ladder:?}");
                }
                println!("place {:?}", form.place_for(0));
            }
            ["where"] => {
                let player = self
                    .scene()
                    .player
                    .map(|player| (player.frame, player.feet, player.usable));
                println!("{player:?}, in the world at {:.2}", self.feet());
            }
            ["grant", _] => {
                let wish = |trial: &Self| trial.session()?.role_wishes.first().copied();
                self.until(number(1)?, "nobody asks for a role", |trial| {
                    wish(trial).is_some()
                })?;
                if let Some((player, role)) = wish(self) {
                    session(self, SessionAct::Role(player, role));
                }
            }
            ["sit"] => {
                // looks down and round for a seat first
                let is_near = |trial: &Self| {
                    let player = trial.scene().player;
                    player.is_some_and(|player| player.usable == Some(Usable::Seat))
                };
                self.controls.turned.y -= 0.8;
                self.go(0.2);
                for _ in 0..24 {
                    if is_near(self) {
                        break;
                    }
                    self.controls.turned.x += 0.27;
                    self.go(0.1);
                }
                if !is_near(self) {
                    return Err("there is no seat".into());
                }
                self.controls.uses += 1;
                self.go(0.8);
                self.controls.turned.y += 0.8;
            }
            ["stand"] => {
                self.controls.uses += 1;
                self.go(0.8);
            }
            ["over", name, _] => {
                let vehicle = self.vehicle(name)?.id;
                self.runner.order(Order::Sit(vehicle, number(2)? as u8));
                self.go(0.1);
            }
            ["cab", name, _] => {
                let id = self.vehicle(name)?.id;
                self.until(number(2)?, "no controls", |trial| trial.cab() == Some(id))?;
            }
            ["no", "cab", _] => self.until(number(2)?, "still controls", |trial| trial.cab().is_none())?,
            ["drive", _, _] => self.drive(number(1)?, number(2)?)?,
            ["press" | "hold", name, ..] => {
                let command = Command::from_name(name).ok_or("no such command")?;
                self.key(command, Phase::Press);
                self.go(if words[0] == "hold" { number(2)? } else { 0.1 });
                self.key(command, Phase::Release);
                self.go(0.1);
            }
            ["together", one, other, _] => {
                self.until(number(3)?, "they aren't coupled", |trial| {
                    trial.together(one, other)
                })?;
            }
            ["apart", one, other, _] => {
                self.until(number(3)?, "they are coupled", |trial| {
                    !trial.together(one, other)
                })?;
            }
            ["become", "moderator", _] => {
                session(self, SessionAct::AskRole(Role::Moderator));
                self.until(number(2)?, "nobody gives the role", |trial| {
                    let session = trial.session();
                    session.is_some_and(|session| session.permissions.has(Permission::Spawn))
                })?;
            }
            ["rules", name] => self.act(Act::Rules(Box::new(difficulty(name)?))),
            ["follows", name, _] => {
                let wanted = difficulty(name)?;
                self.until(number(2)?, "the rules are others", |trial| {
                    let known = trial.scene().facts.rules.as_ref();
                    known.is_some_and(|known| known.chosen == wanted)
                })?;
            }
            ["tend", name, what] => {
                let vehicle = self.vehicle(name)?.id;
                let action = match what {
                    "break" => rsz_sim::Action::Tend {
                        vehicle,
                        what: rsz_sim::Tending::BreakPipe,
                    },
                    "repair" => rsz_sim::Action::Repair(vehicle),
                    _ => return Err("it is either break or repair".into()),
                };
                self.act(Act::Do {
                    action: Box::new(action),
                    afar: true,
                });
                self.go(0.1);
            }
            ["panel", name, how, _] => {
                let vehicle = self.vehicle(name)?.id;
                self.act(Act::Watch(Wanted {
                    panel: Some(PanelOf::Vehicle(vehicle)),
                    ..Wanted::default()
                }));
                self.until(number(3)?, "the panel says something else", |trial| {
                    let facts = trial.scene().facts.vehicle.as_ref();
                    let seen = facts
                        .filter(|facts| facts.vehicle == vehicle)
                        .and_then(|facts| facts.seen.as_ref());
                    seen.is_some_and(|seen| seen.air.alarm_chain == (how == "broken"))
                })?;
            }
            ["log", name, ..] => {
                let vehicle = self.vehicle(name)?.id;
                let on = words.len() == 2;
                self.act(Act::LogPhysics { vehicle, on });
                self.go(0.1);
            }
            ["offer", name] => {
                let to = named(self, name)?;
                session(self, SessionAct::OfferTrain(Some(to)));
            }
            ["couple", name] => {
                let to = named(self, name)?;
                session(self, SessionAct::AllowCoupling(Some(to)));
            }
            ["take", _] => {
                let offer = |trial: &Self| trial.session()?.offered.clone();
                self.until(number(1)?, "no train is offered", |trial| offer(trial).is_some())?;
                if let Some((vehicle, ..)) = offer(self) {
                    session(self, SessionAct::TakeOffered(vehicle));
                }
            }
            ["open"] => session(self, SessionAct::OpenTrain(true)),
            ["pause"] => session(self, SessionAct::Pause(true)),
            ["resume"] => session(self, SessionAct::Pause(false)),
            ["hurt", _] => {
                let dark = |trial: &Self| {
                    let player = trial.scene().player;
                    player.is_some_and(|player| player.blackout > 0.5)
                };
                self.until(number(1)?, "nothing happens", dark)?;
                self.accidents += 1;
                self.until(8.0, "it stays dark", |trial| !dark(trial))?;
            }
            ["moves", name, _, _] => {
                let least = number(2)? / 3.6;
                self.until(number(3)?, "it doesn't move", |trial| {
                    let vehicle = trial.vehicle(name);
                    vehicle.is_ok_and(|vehicle| vehicle.motion.velocity.length() > least)
                })?;
            }
            ["save", ..] => {
                let before = self.said.len();
                self.act(Act::Save(SaveWish {
                    name: rest.to_owned(),
                    kind: SaveKind::ByHand,
                    picture: None,
                    keep: 3,
                }));
                let word = |trial: &Self| {
                    let mut said = trial.said.get(before..).unwrap_or_default().iter();
                    said.find(|(key, _)| key.starts_with("save.")).cloned()
                };
                self.until(20.0, "no word of it", |trial| word(trial).is_some())?;
                match word(self) {
                    Some((key, _)) if key == "save.done" => {}
                    other => return Err(format!("{other:?}")),
                }
            }
            ["leave"] => {
                session(self, SessionAct::Leave);
                self.go(0.2);
            }
            ["report"] => {
                self.report();
            }
            _ => return Err("nobody knows this line".into()),
        }
        Ok(())
    }
}

/// Plays the script of a file with the game of a command line.
pub fn run(args: &Args, script: &Path, folders: Option<&Folders>) -> Result<(), String> {
    let text = std::fs::read_to_string(script).map_err(|error| format!("{}: {error}", script.display()))?;
    let begin =
        start::begin(&args.game, folders, &start::settings_of(folders)).map_err(|message| message.en)?;
    let name = args.game.player.clone().unwrap_or_else(|| "player".into());
    let start = Instant::now();
    let mut trial = Trial::new(&name, begin, folders.map(|folders| folders.cache.clone()))?;
    println!("[{name}] loaded in {:.1} s", start.elapsed().as_secs_f64());
    trial.play(&text)?;
    trial.report();
    println!("[{name}] done");
    Ok(())
}
