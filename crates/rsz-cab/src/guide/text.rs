// SPDX-License-Identifier: MPL-2.0
//! A text in every language of RuSzyna.

use rsz_input::{Language, Text};

/// A name and a sentence, in English and in Polish.
#[derive(Clone, Copy, Debug)]
pub(super) struct Texts {
    english: Text,
    polish: Text,
}

/// The name in English and in Polish, then the sentence in English and in Polish.
pub(super) const fn texts(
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
    pub fn in_language(self, language: Language) -> Text {
        match language {
            Language::English => self.english,
            Language::Polish => self.polish,
        }
    }
}

/// One of two texts, by the language.
pub(super) fn pick<'t>(language: Language, english: &'t str, polish: &'t str) -> &'t str {
    match language {
        Language::English => english,
        Language::Polish => polish,
    }
}
