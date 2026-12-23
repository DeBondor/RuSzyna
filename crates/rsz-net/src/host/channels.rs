// SPDX-License-Identifier: MPL-2.0
//! The weather and the channels of other crates, on the host's side.

use super::*;
use crate::channel::{ChannelId, Note, Senders, rule};
use crate::weather::{LEAD, WeatherNews, WeatherState, check_command, step_at};
use rsz_weather::{Command, Setup};

impl HostSession {
    // --- the weather -------------------------------------------------------------------------------------------------

    /// The weather of the session from now on: what it's made of, and how it is now (`WeatherKeeper::state()` of the host's own
    /// keeper). Before anybody comes in, or to begin it anew. False if the setup is too large.
    pub fn set_weather(&mut self, setup: Setup, state: WeatherState) -> bool {
        let news = WeatherNews::Setup(Box::new(setup.clone()));
        if let Err(error) = news.check() {
            tracing::error!(%error, "the weather isn't told");
            return false;
        }
        self.weather.start(setup, state);
        for news in self.weather.news(true) {
            self.broadcast(&HostMessage::Weather(news), None);
        }
        true
    }

    /// Whether it's time for `keep_weather()`: after some minutes or many commands.
    pub fn wants_weather(&self) -> bool {
        self.weather.wants_state(step_at(self.world_time()))
    }

    /// The weather as it is now: who joins gets it, and only the commands since. If it isn't given for too long, no more commands
    /// are taken.
    pub fn keep_weather(&mut self, state: WeatherState) {
        self.weather.keep(state);
    }

    /// Changes the weather: everybody is told, with the step it holds from, and `HostEvent::Weather` tells the game of the host the
    /// same. False if there is no weather, or the command is too large.
    pub fn change_weather(&mut self, command: Command) -> bool {
        if let Err(error) = check_command(&command) {
            tracing::error!(%error, "the weather isn't changed");
            return false;
        }
        // in a pause at once
        let step = step_at(self.world_time() + LEAD * self.world.rate());
        let Some(news) = self.weather.add(step, command) else {
            return false;
        };
        self.broadcast(&HostMessage::Weather(news.clone()), None);
        self.events.add(HostEvent::Weather(news));
        true
    }

    pub(super) fn on_ask_weather(&mut self, conn: ConnId, player: PlayerId) {
        if self.within(player, |limits| &mut limits.orders) {
            self.send_weather(conn, false);
        }
    }

    pub(super) fn send_weather(&mut self, conn: ConnId, with_setup: bool) {
        for news in self.weather.news(with_setup) {
            self.send(conn, HostMessage::Weather(news));
        }
    }

    // --- the channels ------------------------------------------------------------------------------------------------

    fn note(&self, channel: ChannelId, data: Vec<u8>) -> Option<HostMessage> {
        if rule(&self.config.channels, channel).is_none() {
            tracing::error!(channel = channel.0, "the session has no such channel");
            return None;
        }
        let bytes = data.len();
        let data = Note::new(data);
        if data.is_none() {
            tracing::error!(channel = channel.0, bytes, "a note is too long");
        }
        Some(HostMessage::Note {
            channel,
            data: data?,
        })
    }

    /// Tells everybody bytes of a channel, surely and in the order of everything else. What is told after `begin_world()` reaches
    /// those who join after the state. False if it's too long, or no channel of this session.
    pub fn tell(&mut self, channel: ChannelId, data: Vec<u8>) -> bool {
        self.note(channel, data)
            .map(|message| self.broadcast(&message, None))
            .is_some()
    }

    /// The same for one player who plays.
    pub fn tell_player(&mut self, player: PlayerId, channel: ChannelId, data: Vec<u8>) -> bool {
        self.is_playing(player)
            && self
                .note(channel, data)
                .map(|message| self.send_to(player, message))
                .is_some()
    }

    /// The newest of something of a channel, as often as one likes: what of it goes to whom is decided here. `key`: which one, a number
    /// of the game. `place`: where it is, so that those far away hear less of it. Who joins gets it without anything more to do.
    /// False if it's too long, or no channel of this session, or there are too many.
    pub fn show(&mut self, channel: ChannelId, key: u32, place: Option<DVec3>, data: Vec<u8>) -> bool {
        let Some(data) = Bytes::new(data).filter(|_| rule(&self.config.channels, channel).is_some()) else {
            tracing::error!(channel = channel.0, key, "something can't be shown");
            return false;
        };
        let place = place.filter(|place| crate::wire::is_place(*place));
        self.board.show_piece(channel, key, place, Some(data), self.now)
    }

    /// Something shown isn't there any more.
    pub fn hide(&mut self, channel: ChannelId, key: u32) {
        self.board.show_piece(channel, key, None, None, self.now);
    }

    pub(super) fn on_note(&mut self, player: PlayerId, channel: ChannelId, data: Note) {
        let allowed = match rule(&self.config.channels, channel).map(|rule| rule.senders) {
            None | Some(Senders::HostOnly) => false,
            Some(Senders::Everybody) => true,
            Some(Senders::With(permission)) => self.may(player, permission),
        };
        if allowed && self.within(player, |limits| &mut limits.notes) {
            self.events.add(HostEvent::Note {
                by: player,
                channel,
                data: data.into_vec(),
            });
        }
    }
}
