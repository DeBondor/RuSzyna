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

    /// The name of the program beside its mark, and nothing else.
    fn wordmark(self) -> Self {
        self.font_family(DISPLAY)
            .font_weight(FontWeight::BOLD)
            .text_size(u(23.0))
            .line_height(u(26.0))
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

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    fn files(folder: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                files(&path, found);
            } else if path.extension().is_some_and(|kind| kind == "rs") {
                found.push(path);
            }
        }
    }

    /// Where a size or a colour is made up on the spot, the pages drift apart one by one. So nobody may but the two places for it.
    #[test]
    fn letters_and_colours_come_from_one_place() {
        let mut all = Vec::new();
        files(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut all);
        assert!(all.len() > 80, "{} files", all.len());
        let own = [
            ".text_size(",
            ".font_family(",
            ".text_xs(",
            ".text_sm(",
            ".text_base(",
            ".text_lg(",
        ];
        let own = own.into_iter().chain([".text_xl(", "rgb(0x", "rgba(0x", "hsla("]);
        let own: Vec<_> = own.collect();
        let mut wrong = Vec::new();
        for path in all {
            if path.ends_with("ui/letters.rs") || path.ends_with("theme.rs") {
                continue;
            }
            let code = std::fs::read_to_string(&path).unwrap();
            let code = code.split("#[cfg(test)]").next().unwrap_or_default();
            for (line, words) in (1..).zip(code.lines()) {
                if own.iter().any(|one| words.contains(one)) {
                    wrong.push(format!("{}:{line}: {}", path.display(), words.trim()));
                }
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}
