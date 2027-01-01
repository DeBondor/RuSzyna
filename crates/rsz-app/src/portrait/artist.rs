// SPDX-License-Identifier: MPL-2.0
//! Who draws the vehicles: finds the files, gives the renderer the models and the textures in the sizes the picture needs, and frames it.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use rayon::prelude::*;
use rsz_core::glam::{DMat4, DVec3};
use rsz_launcher_core::portraits::{Portrait, Wish, kept};
use rsz_launcher_core::text::Message;
use rsz_model::Conditions;
use rsz_render::frame::{Instance, Surrounding};
use rsz_render::{
    Gpu, GpuOptions, MaterialId, ModelId, PreparedModel, PreparedTexture, Resources, TextureId, Wanted,
};
use rsz_text::Diagnostics;
use rsz_texture::Image;
use rsz_vfs::{UserDir, Vfs};

use super::density;
use super::matte::{bounds, cropped};
use super::panes;
use super::sitter::{Piece, Sitter};
use super::studio::{Framing, Studio};
use crate::content::materials::{MaterialSpec, Materials};
use crate::content::models::{ModelInfo, ModelShelf, prepare};
use crate::stage::book::Book;
use crate::stage::controls::apart;
use crate::text::{plain, say_with};
use crate::world::scene::VehicleModel;

/// Pixels of the shots along each pixel of the picture.
const FINER: u32 = 4;
/// Beyond the buffers so much is looked at, metres: ploughs, gangways and mirrors reach there.
const MARGIN: f64 = 3.0;
/// Nothing on rails is higher, metres.
const HIGHEST: f64 = 8.0;
/// A definition may give any length; no vehicle is longer, metres.
const LONGEST: f64 = 120.0;
/// When textures and models take more bytes on the card, those of earlier vehicles go before the next one is drawn.
const FULL: u64 = 240 << 20;
/// Frames drawn at most until all textures are there.
const MOST_FRAMES: usize = 40;
/// The side of a texture nothing is known of.
const USUAL_SIDE: u32 = 1024;

/// What the sets in brackets of the materials are drawn by. The pictures are kept from one game to the next, whatever seed a game has, so
/// they always have the same one: a picture drawn again is the same picture.
const SEED: u64 = 0;

/// A picture which was just drawn.
pub struct Drawn {
    /// It, with straight alpha.
    pub image: Image,
    /// What there is to know of it, without a file.
    pub portrait: Portrait,
    /// The files it was drawn from.
    pub sources: BTreeSet<String>,
}

/// A texture which was given to the renderer.
struct Given {
    id: TextureId,
    colour: rsz_texture::ColorSpace,
    side: u32,
}

/// Draws vehicles of one set of files.
pub struct Artist {
    files: Vfs,
    materials: Materials,
    shelf: ModelShelf,
    diagnostics: Arc<Diagnostics>,
    studio: Studio,
    book: Book,
    infos: HashMap<ModelId, Arc<ModelInfo>>,
    given: HashMap<Arc<str>, Given>,
}

fn broken(error: &dyn std::fmt::Display) -> Message {
    say_with("portrait.no_card", &[("reason", &error.to_string())])
}

/// The file in the name a texture is asked for by: the letters after a colon only say how it repeats.
fn file_of(name: &str) -> &str {
    name.rsplit_once(':').map_or(name, |(file, _)| file)
}

impl Artist {
    /// Opens the studio. It takes the card.
    pub fn new(files: Vfs) -> Result<Self, Message> {
        let gpu = Gpu::headless(&GpuOptions::default()).map_err(|error| broken(&error))?;
        let diagnostics = Arc::new(Diagnostics::default());
        let materials = Materials::new(files.clone(), Conditions::default(), Arc::clone(&diagnostics));
        Ok(Self {
            materials: materials.with_seed(SEED),
            files,
            shelf: ModelShelf::default(),
            diagnostics,
            studio: Studio::open(gpu).map_err(|error| broken(&error))?,
            book: Book::default(),
            infos: HashMap::new(),
            given: HashMap::new(),
        })
    }

    /// The picture of a checked wish: that which is kept, or a new one, which is kept from now on.
    pub fn portrait(&mut self, cache: &UserDir, wish: &Wish) -> Result<Portrait, Message> {
        if let Some(kept) = kept::find(&self.files, cache, wish) {
            return Ok(kept);
        }
        let drawn = self.draw(wish)?;
        let png = drawn.image.to_png().map_err(|error| plain(error.to_string()))?;
        kept::keep(&self.files, cache, wish, drawn.portrait, &png, drawn.sources)
            .map_err(|failure| failure.message)
    }

    /// Draws the picture of a checked wish.
    pub fn draw(&mut self, wish: &Wish) -> Result<Drawn, Message> {
        let sitter = Sitter::read(&self.files, &self.materials, &self.shelf, wish, &self.diagnostics)?;
        // nobody reads them here, and they would grow with every vehicle
        drop(self.diagnostics.take());
        let kind = &sitter.kind;
        let specs = (kind.skin.as_deref()).map(|skin| self.materials.skins(&kind.folder, skin));
        let specs = specs.unwrap_or_default();
        let loaded = sitter.pieces.iter().map(|piece| &piece.loaded);
        let sides = density::sides(loaded, &specs, wish.scale);
        let framing = self.framing(&sitter, wish)?;
        self.make_room(FULL);
        let things = self.things(&sitter, &specs, wish);
        self.supply(&framing, &sitter, &things, &sides);
        let mut image = (self.studio.picture(&framing, &things)).map_err(|error| broken(&error))?;
        panes::darken(&mut image, wish.rail(), wish.scale);
        let sources = self.sources(&sitter, &specs);
        let (image, portrait) = trimmed(&image, &framing, sitter.kind.length().min(LONGEST), wish)
            .ok_or_else(|| self.nothing_seen(wish))?;
        Ok(Drawn {
            image,
            portrait,
            sources,
        })
    }

    fn nothing_seen(&self, wish: &Wish) -> Message {
        let vehicle = format!("{}/{}", wish.folder, wish.model);
        say_with("portrait.nothing_seen", &[("vehicle", &vehicle)])
    }

    /// How the vehicle is put into the picture: its left buffers and the rail on the edge between two pixels.
    fn framing(&self, sitter: &Sitter, wish: &Wish) -> Result<Framing, Message> {
        let scale = f64::from(wish.scale);
        let half = sitter.kind.length().min(LONGEST) * 0.5;
        let (high, [front, back]) = sitter.reach();
        let (left, right) = if wish.turned { (back, front) } else { (front, back) };
        let beyond = |reach: f64| ((reach.clamp(half, half + MARGIN) - half) * scale).ceil() + 2.0;
        let columns = beyond(left) + (2.0 * half * scale).ceil() + beyond(right);
        let foot = f64::from(wish.rail());
        let rows = foot + ((high.min(HIGHEST) + 0.1) * scale).ceil();
        let largest = f64::from(self.studio.largest());
        let finer = (largest / columns.max(rows)).floor();
        if finer < 1.0 {
            let length = format!("{:.0}", 2.0 * half);
            return Err(say_with("portrait.too_long", &[("length", &length)]));
        }
        let from = -half - beyond(left) / scale;
        Ok(Framing {
            right: from + columns / scale * 0.5,
            up: (rows * 0.5 - foot) / scale,
            size: [columns / scale, rows / scale],
            pixels: [columns as u32, rows as u32],
            finer: (finer as u32).min(FINER),
        })
    }

    /// The models of the vehicle, those the card hasn't yet made ready for it.
    fn things(
        &mut self,
        sitter: &Sitter,
        specs: &[Option<Arc<MaterialSpec>>; 4],
        wish: &Wish,
    ) -> Vec<Instance> {
        let resources = &mut self.studio.renderer.resources;
        let skins: [Option<MaterialId>; 4] = self.book.skins(resources, specs, [false; 4]);
        let place = Studio::place(wish.turned);
        let mut things = Vec::new();
        for (number, piece) in (10_u64..).zip(&sitter.pieces) {
            let model = resources.model(&sitter.kind.name_of(&piece.path));
            if resources.model_ball(model).is_none() || !self.infos.contains_key(&model) {
                let ready = made_ready(&mut self.book, resources, sitter, piece);
                let info = ready_info(&piece.loaded.info, &ready);
                self.infos.insert(model, info);
                resources.supply_model(model, ready);
            }
            let Some(info) = self.infos.get(&model) else {
                continue;
            };
            let (pose, states) = sitter.look(piece.which, info);
            let mut transform = place;
            if piece.which == VehicleModel::Load {
                transform *= DMat4::from_translation(DVec3::Y * sitter.load_offset());
            }
            things.push(Instance {
                pose,
                states: states.into(),
                skins,
                place: if piece.which == VehicleModel::Interior {
                    Surrounding::Inside
                } else {
                    Surrounding::Open
                },
                shadows: false,
                ..Instance::new(number, model, transform)
            });
        }
        things
    }

    /// Gives the renderer what it asks for, until it has all of it.
    fn supply(
        &mut self,
        framing: &Framing,
        sitter: &Sitter,
        things: &[Instance],
        sides: &HashMap<String, u32>,
    ) {
        // what an earlier picture was content with may be too small for this one
        let too_small = self.given.iter().filter_map(|(name, given)| {
            let side = *sides.get(file_of(name))?;
            (given.side < side).then(|| (Arc::clone(name), given.id, given.colour, side))
        });
        let mut wanted: Vec<_> = too_small.collect();
        let mut absent = Vec::new();
        for _ in 0..MOST_FRAMES {
            let compressed = self.studio.renderer.resources.compressed();
            let files = &self.files;
            let read: Vec<_> = (wanted.par_drain(..))
                .map(|(name, id, colour, side)| {
                    let texture = read_texture(files, &name, colour, side, compressed);
                    (name, id, colour, side, texture)
                })
                .collect();
            let resources = &mut self.studio.renderer.resources;
            for (name, id, colour, side, texture) in read {
                match texture {
                    Some(texture) => resources.supply_texture(id, texture),
                    None => resources.texture_missing(id),
                }
                self.given.insert(name, Given { id, colour, side });
            }
            self.studio.look(framing, things);
            let resources = &mut self.studio.renderer.resources;
            for request in resources.take_requests() {
                match request.wanted {
                    Wanted::Texture(id, colour) => {
                        let side = sides.get(file_of(&request.name)).copied().unwrap_or(USUAL_SIDE);
                        wanted.push((request.name, id, colour, side));
                    }
                    Wanted::Model(id) => absent.push(id),
                }
            }
            // they were given before, but a full card lets go of what it hasn't seen for a while, and of what it never saw
            for id in absent.drain(..) {
                let piece = (sitter.pieces.iter())
                    .find(|piece| resources.model(&sitter.kind.name_of(&piece.path)) == id);
                match piece {
                    Some(piece) => {
                        let ready = made_ready(&mut self.book, resources, sitter, piece);
                        resources.supply_model(id, ready);
                    }
                    None => resources.model_missing(id),
                }
            }
            if wanted.is_empty() && !resources.holdings().busy {
                return;
            }
        }
        tracing::warn!("not all textures were there in time");
    }

    /// The files the vehicle is drawn from.
    fn sources(&self, sitter: &Sitter, specs: &[Option<Arc<MaterialSpec>>]) -> BTreeSet<String> {
        let kind = &sitter.kind;
        let definition = format!("{}{}", kind.folder, kind.type_name);
        let mut found: BTreeSet<String> = ["fiz", "mmd"]
            .into_iter()
            .map(|ending| format!("{definition}.{ending}"))
            .collect();
        let of_models = (sitter.pieces.iter()).flat_map(|piece| &piece.loaded.materials);
        let specs = of_models.map(|(_, spec)| spec).chain(specs).flatten();
        for spec in specs {
            found.insert(spec.name.clone());
            found.extend(spec.textures.values().flatten().cloned());
        }
        for piece in &sitter.pieces {
            let endings = ["ng3d", "e3d", "t3d"].iter();
            let there = endings.map(|ending| format!("{}.{ending}", piece.path));
            found.extend(there);
        }
        found.retain(|path| self.files.find(path).is_some());
        found
    }

    /// Bytes on the card: of textures and of models.
    pub fn on_card(&self) -> [u64; 2] {
        self.studio.on_card()
    }

    /// Lets go of the vehicles on the card when all of it is more than so many bytes.
    pub fn make_room(&mut self, most: u64) {
        self.studio.make_room(most);
    }
}

/// A model of the vehicle as the card takes it.
fn made_ready(book: &mut Book, resources: &mut Resources, sitter: &Sitter, piece: &Piece) -> PreparedModel {
    let named = book.of_model(resources, &piece.loaded);
    let is_load = piece.which == VehicleModel::Load;
    let alone = apart(&sitter.kind, &piece.loaded.model, is_load);
    prepare(&piece.loaded, &named, &|number, _| alone.contains(&number))
}

fn ready_info(info: &Arc<ModelInfo>, ready: &PreparedModel) -> Arc<ModelInfo> {
    info.with_lamps_of(ready)
        .map_or_else(|| Arc::clone(info), Arc::new)
}

fn read_texture(
    files: &Vfs,
    name: &str,
    colour: rsz_texture::ColorSpace,
    side: u32,
    compressed: bool,
) -> Option<PreparedTexture> {
    let path = file_of(name);
    let options = rsz_texture::Options {
        color: colour,
        max_size: side,
        ..rsz_texture::Options::default()
    };
    let loaded = rsz_texture::load_file(&files.find(path)?.disk_path(), &options)
        .map_err(|error| tracing::warn!("{path}: {error}"))
        .ok()?;
    PreparedTexture::new(loaded.texture, compressed, colour)
        .map_err(|error| tracing::warn!("{path}: {error}"))
        .ok()
}

/// Cuts away what is empty at the sides and at the top. Nothing when there is nothing in the picture.
fn trimmed(image: &Image, framing: &Framing, length: f64, wish: &Wish) -> Option<(Image, Portrait)> {
    let scale = f64::from(wish.scale);
    let [left, right, top, _] = bounds(image)?;
    // the middle of the vehicle is so far from the left edge
    let middle = f64::from(framing.pixels[0]) * 0.5 - framing.right * scale;
    let (from, to) = (middle - length * scale * 0.5, middle + length * scale * 0.5);
    let left = left.min(from.floor().max(0.0) as usize);
    let right = right.max(to.ceil() as usize);
    let image = cropped(image, left, right, top);
    // a thousandth of a pixel is only the noise of the numbers
    let short = |place: f64| (place * 1000.0).round() / 1000.0;
    let portrait = Portrait {
        width: image.width,
        height: image.height,
        length: short(length),
        scale: wish.scale,
        rail: wish.rail(),
        from: short(from - left as f64),
        to: short(to - left as f64),
        ..Portrait::default()
    };
    Some((image, portrait))
}
