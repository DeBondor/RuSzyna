// SPDX-License-Identifier: MPL-2.0
//! How long the processor works on each part of a picture, for whoever measures.

use std::time::Instant;

/// The parts of a picture one after another, each with the milliseconds it took.
#[derive(Clone, Debug, Default)]
pub struct Laps {
    last: Option<Instant>,
    parts: Vec<(&'static str, f32)>,
}

impl Laps {
    /// A picture begins.
    pub fn begin(&mut self) {
        self.parts.clear();
        self.last = Some(Instant::now());
    }

    /// A part is done which began where the one before it ended. Parts of the same name are added up.
    pub fn lap(&mut self, name: &'static str) {
        let now = Instant::now();
        let Some(last) = self.last.replace(now) else {
            return;
        };
        let took = (now - last).as_secs_f32() * 1000.0;
        match self.parts.iter_mut().find(|(known, _)| *known == name) {
            Some((_, sum)) => *sum += took,
            None => self.parts.push((name, took)),
        }
    }

    /// The parts of the last picture in their order, with milliseconds.
    pub fn parts(&self) -> &[(&'static str, f32)] {
        &self.parts
    }

    /// Milliseconds of a part; 0 if there was none.
    pub fn of(&self, name: &str) -> f32 {
        let found = self.parts.iter().find(|(known, _)| *known == name);
        found.map_or(0.0, |(_, took)| *took)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_follow_each_other_and_come_together_by_name() {
        let mut laps = Laps::default();
        laps.lap("before anything began");
        assert!(laps.parts().is_empty());
        laps.begin();
        std::thread::sleep(std::time::Duration::from_millis(3));
        laps.lap("one");
        laps.lap("two");
        std::thread::sleep(std::time::Duration::from_millis(3));
        laps.lap("one");
        let names: Vec<_> = laps.parts().iter().map(|(name, _)| *name).collect();
        assert_eq!(names, ["one", "two"]);
        assert!(laps.of("one") >= 6.0 && laps.of("two") < laps.of("one"));
        assert_eq!(laps.of("three"), 0.0);
        laps.begin();
        assert!(laps.parts().is_empty());
    }
}
