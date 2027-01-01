// SPDX-License-Identifier: MPL-2.0
//! The vehicle which is drawn, as it stands without anybody in it: its brakes on, its lamps dark, its doors shut, its pantographs down
//! and its hoses hung up.

use std::sync::Arc;

use rsz_core::ByEnd;
use rsz_core::{Pose, VehicleId};
use rsz_launcher_core::portraits::Wish;
use rsz_launcher_core::text::Message;
use rsz_model::{Kind, Submodel, SubmodelId};
use rsz_physics::Placement;
use rsz_render::frame::SubmodelState;
use rsz_scenery::{Load, Node};
use rsz_text::Diagnostics;
use rsz_vehicle::animation::interior::SectionKind;
use rsz_vehicle::animation::look::View;
use rsz_vehicle::lights::LightSwitches;
use rsz_vehicle::world::{Stock, StockModels};
use rsz_vfs::Vfs;
use rsz_walk::VehicleMotion;

use crate::content::behaviour::Hang;
use crate::content::materials::Materials;
use crate::content::models::{LoadedModel, ModelInfo, ModelShelf};
use crate::content::vehicle::VehicleKind;
use crate::stage::trains::look_of;
use crate::text::say_with;
use crate::world::scene::{PartState, Scene, VehicleModel, VehicleScene, VehicleShake};
use crate::world::works::{LoadScene, SectionScene, Works};

/// The load which is people. They stay at home.
const PEOPLE: &str = "passengers";
/// The name of the vehicle: what a definition draws by lot is the same in every picture.
const NAME: &str = "portrait";

/// A painted shadow lies lower than this, is flatter than this, and longer and wider than this, metres. No part of a vehicle does.
const SHADOW_UP: f32 = 0.25;
const SHADOW_THICK: f32 = 0.06;
const SHADOW_WIDE: f32 = 1.2;
/// Neither has one a part which lies wholly under the first height and reaches under the second one, over the rail: flanges are of wheels.
const BURIED: [f32; 2] = [0.15, -0.05];

/// A model of the vehicle.
pub struct Piece {
    /// Which one.
    pub which: VehicleModel,
    /// Its path without an extension.
    pub path: String,
    /// It, with its triangles.
    pub loaded: LoadedModel,
}

/// The vehicle.
pub struct Sitter {
    /// Its files.
    pub kind: Arc<VehicleKind>,
    /// Its models. The first one is the vehicle.
    pub pieces: Vec<Piece>,
    /// How it stands.
    scene: VehicleScene,
}

fn failed(key: &str, wish: &Wish, reason: &dyn std::fmt::Display) -> Message {
    let vehicle = format!("{}/{}", wish.folder, wish.model);
    say_with(key, &[("vehicle", &vehicle), ("reason", &reason.to_string())])
}

impl Sitter {
    /// Reads the vehicle of a checked wish.
    pub fn read(
        files: &Vfs,
        materials: &Materials,
        shelf: &ModelShelf,
        wish: &Wish,
        diagnostics: &Diagnostics,
    ) -> Result<Self, Message> {
        let vehicle = rsz_scenery::Vehicle {
            node: Node {
                range_max: -1.0,
                range_min: 0.0,
                name: Some(NAME.into()),
            },
            folder: wish.folder.as_str().into(),
            skin: wish.skin.as_deref().map(Into::into),
            definition: wish.model.as_str().into(),
            own_track: None,
            offset: 0.0,
            turned: wish.turned,
            driver: "nobody".into(),
            coupling: 0,
            parameters: None,
            load: wish.load.as_ref().map(|load| Load {
                count: load.count,
                kind: load.kind.as_str().into(),
            }),
            destination: None,
            at: (NAME.into(), 0),
        };
        let there = |ending: &str| {
            let path = format!("dynamic/{}/{}.{ending}", wish.folder, wish.model);
            files.find(&path).is_some()
        };
        if !there("fiz") && !there("mmd") {
            return Err(failed("portrait.no_vehicle", wish, &""));
        }
        let kind = VehicleKind::read(files, &vehicle, diagnostics)
            .map_err(|error| failed("portrait.no_model", wish, &error))?;
        let mut wanted: Vec<(VehicleModel, String)> = (kind.models.iter())
            .filter(|(which, _)| !matches!(which, VehicleModel::Cab(_)))
            .cloned()
            .collect();
        wanted.sort_by_key(|(which, _)| *which);
        if wanted
            .first()
            .is_none_or(|(which, _)| *which != VehicleModel::Main)
        {
            return Err(failed("portrait.no_model", wish, &kind.def.mmd.models.main));
        }
        let load = wish.load.as_ref().map(|load| load.kind.as_str());
        if load != Some(PEOPLE)
            && let Some(path) = kind.model_of_load(load)
        {
            wanted.push((VehicleModel::Load, path.to_owned()));
        }
        let mut pieces = Vec::new();
        for (which, path) in wanted {
            match kind.load_model(files, materials, shelf, &path, diagnostics) {
                Ok(mut loaded) => {
                    leave_out_what_lies_low(&mut loaded);
                    pieces.push(Piece { which, path, loaded });
                }
                // without its interior or its load it still is that vehicle
                Err(error) if which != VehicleModel::Main => tracing::warn!("{path}: {error}"),
                Err(error) => return Err(failed("portrait.no_model", wish, &error)),
            }
        }
        let kind = Arc::new(kind);
        let mut scene = VehicleScene {
            id: VehicleId(0),
            name: NAME.into(),
            kind: Arc::clone(&kind),
            motion: VehicleMotion::at(Pose::IDENTITY),
            shake: VehicleShake::default(),
            parts: Arc::from([]),
            doors: Arc::from([]),
            coupled: [None, None],
            lamps: Arc::from([]),
            works: Arc::default(),
        };
        rest(&mut scene, &pieces, wish);
        Ok(Self { kind, pieces, scene })
    }

    /// The pose of a model and the states of its submodels. `info` is what is known of it once it was made ready for the card.
    pub fn look(
        &self,
        which: VehicleModel,
        info: &ModelInfo,
    ) -> (Option<Arc<[rsz_core::glam::Mat4]>>, Vec<SubmodelState>) {
        look_of(
            info,
            which,
            &self.scene,
            &Scene::default(),
            false,
            [],
            &mut Hang::default(),
        )
    }

    /// How far the load is over its place in the file, metres.
    pub fn load_offset(&self) -> f64 {
        f64::from(self.scene.works.load.offset)
    }

    /// How high it is with all that is on it, and how far it reaches to the front and to the back of its middle, metres.
    pub fn reach(&self) -> (f64, [f64; 2]) {
        let boxes = self.pieces.iter().filter_map(|piece| piece.loaded.info.bounds);
        boxes.fold((1.0, [0.0; 2]), |(high, [front, back]), own| {
            let up = f64::from(own.max.y) + self.load_offset().max(0.0);
            let ahead = [front.max(f64::from(own.max.z)), back.max(-f64::from(own.min.z))];
            (high.max(up), ahead)
        })
    }
}

/// Many models have a sheet with a painted shadow which lies on the track; from the side it is a line along the rail. Some keep parts they
/// don't use in the ballast, which isn't there to hide them.
fn leave_out_what_lies_low(loaded: &mut LoadedModel) {
    let places = loaded.model.rest_transforms();
    let lies_low = |(id, submodel): (SubmodelId, &Submodel)| {
        let own = submodel.geometry()?.bounds()?;
        let own = own.transformed(places.get(id.index())?);
        let size = own.size();
        let lies = own.max.y < SHADOW_UP && size.y < SHADOW_THICK;
        let is_shadow = lies && size.x > SHADOW_WIDE && size.z > SHADOW_WIDE;
        let is_buried = own.max.y < BURIED[0] && own.min.y < BURIED[1];
        (is_shadow || is_buried).then_some(id)
    };
    let low: Vec<SubmodelId> = loaded.model.iter().filter_map(lies_low).collect();
    if low.is_empty() {
        return;
    }
    let model = loaded.model.to_change();
    for id in low {
        // it stays in the table, as others are found by their numbers
        model[id].kind = Kind::Group;
    }
}

/// Puts what moves of the vehicle where it is when nobody uses it. A vehicle whose definition can't be driven stands as its file has it.
fn rest(scene: &mut VehicleScene, pieces: &[Piece], wish: &Wish) {
    let model = |which| {
        let found = pieces.iter().find(|piece| piece.which == which);
        found.map(|piece| piece.loaded.model.rigged())
    };
    let Some(main) = model(VehicleModel::Main) else {
        return;
    };
    let models = StockModels {
        main: &main.model,
        interior: model(VehicleModel::Interior).map(|rigged| &rigged.model),
        rig: Some(&main.rig),
    };
    let stock = match Stock::new(scene.kind.def.clone(), Some(models)) {
        Ok(stock) => stock,
        Err(error) => {
            tracing::warn!(
                "{}/{} stands as its model has it: {error}",
                wish.folder,
                wish.model
            );
            return;
        }
    };
    let placement = Placement {
        load: wish
            .load
            .as_ref()
            .map(|load| load.kind.clone())
            .unwrap_or_default(),
        amount: wish.load.as_ref().map_or(0.0, |load| load.count as f32),
        ..Placement::default()
    };
    let body = rsz_physics::Vehicle::new(
        VehicleId(0),
        NAME,
        Arc::clone(&stock.definition),
        &placement,
        &rsz_physics::Settings::default(),
        0,
    );
    let state = &body.state;
    let moves = stock.parts.at_rest();
    let mut parts = Vec::new();
    for (part, motion) in stock.parts.motions(&stock.definition, state, &moves) {
        let own = PartState {
            submodel: part.name.as_str().into(),
            motion,
            ..PartState::default()
        };
        if part.moves_interior() {
            parts.push(PartState {
                model: VehicleModel::Interior,
                ..own.clone()
            });
        }
        parts.push(own);
    }
    parts.extend(stock.parts.clips(&moves).map(|(clip, share)| PartState {
        submodel: clip.into(),
        clip: Some(share),
        ..PartState::default()
    }));
    let view = View {
        id: VehicleId(0),
        switches: &LightSwitches::default(),
        joined: ByEnd([None, None]),
        from_cab: false,
        driver: 0,
    };
    let shown = stock.look.shown(&stock.definition, state, &view);
    parts.extend(shown.into_iter().map(|shown| PartState {
        model: if shown.interior {
            VehicleModel::Interior
        } else {
            VehicleModel::Main
        },
        submodel: shown.name.as_str().into(),
        visible: Some(shown.visible),
        ..PartState::default()
    }));
    let sections = stock.interior.sections().iter().map(|section| SectionScene {
        submodel: section.name.as_str().into(),
        level: 0.0,
        is_cab: matches!(section.kind, SectionKind::Cab(_)),
    });
    let load = &state.load;
    scene.parts = parts.into();
    scene.works = Arc::new(Works {
        sections: sections.collect(),
        load: LoadScene {
            kind: load.kind.as_ref().map(|kind| kind.name.as_str().into()),
            share: if load.capacity > 0.0 {
                (load.amount / load.capacity).clamp(0.0, 1.0)
            } else {
                1.0
            },
            offset: rsz_vehicle::load::offset(state),
        },
        sign: (stock.sign.as_ref())
            .filter(|sign| sign.has_light)
            .map(|sign| (sign.submodel.index() as u32, false)),
        ..Works::default()
    });
}

#[cfg(test)]
mod tests {
    use rsz_core::glam::{Mat4, Vec2, Vec3, Vec4};
    use rsz_model::{Geometry, Model, Vertex};

    use super::*;

    fn sheet(wide: f32, up: f32) -> Submodel {
        let corner = |x: f32, z: f32| Vertex {
            position: Vec3::new(x * wide, 0.0, z * 5.0),
            normal: Vec3::Y,
            uv: Vec2::ZERO,
            tangent: Vec4::new(1.0, 0.0, 0.0, 1.0),
        };
        let corners = vec![corner(-0.5, -1.0), corner(0.5, -1.0), corner(0.5, 1.0)];
        let mut sheet = Submodel::new("a", Kind::Mesh(Geometry::new(corners, None).expect("a triangle")));
        sheet.transform = Mat4::from_translation(Vec3::Y * up);
        sheet
    }

    #[test]
    fn only_shadows_and_what_is_in_the_ballast_are_left_out() {
        let mut model = Model::default();
        for (wide, up) in [(3.0, 0.1), (3.0, 1.0), (0.1, 0.1), (0.1, -0.1)] {
            model.add(None, sheet(wide, up));
        }
        let mut loaded = LoadedModel::of_model(model);
        leave_out_what_lies_low(&mut loaded);
        let stays: Vec<bool> = (loaded.model.iter())
            .map(|(_, submodel)| submodel.geometry().is_some())
            .collect();
        assert_eq!(stays, [false, true, true, false]);
    }
}
