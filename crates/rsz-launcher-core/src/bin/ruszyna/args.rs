// SPDX-License-Identifier: MPL-2.0
//! The command line of the launcher.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};
use rsz_launcher_core::date::Date;
use rsz_launcher_core::play::{ClockTime, Reach, Role, Weather};
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::train::Cargo;
use serde::de::DeserializeOwned;

/// A word of one of the types which are read from JSON.
pub fn word<T: DeserializeOwned>(text: &str) -> Result<T, String> {
    serde_json::from_value(serde_json::Value::String(text.to_owned())).map_err(|error| error.to_string())
}

/// Finds MaSzyna, prepares trains, looks after add-ons and starts RuSzyna or the original game.
#[derive(Debug, Parser)]
#[command(name = "ruszyna", version, about)]
pub struct Cli {
    /// Keep all files of the player in this folder
    #[arg(long, global = true, value_name = "FOLDER")]
    pub home: Option<PathBuf>,
    /// Use this installation of MaSzyna, without remembering it
    #[arg(long, global = true, value_name = "FOLDER")]
    pub game: Option<PathBuf>,
    /// The program of the game, if it isn't beside this one
    #[arg(long, global = true, value_name = "FILE")]
    pub program: Option<PathBuf>,
    /// The language of this run: pl or en
    #[arg(long, global = true, value_name = "LANGUAGE")]
    pub lang: Option<String>,
    /// Write lines of JSON for another program
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// How things stand
    Status,
    /// Answer the questions of the first start
    Setup {
        /// auto, pl or en
        #[arg(long, default_value = "auto")]
        language: String,
        /// first_time, played_a_little or know_my_way
        #[arg(long, default_value = "played_a_little")]
        experience: String,
    },
    /// Look for installations of MaSzyna
    Find,
    /// Choose the installation of MaSzyna
    Use { path: PathBuf },
    /// Read what there is to drive
    Library {
        /// Look again for files which have changed
        #[arg(long)]
        reload: bool,
    },
    /// List every train one can take over, as on a board of departures
    Duties,
    /// List the large pictures the game comes with
    Photos,
    /// Draw a vehicle from the side and give the file of the picture
    Portrait {
        /// The vehicle, as `FOLDER/DEFINITION` below `dynamic`
        vehicle: String,
        /// The skin; without it the textures of the model
        skin: Option<String>,
        /// What it carries, as `coal:50`
        #[arg(long, value_name = "KIND:COUNT", value_parser = cargo)]
        load: Option<Cargo>,
        /// Show its other side
        #[arg(long)]
        turned: bool,
        /// Pixels per metre, 8 to 128
        #[arg(long, default_value_t = rsz_launcher_core::portraits::SCALE)]
        scale: f32,
    },
    /// List sceneries
    Sceneries {
        /// Words to look for
        search: Vec<String>,
        /// Only those with a train to drive
        #[arg(long)]
        drivable: bool,
    },
    /// Show a scenery with its trains
    Scenery { file: String },
    /// Show a timetable
    Timetable { name: String },
    /// Show a document of a scenery or an add-on
    Document {
        path: String,
        #[arg(long)]
        addon: Option<String>,
    },
    /// Find vehicles
    Vehicles {
        /// Words to look for; !word must not be there, |word is one of several, <1990 and >1990 are years
        search: Vec<String>,
        /// Only of this class
        #[arg(long)]
        group: Option<String>,
        /// Only those one can drive
        #[arg(long)]
        drivable: bool,
        /// How many to show
        #[arg(long, default_value_t = 100)]
        limit: usize,
        /// How many to leave out from the beginning
        #[arg(long, default_value_t = 0)]
        skip: usize,
    },
    /// Show a vehicle by its id
    Vehicle { id: String },
    /// Make a small picture of a texture and say where it is
    Picture {
        path: String,
        #[arg(long)]
        side: Option<u32>,
    },
    /// Trains the player has put together
    #[command(subcommand)]
    Train(TrainCommand),
    /// Add-ons
    #[command(subcommand)]
    Addon(AddonCommand),
    /// Start RuSzyna
    Play(Play),
    /// Go on with a saved drive, by its id from "saves"
    Continue {
        id: String,
        /// Let others in. The password is taken from RUSZYNA_PASSWORD
        #[arg(long)]
        host: bool,
        /// Only write the command line
        #[arg(long)]
        dry_run: bool,
    },
    /// The saved drives; without a command all of them
    Saves {
        #[command(subcommand)]
        command: Option<SavesCommand>,
    },
    /// Gamepads, desks and other devices; without a command what they do
    Devices {
        #[command(subcommand)]
        command: Option<DevicesCommand>,
        /// On foot and not at the controls
        #[arg(long, global = true)]
        walking: bool,
    },
    /// Go to the session of somebody else, by its code or its ruszyna:// link. The password is taken from RUSZYNA_PASSWORD
    Join {
        invitation: String,
        /// What to be there: driver, dispatcher, conductor, shunter or passenger. The host decides
        #[arg(long, value_enum)]
        role: Option<Role>,
        /// Only compare what the session needs with what is here
        #[arg(long)]
        look: bool,
    },
    /// The original MaSzyna
    #[command(subcommand)]
    Classic(ClassicCommand),
    /// Settings; without a command all of them
    Settings {
        #[command(subcommand)]
        command: Option<SettingsCommand>,
    },
    /// Keys; without a command all of them
    Keys {
        #[command(subcommand)]
        command: Option<KeysCommand>,
        /// On foot and not at the controls
        #[arg(long, global = true)]
        walking: bool,
    },
    /// The player and the driving log
    Profile {
        #[command(subcommand)]
        command: Option<ProfileCommand>,
    },
    /// The recordings of the black box; without a command all of them
    Recordings {
        #[command(subcommand)]
        command: Option<RecordingsCommand>,
    },
    /// The reports of crashes; without a command all of them. Nothing is sent anywhere
    Crashes {
        #[command(subcommand)]
        command: Option<CrashesCommand>,
    },
    /// The servers of the player
    Servers {
        #[command(subcommand)]
        command: Option<ServersCommand>,
    },
    /// Show what is in the computer
    Hardware,
    /// Look for the usual problems
    Diagnose,
    /// Repair something diagnose has found, by its word
    Repair { action: String, id: Option<String> },
    /// Make a report for whoever helps, without personal data
    Report {
        /// Write it into this file
        file: Option<PathBuf>,
    },
    /// RuSzyna itself on this computer; without a command how it is here
    Program {
        #[command(subcommand)]
        command: Option<ProgramCommand>,
    },
    /// Show the log of the last run
    Log {
        /// Of the original
        #[arg(long)]
        classic: bool,
    },
    /// Do one request given as JSON
    Request {
        #[arg(value_name = "JSON")]
        text: String,
    },
    /// Read requests as lines of JSON and write the answers so
    Serve,
}

#[derive(Debug, Subcommand)]
pub enum ProgramCommand {
    /// Install RuSzyna for this player: a folder, shortcuts and ruszyna:// links. Needs no rights of an administrator
    Install {
        /// The zip or its unpacked folder; without it the one this program is in
        #[arg(long)]
        from: Option<PathBuf>,
        /// Another folder than the usual one
        #[arg(long)]
        to: Option<PathBuf>,
        /// Put a shortcut on the desktop, too
        #[arg(long)]
        desktop: bool,
    },
    /// Say what a package would bring
    Inspect { file: PathBuf },
    /// Ask GitHub whether there is a newer version
    Look,
    /// Put the version of a package in the place of this one; without a file the newest one from GitHub
    Update { file: Option<PathBuf> },
    /// Go back to the version before the last update
    RollBack,
    /// Remove RuSzyna from this computer
    Remove {
        /// Also all files of the player: settings, saved drives, the log, trains and add-ons
        #[arg(long)]
        player_files: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum SavesCommand {
    /// Give a saved drive another name
    Rename { id: String, name: String },
    /// Delete a saved drive
    Remove { id: String },
}

#[derive(Debug, Subcommand)]
pub enum DevicesCommand {
    /// Wait for a button or an axis and say which it is
    Press,
    /// Give a button something to do, by the names "devices" shows; without an action nothing
    Button {
        button: String,
        action: Option<String>,
        /// Only for this device
        #[arg(long)]
        device: Option<String>,
    },
    /// Forget the settings of a device, or without one those for all others
    Reset { device: Option<String> },
    /// Open a desk on a serial port in the game, or with --off no more
    Desk {
        port: Option<String>,
        #[arg(long)]
        baud: Option<u32>,
        #[arg(long)]
        off: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum TrainCommand {
    /// List the kept trains
    List,
    /// Show a kept train with its figures and faults
    Show { id: String },
    /// Keep the train of a scenery, by its number as in "scenery"
    Copy {
        scenery: String,
        number: usize,
        name: String,
    },
    /// Put a vehicle into a kept train, or begin a new one
    Add {
        /// The name of the train
        train: String,
        /// The id of the vehicle
        vehicle: String,
        /// The skin
        skin: String,
        /// Before which one, from 1; at the end without a number
        #[arg(long)]
        place: Option<usize>,
    },
    /// Take a vehicle out of a kept train, by its number from 1
    Drop { id: String, place: usize },
    /// Turn vehicles of a kept train around, by their numbers from 1
    Turn { id: String, first: usize, last: usize },
    /// Couple a kept train with everything both sides have
    Couple { id: String },
    /// Forget a kept train
    Remove { id: String },
}

#[derive(Debug, Args)]
pub struct ArchiveArgs {
    /// The .zip or .7z file
    pub file: PathBuf,
    /// The folder of the archive which stands for that of the game
    #[arg(long)]
    pub root: Option<String>,
    /// The folder of the game everything goes to, as dynamic/pkp
    #[arg(long)]
    pub place: Option<String>,
    /// The add-on it is a new version of
    #[arg(long)]
    pub id: Option<String>,
}

#[derive(Debug, Subcommand)]
pub enum AddonCommand {
    /// List the add-ons, the topmost last
    List,
    /// Say what an archive would do, and show its scripts
    Inspect(ArchiveArgs),
    /// Install an archive, or a new version of an add-on
    Install {
        #[command(flatten)]
        archive: ArchiveArgs,
        /// Install the scripts, too: the mark "inspect" has given after showing them
        #[arg(long, value_name = "MARK", conflicts_with = "without_scripts")]
        scripts_seen: Option<String>,
        /// Leave the scripts out
        #[arg(long)]
        without_scripts: bool,
    },
    /// Switch an add-on on
    Enable { id: String },
    /// Switch an add-on off
    Disable { id: String },
    /// Set the order, all ids from the bottom to the top
    Order { ids: Vec<String> },
    /// Remove an add-on
    Uninstall { id: String },
    /// Go back to the version before an update
    RollBack {
        id: String,
        /// The number of another version
        #[arg(long)]
        number: Option<u32>,
    },
    /// Delete the versions which aren't in use
    DropOld { id: String },
    /// Check an add-on, or without an id the whole game
    Check { id: Option<String> },
}

/// What a drive begins with, for both games.
#[derive(Debug, Args)]
pub struct Drive {
    /// The scenery, as td.scn
    pub scenery: String,
    /// The train, by its number as in "scenery"
    #[arg(long, value_name = "NUMBER")]
    pub train: Option<usize>,
    /// A kept train in its place, by its id
    #[arg(long, value_name = "ID", requires = "train")]
    pub with: Option<String>,
    /// The vehicle to begin in, by its name in the scenery
    #[arg(long, value_name = "NAME")]
    pub vehicle: Option<String>,
    /// Begin beside the track
    #[arg(long)]
    pub on_foot: bool,
    /// The number all chance follows from
    #[arg(long)]
    pub seed: Option<u64>,
    /// off, low, lowest or without_addons
    #[arg(long, default_value = "off")]
    pub safe_mode: SafeMode,
}

#[derive(Debug, Args)]
pub struct Play {
    #[command(flatten)]
    pub drive: Drive,
    /// The time to begin at, as 14:05
    #[arg(long)]
    pub time: Option<ClockTime>,
    /// The day, as 2026-12-22
    #[arg(long)]
    pub date: Option<Date>,
    /// The weather
    #[arg(long, value_enum)]
    pub weather: Option<Weather>,
    /// Degrees Celsius
    #[arg(long, allow_negative_numbers = true)]
    pub temperature: Option<f64>,
    /// Let others in. The password is taken from RUSZYNA_PASSWORD
    #[arg(long)]
    pub host: bool,
    /// The most players
    #[arg(long, requires = "host")]
    pub players: Option<u32>,
    /// Who can get in
    #[arg(long, value_enum, requires = "host")]
    pub reach: Option<Reach>,
    /// The UDP port
    #[arg(long, requires = "host")]
    pub port: Option<u16>,
    /// Ask before letting somebody in
    #[arg(long, requires = "host")]
    pub ask: bool,
    /// What to be among the others
    #[arg(long, value_enum, requires = "host")]
    pub role: Option<Role>,
    /// Only say what would stand in the way
    #[arg(long, conflicts_with = "dry_run")]
    pub check: bool,
    /// Only write the command line
    #[arg(long)]
    pub dry_run: bool,
}

#[derive(Debug, Subcommand)]
pub enum ClassicCommand {
    /// Say what putting the add-ons into the folder of the original would do
    Plan,
    /// Put the add-ons into the folder of the original
    Apply {
        /// The folder which may be written to. Naming it is the consent
        #[arg(long, value_name = "FOLDER")]
        write_to: PathBuf,
    },
    /// Put the folder of the original back exactly as it was
    Undo,
    /// Start the original
    Play {
        #[command(flatten)]
        drive: Drive,
        /// The program, when there are several
        #[arg(long)]
        with_program: Option<PathBuf>,
        /// The folder which may be written to, needed for a kept train only. Naming it is the consent
        #[arg(long, value_name = "FOLDER")]
        write_to: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
pub enum SettingsCommand {
    /// Find settings
    Find { words: Vec<String> },
    /// Change a setting. "null" leaves it to the quality
    Set { id: String, value: String },
    /// Bring a setting, or all, back to the usual
    Reset { id: Option<String> },
    /// Set all rules of the drive: easy, usual or full
    Realism { preset: String },
    /// Set the quality which suits the computer
    Suggest,
    /// Take over settings and keys of the original
    Import,
}

#[derive(Debug, Subcommand)]
pub enum KeysCommand {
    /// Find actions by words or by a key
    Find { words: Vec<String> },
    /// Give an action another key
    Add {
        action: String,
        chord: String,
        /// Take the key from what has it now
        #[arg(long)]
        take: bool,
    },
    /// Take a key from an action
    Remove { action: String, chord: String },
    /// Give an action the keys of the layout again
    Reset { action: String },
    /// Take all keys of a layout
    Layout { layout: String },
}

#[derive(Debug, Subcommand)]
pub enum ProfileCommand {
    /// Change the name
    Name { name: String },
    /// Change the picture; without a file take it away
    Avatar { file: Option<PathBuf> },
    /// Write the log into a file: a table for .csv, else a page
    Export {
        file: PathBuf,
        /// Put the name of the player into it
        #[arg(long)]
        with_name: bool,
    },
    /// Show a drive with its mark and what happened, by its id
    Drive { id: String },
    /// Write the report of a drive into a file, without anybody's name
    Report {
        id: String,
        #[command(flatten)]
        file: ReportFile,
    },
    /// Say what the mark of a drive is made by
    Rules,
    /// Forget a drive by its id
    Forget {
        #[arg(required_unless_present = "all")]
        id: Option<String>,
        /// Forget all drives
        #[arg(long, conflicts_with = "id")]
        all: bool,
    },
}

/// A file for the report of a drive.
#[derive(Debug, Args)]
pub struct ReportFile {
    /// The file: a table for .csv, else a page
    pub file: PathBuf,
    /// Which table: summary, stops, events or speed
    #[arg(long, value_name = "TABLE")]
    pub table: Option<String>,
    /// Leave lines on the page for names and remarks, to be filled in by hand
    #[arg(long, conflicts_with = "table")]
    pub signature_lines: bool,
}

#[derive(Debug, Subcommand)]
pub enum RecordingsCommand {
    /// Show what the player did in a recording, by the name of its file
    Show { name: String },
    /// Write a report of it into a file
    Report {
        name: String,
        #[command(flatten)]
        file: ReportFile,
    },
    /// Remove the oldest until the rest is within the limits of the settings
    Prune,
    /// Remove a recording
    Remove { name: String },
}

#[derive(Debug, Subcommand)]
pub enum CrashesCommand {
    /// Show the whole report, by its id
    Show { id: String },
    /// Write it into a file, to give to whoever helps
    Save { id: String, file: PathBuf },
    /// Delete a report
    Forget {
        #[arg(required_unless_present = "all")]
        id: Option<String>,
        /// Delete all of them
        #[arg(long, conflicts_with = "id")]
        all: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum ServersCommand {
    /// Add a server by its code or link
    Add { invitation: String, name: Vec<String> },
    /// Take a server from the list
    Remove { invitation: String },
    /// Add the servers of a list, from a file or an address
    Import { from: String },
    /// Write the list into a file
    Export { file: PathBuf },
}

/// Reads a load as `coal:50`.
fn cargo(text: &str) -> Result<Cargo, String> {
    let (kind, count) = text.split_once(':').ok_or("expected KIND:COUNT")?;
    let count = count.parse().map_err(|error| format!("{count}: {error}"))?;
    Ok(Cargo {
        kind: kind.to_owned(),
        count,
    })
}
