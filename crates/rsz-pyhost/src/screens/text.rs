// SPDX-License-Identifier: MPL-2.0
//! Why a screen stays dark, for the player and for the log.

/// A language the sentences are present in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Language {
    Polish,
    English,
}

/// What keeps a screen dark.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cause {
    /// The installation of MaSzyna has no Python which can be used.
    Interpreter,
    /// The process of the screens can't be confined, so it isn't started.
    Sandbox,
    /// The process of the screens doesn't start, or was lost too often.
    Host,
    /// The script can't be loaded.
    Script,
    /// The script took too long, more than once.
    Hang,
    /// The process ended while the script was drawing, more than once.
    Crash,
}

impl Cause {
    /// Every one of them.
    pub const ALL: [Self; 6] = [
        Self::Interpreter,
        Self::Sandbox,
        Self::Host,
        Self::Script,
        Self::Hang,
        Self::Crash,
    ];

    /// The key of the translation.
    pub fn key(self) -> &'static str {
        match self {
            Self::Interpreter => "screens.dark.interpreter",
            Self::Sandbox => "screens.dark.sandbox",
            Self::Host => "screens.dark.host",
            Self::Script => "screens.dark.script",
            Self::Hang => "screens.dark.hang",
            Self::Crash => "screens.dark.crash",
        }
    }

    /// The sentence for the player.
    pub fn text(self, language: Language) -> &'static str {
        let (polish, english) = match self {
            Self::Interpreter => (
                "Ekrany są wyłączone: w instalacji MaSzyny nie ma potrzebnego Pythona. Zaktualizuj MaSzynę.",
                "The screens are off: the installation of MaSzyna lacks the Python they need. Update MaSzyna.",
            ),
            Self::Sandbox => (
                "Ekrany są wyłączone: nie udało się odizolować ich skryptów od reszty komputera.",
                "The screens are off: their scripts couldn't be isolated from the rest of the computer.",
            ),
            Self::Host => (
                "Ekrany są wyłączone: program, który je rysuje, nie działa.",
                "The screens are off: the program which draws them doesn't work.",
            ),
            Self::Script => (
                "Ekran jest wyłączony: błąd w jego skrypcie.",
                "The screen is off: a fault in its script.",
            ),
            Self::Hang => (
                "Ekran jest wyłączony: jego skrypt się zawiesza.",
                "The screen is off: its script hangs.",
            ),
            Self::Crash => (
                "Ekran jest wyłączony: jego skrypt przerywa pracę programu rysującego ekrany.",
                "The screen is off: its script brings down the program which draws the screens.",
            ),
        };
        match language {
            Language::Polish => polish,
            Language::English => english,
        }
    }
}

/// Why a screen is dark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Darkness {
    /// The reason, which has a sentence for the player.
    pub cause: Cause,
    /// What exactly happened, for the log: in English, and partly in the words of the system or the script.
    pub detail: String,
}

impl Darkness {
    pub(crate) fn new(cause: Cause, detail: impl ToString) -> Self {
        Self {
            cause,
            detail: detail.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn every_cause_has_its_own_key_and_sentences() {
        let mut seen = HashSet::new();
        for cause in Cause::ALL {
            for text in [
                cause.key(),
                cause.text(Language::Polish),
                cause.text(Language::English),
            ] {
                assert!(!text.is_empty() && seen.insert(text), "{text}");
            }
        }
    }
}
