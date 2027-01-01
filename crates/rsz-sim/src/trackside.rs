// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackPoint.cpp (showModel, FollowCell)
//! The points of the train protection as they are seen: the magnets and the balises beside and between the rails.
//!
//! What they do to a train is of the vehicles, which read them as they pass ([`rsz_track::wayside`]); a scenery hides one by the text of
//! its memory cell.

use rsz_scenery::{Entry, Item, Model, Node};
use rsz_text::Location;

use crate::load::Content;
use crate::load::places::{ModelPlace, Places};
use crate::sim::Simulation;

/// They are drawn from so far, metres, as the models a scenery puts there itself.
const RANGE: f64 = 400.0;

/// A model of a point: one for a magnet, one for each balise of a group.
#[derive(Clone, Debug)]
pub struct PointModel {
    /// The number of the point in [`Content::points`].
    pub point: usize,
    /// Which model stands where. It isn't among [`Content::places`]: no event of the scenery knows it.
    pub place: ModelPlace,
}

/// The models of all points which have one, and the names of those whose files aren't there.
pub fn point_models(content: &Content) -> (Vec<PointModel>, Vec<String>) {
    let mut points = Vec::new();
    let mut entries = Vec::new();
    for (number, placed) in content.points.points().iter().enumerate() {
        let Some(model) = &placed.point.model else {
            continue;
        };
        for stand in content.with_network(|network| placed.models(network)) {
            points.push(number);
            entries.push(Entry {
                at: Location::new(content.scenery.as_str(), 0),
                from: Default::default(),
                template: None,
                group: None,
                item: Item::Model(Box::new(Model {
                    node: Node {
                        range_max: RANGE,
                        range_min: 0.0,
                        name: None,
                    },
                    position: stand.position,
                    angles: stand.rotation.as_vec3(),
                    scale: stand.scale.as_vec3(),
                    model: model.file.to_lowercase().into(),
                    skin: (model.skin != "none").then(|| model.skin.as_str().into()),
                    lights: Box::default(),
                    light_colours: Box::default(),
                    light_transition: true,
                    terrain: false,
                })),
            });
        }
    }
    let places = Places::find(&content.files, &entries);
    let models = points.into_iter().zip(&places.models);
    let models = models.map(|(point, place)| PointModel {
        point,
        place: place.clone(),
    });
    (models.collect(), places.missing)
}

impl Simulation {
    /// Whether the memory cell of a point hides its models now: with the text `hide`, which switches the point off as well.
    pub fn is_point_hidden(&self, point: usize) -> bool {
        let placed = self.content().points.points().get(point);
        let cell = placed.and_then(|placed| self.events().cell(placed.cell?));
        cell.is_some_and(|contents| contents.text.eq_ignore_ascii_case("hide"))
    }
}
