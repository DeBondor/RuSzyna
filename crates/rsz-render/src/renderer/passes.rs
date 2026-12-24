// SPDX-License-Identifier: MPL-2.0
//! The passes of a frame, as they are recorded, and the places of the effects between and in them.

use crate::effects::slots::{Binder, Slot};
use crate::effects::{Effect, Effects, Needs, Scene, Slots, Steps, Work};
use crate::kept::Kept;
use crate::overlay::OverlayPainter;
use crate::post::{ExposureRules, Post};
use crate::resolve::Resolve;
use crate::skyview::SkyPictures;
use crate::targets::{
    Layers, ShadowTexture, colour_attachment, depth_attachment, kept_attachment, kept_depth,
};
use crate::timers::Timers;

use super::Target;
use super::canvases::Canvases;

/// Wires of a section.
#[derive(Debug)]
pub(super) struct Wires {
    pub buffer: wgpu::Buffer,
    pub count: u32,
    /// Number of the place of the section in the group `VIEW`.
    pub place: u32,
}

/// What a frame is recorded with.
pub(super) struct Recorder<'r, 'a> {
    pub scene: Scene<'a>,
    pub encoder: wgpu::CommandEncoder,
    pub timers: &'r Timers,
    pub needs: Needs,
    pub effects: &'r mut Effects,
    /// Which of them do something in this frame, in their order.
    pub on: Vec<bool>,
    pub binder: &'r Binder,
    pub kept: &'r mut Kept,
    pub canvases: &'r mut Canvases,
    pub post: &'r mut Post,
    /// Only with several samples a pixel.
    pub resolve: Option<&'r Resolve>,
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
        if !wires.is_empty() {
            pass.set_pipeline(&painter.pipelines.wire);
            for section in wires {
                painter.view(pass, section.place);
                pass.set_vertex_buffer(0, section.buffer.slice(..));
                pass.draw(0..4, 0..section.count);
            }
        }
        painter.batches(pass, &painter.lists.blended, |way, sides| {
            Some(painter.pipelines.of(way, sides))
        });
        self.visit(pass, |effect, pass| effect.transparent(scene, pass));
    }
}

impl<'a> Recorder<'_, 'a> {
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
    }

    /// Everything before the first pass, and the map of the sky if `map` says so.
    pub fn prepare(&mut self, sky: &SkyPictures, map: bool) {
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

    /// The maps of the shadows of the sun and the first lamps, so many of them.
    pub fn shadows(&mut self, maps: &ShadowTexture, count: usize) {
        if count == 0 {
            return;
        }
        let mark = self.timers.start(&mut self.encoder, "shadows");
        for (index, layer) in maps.layers.iter().enumerate().take(count) {
            let mut pass = self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("shadows"),
                depth_stencil_attachment: Some(depth_attachment(layer, 1.0)),
                ..wgpu::RenderPassDescriptor::default()
            });
            self.scene.bind(&mut pass);
            self.scene.painter.casters(&mut pass, index);
            for (effect, _) in self.effects.each().zip(&self.on).filter(|(_, on)| **on) {
                effect.cast(&self.scene, index, &mut pass);
            }
        }
        self.timers.stop(&mut self.encoder, mark);
    }

    /// The scene, up to a picture with one sample a pixel. `stars` with their number.
    pub fn draw(&mut self, wires: &[Wires], stars: (&wgpu::Buffer, u32)) {
        self.early_depth();
        self.visit(|effect, work| effect.before_opaque(work));
        self.bind(Bound::Opaque);
        let split = self.needs.split();
        let mark = self
            .timers
            .start(&mut self.encoder, if split { "opaque" } else { "scene" });
        {
            let within = Within {
                effects: self.effects,
                on: &self.on,
                timers: self.timers,
            };
            let layers = self.canvases.many.as_ref().unwrap_or(&self.canvases.one);
            let targets: Vec<_> = pictures(layers)
                .chain(layers.normal.iter().chain(&layers.albedo))
                .map(colour_attachment)
                .collect();
            let mut pass = self.encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(if split { "opaque" } else { "scene" }),
                color_attachments: &targets,
                depth_stencil_attachment: Some(if self.needs.early_depth {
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
            painter.batches(&mut pass, &painter.lists.opaque, |way, sides| {
                Some(painter.pipelines.of(way, sides))
            });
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
        if split {
            self.between();
            self.transparent(wires);
        }
        self.resolve(!split);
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
                depth_stencil_attachment: Some(depth_attachment(&layers.depth, 0.0)),
                ..wgpu::RenderPassDescriptor::default()
            });
            let scene = &self.scene;
            let painter = &scene.painter;
            scene.bind(&mut pass);
            painter.batches(&mut pass, &painter.lists.opaque, |way, sides| {
                painter.pipelines.early(way, sides)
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
        if let (Some(resolve), Some(many)) = (self.resolve, &self.canvases.many) {
            let mark = self.timers.start(&mut self.encoder, "resolve");
            let (one, gpu) = (&self.canvases.one, self.scene.gpu());
            // the early depth leaves some things out, like the edges of leaves
            resolve.depth(gpu, &mut self.encoder, &many.depth, &one.depth);
            if self.needs.copy || self.needs.copy_levels {
                resolve.colour(gpu, &mut self.encoder, &many.colour, &one.colour);
            }
            self.timers.stop(&mut self.encoder, mark);
        }
    }

    /// Between the opaque and the transparent things.
    fn between(&mut self) {
        self.resolve_opaque();
        if self.needs.depth || self.needs.copy || self.needs.copy_levels {
            let mark = self.timers.start(&mut self.encoder, "copy");
            let one = &self.canvases.one;
            self.kept.take_depth(&mut self.encoder, &one.depth);
            self.kept
                .take_copy(self.scene.gpu(), &mut self.encoder, self.post, &one.colour);
            self.timers.stop(&mut self.encoder, mark);
        }
        if !self.needs.early_depth {
            self.pyramid();
        }
        self.bind(Bound::Buffers);
        self.visit(|effect, work| effect.after_opaque(work));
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
        let targets: Vec<_> = pictures(layers).map(kept_attachment).collect();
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
                let mut work = Work {
                    scene: &self.scene,
                    encoder: &mut self.encoder,
                    timers: self.timers,
                    layers: &self.canvases.one,
                    kept: self.kept,
                    exposure: &self.post.exposure,
                };
                self.effects.upscaling.upscale(&mut work, &colour, &scaled);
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
        if bloom {
            let mark = self.timers.start(&mut self.encoder, "glow");
            self.post.glow(gpu, &mut self.encoder, &source, look.shown);
            self.timers.stop(&mut self.encoder, mark);
        }
        let mark = self.timers.start(&mut self.encoder, "tone");
        let output = (target.view, target.format);
        self.post
            .tone(gpu, &mut self.encoder, &source, output, bloom, look.number);
        self.timers.stop(&mut self.encoder, mark);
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
            );
            self.timers.stop(&mut self.encoder, mark);
        }
    }
}

/// The pictures all passes of the scene draw into.
fn pictures(layers: &Layers) -> impl Iterator<Item = &wgpu::TextureView> {
    [&layers.colour, &layers.motion, &layers.reactive].into_iter()
}
