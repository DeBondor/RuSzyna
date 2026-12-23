// SPDX-License-Identifier: MPL-2.0
//! The launcher for another program, which writes requests and reads answers as lines of JSON.

use std::collections::HashMap;
use std::io::{self, BufRead, Read, Write};
use std::sync::Mutex;

use super::{Asked, Asker, Cancel, Event, FromLauncher, Launcher, ToLauncher, Told, lock};
use crate::text::say;

/// The longest line read: a train of the largest size with room to spare.
const LONGEST: u64 = 16 << 20;
/// The most requests at a time.
const MOST: usize = 64;

/// The failure of a request which makes no sense, with the reason in English.
pub fn bad_request(reason: &str) -> crate::text::Failure {
    say!("error.bad_request", reason = reason).into()
}

/// Only the number of a request, for one which can't be read otherwise.
#[derive(serde::Deserialize)]
struct Number {
    #[serde(default)]
    id: u64,
}

/// Reads requests until there are no more, does them side by side, and writes what comes of them. What still goes on at the
/// end is stopped; a game which was started runs on.
pub fn serve(launcher: &Launcher, mut input: impl BufRead, output: impl Write + Send) -> io::Result<()> {
    let output = Mutex::new(output);
    let failed: Mutex<Option<io::Error>> = Mutex::new(None);
    let running: Mutex<HashMap<u64, Cancel>> = Mutex::default();
    let say_to = |id: u64, what: Told| {
        let line = serde_json::to_string(&FromLauncher { id, what }).unwrap_or_default();
        let mut output = lock(&output);
        if let Err(error) = writeln!(output, "{line}").and_then(|()| output.flush()) {
            lock(&failed).get_or_insert(error);
        }
    };
    let refuse = |id: u64, message| say_to(id, Told::Failure(crate::text::Failure { message }));
    std::thread::scope(|threads| {
        let mut line = Vec::new();
        let read = loop {
            line.clear();
            match (&mut input).take(LONGEST).read_until(b'\n', &mut line) {
                Ok(0) => break Ok(()),
                Ok(_) => {}
                Err(error) => break Err(error),
            }
            if lock(&failed).is_some() {
                break Ok(());
            }
            if line.len() as u64 >= LONGEST {
                refuse(0, say!("error.bad_request", reason = "a line over 16 MiB"));
                break Ok(());
            }
            if line.trim_ascii().is_empty() {
                continue;
            }
            let ToLauncher { id, what } = match serde_json::from_slice(&line) {
                Ok(asked) => asked,
                Err(error) => {
                    let id = serde_json::from_slice::<Number>(&line).map_or(0, |number| number.id);
                    refuse(id, say!("error.bad_request", reason = error.to_string()));
                    continue;
                }
            };
            let asked = match what {
                Asked::Request(_) | Asked::Record(_) => what,
                Asked::Cancel(_) => {
                    if let Some(cancel) = lock(&running).get(&id) {
                        cancel.cancel();
                    }
                    continue;
                }
            };
            let cancel = Cancel::default();
            {
                let mut running = lock(&running);
                if running.len() >= MOST || running.contains_key(&id) {
                    drop(running);
                    refuse(
                        id,
                        say!(
                            "error.bad_request",
                            reason = "too many requests at once, or a number twice"
                        ),
                    );
                    continue;
                }
                running.insert(id, cancel.clone());
            }
            let (running, say_to) = (&running, &say_to);
            threads.spawn(move || {
                let tell = |event: Event| say_to(id, Told::Event(event));
                let asker = Asker::new(&cancel, &tell);
                let done = match asked {
                    Asked::Request(request) => {
                        (launcher.handle(*request, asker)).map(|done| Told::Response(Box::new(done)))
                    }
                    Asked::Record(request) => {
                        (launcher.records(*request, asker)).map(|done| Told::Record(Box::new(done)))
                    }
                    // it was done before
                    Asked::Cancel(_) => return,
                };
                lock(running).remove(&id);
                say_to(id, done.unwrap_or_else(Told::Failure));
            });
        };
        lock(&running).values().for_each(Cancel::cancel);
        read
    })?;
    match lock(&failed).take() {
        Some(error) => Err(error),
        None => Ok(()),
    }
}
