// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/screens.cpp, vehicle/cab/setup.cpp (pyscreen:) in where a screen is, vehicle/dynamic/destinations.cpp (update_destinations)
//! The pictures scripts draw: the screens of cabs, the signs with the destination, the boards of stations.
//!
//! Two halves, on two threads, with plain data between them. [`watch::Watcher`] stands beside the simulation and gathers what the scripts
//! are told into the [`DisplayScene`] of the scene. [`Displays`] is on the side of the pictures: it says who has to draw, passes on what
//! they are told, and lays what they drew on the models. The scripts run elsewhere ([`artists`]), and the texels are made ready on other
//! threads, so a picture of the game waits for none of it.

pub mod artists;
pub mod commands;
pub mod faces;
pub mod made;
pub mod watch;

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use rsz_core::glam::{DMat4, DVec3, Mat4};
use rsz_core::{InstanceId, VehicleId};
use rsz_input::{InputEvent, Phase};
use rsz_model::Surface;
use rsz_pyhost::Values;
use rsz_render::frame::{Instance, SubmodelState};
use rsz_render::material::{MaterialDesc, Role};
use rsz_render::{MaterialId, ModelId, PreparedTexture, Resources, TextureId};
use rsz_script::screen::{ScreenKind, ScreenRequest as ScriptRequest};
use rsz_vehicle_def::cab::CabPlace;
use rsz_vehicle_def::cab::ScreenDef;
use rsz_vehicle_def::screens::{Language, Screen};
use rsz_vfs::{UserDir, Vfs};

use crate::content::Content;
use crate::content::materials::MaterialSpec;
use crate::content::vehicle::VehicleKind;
use crate::stage::book::Book;
use crate::stage::ids;
use crate::world::scene::{Scene, VehicleModel};
use artists::{Artist, Artists, Condition, Picture};
use faces::Faces;
use made::MadeTextures;
pub use watch::{CabDisplay, DisplayScene, SignScene};

/// The least time between two pictures of a Python screen, milliseconds: `python.updatetime` of the original.
const USUAL_INTERVAL: i32 = 200;
/// The signs of vehicles are looked after this near, metres.
const SIGNS: f64 = 400.0;
/// A command given by a screen is let go after so many seconds, as a button pressed and left.
const PRESSED: f64 = 0.25;
/// How much the screens of the cab matter: they come before any sign.
const OF_CAB: f32 = 2.0;
/// The screens of so many cabs the player went away from are kept. A computer of a train starts for half a minute, and it hasn't been
/// switched off because nobody looked.
const RESTING: usize = 3;
/// A screen which is off.
const BLACK: [u8; 4] = [0, 0, 0, 255];
/// Pictures without a window wait so long for those of the scripts, all in all.
const PATIENCE: Duration = Duration::from_secs(40);
/// And so long at a time.
const PAUSE: Duration = Duration::from_secs(1);
/// What the names of our own textures begin with.
const OWN: &str = "display/";
/// The numbers of the instances of the faces, so that no others have them.
const FACES: u64 = 1 << 52;

/// The faces of one model of a kind of vehicles.
enum Slot {
    Asked,
    There {
        faces: Box<Faces>,
        id: ModelId,
        /// The renderer has the model.
        is_given: bool,
    },
    Nothing,
}

/// A screen of the cab which is shown.
struct Shown {
    artist: Option<Artist>,
    /// Its picture, once there is one.
    texture: Option<TextureId>,
    /// The same on a sheet of paper.
    material: Option<MaterialId>,
    touches: Vec<[f32; 2]>,
    /// Incremented whenever a new picture arrives for this screen.
    serial: u64,
}

/// The cab whose screens are drawn.
struct Cab {
    vehicle: VehicleId,
    place: CabPlace,
    kind: Arc<VehicleKind>,
    screens: Vec<Shown>,
    told: Option<Arc<Values>>,
    is_own: bool,
}

/// A folder and the name of a material in it.
type Board = (Arc<str>, Arc<str>);

/// Where a screen was drawn last, for touching it.
struct Spot {
    /// Its place among the screens of the cab.
    screen: usize,
    key: (usize, VehicleModel),
    /// Its place among the faces of the model.
    face: usize,
    transform: DMat4,
    place: Mat4,
}

enum Answer {
    Faces((usize, VehicleModel), Option<Box<Faces>>),
    Picture(Artist, Option<PreparedTexture>),
    Board(Board, Option<Arc<MaterialSpec>>),
}

/// A texture the renderer asks for, which no file has.
#[derive(Clone, Debug, PartialEq)]
pub struct Asked {
    /// Its number.
    pub id: TextureId,
    /// Its name.
    pub name: Arc<str>,
    /// How far away it is seen, metres.
    pub distance: f32,
}

/// Whether a texture of a name is drawn here, and no file.
fn is_drawn(name: &str) -> bool {
    name.starts_with("make:") || name.starts_with(OWN)
}

impl Asked {
    /// Of a request of the renderer, if the displays are to answer it.
    pub fn of(id: TextureId, name: &Arc<str>, distance: f32) -> Option<Self> {
        is_drawn(name).then(|| Self {
            id,
            name: Arc::clone(name),
            distance,
        })
    }
}

/// What there is to know for a picture of the game.
pub struct Round<'r> {
    /// The scene which is drawn.
    pub scene: &'r Scene,
    /// The textures the renderer wants of scripts.
    pub asked: Vec<Asked>,
    /// Where it is looked from.
    pub eye: DVec3,
    /// Seconds of the clock on the wall since the last one.
    pub seconds: f64,
    /// It is a picture without a window, which is to have the screens on it: the scripts are waited for.
    pub patient: bool,
}

/// What the displays cost, for measuring.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Work {
    /// Seconds of the thread of the pictures the last one took.
    pub last: f64,
    /// The most any took.
    pub worst: f64,
    /// Of all of them.
    pub sum: f64,
    /// How many there were.
    pub frames: u64,
    /// How many pictures of scripts were laid on something.
    pub pictures: u64,
}

/// The side of the pictures.
pub struct Displays {
    content: Arc<Content>,
    artists: Artists,
    made: MadeTextures,
    book: Book,
    cab: Option<Cab>,
    /// Those the player went away from, the one left last at the end. Nothing is drawn for them.
    resting: VecDeque<Cab>,
    faces: HashMap<(usize, VehicleModel), Slot>,
    /// The kinds whose faces are there, which keeps their addresses their own.
    kinds: HashMap<usize, Arc<VehicleKind>>,
    /// The materials of signs and boards, by the folder they are looked for in and their names. Nothing yet: on their way.
    boards: HashMap<Board, Option<Option<MaterialId>>>,
    /// Textures nobody uses now, to be used again.
    spare: Vec<(TextureId, MaterialId)>,
    textures: usize,
    black: Option<TextureId>,
    spots: Vec<Spot>,
    no_folder: Arc<str>,
    answers: (Sender<Answer>, Receiver<Answer>),
    /// Pictures being made ready for the card.
    preparing: HashSet<Artist>,
    later: HashMap<Artist, Picture>,
    held: Vec<(InputEvent, f64)>,
    given: Vec<InputEvent>,
    /// The artists whose end was told of.
    told_dark: HashSet<Artist>,
    /// The scripts of screens which aren't there, as far as they were found, and those of them nobody was told of yet.
    missing: HashSet<String>,
    untold: Vec<String>,
    frame: u64,
    cab_generation: u64,
    waited: Duration,
    work: Work,
}

/// The model the cab of a place is in, as in the original: its own, one which holds the cabs of both ends, or the simple interior.
fn model_of(kind: &VehicleKind, place: CabPlace) -> Option<(VehicleModel, &str)> {
    let own = VehicleModel::Cab(place.index() as u8);
    let models = || kind.models.iter().map(|(which, path)| (*which, path.as_str()));
    models()
        .find(|(which, _)| *which == own)
        .or_else(|| models().find(|(which, _)| matches!(which, VehicleModel::Cab(_))))
        .or_else(|| models().find(|(which, _)| *which == VehicleModel::Interior))
}

fn screens_of(kind: &VehicleKind, place: CabPlace) -> impl Iterator<Item = &Screen> {
    let cab = kind.def.mmd.cabs.get(place);
    seen_screens(cab.map_or(&[], |cab| &cab.screens), place)
}

/// The screens of a cab, one for each submodel. A cab has the screens of those after it in the file as well, and both cabs name their
/// submodels alike, so two scripts would draw on one screen: the original lets them take turns, and gives the touches to the last. Here
/// only that of the own cab runs, or the last one if none is.
fn seen_screens(screens: &[ScreenDef], place: CabPlace) -> impl Iterator<Item = &Screen> {
    let rank = move |number: usize| (screens[number].cab == place, number);
    let is_covered = move |number: usize| {
        let target = &screens[number].screen.target;
        let mut others = (0..screens.len()).filter(move |other| rank(*other) > rank(number));
        target != "none" && others.any(|other| screens[other].screen.target.eq_ignore_ascii_case(target))
    };
    (0..screens.len())
        .filter(move |number| !is_covered(*number))
        .map(|number| &screens[number].screen)
}

/// The screens on a model of a vehicle, in the order of its faces.
fn screens_on(kind: &VehicleKind, which: VehicleModel) -> Vec<(CabPlace, usize, &Screen)> {
    let places = CabPlace::ALL.into_iter();
    let here = places.filter(|place| model_of(kind, *place).is_some_and(|(model, _)| model == which));
    here.flat_map(|place| {
        let screens = screens_of(kind, place).enumerate();
        screens.map(move |(number, screen)| (place, number, screen))
    })
    .filter(|(_, _, screen)| screen.target != "none")
    .collect()
}

/// Whether a script in Python is nowhere where the process of the screens looks for it.
fn is_missing(files: &Vfs, script: &str) -> bool {
    let name = script.rsplit('/').next().unwrap_or(script);
    let places = [format!("{script}.py"), format!("python/local/{name}.py")];
    places.iter().all(|place| files.find(place).is_none())
}

/// Which vehicle an instance of the stage is of, and which of its models.
fn vehicle_of(instance: u64) -> Option<(VehicleId, VehicleModel)> {
    let own = instance
        .checked_sub(ids::VEHICLE)
        .filter(|own| *own < ids::VEHICLE)?;
    let model = match own & 1023 {
        0 => VehicleModel::Main,
        1 => VehicleModel::Interior,
        2 => VehicleModel::Load,
        cab @ 3..=5 => VehicleModel::Cab((cab - 3) as u8),
        place => VehicleModel::Attachment((place & 255) as u8),
    };
    Some((VehicleId(u32::try_from(own >> 10).ok()?), model))
}

fn address(kind: &Arc<VehicleKind>) -> usize {
    Arc::as_ptr(kind) as usize
}

impl Displays {
    /// Nothing is drawn yet. `cache` is for what can be made again, `kept` for what the scripts write.
    pub fn new(content: Arc<Content>, cache: Option<&UserDir>, kept: Option<UserDir>) -> Self {
        Self {
            artists: Artists::new(content.files.clone(), cache, kept)
                .every(content.making.screen_frames)
                .without(&content.without),
            content,
            made: MadeTextures::default(),
            book: Book::default(),
            cab: None,
            resting: VecDeque::new(),
            faces: HashMap::new(),
            kinds: HashMap::new(),
            boards: HashMap::new(),
            spare: Vec::new(),
            textures: 0,
            black: None,
            spots: Vec::new(),
            no_folder: "".into(),
            answers: channel(),
            preparing: HashSet::new(),
            later: HashMap::new(),
            held: Vec::new(),
            given: Vec::new(),
            told_dark: HashSet::new(),
            missing: HashSet::new(),
            untold: Vec::new(),
            frame: 0,
            cab_generation: 0,
            waited: Duration::ZERO,
            work: Work::default(),
        }
    }

    /// Whether the programs which draw the screens and signs may run. To be told before the first picture: those which run go on.
    pub fn let_scripts(&mut self, may_run: bool) {
        self.artists.let_run(may_run);
    }

    /// The card was lost, and everything on it. The scripts go on; their next pictures go to the new one.
    pub fn forget_card(&mut self) {
        self.faces.clear();
        self.kinds.clear();
        self.boards.clear();
        self.spare.clear();
        self.black = None;
        self.book = Book::default();
        for artist in self.made.forget_card() {
            self.artists.remove(artist);
        }
        for screen in self.cab.iter_mut().flat_map(|cab| &mut cab.screens) {
            (screen.texture, screen.material) = (None, None);
            if let Some((artist, picture)) = screen
                .artist
                .and_then(|artist| Some((artist, self.artists.picture(artist)?)))
            {
                self.later.insert(artist, picture);
            }
        }
    }

    /// What it costs.
    pub fn work(&self) -> Work {
        self.work
    }

    /// How the processes of the Python screens are.
    pub fn hosts(&self) -> Vec<rsz_pyhost::HostStatus> {
        self.artists.hosts()
    }

    /// The commands of the screens the player has at hand since this was asked last, to be given as the player's own.
    pub fn take_commands(&mut self) -> Vec<InputEvent> {
        std::mem::take(&mut self.given)
    }

    /// The scripts of the screens of the cab which aren't there, each once in a drive: an add-on can be installed without its scripts, and
    /// then its screens are dark.
    pub fn take_missing(&mut self) -> Vec<String> {
        std::mem::take(&mut self.untold)
    }

    /// Goes on by a picture of the game. The screens are added to `instances`, what the stage draws.
    pub fn update(&mut self, resources: &mut Resources, instances: &mut Vec<Instance>, round: Round<'_>) {
        let Round {
            scene,
            asked,
            eye,
            seconds,
            patient,
        } = round;
        let now = Instant::now();
        self.frame += 1;
        for asked in asked {
            self.answer(resources, &asked);
        }
        self.follow_cab(scene);
        let due = self.artists.next_frame(now);
        self.tell_cab(scene, &due, now);
        self.made.tell(&self.artists, &due, &scene.displays.journeys, now);
        self.obey(seconds);
        self.take_pictures();
        self.take_answers(resources);
        self.look_for_ends();
        self.dress(resources, scene, instances, eye);
        let took = now.elapsed().as_secs_f64();
        self.work.last = took;
        self.work.worst = self.work.worst.max(took);
        self.work.sum += took;
        self.work.frames += 1;
        if patient {
            self.wait();
        }
    }

    /// Waits for the next answer of the scripts, if something which is seen has none yet.
    fn wait(&mut self) {
        let start = Instant::now();
        while self.is_awaited() && self.waited + start.elapsed() < PATIENCE && start.elapsed() < PAUSE {
            std::thread::sleep(Duration::from_millis(5));
            self.take_pictures();
            if let Ok(answer) = self.answers.1.try_recv() {
                // it is taken with the next picture, in its turn
                let _ = self.answers.0.send(answer);
                break;
            }
        }
        self.waited += start.elapsed();
    }

    /// The renderer needs a texture: a new one of a script, or one the card has forgotten.
    fn answer(&mut self, resources: &mut Resources, asked: &Asked) {
        if self.black == Some(asked.id) {
            resources.supply_texture(asked.id, PreparedTexture::plain(BLACK));
            return;
        }
        let artist = if asked.name.starts_with(OWN) {
            let screens = self.cab.iter().flat_map(|cab| &cab.screens);
            let mut own = screens.filter(|screen| screen.texture == Some(asked.id));
            own.next().and_then(|screen| screen.artist)
        } else {
            self.made.ask(
                &mut self.artists,
                resources,
                asked.id,
                &asked.name,
                asked.distance,
            )
        };
        if let Some((artist, picture)) =
            artist.and_then(|artist| Some((artist, self.artists.picture(artist)?)))
        {
            self.later.entry(artist).or_insert(picture);
        }
    }

    /// Whether something which is seen has no picture yet, though somebody draws it.
    fn is_awaited(&self) -> bool {
        let faces = self.faces.values().any(|slot| matches!(slot, Slot::Asked));
        let cab = self.cab.iter().flat_map(|cab| &cab.screens);
        let screens = cab
            .filter(|screen| screen.texture.is_none())
            .filter_map(|screen| screen.artist);
        let mut waiting = screens.chain(self.made.waiting());
        faces || waiting.any(|artist| !matches!(self.artists.condition(artist), Condition::Dark(_)))
    }

    /// Another cab, or none: its screens are let go, and those of the new one begin.
    fn follow_cab(&mut self, scene: &Scene) {
        let wanted = scene.displays.cab.as_ref().filter(|cab| cab.has_power);
        let kind = wanted.and_then(|cab| Some(&scene.vehicle(cab.vehicle)?.kind));
        let is_same = match (&self.cab, wanted, kind) {
            (None, None, _) => true,
            (Some(cab), Some(wanted), Some(kind)) => {
                (cab.vehicle, cab.place) == (wanted.vehicle, wanted.place) && Arc::ptr_eq(&cab.kind, kind)
            }
            _ => false,
        };
        if is_same {
            if let (Some(cab), Some(wanted)) = (&mut self.cab, wanted)
                && cab.is_own != wanted.is_own
            {
                cab.is_own = wanted.is_own;
                self.cab_generation = self.cab_generation.wrapping_add(1);
            }
            return;
        }
        if let Some(cab) = self.cab.take() {
            self.cab_generation = self.cab_generation.wrapping_add(1);
            let seen = scene.displays.cab.as_ref();
            let is_off = seen.is_some_and(|seen| {
                !seen.has_power && (seen.vehicle, seen.place) == (cab.vehicle, cab.place)
            });
            self.leave_cab(cab, is_off);
        }
        let (Some(wanted), Some(kind)) = (wanted, kind) else {
            return;
        };
        if self.return_to(wanted, kind) {
            return;
        }
        // whether the submodels are there is known once the model was read
        let Some((which, _)) = model_of(kind, wanted.place) else {
            return;
        };
        self.look_for_faces(kind, which);
        let Some(slot) = self.faces.get(&(address(kind), which)) else {
            return;
        };
        let faces = match slot {
            Slot::Asked => return,
            Slot::There { faces, .. } => Some(faces),
            Slot::Nothing => None,
        };
        let on_model = screens_on(kind, which);
        let found = on_model.iter().zip(faces.iter().flat_map(|faces| &faces.faces));
        let there: HashSet<usize> = found
            .filter(|((place, ..), face)| *place == wanted.place && face.is_some())
            .map(|((_, number, _), _)| *number)
            .collect();
        let name = scene.vehicle(wanted.vehicle).map_or("", |vehicle| &*vehicle.name);
        let of_cab = kind
            .def
            .mmd
            .cabs
            .get(wanted.place)
            .and_then(|cab| cab.screen_interval);
        let mut screens = Vec::new();
        for (number, screen) in screens_of(kind, wanted.place).enumerate() {
            let artist = if screen.target == "none" || there.contains(&number) {
                self.artist_of(kind, screen, name, number, of_cab.unwrap_or(0))
            } else {
                tracing::info!("{name}: there is no submodel {} for a screen", screen.target);
                None
            };
            screens.push(Shown {
                artist,
                texture: None,
                material: None,
                touches: Vec::new(),
                serial: 0,
            });
        }
        self.cab_generation = self.cab_generation.wrapping_add(1);
        self.cab = Some(Cab {
            vehicle: wanted.vehicle,
            place: wanted.place,
            kind: Arc::clone(kind),
            screens,
            told: None,
            is_own: wanted.is_own,
        });
    }

    /// The player went away from a cab, or its screens were switched off, which ends them.
    fn leave_cab(&mut self, mut cab: Cab, is_off: bool) {
        for screen in &mut cab.screens {
            self.spare
                .extend(screen.texture.take().zip(screen.material.take()));
            if let Some(artist) = screen.artist {
                self.later.remove(&artist);
                self.artists.set_priority(artist, 0.0);
            }
        }
        if is_off {
            self.end_cab(cab);
            return;
        }
        self.resting.push_back(cab);
        if self.resting.len() > RESTING
            && let Some(oldest) = self.resting.pop_front()
        {
            self.end_cab(oldest);
        }
    }

    fn end_cab(&mut self, cab: Cab) {
        for artist in cab.screens.iter().filter_map(|screen| screen.artist) {
            self.artists.remove(artist);
        }
    }

    /// The player is back at a cab whose screens are kept: they go on, at first with their last pictures.
    fn return_to(&mut self, wanted: &CabDisplay, kind: &Arc<VehicleKind>) -> bool {
        let is_it = |cab: &Cab| {
            (cab.vehicle, cab.place) == (wanted.vehicle, wanted.place) && Arc::ptr_eq(&cab.kind, kind)
        };
        let Some(mut cab) = (self.resting.iter().position(is_it)).and_then(|at| self.resting.remove(at))
        else {
            return false;
        };
        for artist in cab.screens.iter().filter_map(|screen| screen.artist) {
            self.artists.set_priority(artist, OF_CAB);
            if let Some(picture) = self.artists.picture(artist) {
                self.later.insert(artist, picture);
            }
        }
        cab.is_own = wanted.is_own;
        self.cab_generation = self.cab_generation.wrapping_add(1);
        self.cab = Some(cab);
        true
    }

    fn artist_of(
        &mut self,
        kind: &VehicleKind,
        screen: &Screen,
        vehicle: &str,
        number: usize,
        of_cab: i32,
    ) -> Option<Artist> {
        let mut parameters = Values::default();
        for (key, value) in &screen.parameters {
            parameters.set(key.as_str(), value.as_str());
        }
        match screen.language {
            Language::Python => {
                let script = rsz_vehicle_def::screens::script_path(&kind.folder, &screen.script)?;
                if is_missing(&self.content.files, &script) && self.missing.insert(script.clone()) {
                    self.untold.push(script.clone());
                }
                self.artists.add_python(rsz_pyhost::ScreenRequest {
                    script,
                    parameters,
                    owner: vehicle.to_owned(),
                    refresh: artists::refresh_of(screen.interval, of_cab, USUAL_INTERVAL),
                    priority: OF_CAB,
                })
            }
            Language::Lua | Language::Wasm => self.artists.add_script(ScriptRequest {
                kind: ScreenKind::Cab,
                script: screen.script.clone(),
                parameters,
                key: format!("cab:{vehicle}:{number}:{}:{}", screen.target, screen.script),
                frames: screen.interval.unwrap_or(0),
            }),
        }
    }

    fn tell_cab(&mut self, scene: &Scene, due: &[Artist], now: Instant) {
        let Some(cab) = &mut self.cab else { return };
        let told = scene.displays.cab.as_ref();
        if let Some(told) = told.filter(|told| (told.vehicle, told.place) == (cab.vehicle, cab.place)) {
            cab.told = Some(Arc::clone(&told.values));
        }
        let Some(values) = &cab.told else { return };
        for screen in &mut cab.screens {
            let Some(artist) = screen.artist else { continue };
            if due.contains(&artist) || self.artists.is_due(artist) {
                let touches = std::mem::take(&mut screen.touches);
                self.artists.submit(artist, Arc::clone(values), touches, now);
            }
        }
    }

    /// The commands of the screens. Only the cab the player sits in has any say, and only for what is on the list.
    fn obey(&mut self, seconds: f64) {
        for (_, left) in &mut self.held {
            *left -= seconds;
        }
        let over = self.held.extract_if(.., |(_, left)| *left <= 0.0);
        self.given.extend(over.map(|(event, _)| InputEvent {
            phase: Phase::Release,
            ..event
        }));
        for given in self.artists.take_commands() {
            let is_own = self.cab.as_ref().is_some_and(|cab| {
                cab.is_own && cab.screens.iter().any(|screen| screen.artist == Some(given.by))
            });
            if !is_own {
                continue;
            }
            match commands::of_screen(&given.name, given.parameters) {
                Ok(event) => {
                    self.given.push(event);
                    self.held.push((event, PRESSED));
                }
                Err(why) => tracing::warn!("a screen gives the command {:?}: {why}", given.name),
            }
        }
    }

    /// Has the finished pictures made ready for the card. One which comes while the last of its screen is still at it waits, and a
    /// newer one takes its place.
    fn take_pictures(&mut self) {
        for (artist, picture) in self.artists.take_pictures() {
            self.later.insert(artist, picture);
        }
        let free: Vec<Artist> = self
            .later
            .keys()
            .filter(|artist| !self.preparing.contains(artist))
            .copied()
            .collect();
        for artist in free {
            let Some(picture) = self.later.remove(&artist) else {
                continue;
            };
            self.preparing.insert(artist);
            let sender = self.answers.0.clone();
            rayon::spawn(move || {
                let ready = picture.prepare();
                drop(picture);
                // nobody waits any more: the scenery was left
                let _ = sender.send(Answer::Picture(artist, ready));
            });
        }
    }

    fn take_answers(&mut self, resources: &mut Resources) {
        while let Ok(answer) = self.answers.1.try_recv() {
            match answer {
                Answer::Faces(key, faces) => {
                    let slot = faces.map_or(Slot::Nothing, |faces| {
                        let id = resources.model(&format!("faces/{}/{:?}", key.0, key.1));
                        Slot::There {
                            faces,
                            id,
                            is_given: false,
                        }
                    });
                    self.faces.insert(key, slot);
                }
                Answer::Picture(artist, picture) => {
                    self.preparing.remove(&artist);
                    let Some(picture) = picture else { continue };
                    self.work.pictures += 1;
                    if let Some(picture) = self.made.take(resources, artist, picture) {
                        self.show(resources, artist, picture);
                    }
                }
                Answer::Board(board, spec) => {
                    let material = spec.map(|spec| self.book.material(resources, &spec));
                    self.boards.insert(board, Some(material));
                }
            }
        }
    }

    /// Lays a picture on a screen of the cab.
    fn show(&mut self, resources: &mut Resources, artist: Artist, picture: PreparedTexture) {
        let Some(cab) = &mut self.cab else { return };
        let screen = cab
            .screens
            .iter_mut()
            .find(|screen| screen.artist == Some(artist));
        // it was let go while its last picture was on the way
        let Some(screen) = screen else { return };
        let (texture, material) = match screen.texture.zip(screen.material).or_else(|| self.spare.pop()) {
            Some(known) => known,
            None => {
                self.textures += 1;
                let texture = resources.texture(&format!("{OWN}{}", self.textures), Role::Diffuse);
                (texture, resources.material(MaterialDesc::of_texture(texture)))
            }
        };
        (screen.texture, screen.material) = (Some(texture), Some(material));
        screen.serial = screen.serial.wrapping_add(1);
        resources.supply_texture(texture, picture);
    }

    /// Tells the log of scripts which will draw no more, each once.
    fn look_for_ends(&mut self) {
        if !self.frame.is_multiple_of(60) {
            return;
        }
        self.artists.write_log();
        let of_cab = self.cab.iter().flat_map(|cab| {
            let names = screens_of(&cab.kind, cab.place).map(|screen| screen.script.as_str());
            cab.screens.iter().map(|screen| screen.artist).zip(names)
        });
        let of_cab = of_cab.filter_map(|(artist, name)| Some((artist?, name)));
        for (artist, name) in of_cab.chain(self.made.artists()) {
            if !self.told_dark.contains(&artist)
                && let Condition::Dark(why) = self.artists.condition(artist)
            {
                tracing::warn!("{name} stays dark: {why}");
                self.told_dark.insert(artist);
            }
        }
    }

    /// Has the faces of a model of a vehicle looked for, if they aren't known.
    fn look_for_faces(&mut self, kind: &Arc<VehicleKind>, which: VehicleModel) {
        let key = (address(kind), which);
        if self.faces.contains_key(&key) {
            return;
        }
        self.kinds.entry(key.0).or_insert_with(|| Arc::clone(kind));
        let screens = screens_on(kind, which);
        let path = kind.models.iter().find(|(model, _)| *model == which);
        let Some((_, path)) = path.filter(|_| !screens.is_empty()) else {
            self.faces.insert(key, Slot::Nothing);
            return;
        };
        self.faces.insert(key, Slot::Asked);
        let targets: Vec<String> = screens
            .iter()
            .map(|(_, _, screen)| screen.target.clone())
            .collect();
        let (content, kind, path) = (Arc::clone(&self.content), Arc::clone(kind), path.clone());
        let sender = self.answers.0.clone();
        rayon::spawn(move || {
            let loaded = kind.load_model(
                &content.files,
                &content.materials,
                &content.shelf,
                &path,
                &content.diagnostics,
            );
            let faces = loaded.ok().map(|loaded| {
                // a material may say when it shines, else the submodel does
                let shines = |submodel: &rsz_model::Submodel| {
                    let own = match &submodel.surface {
                        Surface::Material(name) => loaded
                            .materials
                            .iter()
                            .find(|(known, _)| known == name)
                            .and_then(|(_, spec)| spec.as_ref()?.material.self_illumination),
                        _ => None,
                    };
                    own.unwrap_or(submodel.self_illumination) > 0.0 && submodel.light_level > 0.0
                };
                Box::new(Faces::of_screens(&loaded.model, &targets, shines))
            });
            let _ = sender.send(Answer::Faces(key, faces));
        });
    }

    /// Adds the screens to the instances of the vehicles, and gives the signs their textures.
    fn dress(&mut self, resources: &mut Resources, scene: &Scene, instances: &mut Vec<Instance>, eye: DVec3) {
        self.spots.clear();
        let mut faces = Vec::new();
        for instance in instances.iter_mut() {
            let Some((id, which)) = vehicle_of(instance.id) else {
                if !scene.displays.skins.is_empty() {
                    self.dress_model(scene, instance);
                }
                continue;
            };
            let Some(vehicle) = scene.vehicle(id) else {
                continue;
            };
            if let Some(sign) = scene.displays.signs.get(&id)
                && vehicle.motion.pose.position.distance_squared(eye) < SIGNS * SIGNS
            {
                self.dress_sign(sign, which, instance);
            }
            if matches!(which, VehicleModel::Cab(_) | VehicleModel::Interior) {
                let near = vehicle.motion.pose.position.distance(eye) < vehicle.kind.length() * 0.5 + 30.0;
                if near || matches!(which, VehicleModel::Cab(_)) {
                    faces.extend(self.faces_on(resources, id, &vehicle.kind, which, instance));
                }
            }
        }
        instances.extend(faces);
    }

    fn dress_sign(&mut self, sign: &SignScene, which: VehicleModel, instance: &mut Instance) {
        // a vehicle with four textures of its own keeps them
        if instance.skins[3].is_some() {
            return;
        }
        let name = if sign.shows { &sign.texture } else { &sign.blank };
        if let Some(name) = name {
            instance.skins[3] = self.board(&Arc::clone(&self.no_folder), name);
            if name.starts_with("make:") {
                self.made.see_sign(name, sign.frames);
            }
        }
        if which == VehicleModel::Main && sign.lit == Some(false) {
            let mut states = instance.states.to_vec();
            match states.iter_mut().find(|state| state.submodel == sign.submodel) {
                Some(state) => state.emission = Some(0.0),
                None => states.push(SubmodelState {
                    submodel: sign.submodel,
                    emission: Some(0.0),
                    ..SubmodelState::default()
                }),
            }
            instance.states = states.into();
        }
    }

    /// The material of a sign or a board, once it is known.
    fn board(&mut self, folder: &Arc<str>, name: &Arc<str>) -> Option<MaterialId> {
        let board = (Arc::clone(folder), Arc::clone(name));
        if let Some(known) = self.boards.get(&board) {
            return (*known).flatten();
        }
        self.boards.insert(board.clone(), None);
        let (content, sender) = (Arc::clone(&self.content), self.answers.0.clone());
        rayon::spawn(move || {
            let spec = content.materials.find(&board.0, &board.1);
            let _ = sender.send(Answer::Board(board, spec));
        });
        None
    }

    /// Gives a model of the scenery the textures an event gave it.
    fn dress_model(&mut self, scene: &Scene, instance: &mut Instance) {
        let number = instance
            .id
            .checked_sub(ids::OBJECT)
            .filter(|number| *number < ids::OBJECT);
        let Some(number) = number.and_then(|number| usize::try_from(number).ok()) else {
            return;
        };
        let Some(given) = scene.displays.skins.get(&InstanceId::from(number)) else {
            return;
        };
        let content = Arc::clone(&self.content);
        let Some(place) = content.places.models.get(number) else {
            return;
        };
        for (skin, name) in instance.skins.iter_mut().zip(given) {
            if let Some(name) = name {
                *skin = self.board(&place.folder, name).or(*skin);
            }
        }
    }

    /// The faces of the screens on a model of a vehicle, as an instance of their own.
    fn faces_on(
        &mut self,
        resources: &mut Resources,
        vehicle: VehicleId,
        kind: &Arc<VehicleKind>,
        which: VehicleModel,
        instance: &Instance,
    ) -> Option<Instance> {
        let key = (address(kind), which);
        if !self.faces.contains_key(&key) {
            self.look_for_faces(kind, which);
        }
        let Some(Slot::There { faces, id, is_given }) = self.faces.get_mut(&key) else {
            return None;
        };
        if !std::mem::replace(is_given, true) {
            resources.supply_model(*id, faces.model.clone());
            // whoever looks away for a while still finds it there: nobody else has it
            resources.keep_model(*id);
        }
        let black = *self.black.get_or_insert_with(|| {
            let black = resources.texture(&format!("{OWN}black"), Role::Diffuse);
            resources.supply_texture(black, PreparedTexture::plain(BLACK));
            black
        });
        let cab = self.cab.as_ref().filter(|cab| cab.vehicle == vehicle);
        let mut skins = [None; 4];
        let mut states = Vec::new();
        for (number, ((place, screen, _), face)) in
            screens_on(kind, which).into_iter().zip(&faces.faces).enumerate()
        {
            let Some(face) = face else { continue };
            // two screens on one submodel, of both the cabs: that of the cab somebody is in counts
            let shown = cab
                .filter(|cab| cab.place == place)
                .and_then(|cab| cab.screens.get(screen));
            let picture = shown.and_then(|shown| shown.texture.zip(shown.material));
            let state = SubmodelState {
                submodel: face.submodel,
                ..SubmodelState::default()
            };
            let state = match (picture, face.shines) {
                (Some((texture, _)), true) => SubmodelState {
                    screen: Some(texture),
                    emission: face.strength(&instance.states),
                    ..state
                },
                // switched off
                (None, true) => SubmodelState {
                    screen: Some(black),
                    emission: face.strength(&instance.states),
                    ..state
                },
                (picture, false) => {
                    skins[face.skin] = picture.map(|(_, material)| material);
                    SubmodelState {
                        visible: picture.is_none().then_some(false),
                        ..state
                    }
                }
            };
            if picture.is_some() {
                let at = face.submodel as usize;
                let pose = instance.pose.as_ref().and_then(|pose| pose.get(at).copied());
                self.spots.push(Spot {
                    screen,
                    key,
                    face: number,
                    transform: instance.transform,
                    place: pose
                        .or_else(|| faces.rest.get(at).copied())
                        .unwrap_or(Mat4::IDENTITY),
                });
            }
            let known = states
                .iter_mut()
                .find(|known: &&mut SubmodelState| known.submodel == state.submodel);
            match known {
                Some(known) if picture.is_some() => *known = state,
                Some(_) => {}
                None => states.push(state),
            }
        }
        // what the cab hides is hidden here as well
        for own in instance.states.iter().filter(|own| own.visible.is_some()) {
            match states.iter_mut().find(|state| state.submodel == own.submodel) {
                Some(state) => state.visible = state.visible.or(own.visible),
                None => states.push(SubmodelState {
                    submodel: own.submodel,
                    visible: own.visible,
                    ..SubmodelState::default()
                }),
            }
        }
        Some(Instance {
            id: FACES | instance.id,
            model: *id,
            skins,
            states: states.into(),
            shadows: false,
            ..instance.clone()
        })
    }

    /// The screen of the player's own cab a ray in the world meets first: its place among the screens, how far away it is, and the place
    /// in its texture.
    fn screen_at(&self, eye: DVec3, way: DVec3) -> Option<(usize, f64, [f32; 2])> {
        let hit = |spot: &Spot| {
            let Some(Slot::There { faces, .. }) = self.faces.get(&spot.key) else {
                return None;
            };
            let face = faces.faces.get(spot.face)?.as_ref()?;
            let back = spot.transform.inverse();
            let origin = back.transform_point3(eye).as_vec3();
            let (distance, place) = face.hit(&spot.place, origin, back.transform_vector3(way).as_vec3())?;
            Some((spot.screen, f64::from(distance), place))
        };
        let met = self.spots.iter().filter_map(hit);
        met.min_by(|one, other| one.1.total_cmp(&other.1))
    }

    /// How far away the screen is which a ray meets, if the player may touch it: metres.
    pub fn touchable(&self, eye: DVec3, way: DVec3) -> Option<f64> {
        let cab = self.cab.as_ref().filter(|cab| cab.is_own)?;
        let (screen, distance, _) = self.screen_at(eye, way.normalize_or_zero())?;
        cab.screens.get(screen)?.artist?;
        Some(distance)
    }

    /// Touches the screen a ray meets. False when there is none.
    pub fn touch(&mut self, eye: DVec3, way: DVec3) -> bool {
        if self.touchable(eye, way).is_none() {
            return false;
        }
        let met = self.screen_at(eye, way.normalize_or_zero());
        let screens = self.cab.as_mut().map(|cab| &mut cab.screens);
        let Some((screen, place)) = screens
            .zip(met)
            .and_then(|(screens, (number, _, place))| Some((screens.get_mut(number)?, place)))
        else {
            return false;
        };
        screen.touches.push(place);
        true
    }

    /// Generation counter that advances whenever the active cab or its screens change.
    pub(crate) fn phone_generation(&self) -> u64 {
        self.cab_generation
    }

    /// Vehicle owning the currently displayed cab, if it is the player's own cab.
    pub(crate) fn phone_cab_vehicle(&self) -> Option<VehicleId> {
        self.cab.as_ref().filter(|cab| cab.is_own).map(|cab| cab.vehicle)
    }

    /// Metadata of the current cab's screens (excluding `target == "none"`), for the phone view.
    pub(crate) fn phone_screens(&self) -> Vec<crate::phone::ScreenMeta> {
        let Some(cab) = self.cab.as_ref().filter(|cab| cab.is_own) else {
            return Vec::new();
        };
        let Some((which, _)) = model_of(&cab.kind, cab.place) else {
            return Vec::new();
        };
        let faces = match self.faces.get(&(address(&cab.kind), which)) {
            Some(Slot::There { faces, .. }) => Some(faces),
            _ => None,
        };
        let on_model = screens_on(&cab.kind, which);
        let mut result = Vec::new();
        for (index, screen) in screens_of(&cab.kind, cab.place).enumerate() {
            if screen.target == "none" {
                continue;
            }
            if cab.screens.get(index).and_then(|shown| shown.artist).is_none() {
                continue;
            }
            let surfaces = faces
                .and_then(|faces| {
                    let pos = on_model
                        .iter()
                        .position(|(place, num, _)| *place == cab.place && *num == index)?;
                    faces.faces.get(pos)?.as_ref().map(faces::Face::phone_surfaces)
                })
                .unwrap_or_default();
            result.push(crate::phone::ScreenMeta {
                index,
                name: screen.target.clone(),
                surfaces,
            });
        }
        result
    }

    /// What makes the image of `part` of a screen, as JPEG, when there is another picture than the one of `*serial`. Nothing is copied
    /// here: that is for the thread which makes it.
    pub(crate) fn phone_frame(
        &self,
        screen: usize,
        part: crate::phone::taps::Part,
        serial: &mut u64,
    ) -> Option<crate::phone::server::PictureMaker> {
        let cab = self.cab.as_ref().filter(|cab| cab.is_own)?;
        let shown = cab.screens.get(screen)?;
        if shown.serial == 0 || shown.serial == *serial {
            return None;
        }
        let artist = shown.artist?;
        let picture = self.artists.picture(artist)?;
        *serial = shown.serial;
        Some(Box::new(move || {
            let (width, height) = picture.size();
            let image = match &picture {
                Picture::Python(shared) => {
                    crate::phone::taps::crop_rgba(&shared.to_vec(), width, height, part)
                }
                Picture::Script(own) => crate::phone::taps::crop_rgba(&own.pixels, width, height, part),
            };
            drop(picture);
            crate::phone::taps::encode_jpeg(&image)
        }))
    }

    /// The screens of the player's own cab which have a picture: the number of each, the folder of the vehicle and the script. For windows of
    /// their own.
    pub(crate) fn own_screens(&self) -> Vec<(usize, String, String)> {
        let cab = self.cab.as_ref().filter(|cab| cab.is_own);
        let screens = cab.into_iter().flat_map(|cab| {
            screens_of(&cab.kind, cab.place)
                .enumerate()
                .filter(|(number, screen)| {
                    screen.target != "none"
                        && cab
                            .screens
                            .get(*number)
                            .is_some_and(|shown| shown.artist.is_some())
                })
                .map(|(number, screen)| (number, cab.kind.folder.to_string(), screen.script.clone()))
        });
        screens.collect()
    }

    /// The picture of a screen of the player's own cab, once there is one.
    pub(crate) fn picture_of(&self, screen: usize) -> Option<TextureId> {
        let cab = self.cab.as_ref().filter(|cab| cab.is_own)?;
        cab.screens.get(screen)?.texture
    }

    /// Delivers a UV touch from a phone directly to `screen` of the player's own cab.
    pub(crate) fn phone_touch(&mut self, screen: usize, uv: [f32; 2]) -> bool {
        let Some(cab) = self.cab.as_mut().filter(|cab| cab.is_own) else {
            return false;
        };
        let Some(shown) = cab.screens.get_mut(screen) else {
            return false;
        };
        shown.touches.push(uv);
        true
    }
}

#[cfg(test)]
mod tests;
