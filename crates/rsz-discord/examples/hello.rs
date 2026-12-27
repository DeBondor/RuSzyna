// SPDX-License-Identifier: MPL-2.0
//! Greets the Discord of this computer with the number of an application and says what comes back:
//! `cargo run -p rsz-discord --example hello -- 123456789012345678 [text]`. Only with a text something is shown, for a minute.

use std::time::{Duration, Instant};

use rsz_discord::{Activity, Discord, Event, Line, Options};

fn main() -> std::io::Result<()> {
    let mut words = std::env::args().skip(1);
    let discord = Discord::start(Options {
        application: words.next().unwrap_or_default(),
        ..Options::default()
    })?;
    let text = words.next();
    let long = if text.is_some() { 60 } else { 5 };
    discord.show(text.map(|text| Activity {
        details: Some(Line::plain(text)),
        ..Activity::default()
    }));
    let end = Instant::now() + Duration::from_secs(long);
    while Instant::now() < end {
        for event in discord.events() {
            println!("{event:?}");
            if matches!(event, Event::Refused(_)) {
                return Ok(());
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}
