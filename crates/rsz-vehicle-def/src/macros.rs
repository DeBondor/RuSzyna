// SPDX-License-Identifier: MPL-2.0
//! Macros which keep the many small types of this crate next to their defaults and their names in the files.

/// A struct of plain data with the default of each field written beside it; a field without one takes that of its type.
macro_rules! data {
    ($( $(#[$meta:meta])* pub struct $name:ident {
        $( $(#[$fmeta:meta])* pub $field:ident : $type:ty $(= $default:expr)?, )*
    } )*) => { $(
        $(#[$meta])*
        #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
        pub struct $name {
            $( $(#[$fmeta])* pub $field : $type, )*
        }
        impl Default for $name {
            fn default() -> Self {
                Self { $( $field: $crate::macros::or_default!($($default)?), )* }
            }
        }
    )* };
}

macro_rules! or_default {
    () => {
        Default::default()
    };
    ($value:expr) => {
        $value
    };
}

/// An enum with the words of the files each value stands for. The first value is the default.
macro_rules! words {
    ($( $(#[$meta:meta])* pub enum $name:ident {
        $(#[$first_meta:meta])* $first:ident $($first_word:literal)*,
        $( $(#[$vmeta:meta])* $value:ident $($word:literal)*, )*
    } )*) => { $(
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        pub enum $name {
            $(#[$first_meta])* #[default] $first,
            $( $(#[$vmeta])* $value, )*
        }
        impl $crate::macros::Words for $name {
            const WORDS: &'static [(&'static str, Self)] = &[
                $( ($first_word, Self::$first), )*
                $( $( ($word, Self::$value), )* )*
            ];
        }
    )* };
}

pub(crate) use {data, or_default, words};

/// The words of the files which stand for a value.
pub(crate) trait Words: Copy + 'static {
    /// Each word with its value.
    const WORDS: &'static [(&'static str, Self)];

    /// The value the word stands for, its case kept.
    fn from_word(word: &str) -> Option<Self> {
        Self::WORDS
            .iter()
            .find(|(name, _)| *name == word)
            .map(|(_, value)| *value)
    }
}
