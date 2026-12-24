// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/Texture.cpp (make_from_script), vehicle/dynamic/destinations.cpp (update_script_destination, draw_script_texture)
//! The textures named `make:<script>?<parameters>`: signs with the destination and the boards of stations. The renderer asks for one when
//! it is seen, and only then its script runs. The last picture stays with whoever drew it, for the card may forget it.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::Instant;

use rsz_model::Material;
use rsz_pyhost::Values;
use rsz_pyhost::signs::MadeTexture;
use rsz_pyhost::state::Journey;
use rsz_render::{PreparedTexture, Resources, TextureId};
use rsz_script::screen::signs::ScriptTexture;

use super::artists::{Artist, Artists};
use crate::content::materials::MaterialSpec;

/// Pictures kept, at most; those which weren't asked for the longest go.
const KEPT: usize = 256;

/// Who can draw a texture.
enum Recipe {
    Python(MadeTexture),
    Script(ScriptTexture),
}

struct Made {
    recipe: Recipe,
    /// The textures of the renderer: one name may be asked for with other letters after it.
    textures: Vec<TextureId>,
    artist: Option<Artist>,
    has_picture: bool,
    /// It was told what to draw at least once.
    is_told: bool,
    /// It is drawn again and again while it is seen; nothing for once.
    frames: Option<i32>,
    asked: u64,
}

/// The textures made by scripts.
#[derive(Default)]
pub struct MadeTextures {
    by_name: HashMap<Arc<str>, Made>,
    by_artist: HashMap<Artist, Arc<str>>,
    count: u64,
}

fn recipe_of(name: &str) -> Option<Recipe> {
    let script = ScriptTexture::parse(name).map(Recipe::Script);
    script.or_else(|| MadeTexture::parse(name).map(Recipe::Python))
}

impl Made {
    fn values(&self, journeys: &BTreeMap<String, Arc<Journey>>) -> Values {
        let vehicle = match &self.recipe {
            Recipe::Python(made) => made.timetable_of(),
            Recipe::Script(made) => made.timetable_of(),
        };
        let journey = vehicle.and_then(|vehicle| journeys.get(&vehicle.to_lowercase()));
        match &self.recipe {
            Recipe::Python(made) => made.values(journey.map(|journey| &**journey)),
            Recipe::Script(made) => made.values(journey.map(|journey| &**journey)),
        }
    }
}

impl MadeTextures {
    /// The renderer asks for a texture, for it is seen `distance` metres away. Until it is drawn it is grey. Returns who has drawn it
    /// already, if the card has only forgotten it.
    pub fn ask(
        &mut self,
        artists: &mut Artists,
        resources: &mut Resources,
        id: TextureId,
        name: &Arc<str>,
        distance: f32,
    ) -> Option<Artist> {
        self.count += 1;
        if let Some(known) = self.by_name.get_mut(name) {
            known.asked = self.count;
            if !known.textures.contains(&id) {
                known.textures.push(id);
            }
            if !known.has_picture {
                resources.supply_texture(id, grey());
            }
            return known.artist.filter(|_| known.has_picture);
        }
        let Some(recipe) = recipe_of(name) else {
            tracing::warn!("{name}: no script makes this texture");
            resources.texture_missing(id);
            return None;
        };
        self.make_room(artists);
        let artist = match &recipe {
            Recipe::Python(made) => artists.add_python(made.request(1.0 / (1.0 + distance.max(0.0)))),
            Recipe::Script(made) => artists.add_script(made.request(0)),
        };
        if let Some(artist) = artist {
            self.by_artist.insert(artist, Arc::clone(name));
        }
        resources.supply_texture(id, grey());
        let made = Made {
            recipe,
            textures: vec![id],
            artist,
            has_picture: false,
            is_told: false,
            frames: None,
            asked: self.count,
        };
        self.by_name.insert(Arc::clone(name), made);
        None
    }

    /// A sign which is seen now: one in Lua or WebAssembly follows the timetable, as often as it asks.
    pub fn see_sign(&mut self, name: &str, frames: i32) {
        if let Some(made) = self.by_name.get_mut(name) {
            made.frames = Some(frames);
            self.count += 1;
            made.asked = self.count;
        }
    }

    fn make_room(&mut self, artists: &Artists) {
        while self.by_name.len() >= KEPT {
            let oldest = self.by_name.iter().min_by_key(|(_, made)| made.asked);
            let Some(name) = oldest.map(|(name, _)| Arc::clone(name)) else {
                return;
            };
            if let Some(artist) = self.by_name.remove(&name).and_then(|made| made.artist) {
                artists.remove(artist);
                self.by_artist.remove(&artist);
            }
        }
    }

    /// Tells the scripts what to draw. `due` are those in Python who ask.
    pub fn tell(
        &mut self,
        artists: &Artists,
        due: &[Artist],
        journeys: &BTreeMap<String, Arc<Journey>>,
        now: Instant,
    ) {
        for (artist, name) in &self.by_artist {
            let Some(made) = self.by_name.get_mut(name) else {
                continue;
            };
            let wants = match artist {
                Artist::Python(_) => due.contains(artist),
                Artist::Script(_) => !made.is_told || made.frames.is_some() && artists.is_due(*artist),
            };
            if wants {
                artists.submit(*artist, Arc::new(made.values(journeys)), Vec::new(), now);
                made.is_told = true;
            }
            // whoever sees it still says so before the next time
            made.frames = None;
        }
    }

    /// A picture is ready. It comes back when it isn't of these.
    pub fn take(
        &mut self,
        resources: &mut Resources,
        artist: Artist,
        picture: PreparedTexture,
    ) -> Option<PreparedTexture> {
        let Some(made) = self
            .by_artist
            .get(&artist)
            .and_then(|name| self.by_name.get_mut(name))
        else {
            return Some(picture);
        };
        made.has_picture = true;
        if let [others @ .., last] = made.textures.as_slice() {
            for id in others {
                resources.supply_texture(*id, picture.clone());
            }
            resources.supply_texture(*last, picture);
        }
        None
    }

    /// The card was lost: the textures are asked for anew. Returns who drew them.
    pub fn forget_card(&mut self) -> Vec<Artist> {
        self.by_name.clear();
        self.by_artist.drain().map(|(artist, _)| artist).collect()
    }

    /// Those who draw and have no picture yet.
    pub fn waiting(&self) -> impl Iterator<Item = Artist> {
        let waiting = self.by_name.values().filter(|made| !made.has_picture);
        waiting.filter_map(|made| made.artist)
    }

    /// Who draws, with the names of the textures.
    pub fn artists(&self) -> impl Iterator<Item = (Artist, &str)> {
        self.by_artist.iter().map(|(artist, name)| (*artist, &**name))
    }
}

/// The material of a texture which a script makes, as if there was a file of its name.
pub fn material(name: &str) -> MaterialSpec {
    // the letters after the last colon of a file say how it repeats and are put behind it again; here they are a part of the name
    let file = match name.rsplit_once(':') {
        Some((file, rest)) if !rest.contains(['/', '\\']) => file,
        _ => name,
    };
    MaterialSpec {
        name: name.to_owned(),
        material: Material::of_texture(name),
        textures: HashMap::from([(name.to_owned(), Some(file.to_owned()))]),
    }
}

/// What is shown until the script has drawn, as in the original.
fn grey() -> PreparedTexture {
    PreparedTexture::plain([0xc0, 0xc0, 0xc0, 0xff])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_tells_who_draws() {
        assert!(matches!(
            recipe_of("make:scripts/tablica_pti?peron=1&godzina=\"23:20\""),
            Some(Recipe::Python(_))
        ));
        assert!(matches!(
            recipe_of("make:scripts/board.lua?a=1"),
            Some(Recipe::Script(_))
        ));
        assert!(recipe_of("make:../outside?a=1").is_none());
        assert!(recipe_of("textures/a.dds").is_none());
    }
}
