// SPDX-License-Identifier: MPL-2.0
//! What a window, the command line or another program asks of the launcher, and what it hears back. Everything is plain data and
//! goes through JSON; the readme of the crate has examples.

use std::path::PathBuf;

use rsz_scenery::timetable::Timetable;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::Duty;
use super::records::{RecordRequest, RecordResponse};
use crate::addons::{AddonCheck, AddonsView, Archive, PlanView, ScriptChoice};
use crate::classic::{ClassicPlan, Consent, Undone};
use crate::devices::{DeviceChange, DevicesView, PadPress};
use crate::diagnosis::{Diagnosis, Repair};
use crate::find::Found;
use crate::library::{
    Document, LocalText, Photo, Scenery, Train, UnitPart, VehicleKind, VehiclePage, VehicleQuery,
    VehicleSeries, VehicleType,
};
use crate::play::{ClassicStart, Ended, Password, Start};
use crate::portraits::{Portrait, Wish};
use crate::profile::{Drive, ExportFormat, Player, Statistics};
use crate::program::{ProgramView, UpdateView};
use crate::run::{CrashNote, LastLog, SafeMode};
use crate::saves::SavedDrive;
use crate::sessions::{Announcement, Comparison, Server};
use crate::settings::keys::{KeyChange, Keys, Place};
use crate::settings::{Experience, Imported, LanguageChoice, Quality, Realism, Section, Setting};
use crate::system::Hardware;
use crate::text::{Failure, Language, Message, Notice};
use crate::train::{Car, SavedTrain, TrainPlace, TrainReport};
use crate::updates::UpdatesView;

/// Something to be done or to be told. Those which take long tell how far they are by [`Event`]s and can be stopped.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Request {
    /// How things stand: what a window shows first. Gives [`Response::State`].
    State {},
    /// All texts of the launcher with their places unfilled. Gives [`Response::Texts`].
    Texts {},
    /// Ends the first start with what the player has said. The rules of the drive follow from their experience. Gives
    /// [`Response::State`].
    Begin {
        /// The language.
        language: LanguageChoice,
        /// How well they know the game.
        experience: Experience,
    },

    /// Looks for installations of MaSzyna. Gives [`Response::Games`].
    FindGames {},
    /// Takes the installation at a path, which may be that of its program or of a folder near it. Gives [`Response::State`].
    ChooseGame {
        /// The path.
        path: PathBuf,
    },

    /// Reads what there is to drive; the first time of a game it takes a second or two. Gives [`Response::Library`].
    Library {
        /// Looks again for files which have changed.
        #[serde(default)]
        reload: bool,
    },
    /// Every train a player can take over, as on a board of departures. Gives [`Response::Duties`].
    Duties {},
    /// The large pictures the game comes with. Gives [`Response::Photos`].
    Photos {},
    /// A vehicle from the side, as it is, drawn by the program of the game. Gives [`Response::Portrait`].
    Portrait(Wish),
    /// Finds sceneries. Gives [`Response::Sceneries`].
    Sceneries {
        /// Words which have to be in the title, the description, the file or a train.
        #[serde(default)]
        search: String,
        /// Only those with a train to drive.
        #[serde(default)]
        drivable: bool,
    },
    /// All of a scenery. Gives [`Response::Scenery`].
    Scenery {
        /// Its file.
        file: String,
    },
    /// A timetable. Gives [`Response::Timetable`].
    Timetable {
        /// Its name, from a train.
        name: String,
    },
    /// Something to read. Gives [`Response::Document`].
    Document {
        /// Its path, from a scenery or an add-on.
        path: String,
        /// The add-on it comes with, for one which isn't in the folder of the game.
        #[serde(default)]
        addon: Option<String>,
    },
    /// Finds skins of vehicles. Gives [`Response::Vehicles`].
    Vehicles(VehicleQuery),
    /// The series the vehicles which fit are of. Gives [`Response::VehicleSeries`].
    VehicleSeries(VehicleQuery),
    /// All of a type of vehicle. Gives [`Response::Vehicle`].
    Vehicle {
        /// Its id.
        id: String,
    },
    /// A small picture. Gives [`Response::File`].
    Picture {
        /// The picture or the texture, from the folder of the game.
        path: String,
        /// The longer side of the small one, 256 without a number.
        #[serde(default)]
        side: Option<u32>,
    },

    /// Puts another vehicle into a train and couples it. Gives [`Response::Train`].
    AddCar {
        /// The train.
        cars: Vec<Car>,
        /// The id of the vehicle.
        vehicle: String,
        /// The skin.
        skin: String,
        /// What belongs to it and stands behind it, as [`VehicleHit::rest`](crate::library::VehicleHit::rest) says.
        #[serde(default)]
        rest: Vec<UnitPart>,
        /// Before which one; at the end without a number.
        #[serde(default)]
        place: Option<usize>,
    },
    /// Couples a train with everything both sides have. Gives [`Response::Train`].
    CoupleTrain {
        /// The train.
        cars: Vec<Car>,
        /// Leaves the couplings which are possible as they are.
        #[serde(default)]
        keep: bool,
    },
    /// Turns some vehicles of a train around, as a whole. Gives [`Response::Train`].
    TurnTrain {
        /// The train.
        cars: Vec<Car>,
        /// The first of them.
        first: usize,
        /// The last of them.
        last: usize,
    },
    /// Weighs a train and says what is wrong with it. Gives [`Response::Train`].
    CheckTrain {
        /// The train.
        cars: Vec<Car>,
    },
    /// How much rail there is for a train where it begins, m. Reads the scenery the first time, which takes a moment. Gives
    /// [`Response::TrainRoom`], for [`TrainReport::stand_on`](crate::train::TrainReport::stand_on).
    TrainRoom {
        /// The scenery, as `td.scn`.
        scenery: String,
        /// The train.
        train: TrainPlace,
    },
    /// The trains the player has kept. Gives [`Response::SavedTrains`].
    SavedTrains {},
    /// Keeps a train. Gives [`Response::SavedTrains`].
    SaveTrain {
        /// Its name. One of the same name is replaced.
        name: String,
        /// The train.
        cars: Vec<Car>,
    },
    /// Forgets a kept train. Gives [`Response::SavedTrains`].
    RemoveTrain {
        /// Its id.
        id: String,
    },

    /// The drives which were saved. Gives [`Response::Saves`], as all changes of them do. One goes on by [`Request::Play`] with
    /// [`Start::saved`].
    Saves {},
    /// Gives a saved drive another name. One the game has saved by itself is kept from then on.
    RenameSave {
        /// Its id.
        id: String,
        /// The name.
        name: String,
    },
    /// Deletes a saved drive.
    RemoveSave {
        /// Its id.
        id: String,
    },

    /// The add-ons. Gives [`Response::Addons`], as all changes of them do.
    Addons {},
    /// What an archive would do. Gives [`Response::Plan`].
    InspectAddon(Archive),
    /// Installs an archive.
    InstallAddon {
        /// The archive.
        archive: Archive,
        /// What to do with its scripts.
        #[serde(default)]
        scripts: ScriptChoice,
    },
    /// Switches an add-on on or off.
    EnableAddon {
        /// Its id.
        id: String,
        /// On or off.
        enabled: bool,
    },
    /// Changes the order of the add-ons.
    OrderAddons {
        /// All ids, from the bottom to the top.
        ids: Vec<String>,
    },
    /// Removes an add-on with all its versions.
    UninstallAddon {
        /// Its id.
        id: String,
    },
    /// Goes to another version of an add-on which is still there: this undoes an update.
    RollBackAddon {
        /// Its id.
        id: String,
        /// The number of the version; the one before without a number.
        #[serde(default)]
        number: Option<u32>,
    },
    /// Deletes the versions of an add-on which aren't in use.
    DropOldAddon {
        /// Its id.
        id: String,
    },
    /// Checks an add-on, or without an id the whole game, which takes minutes. Gives [`Response::Check`].
    CheckAddon {
        /// Its id.
        #[serde(default)]
        id: Option<String>,
    },

    /// Starts RuSzyna and waits for its end. When it is cancelled the game runs on. Gives [`Response::Ended`].
    Play(Box<Start>),
    /// What would keep a game from starting or trouble it, without starting it. Gives [`Response::Checked`].
    CheckStart(Box<Start>),
    /// The command line [`Request::Play`] would use. Gives [`Response::CommandLine`].
    Preview(Box<Start>),
    /// What putting the add-ons into the folder of the original would do. Gives [`Response::ClassicPlan`].
    ClassicPlan {},
    /// Puts the add-ons into the folder of the original. Gives [`Response::ClassicPlan`].
    ClassicApply {
        /// The consent of the player. It names the folder the plan has named.
        consent: Consent,
    },
    /// Puts the folder of the original back as it was. Gives [`Response::ClassicUndone`].
    ClassicUndo {},
    /// Starts the original and waits for its end. Gives [`Response::Ended`].
    ClassicPlay(Box<ClassicStart>),

    /// All settings. Gives [`Response::Settings`], as all changes of them do.
    Settings {},
    /// Changes a setting.
    ChangeSetting {
        /// Which, as `graphics.quality`.
        id: String,
        /// Its new value; null for one which goes by the quality.
        value: Json,
    },
    /// Brings a setting, or without an id all of them, back to the usual.
    ResetSetting {
        /// Which.
        #[serde(default)]
        id: Option<String>,
    },
    /// Sets all rules of the drive at once.
    SetRealism {
        /// To this preset.
        realism: Realism,
    },
    /// Sets the quality which suits the computer.
    SuggestSettings {},
    /// Takes over what the player has set in the original: settings and keys. Gives [`Response::Imported`].
    ImportSettings {},
    /// Finds settings. Gives [`Response::FoundSettings`].
    SearchSettings {
        /// Words of the names and explanations.
        text: String,
    },
    /// The keys. Gives [`Response::Keys`].
    Keys {
        /// At the controls or on foot.
        #[serde(default)]
        place: Place,
        /// Only actions with these words or this key.
        #[serde(default)]
        search: String,
    },
    /// Changes the keys. Gives [`Response::Keys`].
    ChangeKeys {
        /// At the controls or on foot.
        #[serde(default)]
        place: Place,
        /// The change.
        change: KeyChange,
    },

    /// Gamepads, desks and other devices, with what they do. Gives [`Response::Devices`], as all changes of them do.
    Devices {
        /// At the controls or on foot.
        #[serde(default)]
        place: Place,
    },
    /// Changes a device.
    ChangeDevice {
        /// At the controls or on foot.
        #[serde(default)]
        place: Place,
        /// The change.
        change: DeviceChange,
    },
    /// Waits until the player presses a button of a gamepad or moves an axis, for some seconds. Gives [`Response::Pressed`].
    WaitForPad {},

    /// The player with their log. Gives [`Response::Profile`], as all changes of it do.
    Profile {},
    /// Changes the name.
    SetName {
        /// The new one.
        name: String,
    },
    /// Changes the picture.
    SetAvatar {
        /// Any picture; nothing takes it away.
        #[serde(default)]
        path: Option<PathBuf>,
    },
    /// Forgets a drive, or without an id all of them.
    RemoveDrive {
        /// Its id.
        #[serde(default)]
        id: Option<String>,
    },
    /// Writes the log into a file. Gives [`Response::File`].
    ExportDrives {
        /// The file. One which is there is replaced.
        to: PathBuf,
        /// What it is to be.
        #[serde(default)]
        format: ExportFormat,
        /// Whether the name of the player is to be in it.
        #[serde(default)]
        with_name: bool,
    },

    /// The servers of the player. Gives [`Response::Servers`], as all changes of them do.
    Servers {},
    /// Adds a server, or gives a known one another name.
    AddServer(Server),
    /// Takes a server from the list.
    RemoveServer {
        /// Its code or link.
        invitation: String,
    },
    /// Adds the servers of a list.
    ImportServers {
        /// A file, or an address with `https://`.
        from: String,
    },
    /// Writes the list into a file to give to others. Gives [`Response::File`].
    ExportServers {
        /// The file. One which is there is replaced.
        to: PathBuf,
    },
    /// Goes to a session as far as the door and compares what it needs with what is here. The host sees it. Gives
    /// [`Response::Session`].
    LookAtSession {
        /// The code or the link.
        invitation: String,
        /// The password, if there is one.
        #[serde(default)]
        password: Option<Password>,
    },

    /// The computer, and what of it may trouble the game. Gives [`Response::Hardware`].
    Hardware {},
    /// Looks for the usual problems. Gives [`Response::Diagnosis`].
    Diagnose {},
    /// Repairs something [`Request::Diagnose`] has found. Gives a new [`Response::Diagnosis`].
    Repair {
        /// What to do.
        repair: Repair,
    },
    /// Makes a report for whoever helps, without personal data. Gives [`Response::Report`].
    Report {
        /// Writes it into this file as well.
        #[serde(default)]
        to: Option<PathBuf>,
    },
    /// RuSzyna itself on this computer. Gives [`Response::Program`], as all changes of it do.
    Program {},
    /// Installs RuSzyna for this player: a folder, shortcuts, `ruszyna://` and an entry in the system's list of programs.
    InstallProgram {
        /// The package; without it the one the launcher was started from.
        #[serde(default)]
        from: Option<PathBuf>,
        /// The folder; without it the usual one.
        #[serde(default)]
        to: Option<PathBuf>,
        /// Puts a shortcut on the desktop as well.
        #[serde(default)]
        desktop: bool,
    },
    /// What a package would bring. Gives [`Response::Update`].
    InspectUpdate {
        /// The zip or its unpacked folder.
        path: PathBuf,
    },
    /// Puts the version of a package in the place of this one. The launcher has to be started again after it.
    UpdateProgram {
        /// The zip or its unpacked folder.
        path: PathBuf,
    },
    /// Goes back to the version before the last update. That one isn't put in again by itself.
    RollBackProgram {},
    /// What is known of newer versions, without asking anybody. Gives [`Response::Updates`], as all about them does.
    Updates {},
    /// Asks GitHub for the newest version. An answer of the last hour is good enough, unless it is to be asked `again`.
    LookForUpdate {
        /// Whether it is asked in any case.
        #[serde(default)]
        again: bool,
    },
    /// Fetches the package of the newer version. Nothing of the program is changed by it.
    FetchUpdate {},
    /// Puts the fetched version in the place of this one. Gives [`Response::Program`]. The launcher has to be started again after it.
    InstallUpdate {},
    /// Lets Discord open the launcher when the player goes to a friend's session there and RuSzyna doesn't run, or stops it. Built from
    /// its sources RuSzyna changes nothing.
    DiscordLink {
        /// The number of RuSzyna's application at Discord.
        application: String,
        /// It may be opened.
        opens: bool,
    },
    /// Removes RuSzyna from this computer. The folder of the original is put back first. Gives [`Response::Removed`].
    RemoveProgram {
        /// Also all files of the player: settings, saved drives, the log, trains and add-ons.
        #[serde(default)]
        player_files: bool,
    },
    /// The log of the last run. Gives [`Response::Log`].
    LastLog {
        /// Of the original.
        #[serde(default)]
        classic: bool,
    },
}

/// The game in use.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameState {
    /// The installation.
    #[serde(flatten)]
    pub found: Found,
    /// Its version in a line.
    pub version: Option<String>,
    /// How many files of add-ons are in the folder of the original.
    pub applied: usize,
}

/// How things stand.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    /// The version of the launcher.
    pub version: String,
    /// The player is here for the first time: ask for the language and the experience, then send [`Request::Begin`].
    pub first_start: bool,
    /// The language to show.
    pub language: Language,
    /// How well the player knows the game.
    pub experience: Experience,
    /// The installation of MaSzyna. Nothing: look for one and let the player choose.
    pub game: Option<GameState>,
    /// The program of RuSzyna's game is there.
    pub can_play: bool,
    /// Who plays.
    pub player: Player,
    /// The safe mode to offer for the next start, as the last ones failed.
    pub safe_mode: SafeMode,
    /// The last crash of the game, if the last run ended with one.
    pub crash: Option<CrashNote>,
    /// Where the files of the player are.
    pub home: PathBuf,
    /// What the player should know.
    pub notices: Vec<Notice>,
}

/// A scenery in a list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SceneryRow {
    /// Its file.
    pub file: String,
    /// Its title.
    pub title: LocalText,
    /// The group it belongs to.
    pub category: LocalText,
    /// A picture, for [`Request::Picture`].
    pub picture: Option<String>,
    /// The file of a picture the game took of the player's train when a drive in it began last.
    #[serde(default)]
    pub postcard: Option<PathBuf>,
    /// It is an old one.
    pub old: bool,
    /// The add-on it comes from.
    pub addon: Option<String>,
    /// How many trains one can drive.
    pub drivable: usize,
    /// How many trains there are.
    pub trains: usize,
}

/// A train of a scenery with what is known of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrainRow {
    /// The train.
    #[serde(flatten)]
    pub train: Train,
    /// Its mass without that of the loads, kg.
    pub mass: f64,
    /// The mass of the loads, kg.
    pub load: f64,
    /// Its length, m.
    pub length: f64,
    /// Vehicles which aren't in the game or an add-on.
    pub unknown: usize,
}

/// All of a scenery.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SceneryView {
    /// Its file.
    pub file: String,
    /// Its title.
    pub title: LocalText,
    /// What it is about.
    pub description: LocalText,
    /// The group it belongs to.
    pub category: LocalText,
    /// A picture.
    pub picture: Option<String>,
    /// The file of a picture the game took of the player's train when a drive in it began last.
    #[serde(default)]
    pub postcard: Option<PathBuf>,
    /// What there is to read.
    pub documents: Vec<Document>,
    /// It is an old one.
    pub old: bool,
    /// The add-on it comes from.
    pub addon: Option<String>,
    /// When it begins: the hour and the minute.
    pub begins: Option<(u8, u8)>,
    /// Its trains, those one can drive first.
    pub trains: Vec<TrainRow>,
}

impl SceneryView {
    pub(super) fn new(scenery: &Scenery, trains: Vec<TrainRow>) -> Self {
        Self {
            file: scenery.file.clone(),
            title: scenery.title.clone(),
            description: scenery.description.clone(),
            category: scenery.category.clone(),
            picture: scenery.picture.clone(),
            documents: scenery.documents.clone(),
            old: scenery.old,
            addon: scenery.addon.clone(),
            begins: scenery.begins,
            trains,
            postcard: None,
        }
    }
}

/// What there is to drive, in numbers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LibraryState {
    /// Sceneries.
    pub sceneries: usize,
    /// Trains one can drive.
    pub drivable: usize,
    /// Types of vehicles.
    pub vehicles: usize,
    /// Skins.
    pub skins: usize,
    /// How many skins each class of vehicles has, for a filter.
    pub groups: Vec<(String, usize)>,
    /// The kinds of vehicles there are.
    pub kinds: Vec<KindRow>,
    /// How many files had to be read, the rest being kept from the last time.
    pub read: usize,
    /// How long it took, in milliseconds.
    pub milliseconds: u64,
    /// Files which can't be used by their names, and the like.
    pub notices: Vec<Notice>,
}

/// A kind of vehicles, for a filter.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct KindRow {
    /// The kind.
    pub kind: VehicleKind,
    /// What it is called.
    pub name: Message,
    /// How many types there are.
    pub count: usize,
}

/// Something to read.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentView {
    /// The text, if it is one.
    pub text: Option<String>,
    /// The file, to be opened by the system. It is of a kind which isn't a program.
    pub file: PathBuf,
}

/// A train with what is to be said of it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrainView {
    /// The vehicles.
    pub cars: Vec<Car>,
    /// Figures and faults.
    pub report: TrainReport,
}

/// The settings and what goes with them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SettingsView {
    /// All settings, in their sections.
    pub sections: Vec<Section>,
    /// The preset of the rules.
    pub realism: Realism,
    /// The quality which suits the computer.
    pub suggested: Quality,
    /// Why.
    pub reason: Message,
    /// Entries of the file which were wrong.
    pub notices: Vec<Notice>,
}

/// A drive with its mark.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct DriveRow {
    /// The drive.
    #[serde(flatten)]
    pub drive: Drive,
    /// The mark, 0 to 100.
    pub score: Option<f64>,
}

/// The player with their log.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProfileView {
    /// Who it is.
    pub player: Player,
    /// All drives together, with the qualifications.
    pub statistics: Statistics,
    /// The drives, the newest first.
    pub drives: Vec<DriveRow>,
}

/// The computer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HardwareView {
    /// What is in it.
    pub hardware: Hardware,
    /// What may trouble the game.
    pub notices: Vec<Notice>,
    /// The quality which suits it.
    pub suggested: Quality,
    /// Why.
    pub reason: Message,
}

/// The outcome of a [`Request`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", content = "data", rename_all = "snake_case")]
#[allow(missing_docs)] // the requests say what each of them is
pub enum Response {
    State(Box<State>),
    Texts(Vec<Message>),
    Games(Vec<Found>),
    Library(LibraryState),
    Duties(Vec<Duty>),
    Photos(Vec<Photo>),
    Portrait(Portrait),
    Sceneries(Vec<SceneryRow>),
    Scenery(Box<SceneryView>),
    Timetable(Box<Timetable>),
    Document(DocumentView),
    Vehicles(VehiclePage),
    VehicleSeries(Vec<VehicleSeries>),
    Vehicle(Box<VehicleType>),
    File(PathBuf),
    Train(Box<TrainView>),
    /// Nothing when nobody can tell.
    TrainRoom(Option<f64>),
    SavedTrains(Vec<SavedTrain>),
    Saves(Vec<SavedDrive>),
    Addons(Box<AddonsView>),
    Plan(Box<PlanView>),
    Check(Box<AddonCheck>),
    /// `None` when the waiting was cancelled and the game runs on.
    Ended(Option<Box<Ended>>),
    CommandLine(Vec<String>),
    /// A fault among them means that the game won't start.
    Checked(Vec<Notice>),
    ClassicPlan(Box<ClassicPlan>),
    ClassicUndone {
        undone: Undone,
        message: Message,
    },
    Settings(Box<SettingsView>),
    FoundSettings(Vec<Setting>),
    Imported(Imported),
    Keys(Box<Keys>),
    Devices(Box<DevicesView>),
    /// `None` when nothing was pressed.
    Pressed(Option<PadPress>),
    Profile(Box<ProfileView>),
    Servers {
        servers: Vec<Server>,
        notices: Vec<Notice>,
    },
    Session {
        comparison: Comparison,
        message: Message,
    },
    Hardware(Box<HardwareView>),
    Diagnosis(Box<Diagnosis>),
    Report(String),
    Program(Box<ProgramView>),
    Update(UpdateView),
    Updates(Box<UpdatesView>),
    Removed(Message),
    Log(Option<LastLog>),
}

/// What happens while a request is being done.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum Event {
    /// How far the work is. Comes at most twenty times a second.
    Progress {
        /// What is being done.
        text: Message,
        /// How much is done.
        done: u64,
        /// How much there is, in the same units; 0 when nobody knows.
        total: u64,
        /// What it is at.
        item: String,
    },
    /// The game was started.
    Started {
        /// Its process.
        process: u32,
        /// What the player should know meanwhile.
        notices: Vec<Notice>,
    },
    /// The game lets others in: this is to be given to them.
    Invitation(Announcement),
    /// The host is being asked whether the player may come in.
    HostAsked {},
}

/// A message to the launcher, one of them on a line.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ToLauncher {
    /// Any number, by which the answers are told apart.
    pub id: u64,
    /// What it is.
    #[serde(flatten)]
    pub what: Asked,
}

/// What is asked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Asked {
    /// To do this.
    Request(Box<Request>),
    /// To do this with what is kept of drives and crashes.
    Record(Box<RecordRequest>),
    /// To stop doing what was asked with this number.
    Cancel(bool),
}

/// A message from the launcher.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FromLauncher {
    /// The number of the request.
    pub id: u64,
    /// What it is.
    #[serde(flatten)]
    pub what: Told,
}

/// What is told. Every request ends with one response or one failure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Told {
    /// Something happens.
    Event(Event),
    /// It is done.
    Response(Box<Response>),
    /// It is done, of a `record`.
    Record(Box<RecordResponse>),
    /// It can't be done.
    Failure(Failure),
}
