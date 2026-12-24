// SPDX-License-Identifier: MPL-2.0
//! What the server says to the players in the chat, in English and in Polish.

use crate::config::Language;

/// Something to be said to everybody.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Said<'a> {
    /// Somebody is in the world: the name of the server, and theirs.
    Welcome(&'a str, &'a str),
    /// A restart comes in so many seconds.
    RestartIn(u64),
    /// ... and now.
    RestartNow,
    /// Another state is loaded: everybody is sent out, and can come back.
    Reloading,
    /// The server stops.
    Stopping,
}

impl Said<'_> {
    fn english(self) -> String {
        match self {
            Self::Welcome(server, player) => format!("{player}, welcome to {server}."),
            Self::RestartIn(seconds) => format!("The server restarts in {}.", span(seconds, ["min", "s"])),
            Self::RestartNow => "The server restarts now. Come back in a moment.".into(),
            Self::Reloading => "The server loads another state of the scenery. Come back in a moment.".into(),
            Self::Stopping => "The server stops. Thank you for playing.".into(),
        }
    }

    fn polish(self) -> String {
        match self {
            Self::Welcome(server, player) => format!("{player}, witamy na serwerze {server}."),
            Self::RestartIn(seconds) => {
                format!("Serwer uruchomi się ponownie za {}.", span(seconds, ["min", "s"]))
            }
            Self::RestartNow => "Serwer uruchamia się ponownie. Wróć za chwilę.".into(),
            Self::Reloading => "Serwer wczytuje inny stan scenerii. Wróć za chwilę.".into(),
            Self::Stopping => "Serwer kończy pracę. Dziękujemy za grę.".into(),
        }
    }

    /// The text in the language of the server.
    pub fn text(self, language: Language) -> String {
        match language {
            Language::En => self.english(),
            Language::Pl => self.polish(),
            Language::Both => format!("{} / {}", self.english(), self.polish()),
        }
    }
}

/// Whole minutes as minutes, anything else as seconds.
fn span(seconds: u64, [minutes, short]: [&str; 2]) -> String {
    if seconds >= 60 && seconds.is_multiple_of(60) {
        format!("{} {minutes}", seconds / 60)
    } else {
        format!("{seconds} {short}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_said_in_both_languages_and_fits_a_message() {
        let name = "x".repeat(40);
        for said in [
            Said::Welcome(&name, "Player"),
            Said::RestartIn(300),
            Said::RestartNow,
            Said::Reloading,
            Said::Stopping,
        ] {
            let [english, polish] = [Language::En, Language::Pl].map(|language| said.text(language));
            assert_ne!(english, polish);
            let both = said.text(Language::Both);
            assert!(both.contains(&english) && both.contains(&polish));
            let sent: rsz_net::message::ChatText = rsz_net::bounded::Line::tidy(&both);
            assert_eq!(*sent, *both);
        }
        assert!(Said::RestartIn(300).text(Language::En).contains("5 min"));
        assert!(Said::RestartIn(90).text(Language::Pl).contains("90 s"));
    }
}
