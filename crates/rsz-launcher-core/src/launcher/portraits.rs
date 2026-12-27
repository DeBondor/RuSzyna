// SPDX-License-Identifier: MPL-2.0
//! Side views of vehicles for the window: the kept one, or a new one by the program of the game.

use super::{Asker, Launcher, Response};
use crate::portraits::{Program, Wish, kept};
use crate::text::{Result, say};

impl Launcher {
    /// The picture of a vehicle. A new one takes a moment, the first one of all several seconds.
    pub(super) fn portrait(&self, wish: &Wish, asker: Asker<'_>) -> Result<Response> {
        let wish = wish.clone().checked()?;
        let content = self.content(false)?;
        if let Some(portrait) = kept::find(&content.vfs, &self.folders.cache, &wish) {
            return Ok(Response::Portrait(portrait));
        }
        // one whose end nobody waits for any more has the card all the same
        if crate::run::is_playing(&self.folders.logs()?) {
            return Err(say!("portrait.playing").into());
        }
        let program = Program {
            program: self.program().ok_or_else(|| say!("play.no_program"))?,
            game: content.of.0.clone(),
            home: self.options.home.clone(),
            content: content.of.1.clone(),
        };
        self.painter
            .paint(program, wish, &|| asker.go_on())
            .map(Response::Portrait)
    }
}
