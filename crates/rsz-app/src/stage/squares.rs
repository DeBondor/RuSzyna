// SPDX-License-Identifier: MPL-2.0
//! The squares of ground, the cells of tracks and the blades of the switches: which are kept, and how they get to the card.

use super::*;

impl Stage {
    pub(super) fn keep_ground(&mut self, renderer: &mut Renderer, eye: DVec3) {
        let away = |square: Square| {
            let side = rsz_scenery::CELL;
            distance_to(
                (f64::from(square.0) * side, f64::from(square.1) * side),
                side,
                eye,
            )
        };
        let far = self.reach.ground * SLACK;
        self.ground.retain(|square, kept| {
            let stays = away(*square) < far;
            if !stays && let Kept::There(ground) = kept {
                for (.., section) in &ground.parts {
                    section
                        .iter()
                        .for_each(|section| renderer.scenery.remove(*section));
                }
            }
            stays || matches!(kept, Kept::Asked)
        });
        let wanted: Vec<(Square, f64)> = self
            .ground_squares
            .iter()
            .map(|square| (*square, away(*square)))
            .filter(|(square, away)| *away < self.reach.ground && !self.ground.contains_key(square))
            .collect();
        for (square, away) in wanted {
            self.ground.insert(square, Kept::Asked);
            self.ask_ground(square, away as f32);
        }
        // what is only seen from some distances comes and goes with the camera
        let gpu = renderer.gpu.clone();
        for (square, kept) in &mut self.ground {
            if let Kept::There(ground) = kept {
                show_ranges(&gpu, renderer, ground, away(*square));
            }
        }
    }

    pub(super) fn take_ground(&mut self, renderer: &mut Renderer, square: Square, parts: Vec<GroundPart>) {
        let mut ground = GroundSquare { parts: Vec::new() };
        let old = self.ground.remove(&square);
        for (number, part) in parts.into_iter().enumerate() {
            let id = renderer
                .resources
                .model(&format!("ground/{}/{}/{number}", square.0, square.1));
            self.sources.insert(id, Source::Ground(square));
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
        let side = rsz_scenery::CELL;
        let corner = (f64::from(square.0) * side, f64::from(square.1) * side);
        let eye = self.looked_from.unwrap_or_default();
        let gpu = renderer.gpu.clone();
        show_ranges(&gpu, renderer, &mut ground, distance_to(corner, side, eye));
        self.ground.insert(square, Kept::There(ground));
    }

    pub(super) fn keep_tracks(&mut self, renderer: &mut Renderer, eye: DVec3) {
        let far = self.reach.tracks * SLACK;
        self.tracks.retain(|cell, kept| {
            let stays = cell_distance(*cell, eye) < far;
            if !stays && let Kept::There(tracks) = kept {
                for section in [tracks.bed, tracks.steel_section].into_iter().flatten() {
                    renderer.scenery.remove(section);
                }
            }
            stays || matches!(kept, Kept::Asked)
        });
        let cells: HashSet<Cell> = self
            .lines
            .tracks
            .keys()
            .chain(self.lines.wires.keys())
            .copied()
            .collect();
        for cell in cells {
            let away = cell_distance(cell, eye);
            if away < self.reach.tracks && !self.tracks.contains_key(&cell) {
                self.tracks.insert(cell, Kept::Asked);
                self.ask_tracks(cell, away as f32);
            }
        }
        let gpu = renderer.gpu.clone();
        for (cell, kept) in &mut self.tracks {
            if let Kept::There(tracks) = kept {
                show_steel(&gpu, renderer, tracks, cell_distance(*cell, eye));
            }
        }
    }

    pub(super) fn take_tracks(&mut self, renderer: &mut Renderer, cell: Cell, part: TrackPart) {
        let (gpu, name) = (renderer.gpu.clone(), format!("tracks/{}/{}", cell.0, cell.1));
        let old = match self.tracks.remove(&cell) {
            Some(Kept::There(old)) => Some(old),
            _ => None,
        };
        let bed = renderer.resources.model(&format!("{name}/bed"));
        let steel = renderer.resources.model(&format!("{name}/steel"));
        let mut instances = Vec::new();
        if part.bed.triangles() > 0 {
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
        let has_steel = part.steel.triangles() > 0;
        if has_steel {
            self.sources.insert(steel, Source::Tracks(cell));
            renderer.resources.supply_model(steel, part.steel);
        }
        let mut tracks = TrackCell {
            bed: match old {
                Some(TrackCell {
                    bed: Some(section), ..
                }) => Some(section),
                _ => Some(renderer.scenery.add(&gpu, instances, &part.wires)),
            },
            steel: has_steel.then_some((steel, part.origin)),
            steel_section: old.and_then(|old| old.steel_section),
        };
        let eye = self.looked_from.unwrap_or_default();
        show_steel(&gpu, renderer, &mut tracks, cell_distance(cell, eye));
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
            self.book.skins(&mut renderer.resources, &specs)
        });
        Some((id, skins))
    }

    /// Takes over the state of the switches, and keeps the blades of those nearby.
    pub(super) fn follow_tracks(&mut self, scene: &Scene, eye: DVec3) {
        let same = match (&self.track_state, &scene.tracks) {
            (None, None) => true,
            (Some(old), Some(new)) => Arc::ptr_eq(old, new),
            _ => false,
        };
        let mut moved: HashSet<TrackId> = HashSet::new();
        if !same {
            let before = self.track_state.take();
            if let Some(state) = &scene.tracks {
                Arc::make_mut(&mut self.network).restore(state);
                moved.extend(state.tracks.keys());
            } else {
                self.network = Arc::new(self.content.network.clone());
            }
            moved.extend(before.iter().flat_map(|state| state.tracks.keys()));
            self.track_state.clone_from(&scene.tracks);
        }
        let near: Vec<TrackId> = self
            .network
            .near(eye, BLADES)
            .into_iter()
            .filter(|id| {
                let track = self.network.track(*id);
                track
                    .is_some_and(|track| track.kind == rsz_scenery::TrackKind::Switch && track.look.is_some())
            })
            .collect();
        self.switches.retain(|id, _| near.contains(id));
        for id in near {
            let version = match self.switches.get_mut(&id) {
                Some(_) if !moved.contains(&id) => continue,
                Some(switch) => {
                    switch.version += 1;
                    switch.version
                }
                None => {
                    let new = Switch {
                        version: 0,
                        model: None,
                        place: DVec3::ZERO,
                    };
                    self.switches.insert(id, new);
                    0
                }
            };
            self.ask_blades(id, version, 0.0);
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
    }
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
                        .add(gpu, vec![land::placed(*id, *origin, false)], &[]),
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

fn show_steel(gpu: &Gpu, renderer: &mut Renderer, tracks: &mut TrackCell, away: f64) {
    let seen = away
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
