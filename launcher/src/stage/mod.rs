// SPDX-License-Identifier: MPL-2.0
//! What all pages share behind and under their words: the picture, and the train on its rail. Going from page to page neither goes away;
//! they take their new place.

pub mod convoy;
pub mod likeness;
pub mod photograph;
pub mod run;

use std::sync::Arc;

use gpui_kit::{App, AppContext as _, Entity};
use rsz_launcher_core::launcher::DutyKind;
use rsz_launcher_core::library::{Photo, Subject, photo_for};
use rsz_launcher_core::train::Car;

use crate::backend::Backend;
use crate::stage::convoy::{Convoy, facing_right};
use crate::stage::likeness::Likenesses;
use crate::stage::photograph::Photograph;

/// What is to be seen: a train, and what is known of it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sight<'s> {
    /// Its vehicles.
    pub cars: &'s [Car],
    /// The place of the one at its head.
    pub led: usize,
    /// Its series, as `EP07`.
    pub series: &'s str,
    /// What it is about.
    pub kind: DutyKind,
    /// It needs a wire.
    pub wires: bool,
    /// Tells it from others of its kind, for which another picture is as good.
    pub seed: &'s str,
}

/// The picture and the train.
#[derive(Clone)]
pub struct Stage {
    /// The picture behind the window.
    pub photograph: Entity<Photograph>,
    /// The pictures of the vehicles.
    pub likenesses: Entity<Likenesses>,
    /// The train on the rail.
    pub convoy: Entity<Convoy>,
    /// All pictures there are.
    pub photos: Arc<Vec<Photo>>,
}

impl Stage {
    /// An empty one.
    pub fn new(backend: Arc<dyn Backend>, cx: &mut App) -> Self {
        let likenesses = cx.new(|_| Likenesses::new(backend.clone()));
        Self {
            photograph: cx.new(|_| Photograph::new(backend)),
            convoy: cx.new(|cx| Convoy::new(likenesses.clone(), cx)),
            likenesses,
            photos: Arc::default(),
        }
    }

    /// Shows a train and a picture of its kind, in a window so many pixels wide.
    pub fn show(&self, sight: Sight<'_>, width: f32, cx: &mut App) {
        let wishes = facing_right(sight.cars, sight.led);
        self.convoy.update(cx, |convoy, cx| convoy.bring(wishes, cx));
        self.show_photo(sight, width, cx);
    }

    /// Only the picture.
    pub fn show_photo(&self, sight: Sight<'_>, width: f32, cx: &mut App) {
        let names = sight.cars.get(sight.led).map(|car| {
            let skin = car.skin.as_deref().unwrap_or_default();
            format!("{} {}/{} {skin}", sight.series, car.folder, car.model)
        });
        let seed = (sight.seed.bytes()).fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
        });
        let subject = Subject {
            vehicle: names.as_deref().unwrap_or_default(),
            people: sight.kind == DutyKind::Passenger,
            goods: sight.kind == DutyKind::Freight,
            wires: sight.wires,
            seed: seed >> 7,
        };
        if let Some(photo) = photo_for(&self.photos, subject) {
            self.photograph
                .update(cx, |photograph, cx| photograph.show(photo, width, cx));
        }
    }
}
