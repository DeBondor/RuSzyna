// SPDX-License-Identifier: MPL-2.0
//! The passes of a frame, as they are recorded, and the places of the effects between and in them.

use crate::batches::Batch;
use crate::collect::WIRES_BETWEEN;
use crate::effects::slots::{Binder, Slot};
use crate::effects::{Effect, Effects, Needs, Scene, Slots, Steps, Work};
use crate::eyes::{Eyes, Hidden};
use crate::kept::Kept;
use crate::overlay::OverlayPainter;
use crate::post::{ExposureRules, Post};
use crate::resolve::Resolve;
use crate::shadows::{Casts, FAR_MAPS, ShadowMap};
use crate::skyview::SkyPictures;
use crate::targets::{
    Layers, ShadowTexture, colour_attachment, depth_attachment, kept_attachment, kept_depth,
};
use crate::timers::Timers;

use super::Target;
use super::canvases::Canvases;
use super::finishing::Parts;

/// So many batches in the pass of the scene take `wgpu` longer to finish than all that follows it.
pub(super) const WORTH_HALVING: usize = 200;

/// Wires of a section.
#[derive(Debug)]
pub(super) struct Wires {
    pub buffer: wgpu::Buffer,
    pub count: u32,
    /// Whether some of them cast shadows. They are counted from the camera then.
    pub casts: bool,
    /// Number of the place of the section in the group `VIEW`.
    pub place: u32,
    /// How far away the nearest and the farthest of them may be, metres.
    pub away: (f32, f32),
}

impl Wires {
    /// Whether some of them may be drawn with the translucent things of this number in [`WIRES_BETWEEN`].
    fn belong(&self, band: usize) -> bool {
        let nearer = band
            .checked_sub(1)
            .map_or(f32::INFINITY, |band| WIRES_BETWEEN[band]);
        // the last ones are all which are left
        let least = if band + 1 < WIRES_BETWEEN.len() {
            WIRES_BETWEEN[band]
        } else {
            0.0
        };
        self.away.0 < nearer && self.away.1 >= least
    }
}

/// What a frame is recorded with.
pub(super) struct Recorder<'r, 'a> {
    pub scene: Scene<'a>,
    pub encoder: wgpu::CommandEncoder,
    /// What was recorded before.
    pub parts: Parts,
    pub timers: &'r Timers,
    pub needs: Needs,
    /// [`WORTH_HALVING`], or what a test wants.
    pub halves_from: usize,
    pub effects: &'r mut Effects,
    /// Which of them do something in this frame, in their order.
    pub on: Vec<bool>,
    pub binder: &'r Binder,
    pub kept: &'r mut Kept,
    pub canvases: &'r mut Canvases,
    pub post: &'r mut Post,
    /// Only with several samples a pixel.
    pub resolve: Option<&'r Resolve>,
    /// What of the picture is never seen, if it is that of an eye.
    pub hidden: Option<Hidden>,
}

/// What the group `EFFECTS` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Bound {
    /// The buffers of the effects: while their pictures are made.
    Buffers,
    /// Everything, for the opaque things.
    Opaque,
    /// Everything, for the transparent things.
    Transparent,
}

/// The effects as they are visited in a pass.
#[derive(Clone, Copy)]
struct Within<'r> {
    effects: &'r Effects,
    on: &'r [bool],
    timers: &'r Timers,
}

impl Within<'_> {
    fn visit(&self, pass: &mut wgpu::RenderPass<'_>, place: impl Fn(&dyn Effect, &mut wgpu::RenderPass<'_>)) {
        for (effect, _) in self.effects.each().zip(self.on).filter(|(_, on)| **on) {
            let mark = self.timers.start_within(pass, effect.name());
            place(effect, pass);
            self.timers.stop_within(pass, mark);
        }
    }

    /// Everything transparent.
    fn transparent(&self, scene: &Scene<'_>, wires: &[Wires], pass: &mut wgpu::RenderPass<'_>) {
        let painter = &scene.painter;
        self.visit(pass, |effect, pass| effect.over_opaque(scene, pass));
        let things = |pass: &mut wgpu::RenderPass<'_>, batches: std::ops::Range<usize>| {
            let batches = &painter.lists.blended[batches];
            painter.batches(pass, batches, |batch| Some(painter.seen(batch).into()));
        };
        let mut done = 0;
        for (band, &farther) in painter.lists.farther.iter().enumerate() {
            things(pass, done..farther);
            done = farther;
            let mut begun = false;
            for section in wires.iter().filter(|section| section.belong(band)) {
                if !std::mem::replace(&mut begun, true) {
                    pass.set_pipeline(&painter.pipelines.wire);
                }
                painter.view(pass, section.place);
                pass.set_vertex_buffer(0, section.buffer.slice(..));
                // the number of a corner tells the shader which wires are wanted
                let first = 4 * band as u32;
                pass.draw(first..first + 4, 0..section.count);
            }
            if begun {
                // the places of the sections were where the other programs look for the rays
                scene.bind_rays(pass);
            }
        }
        things(pass, done..painter.lists.blended.len());
        self.visit(pass, |effect, pass| effect.transparent(scene, pass));
    }
}

impl<'a> Recorder<'_, 'a> {
    /// What is recorded so far goes to another thread, and what follows into a list of its own.
    pub fn cut(&mut self) {
        let next = self
            .scene
            .gpu()
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("frame") });
        self.parts.give(std::mem::replace(&mut self.encoder, next));
    }

    /// Visits a place outside of the passes.
    fn visit(&mut self, mut place: impl FnMut(&mut dyn Effect, &mut Work<'_, 'a>)) {
        for (effect, _) in self.effects.each_mut().zip(&self.on).filter(|(_, on)| **on) {
            let mark = self.timers.start(&mut self.encoder, effect.name());
            let mut work = Work {
                scene: &self.scene,
                encoder: &mut self.encoder,
                timers: self.timers,
                layers: &self.canvases.one,
                kept: self.kept,
                exposure: &self.post.exposure,
            };
            place(effect, &mut work);
            self.timers.stop(&mut self.encoder, mark);
        }
    }

    /// Asks the effects what is in their group.
    fn bind(&mut self, bound: Bound) {
        let mut slots = Slots::default();
        for (effect, _) in self.effects.each().zip(&self.on).filter(|(_, on)| **on) {
            effect.bind(&mut slots);
        }
        if bound == Bound::Buffers {
            slots = slots.without_pictures();
        } else {
            // before the opaque things are drawn the only depth of this frame is the early one
            let depth = self
                .kept
                .depth()
                .filter(|_| bound == Bound::Transparent || self.needs.early_depth);
            let copy = self.kept.copy().map(|copy| &copy.whole);
            let pyramid = self.kept.pyramids()[0].map(|pyramid| &pyramid.whole);
            for (slot, view) in [
                (Slot::SceneDepth, depth),
                (Slot::SceneCopy, copy),
                (Slot::ScenePyramid, pyramid),
            ] {
                if let Some(view) = view {
                    slots.picture(slot, view);
                }
            }
        }
        self.scene.effects = self.binder.group(self.scene.gpu(), &slots);
        if bound != Bound::Buffers
            && let Some(group) = self.effects.rays.group(self.scene.look)
        {
            self.scene.rays = Some(group.clone());
        }
    }

    /// Everything before the first pass, and the map of the sky if `map` says so.
    pub fn prepare(&mut self, sky: &SkyPictures, map: bool) {
        self.kept.begin();
        self.bind(Bound::Buffers);
        self.visit(|effect, work| effect.prepare(work));
        if !map {
            return;
        }
        self.bind(Bound::Opaque);
        let mark = self.timers.start(&mut self.encoder, "sky map");
        if let Some(first) = sky.map_levels.first() {
            let mut pass = self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("sky map"),
                color_attachments: &[colour_attachment(first)],
                ..wgpu::RenderPassDescriptor::default()
            });
            pass.set_pipeline(&self.scene.pipelines().sky_map);
            self.scene.bind(&mut pass);
            pass.draw(0..3, 0..1);
        }
        self.post
            .soften(self.scene.gpu(), &mut self.encoder, &sky.map_levels);
        self.timers.stop(&mut self.encoder, mark);
        self.bind(Bound::Buffers);
    }

    /// The maps of the shadows of the sun, the first `of_sun`, and the first lamps.
    pub fn shadows(&mut self, texture: &ShadowTexture, maps: &[ShadowMap], of_sun: usize, wires: &[Wires]) {
        if maps.is_empty() {
            return;
        }
        let mark = self.timers.start(&mut self.encoder, "shadows");
        let drawn = |(_, (map, _)): &(usize, (&ShadowMap, _))| map.casts != Casts::Nothing;
        for (index, (_, layer)) in maps.iter().zip(&texture.layers).enumerate().filter(drawn) {
            let mut pass = self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadows"),
                depth_stencil_attachment: Some(depth_attachment(layer, 1.0)),
                ..wgpu::RenderPassDescriptor::default()
            });
            self.scene.bind(&mut pass);
            self.scene.painter.casters(&mut pass, index);
            // in the farther maps a wire would be as wide as a hand
            if index < of_sun.min(FAR_MAPS) {
                for near in wires.iter().filter(|wires| wires.casts) {
                    pass.set_pipeline(&self.scene.painter.pipelines.wire_cast);
                    pass.set_vertex_buffer(0, near.buffer.slice(..));
                    pass.draw(0..2, 0..near.count);
                }
            }
            for (effect, _) in self.effects.each().zip(&self.on).filter(|(_, on)| **on) {
                effect.cast(&self.scene, index, &mut pass);
            }
        }
        self.timers.stop(&mut self.encoder, mark);
    }

    /// The scene, up to a picture with one sample a pixel. `stars` with their number.
    pub fn draw(&mut self, wires: &[Wires], stars: (&wgpu::Buffer, u32)) {
        self.hide();
        self.early_depth();
        let camera = self.scene.look.camera.position;
        self.effects.sky_volume.dark = self.effects.lamps.dark(camera);
        self.visit(|effect, work| effect.before_opaque(work));
        self.cut();
        self.bind(Bound::Opaque);
        let split = self.needs.split();
        let mark = self
            .timers
            .start(&mut self.encoder, if split { "opaque" } else { "scene" });
        let (first, rest) = self.halves(split);
        let begun = !first.is_empty();
        if begun {
            self.first_things(first);
            self.cut();
        }
        {
            let within = Within {
                effects: self.effects,
                on: &self.on,
                timers: self.timers,
            };
            let copies = self.copies_before();
            // nobody else reads the movement here, and at the end it comes with the rest where it is needed
            let moves = self.effects.picture.occluders().measures(self.scene.look);
            let layers = self.canvases.many.as_ref().unwrap_or(&self.canvases.one);
            let surfaces = if begun { kept_attachment } else { colour_attachment };
            // Every sample is drawn over: by a thing, or by the sky, which writes all of these pictures but the last two. So what the frame before
            // left there needs no clearing, which takes the card longer with several samples than the maps of the shadows
            let mut targets: Vec<_> = pictures(layers)
                .map(|view| view.and_then(kept_attachment))
                .chain(layers.normal.iter().chain(&layers.albedo).map(surfaces))
                .collect();
            // what is seen in drops and reflections is made of this picture. The card itself makes one sample of several for it, for to read them
            // in a program takes long however few are read. That mean lets bright edges have stairs, so the picture itself follows at the end
            if let (true, true, [colour, motion, ..]) =
                (split, self.canvases.many.is_some(), &mut targets[..])
            {
                let one = &self.canvases.one;
                if let Some(colour) = colour.as_mut().filter(|_| copies) {
                    colour.resolve_target = Some(&one.colour);
                }
                // at the edge of what moves the mean is neither the one movement nor the other, but what stands still keeps its own
                if let Some(motion) = motion.as_mut().filter(|_| moves) {
                    motion.resolve_target = Some(&one.motion);
                }
            }
            let mut pass = self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(if split { "opaque" } else { "scene" }),
                color_attachments: &targets,
                depth_stencil_attachment: Some(if self.needs.early_depth || begun || self.hidden.is_some() {
                    kept_depth(&layers.depth)
                } else {
                    depth_attachment(&layers.depth, 0.0)
                }),
                ..wgpu::RenderPassDescriptor::default()
            });
            let scene = &self.scene;
            let painter = &scene.painter;
            scene.bind(&mut pass);
            let part = self.timers.start_within(&mut pass, "models");
            painter.batches(&mut pass, rest, |batch| Some(painter.seen(batch).into()));
            self.timers.stop_within(&mut pass, part);
            within.visit(&mut pass, |effect, pass| effect.opaque(scene, pass));
            let part = self.timers.start_within(&mut pass, "sky");
            pass.set_pipeline(&painter.pipelines.sky);
            pass.draw(0..3, 0..1);
            if stars.1 > 0 {
                pass.set_pipeline(&painter.pipelines.star);
                pass.set_vertex_buffer(0, stars.0.slice(..));
                pass.draw(0..4, 0..stars.1);
            }
            self.timers.stop_within(&mut pass, part);
            if !split {
                within.transparent(scene, wires, &mut pass);
            }
        }
        self.timers.stop(&mut self.encoder, mark);
        self.cut();
        if split {
            self.between();
            self.transparent(wires);
        }
        self.resolve_end(split);
        if split && self.needs.copies() && !self.kept.is_of_this_frame() && !self.spares_copy() {
            let mark = self.timers.start(&mut self.encoder, "copy");
            self.copy();
            self.timers.stop(&mut self.encoder, mark);
        }
    }

    /// The opaque things in two parts of about as much work, for lists of commands which are finished at the same time; the first is empty if
    /// that isn't worth another pass.
    fn halves(&self, split: bool) -> (&'a [Batch], &'a [Batch]) {
        let lists = self.scene.painter.lists;
        let with_them = if split { 0 } else { lists.blended.len() };
        let all = lists.opaque.len() + with_them;
        let first = if all < self.halves_from { 0 } else { all / 2 };
        lists.opaque.split_at(first.min(lists.opaque.len()))
    }

    /// The pass before that of the scene, for the first half of the opaque things.
    fn first_things(&mut self, batches: &[Batch]) {
        let layers = self.canvases.many.as_ref().unwrap_or(&self.canvases.one);
        let targets: Vec<_> = pictures(layers)
            .map(|view| view.and_then(kept_attachment))
            .chain(layers.normal.iter().chain(&layers.albedo).map(colour_attachment))
            .collect();
        let mut pass = self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("first things"),
            color_attachments: &targets,
            depth_stencil_attachment: Some(if self.needs.early_depth || self.hidden.is_some() {
                kept_depth(&layers.depth)
            } else {
                depth_attachment(&layers.depth, 0.0)
            }),
            ..wgpu::RenderPassDescriptor::default()
        });
        let painter = &self.scene.painter;
        self.scene.bind(&mut pass);
        let part = self.timers.start_within(&mut pass, "models");
        painter.batches(&mut pass, batches, |batch| Some(painter.seen(batch).into()));
        self.timers.stop_within(&mut pass, part);
    }

    /// From several samples to one when everything is drawn.
    fn resolve_end(&mut self, split: bool) {
        let whole = !split
            || self.needs.all_moves
            || self.canvases.scaled.is_some()
            || self.canvases.one.normal.is_some();
        if whole {
            self.resolve(!split);
        } else if let (Some(resolve), Some(many)) = (self.resolve, &self.canvases.many) {
            let mark = self.timers.start(&mut self.encoder, "resolve");
            resolve.colour(self.scene.gpu(), &mut self.encoder, many, &self.canvases.one);
            self.timers.stop(&mut self.encoder, mark);
        }
    }

    /// Closes the part of the picture which is never seen before anything else is drawn. The passes which follow keep the depth.
    fn hide(&mut self) {
        let Some(hidden) = &self.hidden else { return };
        let mark = self.timers.start(&mut self.encoder, "hidden area");
        let layers = self.canvases.many.as_ref().unwrap_or(&self.canvases.one);
        let targets: Vec<_> = pictures(layers)
            .map(|view| view.and_then(kept_attachment))
            .collect();
        hidden.draw(&mut self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("hidden area"),
            color_attachments: &targets,
            depth_stencil_attachment: Some(depth_attachment(&layers.depth, 0.0)),
            ..wgpu::RenderPassDescriptor::default()
        }));
        self.timers.stop(&mut self.encoder, mark);
    }

    fn early_depth(&mut self) {
        if !self.needs.early_depth {
            return;
        }
        let mark = self.timers.start(&mut self.encoder, "early depth");
        let one = &self.canvases.one;
        {
            let within = Within {
                effects: self.effects,
                on: &self.on,
                timers: self.timers,
            };
            let layers = self.canvases.many.as_ref().unwrap_or(one);
            let mut pass = self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("early depth"),
                depth_stencil_attachment: Some(if self.hidden.is_some() {
                    kept_depth(&layers.depth)
                } else {
                    depth_attachment(&layers.depth, 0.0)
                }),
                ..wgpu::RenderPassDescriptor::default()
            });
            let scene = &self.scene;
            let painter = &scene.painter;
            scene.bind(&mut pass);
            painter.batches(&mut pass, &painter.lists.laid, |batch| {
                painter.pipelines.early(batch)
            });
            within.visit(&mut pass, |effect, pass| effect.depth(scene, pass));
        }
        if let (Some(resolve), Some(many)) = (self.resolve, &self.canvases.many) {
            resolve.depth(self.scene.gpu(), &mut self.encoder, &many.depth, &one.depth);
        }
        self.kept.take_depth(&mut self.encoder, &one.depth);
        self.timers.stop(&mut self.encoder, mark);
        self.pyramid();
    }

    fn pyramid(&mut self) {
        if self.needs.pyramid {
            let mark = self.timers.start(&mut self.encoder, "pyramid");
            self.kept
                .make_pyramid(self.scene.gpu(), &mut self.encoder, &self.canvases.one.depth);
            self.timers.stop(&mut self.encoder, mark);
        }
    }

    fn resolve(&mut self, surfaces: bool) {
        if let (Some(resolve), Some(many)) = (self.resolve, &self.canvases.many) {
            let mark = self.timers.start(&mut self.encoder, "resolve");
            let one = &self.canvases.one;
            resolve.all(self.scene.gpu(), &mut self.encoder, many, one, surfaces);
            self.timers.stop(&mut self.encoder, mark);
        }
    }

    /// What the effects between the opaque and the transparent things read. The whole follows after the transparent ones, so here it is as
    /// little as will do.
    fn resolve_opaque(&mut self) {
        if self.needs.normals || self.needs.albedo || self.canvases.one.normal.is_some() {
            self.resolve(true);
            return;
        }
        // the early depth leaves out what is only half there, like the edges of leaves, but nobody sees that in what is made of it. To read
        // all samples once more would take the card as long as the shadows of the sun
        if let (false, Some(resolve), Some(many)) =
            (self.needs.early_depth, self.resolve, &self.canvases.many)
        {
            let mark = self.timers.start(&mut self.encoder, "resolve");
            let (one, gpu) = (&self.canvases.one, self.scene.gpu());
            resolve.depth(gpu, &mut self.encoder, &many.depth, &one.depth);
            self.timers.stop(&mut self.encoder, mark);
        }
    }

    /// Whether the copy of the picture is wanted in its own size in this frame.
    fn copies_whole(&self) -> bool {
        // without one yet there is nothing the part for the water could be put into
        self.needs.copy || self.kept.copy().is_none() && self.behind_water().is_some()
    }

    /// The part of the picture in which water shows what is behind it, bent: its left upper corner and its size.
    fn behind_water(&self) -> Option<[u32; 4]> {
        // so many times its depth something a metre under the surface may be bent aside by a wave (`lake_bend` in lake.wgsl)
        const BENT: f32 = 0.12 * 2.0;
        let water = self
            .scene
            .painter
            .lists
            .water
            .filter(|_| self.needs.copy_for_water)?;
        let drawn = self.scene.look.drawn;
        Some(water.pixels(drawn, BENT * drawn.1 as f32 / water.nearest.max(1.0) + 2.0))
    }

    /// Whether the transparent things of this frame show the picture without themselves. Else the copy is made at the end, for the opaque
    /// things of the next frame: that spares the card to put the samples together twice.
    fn copies_before(&self) -> bool {
        self.copies_whole()
            || self.needs.copies() && self.effects.windscreen.sees_through() && !self.spares_copy()
    }

    /// Whether the copy of the last frame is good enough: what is made of it is soft anyway.
    fn spares_copy(&self) -> bool {
        !self.copies_whole() && self.kept.copy().is_some() && self.scene.look.spares(1)
    }

    /// Keeps the picture as it is.
    fn copy(&mut self) {
        let (from, gpu) = (&self.canvases.one.colour, self.scene.gpu());
        if self.copies_whole() {
            self.kept.take_copy(gpu, &mut self.encoder, self.post, from);
        } else if self.needs.copy_levels {
            self.kept.take_levels(gpu, &mut self.encoder, self.post, from);
        }
    }

    /// Between the opaque and the transparent things.
    fn between(&mut self) {
        self.resolve_opaque();
        let copies = self.copies_before();
        if self.needs.depth || copies {
            let mark = self.timers.start(&mut self.encoder, "copy");
            // with several samples it is still the early one, which is there already
            if !(self.needs.early_depth && self.canvases.many.is_some()) {
                self.kept.take_depth(&mut self.encoder, &self.canvases.one.depth);
            }
            if copies {
                self.copy();
            }
            self.timers.stop(&mut self.encoder, mark);
        }
        self.copy_behind_water();
        if !self.needs.early_depth {
            self.pyramid();
        }
        self.bind(Bound::Buffers);
        self.visit(|effect, work| effect.after_opaque(work));
    }

    /// Brings the part of the copy which water shows to this frame. The smaller levels wait for their turn.
    fn copy_behind_water(&mut self) {
        let Some(part) = self.behind_water().filter(|_| !self.copies_whole()) else {
            return;
        };
        let Some(to) = self.kept.copy().and_then(|copy| copy.each.first()) else {
            return;
        };
        let mark = self.timers.start(&mut self.encoder, "behind water");
        match (self.resolve, &self.canvases.many) {
            (Some(resolve), Some(many)) => {
                resolve.part(self.scene.gpu(), &mut self.encoder, &many.colour, to, part);
            }
            _ => crate::kept::copy_part(&mut self.encoder, &self.canvases.one.colour, to, part),
        }
        self.timers.stop(&mut self.encoder, mark);
    }

    fn transparent(&mut self, wires: &[Wires]) {
        self.bind(Bound::Transparent);
        let mark = self.timers.start(&mut self.encoder, "transparent");
        let within = Within {
            effects: self.effects,
            on: &self.on,
            timers: self.timers,
        };
        let layers = self.canvases.many.as_ref().unwrap_or(&self.canvases.one);
        let targets: Vec<_> = pictures(layers)
            .map(|view| view.and_then(kept_attachment))
            .collect();
        let mut pass = self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("transparent"),
            color_attachments: &targets,
            depth_stencil_attachment: Some(kept_depth(&layers.depth)),
            ..wgpu::RenderPassDescriptor::default()
        });
        self.scene.bind(&mut pass);
        within.transparent(&self.scene, wires, &mut pass);
        drop(pass);
        self.timers.stop(&mut self.encoder, mark);
    }

    /// From the scene to the picture on the screen. `bloom`: bright things glow.
    /// Without `exposure` it is exposed as the picture before.
    pub fn finish(&mut self, target: &Target<'_>, exposure: Option<ExposureRules>, bloom: bool) {
        self.bind(Bound::Buffers);
        let look = self.scene.look;
        let gpu = look.gpu;

        let (mut colour, mut spare) = (self.canvases.one.colour.clone(), self.canvases.spare.take());
        let mut steps = Steps::new(&mut colour, &mut spare, look.drawn);
        self.visit(|effect, work| effect.before_upscaler(work, &mut steps));
        steps.end();
        self.canvases.spare = spare;

        let (mut source, mut spare) = match self.canvases.scaled.clone() {
            Some(scaled) => {
                let mark = self.timers.start(&mut self.encoder, "upscaler");
                // one which the library of the system records goes between two parts of the frame
                let apart = self.effects.upscaling.apart(
                    &Work {
                        scene: &self.scene,
                        encoder: &mut self.encoder,
                        timers: self.timers,
                        layers: &self.canvases.one,
                        kept: self.kept,
                        exposure: &self.post.exposure,
                    },
                    &colour,
                );
                if let Some(apart) = apart {
                    self.cut();
                    self.parts.give(apart);
                }
                self.effects.upscaling.upscale(
                    &mut Work {
                        scene: &self.scene,
                        encoder: &mut self.encoder,
                        timers: self.timers,
                        layers: &self.canvases.one,
                        kept: self.kept,
                        exposure: &self.post.exposure,
                    },
                    &colour,
                    &scaled,
                );
                self.timers.stop(&mut self.encoder, mark);
                self.canvases.one.colour = colour;
                (scaled, self.canvases.scaled_spare.take())
            }
            None => (colour, self.canvases.scaled_spare.take()),
        };
        let mut steps = Steps::new(&mut source, &mut spare, look.shown);
        self.visit(|effect, work| effect.after_upscaler(work, &mut steps));
        steps.end();
        self.canvases.scaled_spare = spare;
        if self.canvases.scaled.is_some() {
            self.canvases.scaled = Some(source.clone());
        } else {
            self.canvases.one.colour = source.clone();
        }

        if let Some(rules) = exposure {
            let mark = self.timers.start(&mut self.encoder, "exposure");
            self.post
                .expose(gpu, &mut self.encoder, &source, look.shown, rules);
            self.timers.stop(&mut self.encoder, mark);
        }
        if bloom && !(look.spares(3) && self.post.has_glow(look.shown)) {
            let mark = self.timers.start(&mut self.encoder, "glow");
            self.post.glow(gpu, &mut self.encoder, &source, look.shown);
            self.timers.stop(&mut self.encoder, mark);
        }
        let mark = self.timers.start(&mut self.encoder, "tone");
        let output = (target.view, target.format, self.timers.ends());
        self.post
            .tone(gpu, &mut self.encoder, &source, output, bloom, look.number);
        self.timers.stop(&mut self.encoder, mark);
    }

    /// What only the eye of a headset has: panels in the room, and nothing where nothing is seen.
    pub fn eye(&mut self, eyes: &mut Eyes, target: &Target<'_>) {
        let look = self.scene.look;
        let from = (look.camera.position, &look.view.steady_clip);
        eyes.panels(look.gpu, &mut self.encoder, look.frame.eye.panels, from, target);
        if let Some(hidden) = &self.hidden {
            hidden.blacken(&mut self.encoder, target.view);
        }
    }

    /// What is drawn over the picture.
    pub fn interface(&mut self, painter: &mut OverlayPainter, target: &Target<'_>) {
        let look = self.scene.look;
        if let Some(overlay) = look.frame.overlay.filter(|overlay| !overlay.is_empty()) {
            let mark = self.timers.start(&mut self.encoder, "interface");
            painter.draw(
                look.gpu,
                &mut self.encoder,
                self.scene.resources(),
                overlay,
                target.view,
                target.format,
                target.size,
                false,
                self.timers.ends(),
            );
            self.timers.stop(&mut self.encoder, mark);
        }
    }
}

/// The pictures all passes of the scene draw into. One may be missing in between.
fn pictures(layers: &Layers) -> impl Iterator<Item = Option<&wgpu::TextureView>> {
    [
        Some(&layers.colour),
        Some(&layers.motion),
        layers.reactive.as_ref(),
    ]
    .into_iter()
}
