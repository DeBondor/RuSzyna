// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/TreeGenXModels.cpp, and the use of world/trees/treeclassic.h in
// simulation/simulationstateserializer.cpp
//! The generated trees (`rsz-trees`) of a scenery: those it names as models `treegenx/...`, and with the setting for it those which stand for
//! the old flat trees. All of them are grown while the scenery loads, on all processors, and kept in the folder of the player; the
//! stage fetches their triangles from there on its own threads.

use std::collections::HashMap;
use std::io;
use std::sync::Arc;

use rsz_model::eu07m::Rigged;
use rsz_model::rig::Rig;
use rsz_model::{Material, Slot, Surface, TextureBinding};
use rsz_render::PreparedTexture;
use rsz_scenery::{Entry, Item, Model};
use rsz_text::{FileBytes, Files};
use rsz_texture::{ColorSpace, Texture};
use rsz_trees::{Image, PoolSettings, TreeCache, TreeMaterial, TreeMaterialKind, TreeOptions, TreeStock};
use rsz_vfs::{UserDir, Vfs};

use super::Watch;
use super::materials::MaterialSpec;
use super::models::{LoadedModel, ModelInfo};

/// The folder of the trees in that of the cache.
const FOLDER: &str = "trees";
/// What the names of the pictures of trees begin with.
const PICTURE: &str = "grown|";
/// Behind the name of a material on something without thickness.
const BOTH_SIDES: &str = "|both";
/// The trunk one bumps into: that of the third level, which has some tens of triangles.
const SOLID: &str = "lod2_bark";
/// What the text of a scenery has in the place of the old flat trees: a folder nobody has.
const CLASSIC: &str = "treegenx_classic/";
/// The folder the files of sceneries are included from.
const ROOT: &str = "scenery/";

/// How a material of a generated tree is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Look {
    /// It sways.
    pub wind: bool,
    /// The sun shines through.
    pub translucent: bool,
    /// Both sides are seen.
    pub both_sides: bool,
}

/// What a species is drawn with, by the names in its models.
#[derive(Default)]
struct Dress {
    materials: Vec<(String, Option<Arc<MaterialSpec>>)>,
    looks: Arc<HashMap<String, Look>>,
}

/// The generated trees of a scenery.
pub struct Trees {
    stock: TreeStock,
    dresses: HashMap<String, Dress>,
}

impl Trees {
    /// Grows the trees `named` names. Nothing if none of them is one.
    pub fn grow<'n>(
        files: &Vfs,
        named: impl Iterator<Item = &'n str>,
        options: &TreeOptions,
        year_day: u16,
        kept: Option<&UserDir>,
        watch: &Watch,
    ) -> Option<Self> {
        let mut names: Vec<&str> = named.filter(|name| rsz_trees::is_tree_model(name)).collect();
        names.sort_unstable();
        names.dedup();
        if names.is_empty() {
            return None;
        }
        let start = std::time::Instant::now();
        let folder = kept.and_then(|kept| {
            let folder = kept.subfolder(FOLDER);
            folder
                .inspect_err(|error| tracing::warn!("trees aren't kept: {error}"))
                .ok()
        });
        let cache = folder.map(|folder| TreeCache::new(folder, rsz_trees::DEFAULT_MAX_BYTES));
        let made_as = options.made_as(year_day.into());
        let stopped = || watch.is_stopped();
        let (stock, report) = TreeStock::new(&names, made_as, Some(files), cache, &stopped);
        for (name, error) in &report.failed {
            tracing::warn!("the trees {name} are left out: {error}");
        }
        for warning in &report.warnings {
            tracing::warn!("{warning}");
        }
        if let Some(why) = &report.not_kept {
            tracing::warn!("trees can't be kept and stay in memory: {why}");
        }
        tracing::info!(
            cached = report.cached,
            grown = report.grown,
            season = rsz_trees::season_name(made_as.time),
            "generated trees: {:.2} s",
            start.elapsed().as_secs_f64()
        );
        let dresses = stock
            .materials()
            .map(|(species, materials)| (species.to_owned(), Dress::of(species, materials, options)))
            .collect();
        (!stock.is_empty()).then_some(Self { stock, dresses })
    }

    /// The name a tree is known by, for a model with this name in the scenery. Nothing for other models.
    pub fn name_of(&self, model: &str) -> Option<String> {
        self.stock.name_of(model)
    }

    /// How far a tree of [`Trees::name_of`] reaches from its place, metres.
    pub fn radius(&self, name: &str) -> Option<f32> {
        self.stock.radius(name)
    }

    /// The model of a tree. It takes some milliseconds.
    pub fn load(&self, name: &str) -> Option<LoadedModel> {
        let tree = self.stock.tree(name)?;
        let dress = self.dresses.get(&tree.variant.species)?;
        let mut model = tree.model.clone();
        let ids: Vec<_> = model.iter().map(|(id, _)| id).collect();
        for id in ids {
            let submodel = &mut model[id];
            let part = submodel.name.rsplit('_').next().unwrap_or_default();
            // what has only a colour needs a material as well, for that knows of the wind
            let stem = match &submodel.surface {
                Surface::Material(stem) => stem.as_str(),
                _ => part,
            };
            let both = rsz_trees::seen_from_both_sides(&submodel.name);
            let name = format!("{stem}{}", if both { BOTH_SIDES } else { "" });
            submodel.surface = Surface::Material(name);
        }
        let rigged = Rigged {
            rig: Rig::new(&model),
            model,
            components: Vec::new(),
            light_vertices: Vec::new(),
        };
        Some(LoadedModel {
            info: Arc::new(ModelInfo::rigged(&rigged)),
            model: rigged.into(),
            materials: dress.materials.clone(),
            leaves: None,
            cut_out: Default::default(),
            grown: Some(Arc::clone(&dress.looks)),
        })
    }

    /// The picture of a name in the materials of a tree. Nothing for other names.
    pub fn picture(&self, name: &str, colour: ColorSpace) -> Option<PreparedTexture> {
        let mut parts = name.strip_prefix(PICTURE)?.split('|');
        let (species, stem, kind) = (parts.next()?, parts.next()?, parts.next()?);
        let mut materials = self.stock.materials_of(species)?.iter();
        let material = materials.find(|material| material.name == stem)?;
        let image = match kind {
            "normal" => material.normal_texture.as_ref(),
            _ => material.diffuse_texture.as_ref(),
        }?;
        let made = Texture::from_rgba8(image.width, image.height, texels_of(image), colour).ok()?;
        PreparedTexture::new(made, false, colour).ok()
    }
}

/// With four bytes for each texel and the bottom row first, as textures are here.
fn texels_of(image: &Image) -> Vec<u8> {
    let rows = image.rgb.chunks_exact(image.width.max(1) as usize * 3).rev();
    let texels = rows.flat_map(|row| row.as_chunks::<3>().0);
    texels.flat_map(|[r, g, b]| [*r, *g, *b, 255]).collect()
}

impl Dress {
    fn of(species: &str, materials: &[TreeMaterial], options: &TreeOptions) -> Self {
        let mut dress = Self::default();
        let mut looks = HashMap::new();
        for material in materials {
            let spec = Arc::new(spec_of(species, material));
            for both in [false, true] {
                let name = format!("{}{}", material.name, if both { BOTH_SIDES } else { "" });
                let look = Look {
                    wind: options.wind,
                    translucent: options.translucency && matches!(material.kind, TreeMaterialKind::Leaves(_)),
                    both_sides: both || material.two_sided,
                };
                looks.insert(name.clone(), look);
                dress.materials.push((name, Some(Arc::clone(&spec))));
            }
        }
        dress.looks = Arc::new(looks);
        dress
    }
}

/// A material as if its files were there.
fn spec_of(species: &str, material: &TreeMaterial) -> MaterialSpec {
    let mut made = Material::default();
    let mut textures = HashMap::new();
    let mut add = |slot: &str, kind: &str| {
        let name = format!("{PICTURE}{species}|{}|{kind}", material.name);
        made.textures.push(TextureBinding {
            slot: Slot::Named(slot.to_owned()),
            names: vec![name.clone()],
        });
        textures.insert(name.clone(), Some(name));
    };
    if material.diffuse_texture.is_some() {
        add("diffuse", "colour");
    }
    if material.normal_texture.is_some() {
        add("normalmap", "normal");
    }
    made.shader = Some(
        match (&material.diffuse_texture, &material.normal_texture) {
            (None, _) => "colored",
            (_, Some(_)) => "normalmap",
            _ => "default_1",
        }
        .to_owned(),
    );
    MaterialSpec {
        name: format!("{PICTURE}{species}|{}", material.name),
        material: made,
        textures,
    }
}

/// Whether a submodel of a generated tree is what one bumps into.
pub fn is_solid(submodel: &str) -> bool {
    submodel == SOLID
}

/// The files of a scenery with the includes of old flat trees leading to generated ones.
///
/// The original changes each such include as it reads it (`cParser::rewriteIncludes`). Here the three files which are included have another
/// text, which includes one by the name of the texture: for a texture which shows a tree that one puts a model, whose name says all
/// there is to know of the tree, and for any other it is the old file. So the texts of the scenery itself, which may have hundreds of
/// megabytes, are read as they are, and the cache of them goes by the files alone.
pub struct ClassicFiles<'a>(pub &'a dyn Files);

impl Files for ClassicFiles<'_> {
    fn open(&self, path: &str) -> io::Result<FileBytes> {
        let name = path
            .get(..ROOT.len())
            .filter(|root| root.eq_ignore_ascii_case(ROOT));
        let Some(name) = name.map(|root| &path[root.len()..]) else {
            return self.0.open(path);
        };
        if let Some(asked) = name.strip_prefix(CLASSIC) {
            let (file, texture) = asked.split_once(".inc/").ok_or(io::ErrorKind::NotFound)?;
            let texture = texture.strip_suffix(".inc").unwrap_or(texture);
            if rsz_trees::classic_species(texture).is_none() {
                return self.0.open(&format!("{ROOT}{file}.inc"));
            }
            let range = rsz_trees::classic_range(&format!("{file}.inc"));
            let text = format!(
                "origin (p2) (p3) (p4)\nrotate 0 0 0\n\
                 node {range} 0 none model 0 0 0 0 {CLASSIC}(p2)/(p4)/(p5)/(p6)/(p1) none endmodel\n\
                 rotate 0 0 0\nendorigin\n"
            );
            return Ok(FileBytes::new(text.into_bytes()));
        }
        if rsz_trees::is_classic_include(name) {
            let own = "(p1) (p2) (p3) (p4) (p5) (p6) (p7) (p8) (p9)";
            let text = format!("include {CLASSIC}{name}/(p1).inc {own} end\n");
            return Ok(FileBytes::new(text.into_bytes()));
        }
        self.0.open(path)
    }
}

/// Takes the trees [`ClassicFiles`] put into a scenery out of its entries, as models which name generated trees.
///
/// They are apart from the others because a model is known by its number, also to the other players of a session, who may see flat
/// trees: these come after all which the scenery has itself.
pub fn take_classic(entries: Vec<Entry>) -> (Vec<Entry>, Vec<Entry>) {
    let pool = PoolSettings::default();
    let (mut own, mut trees) = (Vec::with_capacity(entries.len()), Vec::new());
    for mut entry in entries {
        match &mut entry.item {
            Item::Model(model) if model.model.starts_with(CLASSIC) => {
                if stand(model, &pool).is_some() {
                    trees.push(entry);
                }
            }
            _ => own.push(entry),
        }
    }
    (own, trees)
}

/// Makes a model of [`ClassicFiles`] the tree it stands for. Nothing for one without a height, which is not seen on the flat picture either.
fn stand(model: &mut Model, pool: &PoolSettings) -> Option<()> {
    let mut told = model
        .model
        .strip_prefix(CLASSIC)?
        .splitn(5, '/')
        .map(str::to_owned);
    let [x, z, turn, height, texture] = [(); 5].map(|()| told.next().unwrap_or_default());
    let parameters = [texture, x, String::new(), z, turn, height];
    let (placed, turn) = rsz_trees::classic_placement("tree.inc", &parameters, pool)?;
    model.model = placed.model.model().into();
    model.angles.y += turn;
    model.scale *= placed.scale;
    Some(())
}

/// The old flat trees a scenery places as models (`tree.t3d`, `tree_small.t3d`), as the generated ones drawn in their place: the number of each
/// among the models of the entries with the model it becomes. The entries stay as they are, for the events and the other players go by them.
///
/// One with a name isn't taken, as an event may ask for it, and neither is a terrain.
pub fn stand_ins(entries: &[Entry]) -> HashMap<usize, Model> {
    let pool = PoolSettings::default();
    let models = entries.iter().filter_map(|entry| match &entry.item {
        Item::Model(model) => Some(model),
        _ => None,
    });
    let stand_in = |model: &Model| {
        if model.node.name.is_some() || model.terrain {
            return None;
        }
        let at = [model.position.x, model.position.z];
        let skin = model.skin.as_deref()?;
        let placed = rsz_trees::classic_model_tree(&model.model, skin, model.scale.y, at, &pool)?;
        let mut tree = model.clone();
        tree.model = placed.model.model().into();
        tree.skin = None;
        tree.angles.y += placed.yaw;
        tree.scale = placed.scale;
        Some(tree)
    };
    models
        .enumerate()
        .filter_map(|(number, model)| Some((number, stand_in(model)?)))
        .collect()
}
