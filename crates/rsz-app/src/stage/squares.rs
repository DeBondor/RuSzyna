// SPDX-License-Identifier: MPL-2.0
//! The squares of ground, the cells of tracks and the blades of the switches: which are kept, and how they get to the card.

use std::collections::BTreeMap;

use rsz_scenery::{Name, TrackKind};
use rsz_sim::objects::Shown;
use rsz_track::buckle::Lobes;
use rsz_track::look::{ChunkId, Level};

use super::*;
use crate::stage::book::Use;
use rsz_render::Resources;

use crate::stage::line::growth::clump_kind;
use crate::stage::line::rails::{self, Round};

impl Stage {
    pub(super) fn keep_ground(&mut self, renderer: &mut Renderer, eye: DVec3) {
        let reach = self.reach.ground;
        let ahead = std::mem::take(&mut self.ahead);
        let away = |plot: &Plot| ahead.away(eye, reach, |place| ground_distance(*plot, place));
        let mut gone = Vec::new();
        self.ground.retain(|plot, kept| {
            let stays = away(plot) < reach * SLACK;
            if !stays && let Kept::There(ground) = kept {
                for (id, .., section) in &ground.parts {
                    section
                        .iter()
                        .for_each(|section| renderer.scenery.remove(*section));
                    gone.push(*id);
                }
            }
            stays || matches!(kept, Kept::Asked)
        });
        let wanted: Vec<(Plot, f64)> = self
            .ground_squares
            .iter()
            .map(|plot| (*plot, away(plot)))
            .filter(|(plot, away)| *away < reach && !self.ground.contains_key(plot))
            .collect();
        for (plot, away) in wanted {
            self.ground.insert(plot, Kept::Asked);
            self.ask_ground(plot, away as f32);
        }
        for (piece, away) in self.growth.plan(eye, reach, self.reach.grass.unwrap_or(0.0)) {
            self.ask_growth(piece, away);
        }
        // what is only seen from some distances comes and goes with the camera
        let gpu = renderer.gpu.clone();
        for (plot, kept) in &mut self.ground {
            if let Kept::There(ground) = kept {
                show_ranges(&gpu, renderer, ground, away(plot));
            }
        }
        self.ahead = ahead;
        self.drop_models(renderer, gone, None);
    }

    /// The materials of the clumps of grass where blades stand in their place, or none, and the ground made anew with them.
    pub(super) fn want_clumps(&mut self, resources: &mut Resources) {
        let blades = self.reach.grass.map(|reach| (reach as f32 * 0.6, reach as f32));
        self.book.set_blades(resources, blades);
        let had = !self.clump_materials.is_empty();
        let clumps: Vec<Option<MaterialId>> = match blades {
            Some(_) => (self.content.ground.surfaces.iter())
                .zip(&self.content.ground_materials)
                .map(|(surface, spec)| {
                    clump_kind(surface)?;
                    Some(self.book.make(resources, spec.as_ref()?, Use::Clump))
                })
                .collect(),
            None => Vec::new(),
        };
        let has = clumps.iter().any(Option::is_some);
        self.clump_materials = Arc::new(if has { clumps } else { Vec::new() });
        if has != had {
            let plots: Vec<Plot> = self.ground.keys().copied().collect();
            plots.into_iter().for_each(|plot| self.ask_ground(plot, 0.0));
        }
    }

    /// Has the materials read again which have something for another season or weather than it was, and the grass made for the season.
    pub(super) fn follow_season(&mut self, scene: &Scene) {
        let now = self.content.conditions_in(&scene.weather);
        if now == self.conditions || self.changing_materials {
            return;
        }
        if now.season != self.conditions.season {
            self.growth.set_season(now.season);
            // the squares of the grass are looked for again
            self.looked_from = None;
        }
        self.conditions = now;
        self.changing_materials = true;
        let content = Arc::clone(&self.content);
        self.jobs.give(0.0, move || {
            Some(Answer::Materials(content.materials.change(now)))
        });
    }

    pub(super) fn take_ground(&mut self, renderer: &mut Renderer, plot: Plot, parts: Vec<GroundPart>) {
        let mut ground = GroundSquare { parts: Vec::new() };
        let old = self.ground.remove(&plot);
        for (number, part) in parts.into_iter().enumerate() {
            let id = renderer.resources.model(&format!("ground/{plot:?}/{number}"));
            self.sources.insert(id, Source::Ground(plot));
            renderer.resources.supply_model(id, part.model);
            // one which was only thrown out of the card's memory still stands in the scenery
            let section = match &old {
                Some(Kept::There(old)) => old.parts.get(number).and_then(|part| part.4),
                _ => None,
            };
            ground
                .parts
                .push((id, part.origin, part.nearest, part.farthest, section));
        }
        let eye = self.looked_from.unwrap_or_default();
        let gpu = renderer.gpu.clone();
        show_ranges(&gpu, renderer, &mut ground, ground_distance(plot, eye));
        self.ground.insert(plot, Kept::There(ground));
    }

    pub(super) fn keep_tracks(&mut self, renderer: &mut Renderer, eye: DVec3) {
        let reach = self.reach.tracks;
        let ahead = std::mem::take(&mut self.ahead);
        let lines = Arc::clone(&self.lines);
        let away = |cell: Cell| {
            let away = ahead.away(eye, reach, |place| cell_distance(cell, place));
            (away - lines.farther(cell)).max(0.0)
        };
        let mut gone = Vec::new();
        self.tracks.retain(|cell, kept| {
            let stays = away(*cell) < reach * SLACK;
            if !stays && let Kept::There(tracks) = kept {
                let sections = [tracks.bed, tracks.steel_section, tracks.ballast_section];
                for section in sections.into_iter().flatten() {
                    renderer.scenery.remove(section);
                }
                let models = [tracks.steel, tracks.ballast].into_iter().flatten();
                gone.extend(models.map(|(id, _)| id).chain(tracks.bed_model));
            }
            stays || matches!(kept, Kept::Asked)
        });
        let cells: HashSet<Cell> = self
            .lines
            .tracks
            .keys()
            .chain(self.lines.wires.keys())
            .chain(self.rails.chunks.keys())
            .copied()
            .collect();
        for cell in cells {
            let away = away(cell);
            if away < reach && !self.tracks.contains_key(&cell) {
                self.tracks.insert(cell, Kept::Asked);
                self.ask_tracks(cell, away as f32);
            }
        }
        self.ahead = ahead;
        self.drop_models(renderer, gone, None);
        let round = self.rails.plan(self.reach.rails, eye);
        for (chunk, level, version, away) in &round.build {
            self.ask_rails(*chunk, *level, *version, *away);
        }
        self.finish_round(renderer, round);
        let mut gone = Vec::new();
        let dusty = renderer.settings().line_dust.on && self.content.structures.line.is_some();
        let builds = self.built.plan(self.reach.built(), dusty, eye, &mut gone);
        for (number, detail, version, away) in builds {
            self.ask_built(number, detail, version, away);
        }
        for (models, section) in gone {
            self.drop_models(renderer, models, Some(section));
        }
        self.keep_laid(renderer, eye);
        self.levers.look_around(eye);
        let gpu = renderer.gpu.clone();
        for (cell, kept) in &mut self.tracks {
            if let Kept::There(tracks) = kept {
                let whole = self.rails.is_whole(*cell);
                show_steel(&gpu, renderer, tracks, cell_distance(*cell, eye), whole);
            }
        }
    }

    fn drop_models(&mut self, renderer: &mut Renderer, models: Vec<ModelId>, section: Option<SectionId>) {
        if let Some(section) = section {
            renderer.scenery.remove(section);
        }
        for model in models {
            self.sources.remove(&model);
            renderer.resources.model_missing(model);
        }
    }

    /// What lies along curves, if the player wants it.
    fn keep_laid(&mut self, renderer: &mut Renderer, eye: DVec3) {
        if self.laid.begin(self.reach.laid) {
            let content = Arc::clone(&self.content);
            self.jobs.give(-1.0, move || {
                Some(Answer::LaidAll(Box::new(laid::make(&content)?)))
            });
        }
        let mut gone = Vec::new();
        for (number, detail, version, away) in self.laid.plan(self.reach.laid, eye, &mut gone) {
            self.ask_laid(number, detail, version, away);
        }
        for (model, section) in gone {
            self.drop_models(renderer, vec![model], Some(section));
        }
    }

    /// A square of it was made.
    pub(super) fn take_laid(
        &mut self,
        renderer: &mut Renderer,
        number: usize,
        detail: Detail,
        version: u32,
        model: PreparedModel,
    ) {
        if !self.laid.wants(number, version) {
            return;
        }
        let there = (model.triangles() > 0).then(|| {
            let id = renderer.resources.model(&format!("laid/{number}/{detail:?}"));
            renderer.resources.supply_model(id, model);
            self.sources.insert(id, Source::Laid(number));
            let gpu = renderer.gpu.clone();
            // from where the smallest things are left out no shadow is seen
            let place = land::placed(id, self.laid.origin(number), detail != Detail::Far);
            (id, renderer.scenery.add(&gpu, vec![place], &[]))
        });
        if let Some((old, section)) = self.laid.put(number, detail, there) {
            let gone = Some(old).filter(|old| there.is_none_or(|(id, _)| id != *old));
            self.drop_models(renderer, gone.into_iter().collect(), Some(section));
        }
    }

    /// The lamps on the poles of power lines go on and off.
    pub(super) fn light_poles(&mut self, renderer: &mut Renderer, around: lights::Around, dt: f32) {
        let Renderer {
            gpu,
            resources,
            scenery,
            ..
        } = renderer;
        let sources = &mut self.sources;
        let model = |number: usize, is_lit: bool| {
            let id = resources.model(&format!("lamp of a pole/{number}/{is_lit}"));
            sources.entry(id).or_insert(Source::PoleLamp(number, is_lit));
            id
        };
        self.built.light(around, dt, model, |old, bodies| {
            old.into_iter().for_each(|old| scenery.remove(old));
            (!bodies.is_empty()).then(|| scenery.add_changing(gpu, bodies))
        });
        self.lamps.extend(self.built.lamps());
    }

    /// A square of what was built along the line was made.
    pub(super) fn take_built(
        &mut self,
        renderer: &mut Renderer,
        number: usize,
        detail: Detail,
        version: u32,
        mut part: built::Part,
    ) {
        if !self.built.wants(number, version) {
            return;
        }
        let resources = &mut renderer.resources;
        let models = self.built.models(&part, &mut self.book, resources, &self.content);
        let (mut ids, mut instances) = (Vec::new(), Vec::new());
        for (kind, model) in models.into_iter().enumerate() {
            if model.triangles() > 0 {
                let id = resources.model(&format!("built/{number}/{detail:?}/{kind}"));
                resources.supply_model(id, model);
                self.sources.insert(id, Source::Built(number));
                ids.push(id);
                instances.push(land::placed(id, part.origin(), kind == 0));
            }
        }
        for stood in part.stood() {
            let id = resources.model(&stood.path);
            let source = || Source::Scenery(Arc::clone(&stood.path), Arc::clone(&stood.folder));
            self.sources.entry(id).or_insert_with(source);
            let skins = self.built.skins(stood, &mut self.book, resources);
            instances.extend(stood.at.iter().map(|(transform, rail)| Instance {
                skins,
                rail: *rail,
                ..Instance::new(0, id, *transform)
            }));
        }
        let gpu = renderer.gpu.clone();
        let section = renderer.scenery.add(&gpu, instances, &[]);
        let old = self
            .built
            .put(number, detail, ids.clone(), section, part.take_lamps());
        if let Some((models, section)) = old {
            let gone = models.into_iter().filter(|model| !ids.contains(model)).collect();
            self.drop_models(renderer, gone, Some(section));
        }
    }

    /// Takes off the card what the rails near the camera don't need any more, and shows or hides the plain forms.
    fn finish_round(&mut self, renderer: &mut Renderer, round: Round) {
        for section in round.sections {
            renderer.scenery.remove(section);
        }
        for model in round.models {
            self.sources.remove(&model);
            renderer.resources.model_missing(model);
        }
        let (gpu, eye) = (renderer.gpu.clone(), self.looked_from.unwrap_or_default());
        for cell in round.changed {
            if let Some(Kept::There(tracks)) = self.tracks.get_mut(&cell) {
                let whole = self.rails.is_whole(cell);
                show_steel(&gpu, renderer, tracks, cell_distance(cell, eye), whole);
            }
        }
    }

    /// A chunk of the rails near the camera was made.
    pub(super) fn take_rails(
        &mut self,
        renderer: &mut Renderer,
        chunk: ChunkId,
        level: Level,
        version: u32,
        part: rails::Part,
    ) {
        if !self.rails.wants(chunk, version) {
            return;
        }
        let place = |number: usize| format!("rails/{}/{level:?}/{number}", chunk.0);
        let (mut models, mut instances) = (Vec::new(), Vec::new());
        // only the rails are high enough for a shadow which is seen
        for (number, model) in part.models.into_iter().enumerate() {
            if model.triangles() == 0 {
                continue;
            }
            let id = renderer.resources.model(&place(number));
            renderer.resources.supply_model(id, model);
            models.push(id);
            instances.push(land::placed(id, part.origin, number == 0));
        }
        let mut passings = Vec::new();
        for (number, bed) in part.passing.into_iter().enumerate() {
            let passes = self.rails.number(chunk, number);
            let stones = bed.beams && level != Level::Far;
            let mut material = |name: &Name, passes| {
                let spec = self.content.track_materials.get(name)?.as_ref()?;
                let needed = Use::Ballast { stones, passes };
                Some(self.book.make(&mut renderer.resources, spec, needed))
            };
            let own = material(&bed.texture, passes).unwrap_or(self.grey);
            let neighbours = bed
                .neighbours
                .each_ref()
                .map(|name| material(name.as_ref()?, None));
            let corners = bed.mesh.vertices.iter().zip(&bed.passing);
            let corners = corners.map(|(vertex, values)| (part.origin + vertex.position.as_dvec3(), *values));
            passings.extend(passes.and_then(|number| TrackPassing::of_values(number, corners, neighbours)));
            let vertices: Vec<_> = (bed.mesh.vertices.iter())
                .map(|vertex| rsz_render::mesh::MeshVertex {
                    position: vertex.position,
                    normal: vertex.normal,
                    uv: vertex.uv,
                })
                .collect();
            let mut model = PreparedModel::default();
            model.add_mesh(&vertices, &bed.mesh.indices, own);
            let id = renderer.resources.model(&place(3 + number));
            renderer.resources.supply_model(id, model);
            models.push(id);
            instances.push(land::placed(id, part.origin, false));
        }
        for id in &models {
            self.sources.insert(*id, Source::Rails(chunk));
        }
        let gpu = renderer.gpu.clone();
        let section = (!instances.is_empty()).then(|| renderer.scenery.add(&gpu, instances, &[]));
        let round = self.rails.put(chunk, level, models, section, passings);
        self.finish_round(renderer, round);
    }

    pub(super) fn take_tracks(&mut self, renderer: &mut Renderer, cell: Cell, part: TrackPart) {
        let (gpu, name) = (renderer.gpu.clone(), format!("tracks/{}/{}", cell.0, cell.1));
        if part.shown != self.shown {
            // an event has come between, and a later answer needn't come later
            self.ask_tracks(cell, 1.0);
            return;
        }
        let mut old = match self.tracks.remove(&cell) {
            Some(Kept::There(old)) => Some(old),
            _ => None,
        };
        if let Some(before) = old.take_if(|old| old.shown != part.shown) {
            // another set of tracks and wires, where else only their models are others
            let sections = [before.bed, before.steel_section, before.ballast_section];
            for section in sections.into_iter().flatten() {
                renderer.scenery.remove(section);
            }
        }
        let bed = renderer.resources.model(&format!("{name}/bed"));
        let steel = renderer.resources.model(&format!("{name}/steel"));
        let mut instances = Vec::new();
        let has_bed = part.bed.triangles() > 0;
        if has_bed {
            self.sources.insert(bed, Source::Tracks(cell));
            renderer.resources.supply_model(bed, part.bed);
            instances.push(land::placed(bed, part.origin, false));
        }
        for (model, skin, places) in part.sleepers {
            let Some((id, skins)) = self.sleeper(renderer, &model, skin.as_deref()) else {
                continue;
            };
            instances.extend(places.into_iter().map(|transform| Instance {
                skins,
                ..Instance::new(0, id, transform)
            }));
        }
        let ballast = renderer.resources.model(&format!("{name}/ballast"));
        let has_ballast = part.ballast.triangles() > 0;
        if has_ballast {
            self.sources.insert(ballast, Source::Tracks(cell));
            renderer.resources.supply_model(ballast, part.ballast);
        }
        let has_steel = part.steel.triangles() > 0;
        if has_steel {
            self.sources.insert(steel, Source::Tracks(cell));
            renderer.resources.supply_model(steel, part.steel);
        }
        let mut tracks = TrackCell {
            bed: match &old {
                Some(TrackCell {
                    bed: Some(section), ..
                }) => Some(*section),
                _ => Some(renderer.scenery.add(&gpu, instances, &part.wires)),
            },
            bed_model: has_bed.then_some(bed),
            ballast: has_ballast.then_some((ballast, part.origin)),
            ballast_section: old.as_ref().and_then(|old| old.ballast_section),
            steel: has_steel.then_some((steel, part.origin)),
            steel_section: old.and_then(|old| old.steel_section),
            shown: part.shown,
        };
        let eye = self.looked_from.unwrap_or_default();
        let whole = self.rails.is_whole(cell);
        show_steel(&gpu, renderer, &mut tracks, cell_distance(cell, eye), whole);
        self.tracks.insert(cell, Kept::There(tracks));
    }

    fn sleeper(
        &mut self,
        renderer: &mut Renderer,
        model: &str,
        skin: Option<&str>,
    ) -> Option<(ModelId, [Option<MaterialId>; 4])> {
        let path: Arc<str> = crate::content::models::model_file(&self.content.files, model)?.into();
        let folder: Arc<str> = crate::content::models::material_folder(model).into();
        let id = renderer.resources.model(&path);
        self.sources
            .entry(id)
            .or_insert_with(|| Source::Scenery(path, Arc::clone(&folder)));
        let specs = skin.map(|skin| self.content.materials.skins(&folder, skin));
        let skins = specs.map_or([None; 4], |specs| {
            self.book.skins(&mut renderer.resources, &specs, [false; 4])
        });
        Some((id, skins))
    }

    /// Takes over the state of the tracks, and keeps the blades of the switches nearby.
    pub(super) fn follow_tracks(&mut self, scene: &Scene, eye: DVec3) {
        let same = match (&self.track_state, &scene.tracks) {
            (None, None) => true,
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            _ => false,
        };
        if !same {
            let before = std::mem::replace(&mut self.track_state, scene.tracks.clone());
            let bent = |state: &Option<Arc<rsz_track::State>>| -> BTreeMap<TrackId, Lobes> {
                let tracks = state.iter().flat_map(|state| &state.tracks);
                tracks
                    .filter_map(|(id, state)| Some((*id, state.buckle?)))
                    .collect()
            };
            let (before, now) = (bent(&before), bent(&self.track_state));
            if before != now {
                self.ask_bent(before.into_keys().chain(now.into_keys()).collect());
            }
        }
        if !Arc::ptr_eq(&self.shown, &scene.shown) {
            self.follow_shown(&scene.shown);
        }
        if self.warmth.calls(&scene.weather, &self.rails.look) {
            self.ask_bent(Vec::new());
        }
        let near: Vec<TrackId> = self
            .content
            .network
            .near(eye, BLADES)
            .into_iter()
            .filter(|id| {
                let track = self.content.network.track(*id);
                track.is_some_and(|track| track.kind == TrackKind::Switch && track.look.is_some())
                    && land::is_shown(&self.shown, *id)
            })
            .collect();
        self.switches.retain(|id, _| near.contains(id));
        for id in near {
            let changed = self.track_state.as_ref().and_then(|state| state.tracks.get(&id));
            let blades = changed.map_or_else(|| self.content.network.blades(id), |state| state.blades);
            let Some(place) = self.content.network.track(id).map(|track| track.middle) else {
                continue;
            };
            let switch = self.switches.entry(id).or_insert(Switch {
                model: None,
                place,
                made: None,
                waits: false,
            });
            let before = switch.made.map(|(_, level)| level);
            let rails = self.reach.rails;
            let level = rails.map(|reach| reach.level(place.distance(eye) - 15.0, before.flatten()));
            // while they move there is always one on its way, and the next when it is there
            if !switch.waits && switch.made != Some((blades, level)) {
                (switch.waits, switch.made) = (true, Some((blades, level)));
                self.ask_blades(id, blades, level);
            }
        }
    }

    /// Takes over which tracks and wires events have hidden or shown, and has their squares made anew.
    fn follow_shown(&mut self, shown: &Arc<Shown>) {
        let before = std::mem::replace(&mut self.shown, Arc::clone(shown));
        self.wires.show(shown);
        let tracks: Vec<TrackId> = (shown.tracks.iter())
            .filter(|(track, seen)| before.tracks.get(track) != Some(seen))
            .map(|(track, _)| *track)
            .collect();
        let wires = (shown.wires.iter()).filter(|(wire, seen)| before.wires.get(wire) != Some(seen));
        let mut cells: HashSet<Cell> = wires
            .filter_map(|(wire, _)| self.content.wires.get(wire.0 as usize))
            .map(|span| land::cell_of((span.contact[0] + span.contact[1]) * 0.5))
            .collect();
        cells.extend((tracks.iter()).filter_map(|track| {
            let track = self.content.network.track(*track)?;
            Some(land::cell_of(track.middle))
        }));
        for cell in cells {
            if matches!(self.tracks.get(&cell), Some(Kept::There(_) | Kept::Asked)) {
                self.ask_tracks(cell, 1.0);
            }
        }
        if !tracks.is_empty() && self.reach.rails.is_some() {
            self.ask_bent(tracks);
        }
    }

    pub(super) fn add_switches(&mut self, eye: DVec3) {
        for (id, switch) in &self.switches {
            let Some(model) = switch.model.filter(|_| switch.place.distance(eye) < BLADES * 2.0) else {
                continue;
            };
            self.instances.push(Instance {
                id: ids::SWITCH | u64::from(id.0),
                ..land::placed(model, switch.place, true)
            });
        }
        for number in 0..self.tables.len() {
            let table = &mut self.tables[number];
            let id = table.track;
            let Some(track) = self.content.network.track(id) else {
                continue;
            };
            if track.middle.distance(eye) > self.reach.tracks || !land::is_shown(&self.shown, id) {
                continue;
            }
            if let Some(model) = table.model {
                let state = self.track_state.as_ref().and_then(|state| state.tracks.get(&id));
                let place = land::turned(track, state.and_then(|state| state.turn));
                self.instances
                    .push(Instance::new(ids::TABLE | u64::from(id.0), model, place));
            } else if !std::mem::replace(&mut table.asked, true) {
                self.ask_table(id);
            }
        }
    }
}

/// How far a square of the ground is from a place, metres.
fn ground_distance(plot: Plot, eye: DVec3) -> f64 {
    let side = rsz_scenery::CELL;
    let corner = (f64::from(plot.0) * side, f64::from(plot.1) * side);
    distance_to(corner, side, eye)
}

fn show_ranges(gpu: &Gpu, renderer: &mut Renderer, ground: &mut GroundSquare, away: f64) {
    for (id, origin, nearest, farthest, section) in &mut ground.parts {
        // the farthest corner of the square decides whether it is all too near
        let across = rsz_scenery::CELL * std::f64::consts::SQRT_2;
        let seen =
            away <= f64::from(*farthest) && (*nearest <= 0.0 || away + across * 0.5 > f64::from(*nearest));
        match (seen, *section) {
            (true, None) => {
                *section = Some(
                    renderer
                        .scenery
                        .add(gpu, vec![land::placed(*id, *origin, true)], &[]),
                );
            }
            (false, Some(old)) => {
                renderer.scenery.remove(old);
                *section = None;
            }
            _ => {}
        }
    }
}

/// Shows the plain forms of a square of tracks, unless the finer ones are `whole`.
fn show_steel(gpu: &Gpu, renderer: &mut Renderer, tracks: &mut TrackCell, away: f64, whole: bool) {
    match (whole, tracks.ballast, tracks.ballast_section) {
        (false, Some((id, origin)), None) => {
            let instances = vec![land::placed(id, origin, false)];
            tracks.ballast_section = Some(renderer.scenery.add(gpu, instances, &[]));
        }
        (true, _, Some(old)) => {
            renderer.scenery.remove(old);
            tracks.ballast_section = None;
        }
        _ => {}
    }
    let seen = !whole
        && away
            < if tracks.steel_section.is_some() {
                land::STEEL * SLACK
            } else {
                land::STEEL
            };
    match (seen, tracks.steel, tracks.steel_section) {
        (true, Some((id, origin)), None) => {
            tracks.steel_section = Some(
                renderer
                    .scenery
                    .add(gpu, vec![land::placed(id, origin, true)], &[]),
            );
        }
        (false, _, Some(old)) => {
            renderer.scenery.remove(old);
            tracks.steel_section = None;
        }
        _ => {}
    }
}
