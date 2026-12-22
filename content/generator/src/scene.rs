// SPDX-License-Identifier: MPL-2.0
//! A file of the scenery while it is written: statements, and which models they place.

use crate::line::Place;
use crate::math::{V3, deg, num, nums};
use std::collections::BTreeSet;
use std::fmt::Write;

/// The text of an `.inc`.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub text: String,
    /// The models placed in it, by their names in `models/testowo`.
    pub models: BTreeSet<String>,
}

impl Scene {
    /// Begins a file with what it is about.
    pub fn new(about: &str) -> Self {
        Self {
            text: format!(
                "// Testowo: {about}\n// CC0. Written by content/generator, change that instead.\n"
            ),
            models: BTreeSet::new(),
        }
    }

    /// A line which only people read.
    pub fn note(&mut self, text: &str) {
        let _ = writeln!(self.text, "\n// {text}");
    }

    /// A statement as it is.
    pub fn say(&mut self, text: &str) {
        self.text.push_str(text);
        self.text.push('\n');
    }

    /// Places a model at a point, turned by `angle` degrees from `+z` towards `+x`. An empty name leaves it nameless.
    pub fn model(&mut self, name: &str, model: &str, at: V3, angle: f64) {
        self.model_with(name, model, at, angle, "");
    }

    /// Places a model with something more at the end of the statement, such as `lights 3`.
    pub fn model_with(&mut self, name: &str, model: &str, at: V3, angle: f64, more: &str) {
        self.models.insert(model.into());
        let _ = writeln!(
            self.text,
            "node -1 0 {} model {} {} testowo/{model}.t3d none{}{more} endmodel",
            if name.is_empty() { "none" } else { name },
            nums(at, 3),
            num(angle.rem_euclid(360.0), 2),
            if more.is_empty() { "" } else { " " },
        );
    }

    /// Places a model beside the line, turned with it and then by `turn` degrees.
    pub fn beside(&mut self, name: &str, model: &str, place: &Place, (right, up): (f64, f64), turn: f64) {
        self.model(name, model, place.beside(right, up), angle(place) + turn);
    }
}

/// The angle a model is placed with so that its `y` goes ahead along the line.
pub fn angle(place: &Place) -> f64 {
    deg(place.heading)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line::Line;
    use crate::tracks::facing;

    #[test]
    fn models_look_along_the_line() {
        let line = Line::new();
        for s in [0.0, 1300.0, 1900.0, 3000.0] {
            let place = line.at(s);
            assert!((facing(angle(&place)) - place.ahead).length() < 1e-9);
        }
    }

    #[test]
    fn statements_are_complete() {
        let mut scene = Scene::new("a test");
        scene.model("", "dom1", V3::default(), -90.0);
        assert!(
            scene
                .text
                .ends_with("node -1 0 none model 0 0 0 270 testowo/dom1.t3d none endmodel\n"),
            "{}",
            scene.text
        );
        assert!(scene.models.contains("dom1"));
    }
}
