// SPDX-License-Identifier: MPL-2.0
//! What the thread with the sound tells the world: where one listens from, in which language one reads, and what the devices said.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rsz_core::glam::DVec3;

/// The most texts which wait for the world.
const MOST_SAID: usize = 100;

/// Where one listens from.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ear {
    /// In the world.
    pub place: DVec3,
    /// The first station of the list of the broadcast receiver \[MHz\].
    pub first_station: Option<f32>,
    /// Somebody is heard on the radio of the cab, so its lamp is lit.
    pub radio_speaks: bool,
}

/// Tells the world where one listens from. Shared by the two threads.
#[derive(Debug, Default)]
pub struct Ears {
    ear: Mutex<Option<Ear>>,
    language: Mutex<Option<Arc<str>>>,
    said: Mutex<Vec<Arc<str>>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Ears {
    /// Somebody listens from there from now on, or nobody.
    pub fn set(&self, ear: Option<Ear>) {
        *lock(&self.ear) = ear;
    }

    /// Where from.
    pub fn get(&self) -> Option<Ear> {
        *lock(&self.ear)
    }

    /// The language of the texts of what is spoken, `pl` or `en`.
    pub fn set_language(&self, language: Arc<str>) {
        *lock(&self.language) = Some(language);
    }

    /// The language, once it is told.
    pub fn language(&self) -> Option<Arc<str>> {
        lock(&self.language).clone()
    }

    /// The text of a recording which began by itself, one the world doesn't know of: of a device of a vehicle or of a cab.
    pub fn say(&self, text: Arc<str>) {
        let mut said = lock(&self.said);
        if said.len() < MOST_SAID {
            said.push(text);
        }
    }

    /// What was said since this was asked last.
    pub fn take_said(&self) -> Vec<Arc<str>> {
        std::mem::take(&mut lock(&self.said))
    }
}
