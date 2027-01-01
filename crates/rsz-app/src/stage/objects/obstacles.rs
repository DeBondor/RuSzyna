// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulation.cpp (insertmodel, deletemodel)
//! The obstacles an instructor has put onto the tracks. Each is a model like those of the scenery, with its lights and its skin, but it
//! has no number among them, for it comes and goes while one plays.

use std::sync::Arc;

use rsz_render::Renderer;
use rsz_render::frame::Instance;

use super::lively::{Lively, Shown};
use super::{Objects, SkinKey, View};
use crate::content::places::ModelPlace;
use crate::world::scene::ObstacleScene;

/// Their numbers begin here, far above those of the models of any scenery.
const FIRST: usize = 1 << 30;

/// One which was put down.
struct Obstacle {
    number: u32,
    place: ModelPlace,
    /// What is drawn, once its skin is known.
    shown: Option<Lively>,
}

/// Those which are there now.
#[derive(Default)]
pub(super) struct Obstacles {
    /// The list they were taken from.
    of: Option<Arc<[ObstacleScene]>>,
    all: Vec<Obstacle>,
}

/// The same place as the models of a scenery have it here.
fn place_of(place: &rsz_sim::load::places::ModelPlace) -> ModelPlace {
    let text = place.skin.as_ref().filter(|skin| skin.starts_with('*')).cloned();
    ModelPlace {
        name: place.name.clone(),
        path: place.path.clone(),
        folder: Arc::clone(&place.folder),
        skin: place.skin.clone().filter(|_| text.is_none()),
        text,
        transform: place.transform,
        nearest: place.nearest,
        farthest: place.farthest,
        lights: Arc::clone(&place.lights),
        colours: Arc::from([]),
        gradual: true,
        terrain: false,
        reach: 0.0,
    }
}

impl Obstacles {
    /// Takes over who came and who went. Those which stay keep their state.
    fn follow(&mut self, now: &Arc<[ObstacleScene]>) {
        let is_same = match &self.of {
            Some(known) => Arc::ptr_eq(known, now),
            None => now.is_empty(),
        };
        if is_same {
            return;
        }
        self.of = Some(Arc::clone(now));
        self.all
            .retain(|known| now.iter().any(|obstacle| obstacle.number == known.number));
        for obstacle in now.iter() {
            if self.all.iter().any(|known| known.number == obstacle.number) {
                continue;
            }
            // one whose file isn't here was told of by the world
            if let Some(place) = obstacle
                .place
                .as_ref()
                .filter(|place| place.path.is_some() && place.transform.is_finite())
            {
                self.all.push(Obstacle {
                    number: obstacle.number,
                    place: place_of(place),
                    shown: None,
                });
            }
        }
    }
}

impl Objects {
    /// Puts the obstacles into the picture. Without any it is only seen that there is none.
    pub(super) fn add_obstacles(
        &mut self,
        renderer: &mut Renderer,
        view: &mut View<'_>,
        asked: &mut Vec<SkinKey>,
        instances: &mut Vec<Instance>,
    ) {
        self.obstacles.follow(&view.scene.obstacles);
        if self.obstacles.all.is_empty() {
            return;
        }
        let mut all = std::mem::take(&mut self.obstacles.all);
        for obstacle in &mut all {
            let place = &obstacle.place;
            if obstacle.shown.is_none()
                && let Some(skins) = self.skins_of(place, asked)
                && let Some(model) = self.model_of(renderer, view, place)
            {
                let number = FIRST + obstacle.number as usize % FIRST;
                obstacle.shown = Some(Lively::new(
                    number,
                    place.transform.w_axis.truncate(),
                    model,
                    skins,
                ));
            }
            if let Some(shown) = &mut obstacle.shown
                && shown.bring(view, place, None) != Shown::Hidden
            {
                shown.add(place, view.eye, instances);
            }
        }
        self.obstacles.all = all;
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::glam::{DMat4, DVec3, Vec3};

    use super::*;

    fn obstacle(number: u32, path: Option<&str>) -> ObstacleScene {
        ObstacleScene {
            number,
            place: path.map(|path| {
                Arc::new(rsz_sim::load::places::ModelPlace {
                    name: None,
                    path: Some(path.into()),
                    folder: "textures/".into(),
                    skin: Some("*stop".into()),
                    transform: DMat4::from_translation(DVec3::new(f64::from(number), 0.0, 0.0)),
                    angles: Vec3::ZERO,
                    nearest: 0.0,
                    farthest: f32::INFINITY,
                    lights: Arc::from([1.0]),
                })
            }),
        }
    }

    #[test]
    fn they_come_and_go_with_the_list() {
        let mut there = Obstacles::default();
        let numbers = |there: &Obstacles| there.all.iter().map(|one| one.number).collect::<Vec<_>>();
        there.follow(&Arc::from([]));
        assert!(there.of.is_none(), "nothing is kept of an empty list");
        let two: Arc<[_]> = [obstacle(4, Some("a")), obstacle(5, None), obstacle(6, Some("b"))].into();
        there.follow(&two);
        assert_eq!(numbers(&there), [4, 6], "one has no file");
        let first = &there.all[0].place;
        assert_eq!(
            (first.skin.as_deref(), first.text.as_deref()),
            (None, Some("*stop"))
        );
        assert_eq!(first.lights[..], [1.0]);
        there.follow(&[obstacle(6, Some("b")), obstacle(7, Some("a"))].into());
        assert_eq!(numbers(&there), [6, 7]);
        assert_eq!(there.all[1].place.transform.w_axis.x, 7.0);
        there.follow(&Arc::from([]));
        assert!(numbers(&there).is_empty());
    }
}
