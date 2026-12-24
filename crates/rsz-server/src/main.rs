// SPDX-License-Identifier: MPL-2.0
//! Command-line entry point for the RuSzyna dedicated server.

use std::process::ExitCode;

use clap::Parser;
use rsz_server::config::{Cli, ServerConfig, write_default_toml};
use rsz_server::log::init_logging;
use rsz_server::server::{RunningServer, StartOptions};

fn main() -> ExitCode {
    let cli = Cli::parse();

    if cli.write_config {
        return match write_default_toml(&cli.config) {
            Ok(()) => {
                println!("Wrote default configuration to {}", cli.config.display());
                ExitCode::SUCCESS
            }
            Err(error) => {
                eprintln!("Failed to write configuration: {error}");
                ExitCode::FAILURE
            }
        };
    }

    let (mut config, created) = match ServerConfig::load_or_create(&cli.config) {
        Ok(result) => result,
        Err(error) => {
            eprintln!("Configuration error: {error}");
            return ExitCode::FAILURE;
        }
    };
    config.apply_cli(&cli);

    if let Err(error) = config.validate() {
        eprintln!("Configuration validation failed: {error}");
        return ExitCode::FAILURE;
    }

    let log_writer = match init_logging(&config.logging) {
        Ok(writer) => writer,
        Err(error) => {
            eprintln!("Failed to initialise logging: {error}");
            return ExitCode::FAILURE;
        }
    };

    if created {
        tracing::info!(
            path = %cli.config.display(),
            "first start: wrote commented default configuration"
        );
    }

    let options = StartOptions {
        load_save: cli.load,
        console: !cli.no_console,
        content: None,
    };

    let server = match RunningServer::start(config, options) {
        Ok(server) => server,
        Err(error) => {
            tracing::error!(%error, "server failed to start");
            if let Some(writer) = log_writer {
                let _ = writer.flush();
            }
            return ExitCode::FAILURE;
        }
    };

    if let Some(code) = server.code {
        println!("Session code: {code}");
    }
    println!("Direct link:  {}", server.invitation.link());
    if let Some(addr) = server.control_addr {
        println!("Control port: {addr} (127.0.0.1 only)");
    }

    server.install_signal_handlers();
    let summary = server.wait();
    tracing::info!(
        reason = ?summary.reason,
        frames = summary.frames,
        mean_step_ms = summary.steps.mean_ms,
        max_step_ms = summary.steps.max_ms,
        autosaves = summary.autosaves,
        "server stopped cleanly"
    );
    if let Some(writer) = log_writer {
        let _ = writer.flush();
    }
    ExitCode::SUCCESS
}
