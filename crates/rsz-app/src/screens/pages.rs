// SPDX-License-Identifier: MPL-2.0
//! Pages of the settings which other parts of the game give: lists of entries, as `rsz-launcher-core` has them for its own. Whoever
//! has one implements [`Page`] and gives it to [`Game::add_page`](crate::game::Game::add_page); the screen, the search and the
//! keyboard need to know nothing more.

use rsz_launcher_core::settings::Section;
use serde_json::Value as Json;

/// A page of the settings.
pub trait Page: Send {
    /// Its name and its entries with the values they have now. The ids begin with that of the section and a full stop, and are used
    /// by nobody else.
    fn section(&self) -> Section;

    /// Another value for an entry. False if there is no such entry here.
    fn set(&mut self, id: &str, value: &Json) -> bool;

    /// Everything as it was at first.
    fn reset(&mut self);
}
