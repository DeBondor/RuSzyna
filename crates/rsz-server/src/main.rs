// SPDX-License-Identifier: MPL-2.0
//! The program `rsz-server`.

use std::process::ExitCode;

use clap::Parser;
use rsz_server::config::{Cli, ServerConfig, write_default_toml};
use rsz_server::log::init_logging;
use rsz_server::server::{RunningServer, StartOptions, StopReason};

fn main() -> ExitCode {
    let cli = Cli::parse();
    if cli.write_config {
        if cli.config.exists() {
            eprintln!("{} is there already and stays as it is", cli.config.display());
            return ExitCode::FAILURE;
        }
        return match write_default_toml(&cli.config) {
            Ok(()) => {
                println!("wrote {}", cli.config.display());
                ExitCode::SUCCESS
            }
            Err(error) => fail(&error),
        };
    }

    let read = ServerConfig::load_or_create(&cli.config).and_then(|(mut config, created)| {
        config.apply_cli(&cli)?;
        config.validate()?;
        Ok((config, created))
    });
    let (config, created) = match read {
        Ok(read) => read,
        Err(error) => return fail(&error),
    };
    if let Err(error) = init_logging(&config.logging) {
        return fail(&format!("the log can't be written: {error}"));
    }
    if created {
        tracing::info!(path = %cli.config.display(), "first start: the configuration was made");
    }

    let options = StartOptions {
        load_save: cli.load,
        console: !cli.no_console,
        content: None,
    };
    let server = match RunningServer::start(config, options) {
        Ok(server) => server,
        Err(error) => {
            tracing::error!(%error, "the server doesn't start");
            return ExitCode::FAILURE;
        }
    };
    server.install_signal_handlers();
    if let Some(code) = server.code {
        println!("Session code: {code}");
    }
    println!("Direct link:  {}", server.invitation.link());
    if let Some(address) = server.control_addr {
        println!("Control port: {address}");
    }

    let summary = server.wait();
    match summary.reason {
        Some(reason) if reason != StopReason::Failed => {
            tracing::info!(
                ?reason,
                frames = summary.frames,
                mean_ms = summary.steps.mean_ms,
                longest_ms = summary.steps.max_ms,
                autosaves = summary.autosaves,
                "the server has stopped"
            );
            ExitCode::SUCCESS
        }
        _ => {
            tracing::error!("the server broke down; the next start goes on from the newest save");
            ExitCode::FAILURE
        }
    }
}

fn fail(error: &dyn std::fmt::Display) -> ExitCode {
    eprintln!("{error}");
    ExitCode::FAILURE
}
