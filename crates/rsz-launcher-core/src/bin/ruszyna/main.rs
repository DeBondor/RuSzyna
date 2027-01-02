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
use rsz_launcher_core::devices::DeviceChange;
use rsz_launcher_core::diagnosis::Repair;
use rsz_launcher_core::launcher::{
    Asker, Cancel, Event, FromLauncher, Launcher, Options, RecordRequest, Request, Response, Told,
    bad_request, serve, show, show_event, show_record,
};
use rsz_launcher_core::library::VehicleQuery;
use rsz_launcher_core::portraits::Wish;
use rsz_launcher_core::profile::{ExportFormat, ReportForm};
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

    /// Puts in the newest version there is on GitHub, or says that it is here already.
    fn newest(&self) -> Result<Response> {
        let found = self.ask(Request::LookForUpdate { again: true })?;
        if matches!(&found, Response::Updates(view) if view.offer.is_none()) {
            return Ok(found);
        }
        self.ask(Request::FetchUpdate {})?;
        self.ask(Request::InstallUpdate {})
    }

    /// Does a request about drives, recordings or crashes, and writes the outcome.
    fn record(&self, request: Result<RecordRequest>) -> ExitCode {
        let cancel = Cancel::default();
        let tell = |event| self.tell(event);
        let done = request.and_then(|request| self.launcher.records(request, Asker::new(&cancel, &tell)));
        match done {
            Ok(response) if self.json => self.line(Told::Record(Box::new(response))),
            Ok(response) => write_out(&show_record(&response, self.language)),
            Err(failure) => return self.finish(Err(failure)),
        }
        ExitCode::SUCCESS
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

/// The requests about what stays of drives and crashes. Gives the command back when it is about something else.
fn record(command: Command) -> std::result::Result<Result<RecordRequest>, Box<Command>> {
    let report = |id, recording, to: ReportFile| {
        let is_table = to
            .file
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("csv"));
        let form = match &to.table {
            Some(table) => word(table).map_err(wrong)?,
            None if is_table => ReportForm::Summary,
            None => ReportForm::Page,
        };
        Ok(RecordRequest::DriveReport {
            id,
            recording,
            to: to.file,
            form,
            signature_lines: to.signature_lines,
        })
    };
    Ok(match command {
        Command::Profile {
            command: Some(ProfileCommand::Drive { id }),
        } => Ok(RecordRequest::Drive { id }),
        Command::Profile {
            command: Some(ProfileCommand::Report { id, file }),
        } => report(Some(id), None, file),
        Command::Profile {
            command: Some(ProfileCommand::Rules),
        } => Ok(RecordRequest::Rules {}),
        Command::Recordings { command } => match command {
            None => Ok(RecordRequest::Recordings {}),
            Some(RecordingsCommand::Show { name }) => Ok(RecordRequest::Recording { name }),
            Some(RecordingsCommand::Report { name, file }) => report(None, Some(name), file),
            Some(RecordingsCommand::Prune) => Ok(RecordRequest::PruneRecordings {}),
            Some(RecordingsCommand::Remove { name }) => Ok(RecordRequest::RemoveRecording { name }),
        },
        Command::Crashes { command } => Ok(match command {
            None => RecordRequest::Crashes {},
            Some(CrashesCommand::Show { id }) => RecordRequest::Crash { id },
            Some(CrashesCommand::Save { id, file }) => RecordRequest::SaveCrash { id, to: file },
            // without an id only when all were asked for
            Some(CrashesCommand::Forget { id, .. }) => RecordRequest::RemoveCrash { id },
        }),
        other => return Err(Box::new(other)),
    })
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
        Command::Duties => Request::Duties {},
        Command::Photos => Request::Photos {},
        Command::Portrait {
            vehicle,
            skin,
            load,
            turned,
            scale,
        } => {
            let (folder, model) = vehicle.rsplit_once(['/', '\\']).unwrap_or(("", &vehicle));
            Request::Portrait(Wish {
                folder: folder.to_owned(),
                model: model.to_owned(),
                skin,
                load,
                turned,
                scale,
            })
        }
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
            // done before
            Some(ProfileCommand::Drive { .. } | ProfileCommand::Report { .. } | ProfileCommand::Rules) => {
                Request::Profile {}
            }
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
        Command::Saves { command } => match command {
            None => Request::Saves {},
            Some(SavesCommand::Rename { id, name }) => Request::RenameSave { id, name },
            Some(SavesCommand::Remove { id }) => Request::RemoveSave { id },
        },
        Command::Devices { command, walking } => {
            let place = place(walking);
            let change = match command {
                None => return Ok(Request::Devices { place }),
                Some(DevicesCommand::Press) => return Ok(Request::WaitForPad {}),
                Some(DevicesCommand::Button {
                    button,
                    action,
                    device,
                }) => DeviceChange::Button {
                    device,
                    button,
                    action,
                    shift: false,
                },
                Some(DevicesCommand::Reset { device }) => DeviceChange::ResetPad { device },
                Some(DevicesCommand::Desk { port, baud, off }) => DeviceChange::Desk {
                    enabled: Some(!off),
                    port,
                    baud,
                },
            };
            Request::ChangeDevice { place, change }
        }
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
        Command::Program { command } => match command {
            None => Request::Program {},
            Some(ProgramCommand::Install { from, to, desktop }) => {
                Request::InstallProgram { from, to, desktop }
            }
            Some(ProgramCommand::Inspect { file }) => Request::InspectUpdate { path: file },
            Some(ProgramCommand::Look) => Request::LookForUpdate { again: true },
            Some(ProgramCommand::Update { file: Some(path) }) => Request::UpdateProgram { path },
            // the last step of it, after those of `newest`
            Some(ProgramCommand::Update { file: None }) => Request::InstallUpdate {},
            Some(ProgramCommand::RollBack) => Request::RollBackProgram {},
            Some(ProgramCommand::Remove { player_files }) => Request::RemoveProgram { player_files },
        },
        Command::Log { classic } => Request::LastLog { classic },
        Command::Request { text } => serde_json::from_str(&text).map_err(wrong)?,
        // done before
        Command::Train(_)
        | Command::Play(_)
        | Command::Continue { .. }
        | Command::Join { .. }
        | Command::Classic(_)
        | Command::Recordings { .. }
        | Command::Crashes { .. }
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
    let command = match record(cli.command) {
        Ok(request) => return program.record(request),
        Err(command) => *command,
    };
    let outcome = match command {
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
        Command::Continue { id, host, dry_run } => program.go_on(id, host, dry_run),
        Command::Join {
            invitation,
            role,
            look,
        } => program.join(invitation, role, look),
        Command::Classic(ClassicCommand::Play {
            drive,
            with_program,
            write_to,
        }) => program.classic(drive, with_program, write_to),
        Command::Program {
            command: Some(ProgramCommand::Update { file: None }),
        } => program.newest(),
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
        let about = |line: &str| record(Cli::try_parse_from(line.split_whitespace()).unwrap().command);
        assert_eq!(
            about("ruszyna recordings").unwrap(),
            Ok(RecordRequest::Recordings {})
        );
        let report = about("ruszyna profile report 12ab a.csv --table stops")
            .unwrap()
            .unwrap();
        assert!(matches!(
            &report,
            RecordRequest::DriveReport { id: Some(id), form: ReportForm::Stops, .. } if id == "12ab"
        ));
        assert!(
            about("ruszyna profile report 12ab a.csv --table all")
                .unwrap()
                .is_err()
        );
        assert!(about("ruszyna profile name x").is_err());
        assert!(Cli::try_parse_from(["ruszyna", "crashes", "forget"]).is_err());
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
