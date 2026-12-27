// SPDX-License-Identifier: MPL-2.0
//! The letters: eight roles and no other sizes. `docs/DESIGN.md` has the table.

use std::sync::Arc;

use gpui_kit::{FontFeatures, FontWeight, Styled};

use crate::assets::{DISPLAY, SANS};
use crate::theme::u;

/// Figures of the same width, so that times and numbers stand below each other.
fn even_figures() -> FontFeatures {
    static FEATURES: std::sync::LazyLock<Arc<Vec<(String, u32)>>> =
        std::sync::LazyLock::new(|| Arc::new(vec![("tnum".to_owned(), 1)]));
    FontFeatures(FEATURES.clone())
}

/// Sets a role of letters on what holds a text. The colour is a matter of its own.
pub trait Letters: Styled + Sized {
    /// The name of a duty, as on the board at the end of a platform.
    fn board(self) -> Self {
        self.font_family(DISPLAY)
            .font_weight(FontWeight::BOLD)
            .text_size(u(50.0))
            .line_height(u(54.0))
    }

    /// The title of a place or a large section.
    fn title(self) -> Self {
        self.font_family(DISPLAY)
            .font_weight(FontWeight::BOLD)
            .text_size(u(32.0))
            .line_height(u(38.0))
    }

    /// The heading of a group.
    fn heading(self) -> Self {
        self.font_family(SANS)
            .font_weight(FontWeight::SEMIBOLD)
            .text_size(u(20.0))
            .line_height(u(26.0))
    }

    /// One sentence below a board.
    fn lead(self) -> Self {
        self.font_family(SANS)
            .font_weight(FontWeight::MEDIUM)
            .text_size(u(17.0))
            .line_height(u(24.0))
    }

    /// Text to read.
    fn prose(self) -> Self {
        self.font_family(SANS)
            .font_weight(FontWeight::NORMAL)
            .text_size(u(15.0))
            .line_height(u(22.0))
    }

    /// Words on a control or in a row.
    fn control(self) -> Self {
        self.font_family(SANS)
            .font_weight(FontWeight::MEDIUM)
            .text_size(u(15.0))
            .line_height(u(20.0))
    }

    /// Times, numbers, and stations in a table.
    fn data(self) -> Self {
        self.font_family(SANS)
            .font_weight(FontWeight::MEDIUM)
            .font_features(even_figures())
            .text_size(u(15.0))
            .line_height(u(20.0))
    }

    /// Captions and other small words.
    fn note(self) -> Self {
        self.font_family(SANS)
            .font_weight(FontWeight::MEDIUM)
            .text_size(u(13.0))
            .line_height(u(18.0))
    }

    /// The chosen or the most important one among its like.
    fn strong(self) -> Self {
        self.font_weight(FontWeight::SEMIBOLD)
    }
}

impl<T: Styled + Sized> Letters for T {}
