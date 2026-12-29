// SPDX-License-Identifier: MPL-2.0
//! Frames nobody sees: the window is folded up, or covered.

use super::Renderer;

impl Renderer {
    /// A frame goes by without a picture, for nobody would see it. What the card was given since the last one still goes there: else all of
    /// it would wait in memory until there is a picture again, and textures and models would never be done.
    pub fn pass(&mut self) {
        self.settle();
        self.wait_for_card();
        self.resources.begin(&self.settings);
        self.resources.weights.send(&self.gpu);
        // a screen painted a hundred times still needs its smaller levels made only once
        let stale = &mut self.resources.textures.stale;
        stale.sort_unstable_by_key(|canvas| canvas.index());
        stale.dedup();
        let given = self.gpu.queue.submit([]);
        self.given.extend(given);
    }
}
