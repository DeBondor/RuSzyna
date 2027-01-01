// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/AnimModel.cpp (RaPrepare, on_season_update), rendering/common/scenewalk.cpp (Render_text)
//! A model of the scenery which can change: its lights, its clock, its displays, its season, and what events and clips move of it.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock};

use rsz_core::InstanceId;
use rsz_core::glam::{DMat4, DVec3, Mat4};
use rsz_model::rig::{Animator, Pose};
use rsz_model::{Kind, Motion, SubmodelId, Surroundings};
use rsz_render::ModelId;
use rsz_render::frame::{Instance, SubmodelState};
use rsz_sim::movement::Movement;
use rsz_weather::Season;

use super::{Skins, View, surroundings};
use crate::content::behaviour::Hang;
use crate::content::models::ModelInfo;
use crate::content::places::ModelPlace;
use crate::stage::ids;
use crate::stage::lights::Lights;
use crate::world::scene::ModelChange;

/// Clocks and the like go on their way within this distance, metres.
const CLOCKS: f64 = 400.0;
/// What moves by a clip or a channel goes on its way as far as this many times its own size: farther off it is about a dot.
const MOVES: f64 = 1000.0;
/// A model which could change but didn't for so many seconds stands with those which can't. The slowest lamps go on or off every five.
const CALM: f32 = 5.5;
/// Texts on displays are put together within this distance, metres.
const TEXTS: f64 = 350.0;
/// The most letters on a display.
const LETTERS: usize = 100;

/// What a model which changes is like now.
pub(super) struct Lively {
    pub place: usize,
    pub model: ModelId,
    skins: Skins,
    lights: Lights,
    states: Arc<[SubmodelState]>,
    pose: Option<Arc<[Mat4]>>,
    season: Option<Season>,
    /// The change its pose was made of.
    change: Option<ModelChange>,
    /// What its clips and channels do, and the moment its pose is of.
    animator: Option<(Animator, f64)>,
    /// What swings in it, and that it has come to rest.
    hang: Hang,
    hangs_still: bool,
    /// The parts of lamps its states were made of.
    shared_lamps: usize,
    letters: Vec<Instance>,
    text: Option<Arc<str>>,
    /// The time its clock shows.
    clock: Option<Surroundings>,
    /// Seconds nothing of it has changed.
    calm: f32,
    /// It is in the section of those which are calm.
    pub stands: bool,
}

/// How a model which changes comes into the picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shown {
    Hidden,
    /// By itself, in each picture anew.
    Alone,
    /// In the section of those which are calm.
    Stands,
}

impl Lively {
    pub fn new(place: usize, at: DVec3, model: ModelId, skins: Skins) -> Self {
        Self {
            place,
            model,
            skins,
            lights: Lights::at(at),
            states: Arc::from([]),
            pose: None,
            season: None,
            change: None,
            animator: None,
            hang: Hang::default(),
            hangs_still: false,
            shared_lamps: 0,
            letters: Vec::new(),
            text: None,
            clock: None,
            calm: 0.0,
            stands: false,
        }
    }

    /// Brings it to the scene.
    pub fn bring(&mut self, view: &View<'_>, place: &ModelPlace, change: Option<&ModelChange>) -> Shown {
        if change.is_some_and(|change| change.hidden) {
            return Shown::Hidden;
        }
        let away = place.transform.w_axis.truncate().distance(view.eye);
        if away < f64::from(place.nearest) || away > f64::from(place.farthest) {
            return Shown::Hidden;
        }
        let Some(info) = view.infos.get(&self.model) else {
            return Shown::Alone;
        };
        let changed = self.follow(view, place, change, info, away);
        self.calm = if changed { 0.0 } else { self.calm + view.dt };
        // the letters of a display come and go with the distance, and the pictures an event gave are laid on what is drawn by itself.
        // What was moved may reach out of its section
        let given = &view.scene.displays.skins;
        let hangs = info.behaviour.as_ref().is_some_and(|own| own.has_springs());
        let is_moved = info.rig.is_some() || hangs || change.is_some_and(|change| !change.motions.is_empty());
        let is_own =
            !self.letters.is_empty() || is_moved || given.contains_key(&InstanceId::from(self.place));
        if self.calm < CALM || is_own {
            Shown::Alone
        } else {
            Shown::Stands
        }
    }

    pub fn instance(&self, place: &ModelPlace) -> Instance {
        let id = ids::OBJECT | self.place as u64;
        Instance {
            pose: self.pose.clone(),
            skins: self.skins,
            states: Arc::clone(&self.states),
            ..Instance::new(id, self.model, place.transform)
        }
    }

    pub fn add(&self, place: &ModelPlace, eye: DVec3, out: &mut Vec<Instance>) {
        out.push(self.instance(place));
        if place.transform.w_axis.truncate().distance(eye) < TEXTS {
            out.extend(self.letters.iter().cloned());
        }
    }

    /// Makes its states and its pose anew if they have to be. True: something of it is another than before.
    fn follow(
        &mut self,
        view: &View<'_>,
        place: &ModelPlace,
        change: Option<&ModelChange>,
        info: &ModelInfo,
        away: f64,
    ) -> bool {
        let season = view.scene.weather.season;
        let mut anew = self.season != Some(season);
        self.season = Some(season);
        anew |= std::mem::replace(&mut self.shared_lamps, info.shared_lamps.len()) != info.shared_lamps.len();
        let moved = self.change.as_ref() != change;
        if moved {
            self.change = change.cloned();
        }
        let by_rig = self.animate(view.scene.moment, place, info, away, moved);
        let mut states = change
            .and_then(|change| change.lights.as_deref())
            .unwrap_or(&place.lights);
        let of_components;
        if let Some(behaviour) = &info.behaviour {
            of_components = behaviour.lamp_states(self.animator(), states);
            states = &of_components;
            // a channel may choose another variant
            anew |= moved;
        }
        if let Some(since) = change.and_then(|change| change.flash_since.as_deref()) {
            self.lights.switched(since);
        }
        anew |= info.light_count > 0
            && self
                .lights
                .step(states, info.light_count, place.gradual, view.around, view.dt);
        let text = change
            .and_then(|change| change.text.as_ref())
            .or(place.text.as_ref());
        if self.text.as_ref() != text {
            self.text = text.cloned();
            anew = true;
        }
        if anew {
            let mut states = Vec::new();
            self.lights.states(info, &place.colours, &mut states);
            seasons(info, season, &mut states);
            for display in &info.displays {
                states.extend(children(info, *display).map(|child| hidden(child, true)));
            }
            if let Some(behaviour) = &info.behaviour {
                self.lights
                    .components(info, behaviour, self.animator(), &place.colours, &mut states);
            }
            self.states = states.into();
            let row = letters(place, info, self.text.as_deref());
            let letter = |(number, (transform, states)): (usize, (DMat4, Vec<SubmodelState>))| {
                let id = ids::LETTER | (self.place as u64) << 8 | number as u64 & 255;
                Instance {
                    skins: self.skins,
                    states: states.into(),
                    ..Instance::new(id, self.model, transform)
                }
            };
            self.letters = row.into_iter().enumerate().map(letter).collect();
        }
        let now = surroundings(view.scene);
        let ticks = info.has_clock && away < CLOCKS && self.clock != Some(now);
        if ticks {
            self.clock = Some(now);
        }
        let hangs = info.behaviour.as_ref().filter(|own| own.has_springs());
        let is_first = hangs.is_some() && self.pose.is_none();
        let swings = hangs.is_some_and(|own| own.swings() && away < CLOCKS) && !self.hangs_still;
        let posed = moved || by_rig || ticks || is_first || swings;
        if posed {
            // the clips first, then the channels; what an event turned or shifted goes over both
            let mut rigged = Pose::default();
            if let (Some((animator, at)), Some(rig)) = (&self.animator, &info.rig) {
                rigged = Pose::new(&info.tree);
                animator.apply(rig, *at, &mut rigged);
            }
            let motions = change.map(|change| change.motions.as_slice()).unwrap_or_default();
            let mut by_id: HashMap<SubmodelId, Motion> = HashMap::new();
            for (name, motion) in motions {
                // the first of the name moves, as in the original
                by_id.extend(info.tree.find(name).map(|id| (id, *motion)));
            }
            let motion = |id| by_id.get(&id).copied().unwrap_or_else(|| rigged.motion(id));
            let pose = match hangs {
                Some(behaviour) => {
                    let before = self.hang.clone();
                    self.hang.pass(&place.transform, DVec3::ZERO, view.dt);
                    let pose = behaviour.pose(&info.tree, &now, motion, &mut self.hang);
                    self.hangs_still =
                        !(moved || by_rig || is_first) && behaviour.is_calm(&before, &self.hang);
                    pose
                }
                None => info.tree.pose(&now, motion),
            };
            self.pose = Some(pose.into());
        }
        anew || posed
    }

    /// What its clips and channels do, for its components.
    fn animator(&self) -> &Animator {
        static STILL: LazyLock<Animator> = LazyLock::new(Animator::default);
        self.animator.as_ref().map_or(&STILL, |(animator, _)| animator)
    }

    /// Follows the clips and channels of the model. Whether it has to be put into another pose.
    fn animate(&mut self, now: f64, place: &ModelPlace, info: &ModelInfo, away: f64, changed: bool) -> bool {
        let Some(rig) = &info.rig else { return false };
        let is_near = away <= f64::from(place.reach.max(1.0)) * MOVES;
        match &mut self.animator {
            Some((animator, at)) if !changed => {
                // back in time: another drive was loaded
                if !is_near || *at == now || (*at < now && !animator.is_moving(rig, *at)) {
                    return false;
                }
                *at = now;
            }
            own => {
                let movement = self.change.as_ref().map(|change| &change.movement);
                let animator = movement.map(|movement| movement.animator(rig));
                *own = Some((animator.unwrap_or_else(|| Movement::default().animator(rig)), now));
            }
        }
        true
    }
}

fn hidden(submodel: SubmodelId, hidden: bool) -> SubmodelState {
    SubmodelState {
        submodel: submodel.index() as u32,
        visible: Some(!hidden),
        ..SubmodelState::default()
    }
}

fn children(info: &ModelInfo, of: SubmodelId) -> impl Iterator<Item = SubmodelId> {
    info.tree
        .get(of)
        .into_iter()
        .flat_map(|submodel| submodel.children().iter().copied())
}

/// The parts for the other seasons are hidden.
fn seasons(info: &ModelInfo, season: Season, states: &mut Vec<SubmodelState>) {
    let order = [Season::Winter, Season::Spring, Season::Summer, Season::Autumn];
    for (part, of) in info.seasons.iter().zip(order) {
        if let Some(submodel) = part {
            states.push(SubmodelState {
                submodel: *submodel,
                visible: Some(of == season),
                ..SubmodelState::default()
            });
        }
    }
}

/// The letters of the displays: each is the whole model with everything hidden but the letter, moved to its place in the row.
fn letters(place: &ModelPlace, info: &ModelInfo, text: Option<&str>) -> Vec<(DMat4, Vec<SubmodelState>)> {
    let mut all = Vec::new();
    // the star which marks a text isn't a part of it; the display then leaves out the first letter
    let Some(text) = text.map(|text| text.strip_prefix('*').unwrap_or(text)) else {
        return all;
    };
    let rest = info.tree.rest_transforms();
    for display in &info.displays {
        if !info
            .tree
            .get(*display)
            .is_some_and(|submodel| submodel.kind == Kind::Text)
        {
            continue;
        }
        let Some(at) = rest.get(display.index()).filter(|at| at.determinant() != 0.0) else {
            continue;
        };
        let mut row = Mat4::IDENTITY;
        for letter in info.tree.letters(*display, text).into_iter().take(LETTERS) {
            let moved = (*at * row * at.inverse()).as_dmat4();
            all.push((place.transform * moved, only(info, letter)));
            if let Some(submodel) = info.tree.get(letter) {
                row *= submodel.transform;
            }
        }
    }
    all
}

/// Hides everything but a submodel and what hangs on it.
fn only(info: &ModelInfo, shown: SubmodelId) -> Vec<SubmodelState> {
    let mut above = HashSet::from([shown]);
    let mut at = info.tree.get(shown).and_then(|submodel| submodel.parent());
    while let Some(id) = at {
        above.insert(id);
        at = info.tree.get(id).and_then(|submodel| submodel.parent());
    }
    let beside = info.tree.iter().filter(|(id, submodel)| {
        let hangs_on_the_way = submodel
            .parent()
            .is_none_or(|parent| parent != shown && above.contains(&parent));
        hangs_on_the_way && !above.contains(id)
    });
    let mut states: Vec<_> = beside.map(|(id, _)| hidden(id, true)).collect();
    states.push(hidden(shown, false));
    states
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_model::{Model, Submodel};

    fn moved(name: &str, kind: Kind, x: f32, y: f32) -> Submodel {
        let mut submodel = Submodel::new(name, kind);
        submodel.transform = Mat4::from_translation(rsz_core::glam::Vec3::new(x, y, 0.0));
        submodel
    }

    fn display() -> ModelInfo {
        let mut model = Model::default();
        let root = model.add(None, Submodel::new("board", Kind::Group));
        let text = model.add(Some(root), moved("text", Kind::Text, 0.0, 2.0));
        for (name, width) in [("a", 1.0), ("b", 2.0)] {
            model.add(Some(text), moved(name, Kind::Group, width, 0.0));
        }
        ModelInfo::of(&model)
    }

    fn place() -> ModelPlace {
        ModelPlace {
            name: None,
            path: None,
            folder: "".into(),
            skin: None,
            text: Some("*-ab".into()),
            transform: DMat4::from_translation(DVec3::new(100.0, 0.0, 0.0)),
            nearest: 0.0,
            farthest: f32::INFINITY,
            lights: Arc::from([]),
            colours: Arc::from([]),
            gradual: true,
            terrain: false,
            reach: 0.0,
        }
    }

    #[test]
    fn a_row_of_letters_goes_on_by_the_width_of_each() {
        let info = display();
        let row = letters(&place(), &info, Some("*-ab"));
        let at: Vec<f64> = row.iter().map(|letter| letter.0.w_axis.x).collect();
        assert_eq!(at, [100.0, 101.0]);
        // the second letter hides the first one and shows itself
        let hidden: Vec<_> = row[1]
            .1
            .iter()
            .map(|state| (state.submodel, state.visible))
            .collect();
        assert_eq!(hidden, [(2, Some(false)), (3, Some(true))]);
    }

    #[test]
    fn a_season_shows_its_own_part() {
        let mut model = Model::default();
        for name in ["winter_variant", "summer_variant"] {
            model.add(None, Submodel::new(name, Kind::Group));
        }
        let mut states = Vec::new();
        seasons(&ModelInfo::of(&model), Season::Winter, &mut states);
        let shown: Vec<_> = states
            .iter()
            .map(|state| (state.submodel, state.visible))
            .collect();
        assert_eq!(shown, [(0, Some(true)), (1, Some(false))]);
    }
}
