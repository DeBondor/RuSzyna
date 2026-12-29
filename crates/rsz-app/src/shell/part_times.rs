// SPDX-License-Identifier: MPL-2.0
//! How long the processor works on the pictures, for whoever measures.

use rsz_render::{Laps, Renderer};

use crate::play::Play;

/// The middle one of some times, the one 99 of 100 are not above, and the longest.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Spread {
    pub middle: f64,
    pub most: f64,
    pub longest: f64,
}

impl Spread {
    pub fn of(times: &[f64]) -> Self {
        let mut times = times.to_vec();
        times.sort_by(f64::total_cmp);
        let at = |place: usize| times.get(place.min(times.len().saturating_sub(1))).copied();
        Self {
            middle: at(times.len() / 2).unwrap_or_default(),
            most: at(times.len() * 99 / 100).unwrap_or_default(),
            longest: times.last().copied().unwrap_or_default(),
        }
    }
}

impl std::fmt::Display for Spread {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Self {
            middle,
            most,
            longest,
        } = self;
        write!(f, "{middle:.3} ms (99 % {most:.2}, longest {longest:.2})")
    }
}

/// The times of the processor in some frames, milliseconds.
#[derive(Default)]
pub(super) struct PartTimes {
    pub stage: Vec<f64>,
    /// Without the time the card was waited for.
    pub drawing: Vec<f64>,
    pub waiting: Vec<f64>,
    /// The stage and the drawing of each frame.
    pub both: Vec<f64>,
    parts: Vec<(&'static str, Vec<f64>)>,
}

impl PartTimes {
    /// A picture was made: with what [`Game::measured`](crate::game::Game::measured) gives.
    pub fn add(&mut self, (play, renderer): (Option<&Play>, &Renderer)) {
        let Some(play) = play else { return };
        let (stage, drawing) = play.costs();
        let waiting = f64::from(renderer.laps().of(Renderer::WAITING));
        let (stage, drawing) = (stage * 1000.0, (drawing * 1000.0 - waiting).max(0.0));
        self.stage.push(stage);
        self.drawing.push(drawing);
        self.waiting.push(waiting);
        self.both.push(stage + drawing);
        self.take(&play.stage.laps);
        self.take(renderer.laps());
    }

    fn take(&mut self, laps: &Laps) {
        for (name, took) in laps.parts() {
            let place = self.parts.iter().position(|(known, _)| known == name);
            let place = place.unwrap_or_else(|| {
                self.parts.push((name, Vec::new()));
                self.parts.len() - 1
            });
            self.parts[place].1.push(f64::from(*took));
        }
    }

    /// The middle time of each part, in the order of a picture.
    pub fn tell(&self) -> String {
        let parts = self.parts.iter().filter(|(name, _)| *name != Renderer::WAITING);
        let parts: Vec<String> = parts
            .map(|(name, times)| format!("{name} {:.3}", Spread::of(times).middle))
            .collect();
        parts.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spread_of_a_hundred_times() {
        let times: Vec<f64> = (1..=100).rev().map(f64::from).collect();
        let spread = Spread::of(&times);
        assert_eq!((spread.middle, spread.most, spread.longest), (51.0, 100.0, 100.0));
        assert_eq!(Spread::of(&[]), Spread::default());
        assert_eq!(
            Spread::of(&[2.0]).to_string(),
            "2.000 ms (99 % 2.00, longest 2.00)"
        );
    }
}
