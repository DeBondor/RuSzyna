// SPDX-License-Identifier: MPL-2.0
//! Which screen the memory of a process went to. The one that happens to be drawn when there is no more isn't the one
//! to blame.

use std::collections::HashMap;

use super::board::ScreenId;

/// How the memory of a process has grown while each of its renderers worked.
#[derive(Debug, Default)]
pub(super) struct Growth {
    memory: u64,
    renderers: HashMap<u32, (ScreenId, i64)>,
}

impl Growth {
    /// Of a process which has so much before the first picture.
    pub fn from(memory: u64) -> Self {
        Self {
            memory,
            renderers: HashMap::new(),
        }
    }

    /// The renderer has drawn that screen, and the process has so much memory now.
    pub fn count(&mut self, renderer: u32, screen: ScreenId, memory: u64) {
        let of = self.renderers.entry(renderer).or_insert((screen, 0));
        let more = i64::try_from(memory)
            .unwrap_or(i64::MAX)
            .saturating_sub_unsigned(self.memory);
        *of = (screen, of.1.saturating_add(more));
        self.memory = memory;
    }

    /// The renderer is there no more.
    pub fn forget(&mut self, renderer: u32) {
        self.renderers.remove(&renderer);
    }

    /// The screen most of the memory went to.
    pub fn largest(&self) -> Option<ScreenId> {
        self.renderers
            .values()
            .max_by_key(|&&(screen, grown)| (grown, screen))
            .map(|&(screen, _)| screen)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_one_which_took_most_is_found() {
        let mut growth = Growth::from(20);
        assert_eq!(growth.largest(), None);
        growth.count(1, ScreenId(11), 60);
        growth.count(2, ScreenId(12), 70);
        growth.count(1, ScreenId(11), 65);
        growth.count(2, ScreenId(12), 80);
        assert_eq!(growth.largest(), Some(ScreenId(11)));
        growth.count(2, ScreenId(13), 91);
        assert_eq!(growth.largest(), Some(ScreenId(13)));
        growth.forget(2);
        assert_eq!(growth.largest(), Some(ScreenId(11)));
    }
}
