// SPDX-License-Identifier: MPL-2.0
//! The content checker for the command line.

#[cfg(feature = "trial")]
mod trial_cli;

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use clap::{Parser, Subcommand, ValueEnum};
use rsz_addon::{Cancel, Language};
use rsz_check::{Options, Package, PackageError, Progress, Stage, Terrain, TextOptions, Watch, check};
use rsz_text::Severity;
use rsz_vfs::{Layer, LayerSource, Vfs};

/// How often the progress is shown.
const SHOWN_EVERY: Duration = Duration::from_millis(200);

/// Checks a MaSzyna installation or an add-on: which files are missing or broken, where, and how to repair it.
///
/// Ends with 0 if there are no errors, 1 if there are some, 2 if nothing could be checked. Nothing is changed.
#[derive(Parser)]
#[command(name = "rsz-check", version, args_conflicts_with_subcommands = true)]
struct Arguments {
    #[command(subcommand)]
    command: Option<Command>,
    /// The folder of the MaSzyna installation.
    #[arg(long, value_name = "FOLDER", env = "RSZ_MASZYNA_DIR")]
    game: Option<PathBuf>,
    /// An add-on: its .zip or .7z as it is sent out, or a folder with dynamic, scenery and so on in it. Several may be given,
    /// the last is on top. Only the add-ons are told of then, unless --everything is given.
    #[arg(long, value_name = "ARCHIVE|FOLDER")]
    addon: Vec<PathBuf>,
    /// The folder in which archives are unpacked for the time of the check; that of the system for temporary files if it isn't
    /// given.
    #[arg(long, value_name = "FOLDER")]
    temporary: Option<PathBuf>,
    /// Checks also the installation when add-ons are given.
    #[arg(long)]
    everything: bool,
    /// Only these kinds of files.
    #[arg(long, value_enum, value_delimiter = ',', value_name = "KINDS")]
    only: Vec<Files>,
    /// Only this scenery, with its tracks, by the name of its file. May be given more than once.
    #[arg(long, value_name = "NAME")]
    scenery: Vec<String>,
    /// How much of the terrain of the sceneries is read.
    #[arg(long, value_enum, default_value = "none")]
    terrain: Shapes,
    /// Reads the textures whole, not only their headers. It takes long for a whole installation.
    #[arg(long)]
    pixels: bool,
    /// A part of the work, as 2/4, for several programs side by side.
    #[arg(long, value_name = "I/N", value_parser = part)]
    part: Option<(usize, usize)>,
    /// How many threads to use; 0 lets the program choose.
    #[arg(long, default_value_t = 0)]
    threads: usize,
    /// The least which is told of.
    #[arg(long, value_enum, default_value = "warning")]
    severity: Least,
    /// The form of the report.
    #[arg(long, value_enum, default_value = "text")]
    format: Format,
    /// The language of the report.
    #[arg(long, value_enum, default_value = "pl")]
    lang: Tongue,
    /// The most groups of faults in the text.
    #[arg(long, default_value_t = 100)]
    groups: usize,
    /// The most places told of in each group in the text.
    #[arg(long, default_value_t = 3)]
    places: usize,
    /// Writes the report into this file.
    #[arg(long, value_name = "FILE")]
    output: Option<PathBuf>,
    /// Doesn't show how far the check is.
    #[arg(long)]
    quiet: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Runs a scenery or the case files of the original without a window, and says how it went.
    #[cfg(feature = "trial")]
    Test(Box<trial_cli::TestArgs>),
}

#[derive(Clone, Copy, ValueEnum)]
enum Files {
    Vehicles,
    Models,
    Sceneries,
    /// The shape of the tracks of the sceneries: limits of curves, cant, joints
    Tracks,
    Materials,
    Textures,
}

#[derive(Clone, Copy, ValueEnum)]
enum Shapes {
    /// Nothing of it.
    None,
    /// The beginning of that of each scenery.
    Sample,
    /// All of it.
    All,
}

#[derive(Clone, Copy, ValueEnum)]
enum Least {
    Error,
    Warning,
    Note,
}

#[derive(Clone, Copy, ValueEnum)]
enum Format {
    Text,
    Json,
}

#[derive(Clone, Copy, ValueEnum)]
enum Tongue {
    Pl,
    En,
}

fn part(text: &str) -> Result<(usize, usize), String> {
    let numbers = text.split_once('/').and_then(|(part, parts)| {
        let (part, parts) = (part.parse().ok()?, parts.parse().ok()?);
        (part >= 1 && part <= parts).then_some((part, parts))
    });
    numbers.ok_or_else(|| "expected a part and the number of parts, as 2/4".to_owned())
}

impl Arguments {
    fn language(&self) -> Language {
        match self.lang {
            Tongue::Pl => Language::Polish,
            Tongue::En => Language::English,
        }
    }
}

/// What is checked.
struct Content {
    vfs: Vfs,
    /// The layer which is asked about alone.
    asked: Option<String>,
    /// The add-ons which were in archives, with the ids of their layers. They are deleted with this.
    packages: Vec<(String, Package)>,
}

/// Unpacks an archive.
fn unpack(archive: &Path, game: Option<&Vfs>, arguments: &Arguments) -> Result<Package, PackageError> {
    let place = arguments.temporary.clone().unwrap_or_else(std::env::temp_dir);
    Package::open(archive, game, &place, &Cancel::default())
}

/// Puts the layers together.
fn mount(arguments: &Arguments) -> Result<Content, Box<dyn std::error::Error>> {
    let mut layers = Vec::new();
    let mut packages = Vec::new();
    if let Some(game) = &arguments.game {
        layers.push(Arc::new(Layer::scan(LayerSource::installation(game))?));
    }
    let game = match &*layers {
        [] => None,
        game => Some(Vfs::new(game.to_vec())?),
    };
    for (number, path) in arguments.addon.iter().enumerate() {
        let package = match path.is_file() {
            true => {
                let package = unpack(path, game.as_ref(), arguments);
                Some(package.map_err(|error| error.text(arguments.language()))?)
            }
            false => None,
        };
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
        let mut id = match &package {
            Some(package) => package.id().to_owned(),
            None => name.unwrap_or_else(|| "addon".to_owned()),
        };
        let folder = package.as_ref().map_or(&**path, Package::folder);
        if layers.iter().any(|layer: &Arc<Layer>| layer.id() == id) {
            id = format!("{id}-{}", number + 1);
        }
        layers.push(Arc::new(Layer::scan(LayerSource::addon(&*id, folder))?));
        packages.extend(package.map(|package| (id, package)));
    }
    if layers.is_empty() {
        return Err("there is nothing to check: give --game or --addon".into());
    }
    // with several add-ons the report keeps them apart, and only the top one can be asked for alone
    let asked = match (&*arguments.addon, arguments.everything) {
        ([_], false) => layers.last().map(|layer| layer.id().to_owned()),
        _ => None,
    };
    Ok(Content {
        vfs: Vfs::new(layers)?,
        asked,
        packages,
    })
}

fn run(arguments: &Arguments) -> Result<bool, Box<dyn std::error::Error>> {
    let Content {
        vfs,
        asked: layer,
        packages,
    } = mount(arguments)?;
    let mut stages: Vec<Stage> = arguments
        .only
        .iter()
        .map(|files| match files {
            Files::Vehicles => Stage::Vehicles,
            Files::Models => Stage::Models,
            Files::Sceneries => Stage::Sceneries,
            Files::Tracks => Stage::Tracks,
            Files::Materials => Stage::Materials,
            Files::Textures => Stage::Textures,
        })
        .collect();
    if stages.is_empty() {
        stages = match arguments.scenery.is_empty() {
            true => Stage::ALL.to_vec(),
            false => vec![Stage::Sceneries, Stage::Tracks],
        };
    }
    let options = Options {
        stages,
        // an add-on is small enough to be read whole
        pixels: arguments.pixels || layer.is_some(),
        layer,
        sceneries: arguments.scenery.clone(),
        terrain: match arguments.terrain {
            Shapes::None => Terrain::Skip,
            Shapes::Sample => Terrain::Sample,
            Shapes::All => Terrain::All,
        },
        part: arguments.part.unwrap_or((1, 1)),
        threads: arguments.threads,
    };
    let shown = Mutex::new(Instant::now());
    let show = |now: &Progress<'_>| {
        // another thread is showing it already
        let Ok(mut shown) = shown.try_lock() else { return };
        if now.done == now.total || shown.elapsed() >= SHOWN_EVERY {
            *shown = Instant::now();
            let line = format!("{} {}/{} {}", now.stage.key(), now.done, now.total, now.item);
            let line: String = line.chars().take(100).collect();
            let _ = write!(std::io::stderr(), "\r{line:<100}");
        }
    };
    let is_shown = !arguments.quiet && std::io::stderr().is_terminal();
    let watch = Watch {
        progress: is_shown.then_some(&show as &(dyn Fn(&Progress<'_>) + Sync)),
        ..Watch::default()
    };
    let mut report = check(&vfs, &options, &watch)?;
    if is_shown {
        let _ = write!(std::io::stderr(), "\r{:<100}\r", "");
    }
    for (id, package) in &packages {
        report.faults.extend(package.faults(id));
    }
    if arguments.addon.len() > 1 && !arguments.everything {
        report.faults.retain(|fault| {
            let mut layers = report.layers.iter();
            layers.any(|layer| layer.is_addon && layer.id == fault.layer)
        });
    }
    let has_errors = report.has_errors();
    report.retain(match arguments.severity {
        Least::Error => Severity::Error,
        Least::Warning => Severity::Warning,
        Least::Note => Severity::Info,
    });
    let language = arguments.language();
    let text = match arguments.format {
        Format::Json => report.to_json(language)? + "\n",
        Format::Text => report.to_text(&TextOptions {
            language,
            groups: arguments.groups,
            places: arguments.places,
        }),
    };
    match &arguments.output {
        Some(file) => {
            if let Some(game) = &arguments.game
                && is_inside(file, game)
            {
                return Err("the report can't be written into the installation".into());
            }
            std::fs::write(file, text)?;
        }
        None => match std::io::stdout().write_all(text.as_bytes()) {
            // who reads it has had enough, as `| head`
            Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => {}
            other => other?,
        },
    }
    Ok(has_errors)
}

/// The file would be in the folder.
fn is_inside(file: &Path, folder: &Path) -> bool {
    let parent = match file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    match (parent.canonicalize(), folder.canonicalize()) {
        (Ok(parent), Ok(folder)) => parent.starts_with(folder),
        _ => false,
    }
}

fn main() -> ExitCode {
    let arguments = Arguments::parse();
    #[cfg(feature = "trial")]
    if let Some(Command::Test(test)) = &arguments.command {
        return trial_cli::run(test);
    }
    match run(&arguments) {
        Ok(false) => ExitCode::SUCCESS,
        Ok(true) => ExitCode::from(1),
        Err(error) => {
            let _ = writeln!(std::io::stderr(), "rsz-check: {error}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn arguments_make_sense() {
        Arguments::command().debug_assert();
        assert_eq!(part("2/4"), Ok((2, 4)));
        for wrong in ["", "0/1", "3/2", "a/b", "1"] {
            assert!(part(wrong).is_err());
        }
    }

    #[test]
    fn a_report_does_not_go_into_the_installation() {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("game")).unwrap();
        let game = folder.path().join("game");
        assert!(is_inside(&game.join("report.txt"), &game));
        assert!(!is_inside(&folder.path().join("report.txt"), &game));
    }
}
