// SPDX-License-Identifier: MPL-2.0
//! What all screens share: the state of the launcher, the chosen drive, the game which runs, and what the player is told and
//! asked. The screens watch it and never each other.

use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    App, AppContext as _, ClipboardItem, Context, EventEmitter, SharedString, Window, WindowAppearance,
};
use rsz_launcher_core::launcher::{Event, LibraryState, Request, Response, SettingsView, State};
use rsz_launcher_core::play::{ClassicStart, Ended, Start, Weather};
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::saves::SavedDrive;
use rsz_launcher_core::sessions::Announcement;
use rsz_launcher_core::settings::Realism;
use rsz_launcher_core::text::{Language, Level, Message, Notice};
use rsz_launcher_core::train::{Car, NO_ROOM};

use crate::answer;
use crate::ask::{ask, job};
use crate::backend::Backend;
use crate::link::{self, Opened};
use crate::load::Load;
use crate::logic::board::{Board, Entry};
use crate::logic::drive::{Choice, ChosenTrain};
use crate::memory::{LastDrive, Memory};
use crate::stage::{Sight, Stage};
use crate::text::{tr, trf};
use crate::theme::{self, Air, Look, Palette, ThemeChoice, look};
use crate::updates::Updates;

/// A place of the launcher.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, clap::ValueEnum)]
#[allow(missing_docs)] // the names are those of the screens
pub enum Screen {
    #[default]
    Home,
    Drive,
    Together,
    Train,
    Addons,
    Learn,
    Log,
    Settings,
    Help,
}

impl Screen {
    /// All of them, as they stand in the bar at the top.
    pub const ALL: [Self; 9] = [
        Self::Home,
        Self::Drive,
        Self::Train,
        Self::Together,
        Self::Learn,
        Self::Log,
        Self::Addons,
        Self::Settings,
        Self::Help,
    ];
}

/// How far a longer work is.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    /// What is being done.
    pub text: Message,
    /// How much of it.
    pub done: u64,
    /// Of how much; 0 when nobody knows.
    pub total: u64,
    /// The file or the name it is at.
    pub item: String,
}

impl Progress {
    /// The part which is done, 0 to 1, if it is known.
    pub fn part(&self) -> Option<f32> {
        (self.total > 0).then(|| (self.done as f64 / self.total as f64).clamp(0.0, 1.0) as f32)
    }

    /// Reads it from an event.
    pub fn of(event: &Event) -> Option<Self> {
        match event {
            Event::Progress {
                text,
                done,
                total,
                item,
            } => Some(Self {
                text: text.clone(),
                done: *done,
                total: *total,
                item: item.clone(),
            }),
            _ => None,
        }
    }
}

/// The game, as far as the window knows.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Game {
    /// None was begun, or it is over.
    #[default]
    None,
    /// It is being prepared.
    Starting(Option<Progress>),
    /// It runs.
    Running {
        /// What was said at the start.
        notices: Vec<Notice>,
        /// The way for the others.
        invitation: Option<Announcement>,
    },
}

/// Something the player is told, and which goes away by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    /// Its number.
    pub id: u64,
    /// How much it matters.
    pub level: Level,
    /// The text.
    pub text: SharedString,
}

/// What is done when the player says yes.
pub type Deed = Rc<dyn Fn(&mut Window, &mut App)>;

/// Something over the whole window, which waits for the player.
#[derive(Clone)]
pub enum Dialog {
    /// Yes or no.
    Ask {
        /// The question.
        title: SharedString,
        /// What it means.
        body: SharedString,
        /// The word for yes.
        yes: SharedString,
        /// Something is lost by it.
        grave: bool,
        /// What is done then.
        deed: Deed,
    },
    /// A text to read: a document, a licence, a log.
    Read {
        /// Its name.
        title: SharedString,
        /// Its text, as it is.
        text: SharedString,
        /// The file of it, which the system can open.
        file: Option<PathBuf>,
    },
    /// The game ended badly.
    Ended(Rc<Ended>),
}

/// What happened, for the screens it matters to.
#[derive(Clone, Debug, PartialEq)]
pub enum News {
    /// The sceneries and vehicles are others now.
    ContentChanged,
    /// The board of departures and the pictures are there.
    BoardChanged,
    /// The settings were changed elsewhere.
    SettingsChanged,
    /// A drive is over.
    DriveEnded,
    /// Files were dropped into the window.
    Dropped(Vec<PathBuf>),
    /// Somebody opened an invitation.
    Invited(String),
    /// Another place was gone to.
    Went(Screen),
    /// The system's list of programs was asked to remove RuSzyna.
    Remove,
}

/// What the command line decides for this run, over what the player chose.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Forced {
    /// The theme.
    pub theme: Option<ThemeChoice>,
    /// The language.
    pub language: Option<Language>,
    /// How large everything is.
    pub scale: Option<f32>,
}

/// What all screens share.
pub struct Desk {
    backend: Arc<dyn Backend>,
    /// The launcher.
    pub state: Load<State>,
    /// The content of the game, once it is read.
    pub library: Load<LibraryState>,
    /// How far the reading is.
    pub reading: Option<Progress>,
    /// Everything there is to drive, once it is known.
    pub board: Load<Arc<Board>>,
    /// The picture and the train every page shares.
    pub stage: Stage,
    /// How wide the window is, in pixels of the screen.
    pub width: f32,
    /// The settings, as far as the window itself follows them.
    pub settings: Load<Box<SettingsView>>,
    /// What the window remembers.
    pub memory: Memory,
    /// Where the player is.
    pub screen: Screen,
    /// What is to be driven.
    pub choice: Choice,
    /// A train on its way to the screen where trains are built, with its name.
    pub workshop: Option<(String, Vec<Car>)>,
    /// The drives which were saved, the newest first.
    pub saves: Vec<SavedDrive>,
    /// What was begun last, with the names of the scenery and the train, to begin it once more.
    pub begun: Option<(Start, String, String)>,
    /// The game.
    pub game: Game,
    /// What the player is told.
    pub toasts: Vec<Toast>,
    /// What waits for the player.
    pub dialog: Option<Dialog>,
    /// Newer versions of RuSzyna.
    pub updates: Updates,
    /// Which way the greys lean: the way of the picture behind the window.
    air: Air,
    forced: Forced,
    system: WindowAppearance,
    said: u64,
}

impl EventEmitter<News> for Desk {}

impl Desk {
    /// Begins to ask how things are.
    pub fn new(
        backend: Arc<dyn Backend>,
        forced: Forced,
        system: WindowAppearance,
        cx: &mut Context<Self>,
    ) -> Self {
        let memory = backend.memory();
        let stage = Stage::new(backend.clone(), cx);
        let mut desk = Self {
            state: Load::Waiting,
            library: Load::Waiting,
            reading: None,
            board: Load::Waiting,
            stage,
            width: 1280.0,
            settings: Load::Waiting,
            memory,
            screen: Screen::Home,
            choice: Choice::default(),
            workshop: None,
            saves: Vec::new(),
            begun: None,
            game: Game::None,
            toasts: Vec::new(),
            dialog: None,
            updates: Updates::default(),
            air: Air::default(),
            forced,
            system,
            said: 0,
            backend,
        };
        let language = desk.backend.language();
        desk.apply_look(Some(language), cx);
        desk.ask_state(cx);
        desk.ask_settings(cx);
        desk.change_saves(Request::Saves {}, cx);
        desk
    }

    /// Who does the work.
    pub fn backend(&self) -> Arc<dyn Backend> {
        self.backend.clone()
    }

    /// Asks how things are.
    pub fn ask_state(&mut self, cx: &mut Context<Self>) {
        ask(
            &self.backend.clone(),
            Request::State {},
            cx,
            |desk, result, cx| {
                desk.take_state(answer!(result, Response::State(state) => *state).into(), cx);
            },
        );
    }

    /// Takes in a new state, which many requests answer with.
    pub fn take_state(&mut self, state: Load<State>, cx: &mut Context<Self>) {
        let root = |state: &Load<State>| {
            let game = state.ready().and_then(|state| state.game.as_ref());
            game.map(|game| game.found.root.clone())
        };
        let other_game = root(&self.state) != root(&state) || self.state.is_waiting();
        let first = self.state.is_waiting();
        let told = self
            .state
            .ready()
            .map(|state| state.notices.clone())
            .unwrap_or_default();
        self.state = state;
        if let Some(state) = self.state.ready() {
            let notices = state.notices.clone();
            // the state is asked for often, but nobody wants to hear the same each time
            for notice in notices.into_iter().filter(|notice| !told.contains(notice)) {
                self.tell_notice(&notice, cx);
            }
            if first {
                self.choice.safe_mode = self.state.ready().map_or(SafeMode::Off, |state| state.safe_mode);
            }
        }
        self.apply_look(None, cx);
        if other_game {
            self.read_library(false, cx);
        }
        cx.notify();
    }

    /// Asks for the settings, and follows them.
    pub fn ask_settings(&mut self, cx: &mut Context<Self>) {
        ask(
            &self.backend.clone(),
            Request::Settings {},
            cx,
            |desk, result, cx| {
                let settings = answer!(result, Response::Settings(settings) => settings);
                desk.take_settings(settings.into(), cx);
            },
        );
    }

    /// Takes in new settings.
    pub fn take_settings(&mut self, settings: Load<Box<SettingsView>>, cx: &mut Context<Self>) {
        self.settings = settings;
        self.apply_look(None, cx);
        cx.notify();
    }

    /// The value of a setting.
    pub fn setting(&self, id: &str) -> Option<&serde_json::Value> {
        let sections = &self.settings.ready()?.sections;
        let mut settings = sections.iter().flat_map(|section| &section.settings);
        settings
            .find(|setting| setting.id == id)
            .map(|setting| &setting.value)
    }

    /// Reads the sceneries and vehicles; `again` even if they are known.
    pub fn read_library(&mut self, again: bool, cx: &mut Context<Self>) {
        if self.state.ready().is_some_and(|state| state.game.is_none()) {
            self.library = Load::Ready(LibraryState::default());
            self.board = Load::Ready(Arc::default());
            cx.emit(News::ContentChanged);
            return;
        }
        self.library = Load::Waiting;
        self.board = Load::Waiting;
        self.reading = None;
        job(
            &self.backend.clone(),
            Request::Library { reload: again },
            cx,
            |desk, event, cx| {
                desk.reading = Progress::of(&event);
                cx.notify();
            },
            |desk, result, cx| {
                desk.reading = None;
                desk.library = answer!(result, Response::Library(library) => library).into();
                match &desk.library {
                    Load::Failed(message) => desk.board = Load::Failed(message.clone()),
                    _ => desk.read_board(cx),
                }
                cx.emit(News::ContentChanged);
                cx.notify();
            },
        );
    }

    /// Asks for all duties, and for the pictures which go with them.
    fn read_board(&mut self, cx: &mut Context<Self>) {
        let backend = self.backend.clone();
        ask(&backend, Request::Photos {}, cx, |desk, result, cx| {
            // without pictures there is the plain ground
            if let Ok(photos) = answer!(result, Response::Photos(photos) => photos) {
                desk.stage.photos = Arc::new(photos);
                cx.emit(News::BoardChanged);
            }
        });
        ask(&backend, Request::Duties {}, cx, |desk, result, cx| {
            let duties = match answer!(result, Response::Duties(duties) => duties) {
                Ok(duties) => duties,
                Err(message) => {
                    desk.board = Load::Failed(message);
                    cx.notify();
                    return;
                }
            };
            let request = Request::Sceneries {
                search: String::new(),
                drivable: false,
            };
            ask(&desk.backend.clone(), request, cx, |_, result, cx| {
                let sceneries = answer!(result, Response::Sceneries(rows) => rows).unwrap_or_default();
                let language = look(cx).language;
                let work = cx.background_spawn(async move { Board::new(duties, sceneries, language) });
                cx.spawn(async move |desk, cx| {
                    let board = work.await;
                    let _gone = desk.update(cx, |desk, cx| {
                        desk.board = Load::Ready(Arc::new(board));
                        cx.emit(News::BoardChanged);
                        cx.notify();
                    });
                })
                .detach();
            });
        });
    }

    /// The duty which is chosen.
    pub fn duty(&self) -> Option<&Entry> {
        let place = self.choice.train.as_ref()?.place.as_ref()?;
        let board = self.board.ready()?;
        board.entries.get(board.find(place)?)
    }

    /// Chooses a duty of the board, and shows its train.
    pub fn take_duty(&mut self, place: usize, cx: &mut Context<Self>) {
        let Some(board) = self.board.ready().cloned() else {
            return;
        };
        if let Some(entry) = board.entries.get(place) {
            self.choice.take_scenery(&entry.duty.scenery, &entry.duty.title);
            self.choice.train = Some(ChosenTrain {
                place: Some(entry.duty.train.clone()),
                title: entry.title.clone(),
            });
            self.show_choice(cx);
            cx.notify();
        }
    }

    /// Shows the train which is chosen, or the player's own in the place of it.
    pub fn show_choice(&mut self, cx: &mut Context<Self>) {
        let (stage, width) = (self.stage.clone(), self.width);
        let Some(entry) = self.duty().cloned() else {
            stage.convoy.update(cx, |convoy, cx| convoy.bring(Vec::new(), cx));
            return;
        };
        let own = self.choice.cars.as_ref().map(|(_, cars)| cars.clone());
        let led = |cars: &[Car]| cars.iter().position(|car| car.crew.drives()).unwrap_or_default();
        let sight = entry.sight();
        let sight = match &own {
            Some(cars) => Sight {
                cars,
                led: led(cars),
                series: "",
                ..sight
            },
            None => sight,
        };
        stage.show(sight, width, cx);
    }

    /// The system went dark or light.
    pub fn system_appearance(&mut self, system: WindowAppearance, cx: &mut Context<Self>) {
        self.system = system;
        self.apply_look(None, cx);
        cx.notify();
    }

    /// Lets the greys lean another way.
    pub fn breathe(&mut self, air: Air, cx: &mut Context<Self>) {
        if self.air != air {
            self.air = air;
            self.apply_look(None, cx);
        }
    }

    fn apply_look(&mut self, language: Option<Language>, cx: &mut Context<Self>) {
        let theme = self.forced.theme.unwrap_or(self.memory.theme);
        let dark = theme.is_dark(self.system);
        let known = self.state.ready().map(|state| state.language);
        let wanted = self
            .setting("interface.scale")
            .and_then(serde_json::Value::as_f64);
        let scale = self
            .forced
            .scale
            .or(wanted.map(|scale| scale as f32))
            .unwrap_or(1.0);
        theme::apply(
            Look {
                palette: Palette::new(dark, self.air),
                air: self.air,
                dark,
                language: self
                    .forced
                    .language
                    .or(known)
                    .or(language)
                    .unwrap_or(look(cx).language),
                scale: scale.clamp(0.75, 2.5),
            },
            cx,
        );
        let preference = if self.memory.reduced_motion {
            gpui_kit::base::ReduceMotionPreference::Reduce
        } else {
            gpui_kit::base::ReduceMotionPreference::System
        };
        gpui_kit::base::set_reduce_motion_preference(preference, cx);
        cx.refresh_windows();
    }

    /// Changes what the window remembers.
    pub fn remember(&mut self, change: impl FnOnce(&mut Memory), cx: &mut Context<Self>) {
        let before = self.memory.clone();
        change(&mut self.memory);
        if self.memory == before {
            return;
        }
        let (backend, memory) = (self.backend.clone(), self.memory.clone());
        cx.background_spawn(async move { backend.remember(&memory) })
            .detach();
        self.apply_look(None, cx);
        cx.notify();
    }

    /// Goes to a place.
    pub fn go(&mut self, screen: Screen, cx: &mut Context<Self>) {
        if self.screen != screen {
            self.screen = screen;
            cx.emit(News::Went(screen));
            cx.notify();
        }
    }

    /// Tells the player something for a few seconds; a fault stays until it is put away.
    pub fn tell(&mut self, level: Level, text: impl Into<SharedString>, cx: &mut Context<Self>) {
        let text = text.into();
        // the same twice is no news
        self.toasts.retain(|toast| toast.text != text);
        self.said += 1;
        let id = self.said;
        self.toasts.push(Toast { id, level, text });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
        cx.notify();
        if level != Level::Fault {
            cx.spawn(async move |desk, cx| {
                cx.background_executor().timer(Duration::from_secs(9)).await;
                let _gone = desk.update(cx, |desk, cx| desk.put_away(id, cx));
            })
            .detach();
        }
    }

    /// Tells what the launcher reported.
    pub fn tell_notice(&mut self, notice: &Notice, cx: &mut Context<Self>) {
        let text = notice.message.text(look(cx).language).to_owned();
        self.tell(notice.level, text, cx);
    }

    /// Tells why something didn't work.
    pub fn tell_failure(&mut self, message: &Message, cx: &mut Context<Self>) {
        let text = message.text(look(cx).language).to_owned();
        self.tell(Level::Fault, text, cx);
    }

    /// Takes a note away.
    pub fn put_away(&mut self, id: u64, cx: &mut Context<Self>) {
        self.toasts.retain(|toast| toast.id != id);
        cx.notify();
    }

    /// Puts something over the window.
    pub fn show(&mut self, dialog: Dialog, cx: &mut Context<Self>) {
        self.dialog = Some(dialog);
        cx.notify();
    }

    /// Asks the player before something is done.
    pub fn question(
        &mut self,
        (title, body, yes): (SharedString, SharedString, SharedString),
        grave: bool,
        deed: impl Fn(&mut Window, &mut App) + 'static,
        cx: &mut Context<Self>,
    ) {
        let deed = Rc::new(deed);
        self.show(
            Dialog::Ask {
                title,
                body,
                yes,
                grave,
                deed,
            },
            cx,
        );
    }

    /// Asks whether a page may be opened outside, showing the whole address. One which isn't plain is refused.
    pub fn open_page(&mut self, address: &str, cx: &mut Context<Self>) {
        let Some(page) = link::page(address).map(ToOwned::to_owned) else {
            self.tell(Level::Warning, tr(cx, "link.refused"), cx);
            return;
        };
        let words = (
            tr(cx, "link.question"),
            trf(
                cx,
                "link.body",
                &[("host", link::host(&page)), ("address", &page)],
            ),
            tr(cx, "link.yes"),
        );
        self.question(words, false, move |_, cx| cx.open_url(&page), cx);
    }

    /// Copies a text for the player.
    pub fn copy(&mut self, text: &str, cx: &mut Context<Self>) {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
        self.tell(Level::Note, tr(cx, "copied"), cx);
    }

    /// Something the program was given to open: a link is never followed, only shown.
    pub fn opened(&mut self, text: &str, cx: &mut Context<Self>) {
        match link::opened(text) {
            Opened::Invitation(invitation) => self.invited(&invitation, cx),
            Opened::Broken => self.tell(Level::Warning, tr(cx, "link.broken"), cx),
            Opened::Other => {}
        }
    }

    /// Shows a way into a session, a code or a link, where the player can take it or leave it.
    pub fn invited(&mut self, way: &str, cx: &mut Context<Self>) {
        match link::invitation(way) {
            Ok(invitation) => {
                self.go(Screen::Together, cx);
                cx.emit(News::Invited(invitation));
            }
            Err(_) => self.tell(Level::Warning, tr(cx, "link.broken"), cx),
        }
    }

    /// Whether a game is being prepared or runs.
    pub fn is_playing(&self) -> bool {
        self.game != Game::None
    }

    /// Changes the saved drives, or only asks for them.
    pub fn change_saves(&mut self, request: Request, cx: &mut Context<Self>) {
        let only_asked = request == Request::Saves {};
        ask(&self.backend.clone(), request, cx, move |desk, result, cx| {
            match answer!(result, Response::Saves(saves) => saves) {
                Ok(saves) => desk.saves = saves,
                // what can't be read at the start is told by the state already
                Err(_) if only_asked => {}
                Err(message) => desk.tell_failure(&message, cx),
            }
            cx.notify();
        });
    }

    /// Goes on with a saved drive.
    pub fn go_on(&mut self, id: String, cx: &mut Context<Self>) {
        let start = Start {
            saved: Some(id),
            safe_mode: self.choice.safe_mode,
            ..Start::default()
        };
        self.play(start, String::new(), String::new(), cx);
    }

    /// Sets the rules of the drive.
    pub fn set_realism(&mut self, realism: Realism, cx: &mut Context<Self>) {
        self.change_settings(Request::SetRealism { realism }, cx);
    }

    fn change_settings(&mut self, request: Request, cx: &mut Context<Self>) {
        ask(&self.backend.clone(), request, cx, |desk, result, cx| {
            match answer!(result, Response::Settings(settings) => settings) {
                Ok(settings) => desk.take_settings(Load::Ready(settings), cx),
                Err(message) => desk.tell_failure(&message, cx),
            }
            cx.emit(News::SettingsChanged);
        });
    }

    /// Begins a drive, and remembers it for the next time. Before, the player is asked what has to be asked, and the launcher looks for
    /// what would keep the game from starting.
    pub fn play(&mut self, start: Start, scenery: String, train: String, cx: &mut Context<Self>) {
        if self.is_playing() {
            self.tell(Level::Warning, tr(cx, "game.runs_already"), cx);
            return;
        }
        let agreed = self.setting("general.live_weather") == Some(&serde_json::Value::Bool(true));
        if start.weather == Some(Weather::Live) && !agreed {
            let words = (tr(cx, "live.question"), tr(cx, "live.body"), tr(cx, "live.yes"));
            let this = cx.entity().downgrade();
            let deed = move |_: &mut Window, cx: &mut App| {
                let (start, scenery, train) = (start.clone(), scenery.clone(), train.clone());
                let _gone = this.update(cx, |desk, cx| {
                    let id = "general.live_weather".to_owned();
                    let value = true.into();
                    desk.change_settings(Request::ChangeSetting { id, value }, cx);
                    desk.check(start, scenery, train, cx);
                });
            };
            self.question(words, false, deed, cx);
            return;
        }
        self.check(start, scenery, train, cx);
    }

    /// Asks whether the game can start at all. When it can't the player may try all the same: a list can be wrong.
    fn check(&mut self, start: Start, scenery: String, train: String, cx: &mut Context<Self>) {
        self.game = Game::Starting(None);
        cx.notify();
        let request = Request::CheckStart(Box::new(start.clone()));
        ask(&self.backend.clone(), request, cx, move |desk, result, cx| {
            desk.game = Game::None;
            let notices = match answer!(result, Response::Checked(notices) => notices) {
                Ok(notices) => notices,
                Err(message) => {
                    desk.tell_failure(&message, cx);
                    cx.notify();
                    return;
                }
            };
            let language = look(cx).language;
            let faults = || notices.iter().filter(|notice| notice.level == Level::Fault);
            // the game starts with such a train, it only doesn't get far
            let (title, yes) = if faults().all(|notice| notice.message.key == NO_ROOM) {
                ("start.train_long", "start.drive_on")
            } else {
                ("start.trouble", "start.anyway")
            };
            let faults: Vec<&str> = faults().map(|notice| notice.message.text(language)).collect();
            if faults.is_empty() {
                desk.begin(start, scenery, train, cx);
                return;
            }
            let words = (tr(cx, title), faults.join("\n\n").into(), tr(cx, yes));
            let this = cx.entity().downgrade();
            let deed = move |_: &mut Window, cx: &mut App| {
                let (start, scenery, train) = (start.clone(), scenery.clone(), train.clone());
                let _gone = this.update(cx, |desk, cx| desk.begin(start, scenery, train, cx));
            };
            desk.question(words, false, deed, cx);
        });
    }

    fn begin(&mut self, start: Start, scenery: String, train: String, cx: &mut Context<Self>) {
        self.begun = Some((start.clone(), scenery.clone(), train.clone()));
        // a session of others and a saved drive have no beginning one could go back to
        if start.saved.is_none() && !matches!(start.session, rsz_launcher_core::play::Session::Join(_)) {
            let last = LastDrive::new(&start, scenery, train, crate::format::now());
            self.remember(|memory| memory.last = Some(last), cx);
        }
        self.run(Request::Play(Box::new(start)), cx);
    }

    /// Begins a drive in the original.
    pub fn play_classic(&mut self, start: ClassicStart, cx: &mut Context<Self>) {
        if self.is_playing() {
            self.tell(Level::Warning, tr(cx, "game.runs_already"), cx);
            return;
        }
        self.run(Request::ClassicPlay(Box::new(start)), cx);
    }

    fn run(&mut self, request: Request, cx: &mut Context<Self>) {
        self.game = Game::Starting(None);
        job(
            &self.backend.clone(),
            request,
            cx,
            Self::hear,
            |desk, result, cx| {
                desk.game = Game::None;
                match answer!(result, Response::Ended(ended) => ended) {
                    Ok(Some(ended)) => desk.game_ended(*ended, cx),
                    Ok(None) => {}
                    Err(message) => desk.tell_failure(&message, cx),
                }
                cx.emit(News::DriveEnded);
                desk.ask_state(cx);
                desk.change_saves(Request::Saves {}, cx);
                cx.notify();
            },
        );
        cx.notify();
    }

    fn hear(&mut self, event: Event, cx: &mut Context<Self>) {
        match (event, &mut self.game) {
            (Event::Started { notices, .. }, game) => {
                *game = Game::Running {
                    notices: notices.clone(),
                    invitation: None,
                };
                for notice in notices.iter().filter(|notice| notice.level != Level::Note) {
                    self.tell_notice(notice, cx);
                }
            }
            (Event::Invitation(announcement), Game::Running { invitation, .. }) => {
                *invitation = Some(announcement);
            }
            (event, Game::Starting(progress)) => *progress = Progress::of(&event),
            _ => {}
        }
        cx.notify();
    }

    fn game_ended(&mut self, ended: Ended, cx: &mut Context<Self>) {
        if ended.failed || ended.crash.is_some() {
            self.choice.safe_mode = ended.safe_mode;
            self.show(Dialog::Ended(Rc::new(ended)), cx);
            return;
        }
        self.tell(Level::Note, tr(cx, "game.over"), cx);
        for notice in &ended.notices {
            self.tell_notice(notice, cx);
        }
    }

    /// Whether the player is to be asked the questions of the first start.
    pub fn is_first_start(&self) -> bool {
        self.state.ready().is_some_and(|state| state.first_start)
    }
}
