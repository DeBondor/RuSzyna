// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/materialdata.cpp, model/material.cpp in where files are looked for
//! What the names of materials stand for: `.mat` files and bare textures, found on any thread and each read once.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};

use rsz_core::Rng;
use rsz_core::glam::Vec2;
use rsz_model::{
    Conditions, Material, MaterialFile, MaterialName, Skins, TEXTURE_EXTENSIONS, material_name, search_paths,
};
use rsz_text::Diagnostics;
use rsz_texture::TextureName;
use rsz_vfs::Vfs;

/// The side of the small picture holes are looked for in, pixels.
const SMALL: u32 = 32;

/// A material with the files of its textures.
#[derive(Clone, Debug, PartialEq)]
pub struct MaterialSpec {
    /// What it is known by.
    pub name: String,
    /// What it says.
    pub material: Material,
    /// The file of each texture, by the name the material has for it. Nothing for one which isn't there.
    pub textures: HashMap<String, Option<String>>,
}

impl MaterialSpec {
    /// The file of the first texture, that of the colour.
    pub fn colour_texture(&self) -> Option<&str> {
        let binding = self
            .material
            .texture(0, "diffuse")
            .or_else(|| self.material.textures.first())?;
        let name = self.material.texture_name(binding, 0);
        self.textures.get(name)?.as_deref()
    }
}

type Found = Option<Arc<MaterialSpec>>;

/// The side of the picture clear texels are looked for in, pixels.
const FINE: u32 = 128;
/// A texel less opaque than this has something clear in it, 0 to 255.
const CLEAR: u8 = 250;

/// How opaque a texture is, coarsely.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opacity {
    width: u32,
    /// Row by row, the top one first.
    texels: Vec<u8>,
}

impl Opacity {
    /// Of a small picture of the texture. Nothing when all of it is opaque.
    pub fn of(image: &rsz_texture::Image) -> Option<Self> {
        let texels: Vec<u8> = image
            .rgba
            .as_chunks::<4>()
            .0
            .iter()
            .map(|texel| texel[3])
            .collect();
        let has_clear = image.width > 0 && texels.iter().any(|texel| *texel < CLEAR);
        has_clear.then_some(Self {
            width: image.width,
            texels,
        })
    }

    /// Whether nothing clear is at a place of the texture, which repeats; `v` counts from the bottom.
    fn is_opaque_at(&self, uv: Vec2) -> bool {
        let height = self.texels.len() as u32 / self.width;
        let at = (uv - uv.floor()) * Vec2::new(self.width as f32, height as f32);
        let column = (at.x as u32).min(self.width - 1);
        let row = height.saturating_sub(1).saturating_sub(at.y as u32);
        let texel = self.texels.get((row * self.width + column) as usize);
        texel.is_some_and(|texel| *texel >= CLEAR)
    }

    /// Whether a triangle with these places in the texture shows nothing clear.
    pub fn is_opaque_in(&self, [a, b, c]: [Vec2; 3]) -> bool {
        if !(a.is_finite() && b.is_finite() && c.is_finite()) {
            return false;
        }
        let span = (b - a).abs().max((c - a).abs()).max((c - b).abs()).max_element();
        // a point for each texel, but for a triangle over which the texture repeats all of it is looked at
        if span >= 1.0 {
            return false;
        }
        let steps = ((span * self.width as f32).ceil() as u32).clamp(1, FINE);
        (0..=steps).all(|u| {
            (0..=steps - u).all(|v| {
                let (u, v) = (u as f32 / steps as f32, v as f32 / steps as f32);
                // a little inside, for the corners lie on the edge of the next patch
                let place = a + (b - a) * u + (c - a) * v;
                self.is_opaque_at(place.lerp((a + b + c) / 3.0, 0.02))
            })
        })
    }
}

/// Finds materials. Shared by all threads which load.
pub struct Materials {
    files: Vfs,
    conditions: RwLock<Conditions>,
    /// What the sets in brackets in the files are drawn by.
    seed: u64,
    diagnostics: Arc<Diagnostics>,
    known: Mutex<HashMap<(String, String), Found>>,
    /// Those of them whose files have something for a season or a weather.
    changing: Mutex<HashSet<(String, String)>>,
    /// Whether the texture of a file has holes one sees through.
    holes: Mutex<HashMap<String, bool>>,
    opacities: Mutex<HashMap<String, Option<Arc<Opacity>>>>,
    missing: Mutex<Vec<String>>,
    /// How many of the names missed since the loading may still go into the log.
    to_log: AtomicU32,
}

/// So many names nothing is found for are written into the log after the loading.
const LOGGED: u32 = 200;

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Whether a name is the word for nothing, or made by a script, so that no file is missing.
fn needs_no_file(name: &str) -> bool {
    match material_name(name) {
        MaterialName::File(name) => name.is_empty() || name == "none",
        MaterialName::Generated(_) => true,
    }
}

/// Where the file of a texture is.
pub fn texture_file(files: &Vfs, folder: &str, name: &str) -> Option<String> {
    let name = TextureName::parse(name)?.path.replace('\\', "/");
    let MaterialName::File(name) = material_name(&name) else {
        return None;
    };
    search_paths(folder, &name).iter().find_map(|path| {
        let extensions = TEXTURE_EXTENSIONS.iter();
        let mut paths = extensions.map(|extension| format!("{path}.{extension}"));
        paths.find(|path| files.find(path).is_some())
    })
}

impl Materials {
    /// For a season and a weather.
    pub fn new(files: Vfs, conditions: Conditions, diagnostics: Arc<Diagnostics>) -> Self {
        Self {
            files,
            conditions: RwLock::new(conditions),
            seed: 0,
            diagnostics,
            known: Mutex::default(),
            changing: Mutex::default(),
            holes: Mutex::default(),
            opacities: Mutex::default(),
            missing: Mutex::default(),
            to_log: AtomicU32::new(0),
        }
    }

    /// The same with other draws: where a file has several names in brackets, one is taken for the whole game. It goes by this number and
    /// the path of the file, so that it doesn't matter which thread reads it, when, and how often.
    #[must_use]
    pub fn with_seed(mut self, seed: u64) -> Self {
        self.seed = seed;
        self
    }

    /// The material of a name found in a model, a scenery or a skin. `folder` is where it is looked for first, with a slash at
    /// the end.
    pub fn find(&self, folder: &str, name: &str) -> Option<Arc<MaterialSpec>> {
        let key = (folder.to_owned(), name.to_owned());
        if let Some(found) = lock(&self.known).get(&key) {
            return found.clone();
        }
        // two threads may read the same file at once, which does no harm
        loop {
            let conditions = self.conditions();
            let found = self.read(folder, name, &conditions).map(Arc::new);
            let mut known = lock(&self.known);
            // the season may have changed in between
            if self.conditions() != conditions {
                continue;
            }
            known.insert(key, found.clone());
            drop(known);
            if found.is_none() && !needs_no_file(name) {
                self.miss(name);
            }
            return found;
        }
    }

    /// The season and the weather materials are taken for.
    pub fn conditions(&self) -> Conditions {
        *self.conditions.read().unwrap_or_else(PoisonError::into_inner)
    }

    /// Takes them for another season or weather from now on. Gives those found already which are others now, each before and after; the
    /// files which have nothing for a season or a weather aren't read again.
    pub fn change(&self, conditions: Conditions) -> Vec<(Arc<MaterialSpec>, Arc<MaterialSpec>)> {
        {
            // nobody puts anything in meanwhile
            let _known = lock(&self.known);
            *self.conditions.write().unwrap_or_else(PoisonError::into_inner) = conditions;
        }
        let keys: Vec<(String, String)> = lock(&self.changing).iter().cloned().collect();
        let mut changed = Vec::new();
        for key in keys {
            let Some(new) = self.read(&key.0, &key.1, &conditions) else {
                continue;
            };
            let mut known = lock(&self.known);
            if let Some(Some(found)) = known.get_mut(&key)
                && **found != new
            {
                let new = Arc::new(new);
                changed.push((std::mem::replace(found, Arc::clone(&new)), new));
            }
        }
        changed
    }

    fn read(&self, folder: &str, name: &str, conditions: &Conditions) -> Option<MaterialSpec> {
        if name.starts_with("make:") {
            return Some(crate::displays::made::material(name));
        }
        if needs_no_file(name) {
            return None;
        }
        let whole = name;
        let MaterialName::File(name) = material_name(whole) else {
            return None;
        };
        let (path, material) = match MaterialFile::find(&self.files, folder, &name, &self.diagnostics).ok()? {
            Some((path, file)) => {
                let mut dice = Rng::named(self.seed, &path.to_ascii_lowercase());
                let material = file.resolve(conditions, Some(&mut dice));
                if file.depends_on_season() || file.depends_on_weather() {
                    lock(&self.changing).insert((folder.to_owned(), whole.to_owned()));
                }
                (path, material)
            }
            None => {
                let file = texture_file(&self.files, folder, &name)?;
                // the letters after a colon say how the texture is taken, and stay with it. Behind an extension they went with that
                let of = match whole.rsplit_once(':') {
                    Some((_, letters)) if !letters.contains(['/', '\\']) => format!("{file}:{letters}"),
                    _ => file.clone(),
                };
                (file, Material::of_texture(of))
            }
        };
        // the textures of a file are looked for beside it, too
        let beside = path.rfind('/').map_or("", |slash| &path[..=slash]);
        let mut textures = HashMap::new();
        for name in material.textures.iter().flat_map(|binding| &binding.names) {
            let file =
                texture_file(&self.files, folder, name).or_else(|| texture_file(&self.files, beside, name));
            if file.is_none() && !needs_no_file(name) {
                self.miss(name);
            }
            textures.insert(name.clone(), file);
        }
        Some(MaterialSpec {
            name: path,
            material,
            textures,
        })
    }

    /// The materials of a skin, for the up to four places a model has for them.
    pub fn skins(&self, folder: &str, name: &str) -> [Option<Arc<MaterialSpec>>; 4] {
        let mut found = [const { None }; 4];
        if needs_no_file(name) && !name.contains('|') && !name.starts_with("make:") {
            return found;
        }
        let skins = Skins::find(folder, name, |path| self.files.find(path).is_some());
        for (place, name) in found.iter_mut().zip(&skins.names) {
            *place = self.find(folder, name);
        }
        found
    }

    /// Whether one can see through a good part of what a material covers: leaves, wire fences, painted figures.
    pub fn has_holes(&self, spec: &MaterialSpec) -> bool {
        let Some(path) = spec.colour_texture() else {
            return false;
        };
        if let Some(known) = lock(&self.holes).get(path) {
            return *known;
        }
        let small = self.files.find(path).and_then(|file| {
            rsz_texture::thumbnail_file(&file.disk_path(), SMALL, &rsz_texture::Options::default()).ok()
        });
        let holes = small.is_some_and(|image| {
            let texels = image.rgba.as_chunks::<4>().0;
            let clear = texels.iter().filter(|texel| texel[3] < 100).count();
            clear * 6 > texels.len()
        });
        lock(&self.holes).insert(path.to_owned(), holes);
        holes
    }

    /// How opaque the first texture of a material is. Nothing when all of it is, or it can't be read.
    pub fn opacity(&self, spec: &MaterialSpec) -> Option<Arc<Opacity>> {
        let path = spec.colour_texture()?;
        if let Some(known) = lock(&self.opacities).get(path) {
            return known.clone();
        }
        let small = self.files.find(path).and_then(|file| {
            rsz_texture::thumbnail_file(&file.disk_path(), FINE, &rsz_texture::Options::default()).ok()
        });
        let made = small.and_then(|image| Opacity::of(&image)).map(Arc::new);
        lock(&self.opacities).insert(path.to_owned(), made.clone());
        made
    }

    /// Keeps a name nothing was found for. After the loading nobody asks for them any more, so they go into the log at once.
    fn miss(&self, name: &str) {
        let left = |left: u32| left.checked_sub(1);
        if self
            .to_log
            .try_update(Ordering::Relaxed, Ordering::Relaxed, left)
            .is_ok()
        {
            tracing::warn!("there is no file for {name}");
        } else {
            lock(&self.missing).push(name.to_owned());
        }
    }

    /// Names nothing was found for while loading. From here on they are written into the log.
    pub fn take_missing(&self) -> Vec<String> {
        self.to_log.store(LOGGED, Ordering::Relaxed);
        let mut missing = std::mem::take(&mut *lock(&self.missing));
        missing.sort();
        missing.dedup();
        missing
    }
}

#[cfg(test)]
mod tests {
    use rsz_vfs::{Layer, LayerSource};

    use super::*;

    #[test]
    fn letters_after_a_name_are_no_part_of_the_file() {
        let folder = tempfile::tempdir().expect("a folder");
        let textures = folder.path().join("textures/peron");
        std::fs::create_dir_all(&textures).expect("a folder in it");
        std::fs::write(textures.join("edge.dds"), "").expect("a texture");
        // the original doesn't find a material by a name with letters either
        std::fs::write(textures.join("edge.mat"), "texture1: other").expect("a material");
        std::fs::write(textures.join("wall.dds"), "").expect("a texture without a material");
        let layer = Layer::scan(LayerSource::installation(folder.path())).expect("a layer");
        let files = Vfs::new(vec![layer.into()]).expect("one layer");
        let materials = Materials::new(files, Conditions::default(), Arc::default());
        for (name, file) in [("peron/edge:#", "edge"), ("Peron\\Wall.tga:st", "wall")] {
            let spec = materials.find("", name).expect("it is there");
            let file = format!("textures/peron/{file}.dds");
            assert_eq!(spec.colour_texture(), Some(&*file), "{name}");
            let binding = spec.material.texture(0, "diffuse").expect("a texture");
            let taken = TextureName::parse(spec.material.texture_name(binding, 0)).expect("its name");
            let wanted = TextureName::parse(name).expect("the name asked for");
            assert_eq!(taken.traits, wanted.traits, "{name}");
        }
        assert_eq!(materials.take_missing(), Vec::<String>::new());
    }

    #[test]
    fn a_material_changes_with_the_season_and_the_weather() {
        use rsz_model::{Season, Weather};
        let folder = tempfile::tempdir().expect("a folder");
        let textures = folder.path().join("textures");
        std::fs::create_dir_all(&textures).expect("a folder in it");
        for name in ["green", "yellow", "white", "wet"] {
            std::fs::write(textures.join(format!("{name}.dds")), "").expect("a texture");
        }
        let file =
            "texture1: green autumn: { texture1: yellow } rain: { texture1: wet } snow: { texture1: white }";
        std::fs::write(textures.join("leaves.mat"), file).expect("a material");
        std::fs::write(textures.join("wall.mat"), "texture1: green").expect("a material");
        let layer = Layer::scan(LayerSource::installation(folder.path())).expect("a layer");
        let files = Vfs::new(vec![layer.into()]).expect("one layer");
        let summer = Conditions {
            season: Season::Summer,
            weather: Weather::Clear,
            snow_textures: true,
        };
        let materials = Materials::new(files, summer, Arc::default());
        let (leaves, wall) = (materials.find("", "leaves"), materials.find("", "wall"));
        let mut was = leaves.expect("it is there");
        assert_eq!(was.colour_texture(), Some("textures/green.dds"));
        for (season, weather, snow_textures, file) in [
            (Season::Autumn, Weather::Clear, true, "yellow"),
            (Season::Autumn, Weather::Rain, true, "wet"),
            (Season::Winter, Weather::Snow, true, "white"),
            (Season::Winter, Weather::Snow, false, "green"),
        ] {
            let changed = materials.change(Conditions {
                season,
                weather,
                snow_textures,
            });
            let [(old, new)] = &changed[..] else {
                panic!("{} changed", changed.len());
            };
            assert!(Arc::ptr_eq(old, &was), "what was found before");
            assert_eq!(new.colour_texture(), Some(&*format!("textures/{file}.dds")));
            let found = materials.find("", "leaves").expect("it is there");
            assert!(Arc::ptr_eq(new, &found), "and who asks now gets the new one");
            was = found;
        }
        let same = materials.change(Conditions {
            season: Season::Summer,
            weather: Weather::Snow,
            snow_textures: false,
        });
        assert!(same.is_empty(), "nothing is another one: {same:?}");
        let other = materials.find("", "wall").expect("it is there");
        assert!(Arc::ptr_eq(&wall.expect("it is there"), &other));
    }

    #[test]
    fn a_set_in_brackets_is_drawn_once_for_a_game() {
        let folder = tempfile::tempdir().expect("a folder");
        let textures = folder.path().join("textures");
        std::fs::create_dir_all(&textures).expect("a folder in it");
        for name in ["a", "b", "c"] {
            std::fs::write(textures.join(format!("{name}.dds")), "").expect("a texture");
        }
        std::fs::write(textures.join("lot.mat"), "texture1: [ a b c ]").expect("a material");
        let layer = Layer::scan(LayerSource::installation(folder.path())).expect("a layer");
        let files = Vfs::new(vec![layer.into()]).expect("one layer");
        let drawn = |seed: u64| {
            let materials = Materials::new(files.clone(), Conditions::default(), Arc::default());
            let spec = materials.with_seed(seed).find("", "lot").expect("it is there");
            spec.colour_texture().expect("one of them").to_owned()
        };
        let all: std::collections::BTreeSet<String> = (0..40).map(drawn).collect();
        assert_eq!(all.len(), 3, "{all:?}");
        assert_eq!(drawn(7), drawn(7));
    }

    #[test]
    fn a_roof_is_whole_though_its_texture_has_a_window() {
        // the upper right quarter is glass
        let mut rgba = Vec::new();
        for row in 0..64 {
            for column in 0..64 {
                rgba.extend([90, 90, 90, if row < 32 && column >= 32 { 90 } else { 255 }]);
            }
        }
        let image = rsz_texture::Image {
            width: 64,
            height: 64,
            rgba,
        };
        let opacity = Opacity::of(&image).expect("there is glass");
        let triangle =
            |x: f32, y: f32, side: f32| [Vec2::new(x, y), Vec2::new(x + side, y), Vec2::new(x, y + side)];
        assert!(opacity.is_opaque_in(triangle(0.0, 0.0, 0.5)));
        assert!(
            opacity.is_opaque_in(triangle(0.0, 0.5, 0.5)),
            "`v` counts from the bottom"
        );
        assert!(opacity.is_opaque_in(triangle(3.0, -2.0, 0.5)), "it repeats");
        assert!(!opacity.is_opaque_in(triangle(0.6, 0.6, 0.1)));
        assert!(
            !opacity.is_opaque_in(triangle(0.1, 0.4, 0.7)),
            "a part of it is glass"
        );
        assert!(!opacity.is_opaque_in(triangle(0.0, 0.0, 2.0)));
        let solid = rsz_texture::Image {
            rgba: vec![255; 64 * 64 * 4],
            ..image
        };
        assert!(Opacity::of(&solid).is_none());
    }
}
