// SPDX-License-Identifier: MPL-2.0
//! The launcher as a command. It asks the same [`Launcher`] the window asks, with the same requests.

mod args;
mod drive;

use std::io::{IsTerminal, Write};
use std::process::ExitCode;

use args::*;
use clap::Parser;
use rsz_launcher_core::addons::{Archive, ScriptChoice};
use rsz_launcher_core::classic::Consent;
use rsz_launcher_core::diagnosis::Repair;
use rsz_launcher_core::launcher::{
    Asker, Cancel, Event, FromLauncher, Launcher, Options, Request, Response, Told, bad_request, serve, show,
    show_event,
};
use rsz_launcher_core::library::VehicleQuery;
use rsz_launcher_core::profile::ExportFormat;
use rsz_launcher_core::sessions::Server;
use rsz_launcher_core::settings::keys::{KeyChange, Place};
use rsz_launcher_core::text::{Failure, Language, Level, Result};

/// The program with what every command needs.
struct Program {
    launcher: Launcher,
    language: Language,
    json: bool,
}

fn write_out(text: &str) {
    // whoever reads it may have gone, as `head` does
    let _ = std::io::stdout().lock().write_all(text.as_bytes());
}

impl Program {
    fn tell(&self, event: Event) {
        if self.json {
            self.line(Told::Event(event));
            return;
        }
        let text = show_event(&event, self.language);
        let mut err = std::io::stderr().lock();
        let _ = match event {
            // one line which is written over, and only where somebody sees it
            Event::Progress { .. } if err.is_terminal() => {
                let short: String = text.chars().take(100).collect();
                write!(err, "\r{short:<100}\r")
            }
            Event::Progress { .. } => Ok(()),
            _ => writeln!(err, "{text}"),
        };
    }

    fn line(&self, what: Told) {
        write_out(&format!(
            "{}\n",
            serde_json::to_string(&FromLauncher { id: 0, what }).unwrap_or_default()
        ));
    }

    fn ask(&self, request: Request) -> Result<Response> {
        self.launcher
            .handle(request, Asker::new(&Cancel::default(), &|event| self.tell(event)))
    }

    /// Writes the outcome, and says whether it is a good one.
    fn finish(&self, outcome: Result<Response>) -> ExitCode {
        let good = match &outcome {
            Ok(Response::Ended(Some(ended))) => !ended.failed,
            Ok(Response::Session { comparison, .. }) => comparison.same,
            Ok(Response::Check(check)) => check.summary.level < Level::Fault,
            Ok(Response::Plan(plan)) => plan.installable,
            Ok(_) => true,
            Err(_) => false,
        };
        match outcome {
            Ok(response) if self.json => self.line(Told::Response(Box::new(response))),
            Err(failure) if self.json => self.line(Told::Failure(failure)),
            Ok(response) => write_out(&show(&response, self.language)),
            Err(failure) => eprintln!("{}", failure.message.text(self.language)),
        }
        if good {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}

/// A word which isn't one of those there are.
fn wrong(error: impl ToString) -> Failure {
    bad_request(&error.to_string())
}

fn archive(args: ArchiveArgs) -> Archive {
    Archive {
        path: args.file,
        root: args.root,
        place: args.place,
        id: args.id,
    }
}

/// The requests which need nothing but themselves. The others are done in `drive`.
fn request(command: Command) -> Result<Request> {
    let place = |walking| if walking { Place::Walking } else { Place::Driving };
    Ok(match command {
        Command::Status => Request::State {},
        Command::Setup { language, experience } => Request::Begin {
            language: word(&language).map_err(wrong)?,
            experience: word(&experience).map_err(wrong)?,
        },
        Command::Find => Request::FindGames {},
        Command::Use { path } => Request::ChooseGame { path },
        Command::Library { reload } => Request::Library { reload },
        Command::Sceneries { search, drivable } => Request::Sceneries {
            search: search.join(" "),
            drivable,
        },
        Command::Scenery { file } => Request::Scenery { file },
        Command::Timetable { name } => Request::Timetable { name },
        Command::Document { path, addon } => Request::Document { path, addon },
        Command::Vehicles {
            search,
            group,
            drivable,
            limit,
            skip,
        } => Request::Vehicles(VehicleQuery {
            search: search.join(" "),
            group,
            drivable,
            limit,
            skip,
            ..VehicleQuery::default()
        }),
        Command::Vehicle { id } => Request::Vehicle { id },
        Command::Picture { path, side } => Request::Picture { path, side },
        Command::Addon(command) => match command {
            AddonCommand::List => Request::Addons {},
            AddonCommand::Inspect(args) => Request::InspectAddon(archive(args)),
            AddonCommand::Install {
                archive: args,
                scripts_seen,
                without_scripts,
            } => Request::InstallAddon {
                archive: archive(args),
                scripts: match scripts_seen {
                    Some(seen) => ScriptChoice::Install { seen },
                    None if without_scripts => ScriptChoice::LeaveOut,
                    None => ScriptChoice::Ask,
                },
            },
            AddonCommand::Enable { id } => Request::EnableAddon { id, enabled: true },
            AddonCommand::Disable { id } => Request::EnableAddon { id, enabled: false },
            AddonCommand::Order { ids } => Request::OrderAddons { ids },
            AddonCommand::Uninstall { id } => Request::UninstallAddon { id },
            AddonCommand::RollBack { id, number } => Request::RollBackAddon { id, number },
            AddonCommand::DropOld { id } => Request::DropOldAddon { id },
            AddonCommand::Check { id } => Request::CheckAddon { id },
        },
        Command::Classic(ClassicCommand::Plan) => Request::ClassicPlan {},
        Command::Classic(ClassicCommand::Apply { write_to }) => Request::ClassicApply {
            consent: Consent { write_to },
        },
        Command::Classic(ClassicCommand::Undo) => Request::ClassicUndo {},
        Command::Settings { command } => match command {
            None => Request::Settings {},
            Some(SettingsCommand::Find { words }) => Request::SearchSettings {
                text: words.join(" "),
            },
            Some(SettingsCommand::Set { id, value }) => Request::ChangeSetting {
                id,
                // a word needn't be in quotes
                value: serde_json::from_str(&value).unwrap_or(serde_json::Value::String(value)),
            },
            Some(SettingsCommand::Reset { id }) => Request::ResetSetting { id },
            Some(SettingsCommand::Realism { preset }) => Request::SetRealism {
                realism: word(&preset).map_err(wrong)?,
            },
            Some(SettingsCommand::Suggest) => Request::SuggestSettings {},
            Some(SettingsCommand::Import) => Request::ImportSettings {},
        },
        Command::Keys { command, walking } => {
            let place = place(walking);
            let change = match command {
                None => {
                    return Ok(Request::Keys {
                        place,
                        search: String::new(),
                    });
                }
                Some(KeysCommand::Find { words }) => {
                    return Ok(Request::Keys {
                        place,
                        search: words.join(" "),
                    });
                }
                Some(KeysCommand::Add { action, chord, take }) => KeyChange::Add { action, chord, take },
                Some(KeysCommand::Remove { action, chord }) => KeyChange::Remove { action, chord },
                Some(KeysCommand::Reset { action }) => KeyChange::Reset { action },
                Some(KeysCommand::Layout { layout }) => KeyChange::Layout { layout },
            };
            Request::ChangeKeys { place, change }
        }
        Command::Profile { command } => match command {
            None => Request::Profile {},
            Some(ProfileCommand::Name { name }) => Request::SetName { name },
            Some(ProfileCommand::Avatar { file }) => Request::SetAvatar { path: file },
            Some(ProfileCommand::Export { file, with_name }) => {
                let is_table = file
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("csv"));
                let format = if is_table {
                    ExportFormat::Csv
                } else {
                    ExportFormat::Html
                };
                Request::ExportDrives {
                    to: file,
                    format,
                    with_name,
                }
            }
            // without an id only when all were asked for
            Some(ProfileCommand::Forget { id, .. }) => Request::RemoveDrive { id },
        },
        Command::Servers { command } => match command {
            None => Request::Servers {},
            Some(ServersCommand::Add { invitation, name }) => Request::AddServer(Server {
                name: name.join(" "),
                invitation,
            }),
            Some(ServersCommand::Remove { invitation }) => Request::RemoveServer { invitation },
            Some(ServersCommand::Import { from }) => Request::ImportServers { from },
            Some(ServersCommand::Export { file }) => Request::ExportServers { to: file },
        },
        Command::Hardware => Request::Hardware {},
        Command::Diagnose => Request::Diagnose {},
        Command::Repair { action, id } => {
            let mut json = serde_json::json!({ "action": action });
            if let Some(id) = id {
                json["id"] = id.into();
            }
            Request::Repair {
                repair: serde_json::from_value::<Repair>(json).map_err(wrong)?,
            }
        }
        Command::Report { file } => Request::Report { to: file },
        Command::Log { classic } => Request::LastLog { classic },
        Command::Request { text } => serde_json::from_str(&text).map_err(wrong)?,
        // done before
        Command::Train(_)
        | Command::Play(_)
        | Command::Join { .. }
        | Command::Classic(_)
        | Command::Serve => Request::State {},
    })
}

fn main() -> ExitCode {
    let mut args: Vec<_> = std::env::args_os().collect();
    // a link opened in a browser comes as the only word. It is only looked at: nobody is brought anywhere by a link
    if args
        .get(1)
        .and_then(|arg| arg.to_str())
        .is_some_and(|arg| arg.to_lowercase().starts_with("ruszyna://"))
    {
        args.splice(1..1, ["join".into(), "--look".into()]);
    }
    let cli = Cli::parse_from(args);
    let wanted = cli.lang.as_deref().and_then(Language::from_code);
    let options = Options {
        home: cli.home,
        game: cli.game,
        program: cli.program,
        ..Options::default()
    };
    let launcher = match Launcher::open(options) {
        Ok(launcher) => launcher,
        Err(failure) => {
            eprintln!("{}", failure.message.text(wanted.unwrap_or_default()));
            return ExitCode::FAILURE;
        }
    };
    let program = Program {
        language: wanted.unwrap_or_else(|| launcher.language()),
        launcher,
        json: cli.json,
    };
    let outcome = match cli.command {
        Command::Serve => {
            return match serve(&program.launcher, std::io::stdin().lock(), std::io::stdout()) {
                Ok(()) => ExitCode::SUCCESS,
                Err(error) => {
                    eprintln!("{error}");
                    ExitCode::FAILURE
                }
            };
        }
        Command::Train(command) => program.train(command),
        Command::Play(play) => program.play(play),
        Command::Join { invitation, look } => program.join(invitation, look),
        Command::Classic(ClassicCommand::Play {
            drive,
            with_program,
            write_to,
        }) => program.classic(drive, with_program, write_to),
        other => request(other).and_then(|request| program.ask(request)),
    };
    program.finish(outcome)
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;

    use super::*;

    #[test]
    fn the_command_line_is_sound() {
        Cli::command().debug_assert();
    }

    #[test]
    fn commands_become_requests() {
        let read = |line: &str| request(Cli::try_parse_from(line.split_whitespace()).unwrap().command);
        assert_eq!(read("ruszyna --json status").unwrap(), Request::State {});
        assert_eq!(
            read("ruszyna --json request {\"do\":\"state\"}").unwrap(),
            Request::State {}
        );
        let install = read("ruszyna addon install a.zip --without-scripts").unwrap();
        assert!(matches!(
            install,
            Request::InstallAddon {
                scripts: ScriptChoice::LeaveOut,
                ..
            }
        ));
        let set = Request::ChangeSetting {
            id: "graphics.quality".to_owned(),
            value: "low".into(),
        };
        assert_eq!(read("ruszyna settings set graphics.quality low").unwrap(), set);
        let repair = Request::Repair {
            repair: Repair::EnableAddon { id: "x".to_owned() },
        };
        assert_eq!(read("ruszyna repair enable_addon x").unwrap(), repair);
        assert!(read("ruszyna repair everything").is_err());
        assert_eq!(
            read("ruszyna profile forget --all").unwrap(),
            Request::RemoveDrive { id: None }
        );
        // all drives go only when that is said
        assert!(Cli::try_parse_from(["ruszyna", "profile", "forget"]).is_err());
        assert!(Cli::try_parse_from(["ruszyna", "classic", "apply"]).is_err());
        assert_eq!(
            read("ruszyna setup --experience first_time").unwrap(),
            Request::Begin {
                language: word("auto").unwrap(),
                experience: word("first_time").unwrap(),
            }
        );
    }
}
