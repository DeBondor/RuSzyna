// SPDX-License-Identifier: MPL-2.0
//! The program itself: its files, a crash, and a stop as it should be.

use std::io::{BufRead, BufReader, Write};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use rsz_net::code::Invitation;
use rsz_server::control::ControlClient;

use crate::common::{TOKEN, testowo, until};

/// A server in a process of its own. Dropping it kills it.
pub struct Program {
    pub child: Child,
    pub control: SocketAddr,
    pub invitation: Invitation,
    runtime: tokio::runtime::Runtime,
}

impl Program {
    /// Starts the server with all it keeps under `root`, on 127.0.0.1 only.
    pub fn start(root: &Path, content: &Path, scenery: &str, extra: &[&str]) -> Self {
        // another build of it, to be measured
        let program = std::env::var_os("RSZ_SERVER_PROGRAM");
        let mut command = Command::new(program.unwrap_or_else(|| env!("CARGO_BIN_EXE_rsz-server").into()));
        command
            .current_dir(root)
            .env_remove("RUST_LOG")
            .args([
                "--config",
                "conf/server.toml",
                "--reach",
                "localhost",
                "--control-port",
                "0",
            ])
            .args([
                "--control-token",
                TOKEN,
                "--seed",
                "11",
                "--scenery",
                scenery,
                "--content",
            ])
            .arg(content)
            .args(extra)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = command.spawn().expect("the server starts");
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let mut told = |key: &str| loop {
            let line = lines.next().unwrap_or_else(|| panic!("it ended before `{key}`"));
            if let Some(rest) = line.unwrap().strip_prefix(key) {
                return rest.trim().to_owned();
            }
        };
        let invitation = Invitation::parse(&told("Direct link:")).expect("a link");
        let control = told("Control port:").parse().expect("an address");
        std::thread::spawn(move || lines.for_each(drop));
        Self {
            child,
            control,
            invitation,
            runtime: tokio::runtime::Runtime::new().unwrap(),
        }
    }

    /// Gives a command through the control port.
    pub fn order(&self, line: &str) -> String {
        let reply = self.runtime.block_on(async {
            let mut control = ControlClient::connect(self.control, TOKEN).await?;
            control.send(line).await
        });
        let reply = reply.unwrap_or_else(|error| panic!("{line}: {error}"));
        assert!(reply.ok, "{line}: {}", reply.text);
        reply.text
    }

    /// Types a line on the console.
    pub fn type_in(&mut self, line: &str) {
        let input = self.child.stdin.as_mut().unwrap();
        writeln!(input, "{line}").unwrap();
    }

    /// Waits for the end, and tells how it ended.
    pub fn end(&mut self) -> Option<i32> {
        let mut code = None;
        until(30, "the server ends", || {
            code = self.child.try_wait().unwrap();
            code.is_some()
        });
        code.and_then(|code| code.code())
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn log(root: &Path) -> String {
    std::fs::read_to_string(root.join("data/logs/server.log")).unwrap()
}

fn is_unclean(root: &Path) -> bool {
    root.join("data/saves/.running").exists()
}

#[test]
fn it_goes_on_after_it_was_killed() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let every_second = ["--autosave-interval", "1"];
    let mut server = Program::start(root, &testowo(), "testowo_spacer.scn", &every_second);
    let config = std::fs::read_to_string(root.join("conf/server.toml")).unwrap();
    assert!(
        config.contains("# "),
        "the first start makes a file with comments"
    );
    server.order("time 03:21");
    // it holds a moment later, for everybody from the same step on
    std::thread::sleep(Duration::from_secs(1));
    server.order("save by_hand");
    std::thread::sleep(Duration::from_secs(3));
    let _ = server.child.kill();
    server.end();
    assert!(is_unclean(root));

    let mut again = Program::start(root, &testowo(), "testowo_spacer.scn", &every_second);
    let status = again.order("status");
    assert!(status.contains("restored after a crash: true"), "{status}");
    assert!(
        again.order("time").contains("time 03:21"),
        "the clock which was set is still so"
    );
    again.type_in("stop");
    assert_eq!(again.end(), Some(0));
    assert!(!is_unclean(root));
    let log = log(root);
    assert!(
        log.contains("the server broke down before") && log.contains("the server has stopped"),
        "{log}"
    );
    assert!(!log.contains("127.0.0.1"), "no addresses: {log}");

    // --load takes a save by hand, and a wrong name in the file is told before anything else is done
    let by_hand = root.join("data/saves/by_hand.rszsave");
    let options = ["--load", by_hand.to_str().unwrap()];
    let third = Program::start(root, &testowo(), "testowo_spacer.scn", &options);
    assert!(third.order("status").contains("restored after a crash: false"));
    assert!(third.order("time").contains("time 03:21"));
    drop(third);
    std::fs::write(root.join("conf/server.toml"), "[session]\nmax_player = 2\n").unwrap();
    let wrong = Command::new(env!("CARGO_BIN_EXE_rsz-server"))
        .args(["--no-console", "--config"])
        .arg(root.join("conf/server.toml"))
        .current_dir(root)
        .output()
        .unwrap();
    assert!(!wrong.status.success());
    assert!(String::from_utf8_lossy(&wrong.stderr).contains("max_player"));
}

/// Each scenery for some seconds, one after another, in processes of their own.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn sceneries_of_the_installation() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    for scenery in ["td.scn", "zwierzyniec_sm42.scn", "l053_poranek.scn"] {
        if !game.join("scenery").join(scenery).is_file() {
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let begun = Instant::now();
        let every = ["--autosave-interval", "3"];
        let mut server = Program::start(dir.path(), &game, scenery, &every);
        let read = begun.elapsed().as_secs_f64();
        std::thread::sleep(Duration::from_secs(12));
        println!(
            "== {scenery}, ready after {read:.1} s\n{}",
            server.order("status")
        );
        let ends = Instant::now();
        server.type_in("stop");
        assert_eq!(server.end(), Some(0));
        println!("stopped in {:.1} s", ends.elapsed().as_secs_f64());
    }
}
