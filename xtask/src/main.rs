// SPDX-License-Identifier: MPL-2.0
//! Developer commands: `cargo xtask <command>`. See README.md.
//!
//! There is deliberately no `tests/` directory here: cargo would then rebuild `xtask.exe` for `cargo xtask check`
//! while it runs, and Windows does not let a running program be replaced.

mod addon;
mod check;
mod dist;
mod doctor;
mod licenses;
mod macos;
mod notices;
mod package;
mod version;
mod workspace;

use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use workspace::{Result, Workspace};

#[derive(Parser)]
#[command(name = "cargo xtask", about = "Developer commands of RuSzyna", version)]
struct Cli {
    /// The workspace to work on, instead of the one xtask belongs to.
    #[arg(long, global = true, value_name = "DIR")]
    root: Option<PathBuf>,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Everything a pull request must pass: fmt, licences, clippy, tests.
    Check(check::CheckArgs),
    /// The tests of one crate; the `rsz-` of its name may be left out.
    Test(check::TestArgs),
    /// A release build of the launcher, in launcher/target/release.
    Launcher,
    /// The package for players: a release build of all programs in a folder and a zip, with content, readme, licences and a sha256.
    Dist(dist::Args),
    /// Is everything needed to build here, and how to install what is not.
    Doctor,
    /// Licence headers, and no files of the MaSzyna installation in the repository.
    Licenses,
    /// The version of the program: print it, set it in both workspaces, or look whether it can be released.
    Version(version::Args),
    /// The skeleton of an add-on.
    NewAddon(addon::Args),
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(&cli) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("error: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Whether the command found everything in order; an error is something that kept it from finding out.
fn run(cli: &Cli) -> Result<bool> {
    // the only command that is of use outside of the repository
    if let Command::NewAddon(args) = &cli.command {
        return addon::run(args);
    }
    let workspace = Workspace::find(cli.root.as_deref())?;
    match &cli.command {
        Command::Check(args) => check::check(&workspace, args),
        Command::Test(args) => check::test(&workspace, args),
        Command::Launcher => check::launcher(&workspace),
        Command::Dist(args) => dist::run(&workspace, args),
        Command::Doctor => doctor::run(&workspace),
        Command::Licenses => licenses::run(&workspace),
        Command::Version(args) => version::run(&workspace, args),
        Command::NewAddon(args) => addon::run(args),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::CommandFactory;

    #[test]
    fn command_line_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn filters_of_the_tests_go_after_two_dashes() {
        let cli = Cli::parse_from(["xtask", "test", "text", "--real", "--", "comments", "--nocapture"]);
        let Command::Test(args) = cli.command else {
            panic!("expected the command test");
        };
        assert_eq!(args.package.as_deref(), Some("text"));
        assert!(args.real);
        assert_eq!(args.rest, ["comments", "--nocapture"]);
    }
}
