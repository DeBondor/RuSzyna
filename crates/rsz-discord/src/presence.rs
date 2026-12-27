// SPDX-License-Identifier: MPL-2.0
//! The line to Discord as the game and the launcher have it: there while the player wants it, and gone when they don't.

use crate::activity::Activity;
use crate::client::{Discord, Event, Options, User};
use crate::config::Config;

/// A line which follows the wishes of the player.
pub struct Presence {
    config: Config,
    line: Option<Discord>,
    joins: bool,
    /// Discord refused our application, and isn't asked again.
    is_refused: bool,
}

impl Presence {
    /// With what `content/discord.toml` says. Nothing without a number of an application. It is silent until [`Self::allow`].
    pub fn new(config: Config) -> Option<Self> {
        (!config.application.is_empty()).then_some(Self {
            config,
            line: None,
            joins: false,
            is_refused: false,
        })
    }

    /// By the file beside the program.
    pub fn of_program() -> Option<Self> {
        let folder = Config::folder()?;
        let config = Config::load(&folder)
            .inspect_err(|fault| tracing::warn!("Discord isn't told anything: {fault}"))
            .ok()?;
        Self::new(config)
    }

    /// What the file says.
    pub fn config(&self) -> &Config {
        &self.config
    }

    /// The player wants friends to see what they do, and to come to them, or not. Whether the line is another one now, which has to be
    /// told everything.
    pub fn allow(&mut self, shows: bool, joins: bool) -> bool {
        if self.is_refused || shows == self.is_on() && (joins == self.joins || !shows) {
            return false;
        }
        // the old line has to say goodbye before the new one greets
        self.line = None;
        self.joins = joins;
        if shows {
            let options = Options {
                application: self.config.application.clone(),
                joins,
                ..Options::default()
            };
            self.line = Discord::start(options)
                .inspect_err(|error| tracing::warn!("no thread for Discord: {error}"))
                .ok();
        }
        true
    }

    /// Whether anything is told at all.
    pub fn is_on(&self) -> bool {
        self.line.is_some()
    }

    /// Whether friends may come through Discord.
    pub fn joins(&self) -> bool {
        self.joins
    }

    /// Shows this of the player.
    pub fn show(&self, activity: Activity) {
        if let Some(line) = &self.line {
            line.show(Some(activity));
        }
    }

    /// Tells somebody who asked whether they may come.
    pub fn answer(&self, user: &User, admits: bool) {
        if let Some(line) = &self.line {
            line.answer(user, admits);
        }
    }

    /// What came since the last call. Once Discord refused us there is no line any more.
    pub fn events(&mut self) -> Vec<Event> {
        let events: Vec<Event> = self.line.iter().flat_map(Discord::events).collect();
        if events.iter().any(|event| matches!(event, Event::Refused(_))) {
            self.is_refused = true;
            self.line = None;
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_made_and_given_up_as_the_player_wants() {
        assert!(Presence::new(Config::default()).is_none());
        // a number nobody has, so that a Discord on this computer shows nothing
        let config = Config {
            application: "100000000000000001".into(),
            ..Config::default()
        };
        let mut presence = Presence::new(config).expect("it has a number");
        assert!(!presence.is_on());
        assert!(!presence.allow(false, true));
        assert!(presence.allow(true, true));
        assert!(presence.is_on() && presence.joins());
        // the same once more is nothing new
        assert!(!presence.allow(true, true));
        assert!(presence.allow(true, false));
        assert!(presence.is_on() && !presence.joins());
        assert!(presence.allow(false, false));
        assert!(!presence.is_on());
        presence.is_refused = true;
        assert!(!presence.allow(true, true));
        assert!(!presence.is_on());
    }
}
