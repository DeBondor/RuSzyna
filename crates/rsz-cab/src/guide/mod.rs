// SPDX-License-Identifier: MPL-2.0
//! For somebody who sits in the cab for the first time.
//!
//! - [`control_text`] and [`lamp_text`]: what each control, needle and lamp is called and is for;
//! - [`Cab::condition`](crate::Cab::condition): what a control is at now, in words;
//! - [`Cab::obstacles`](crate::Cab::obstacles): why it doesn't do anything;
//! - [`Cab::advise`](crate::Cab::advise): the assistant, which names the next thing to do and the control which does it.
//!
//! Every text has a key for the translations, and is here in English and in Polish. [`all_texts`] gives them all.

mod assistant;
mod condition;
mod controls;
mod lamps;
mod obstacles;
mod steps;
mod text;

pub use assistant::{Act, Advice, Goal};
pub use condition::{Condition, Unit};
pub use controls::{control_key, control_name, control_text};
pub use lamps::{lamp_key, lamp_text};
pub use steps::{Obstacle, Step};

use rsz_input::{Language, Text};
use rsz_vehicle_def::cab::{Control, Lamp};

/// Every key with its text in a language, for the files of the translations. The keys of [`Condition`] aren't among them: their
/// words have numbers in them.
pub fn all_texts(language: Language) -> Vec<(String, Text)> {
    let controls = Control::all()
        .into_iter()
        .map(|control| (control_key(control), control_text(control, language)));
    let lamps = Lamp::all()
        .into_iter()
        .map(|lamp| (lamp_key(lamp), lamp_text(lamp, language)));
    let steps = Step::ALL
        .iter()
        .map(|step| (step.key().to_owned(), step.text(language)));
    let obstacles = Obstacle::ALL
        .iter()
        .map(|known| (known.key().to_owned(), known.text(language)));
    controls.chain(lamps).chain(steps).chain(obstacles).collect()
}

#[cfg(test)]
mod tests;
