// SPDX-License-Identifier: MPL-2.0
//! Texts for the player, in the languages of RuSzyna.

use serde::{Deserialize, Serialize};

/// A language the texts are in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Language {
    #[serde(rename = "pl")]
    /// Polski.
    Polish,
    #[serde(rename = "en")]
    /// English.
    English,
}

/// What an action is called and what it does, in one language.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Text {
    /// A few words, for lists and hints.
    pub name: &'static str,
    /// A sentence or two.
    pub description: &'static str,
}

/// A text in every language.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Texts {
    english: Text,
    polish: Text,
}

pub(crate) const fn texts(
    english: &'static str,
    polish: &'static str,
    english_description: &'static str,
    polish_description: &'static str,
) -> Texts {
    Texts {
        english: Text {
            name: english,
            description: english_description,
        },
        polish: Text {
            name: polish,
            description: polish_description,
        },
    }
}

impl Texts {
    pub(crate) fn in_language(self, language: Language) -> Text {
        match language {
            Language::English => self.english,
            Language::Polish => self.polish,
        }
    }
}
