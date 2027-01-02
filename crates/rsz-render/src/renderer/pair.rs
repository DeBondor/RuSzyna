// SPDX-License-Identifier: MPL-2.0
//! Two pictures for the screen out of one frame: the one between it and the last one, and its own.

use super::Renderer;
use crate::between::{Between, Page, Pair};
use crate::gpu::Gpu;
use crate::guard;
use crate::settings::Settings;

/// The name it has among what is left out ([`Renderer::left_out`]).
const NAME: &str = "frame generation";

/// What makes the pictures between, if the settings want it and the card can. Nothing else of it is there otherwise.
#[derive(Debug, Default)]
pub(super) struct Pairs {
    pub between: Option<Between>,
    /// The next frame is drawn into the pair, and whether a picture between is wanted.
    asked: Option<bool>,
    /// The last frame has one.
    pub made: bool,
}

impl Pairs {
    /// Follows the settings. Returns whether it had to be left out because the driver crashed on it before.
    pub fn set(&mut self, gpu: &Gpu, settings: &Settings) -> bool {
        (self.asked, self.made) = (None, false);
        if !settings.frame_generation || !Between::fits(gpu) {
            self.between = None;
            return false;
        }
        if self.between.is_none() {
            self.between = gpu.guarded(|| guard::key(NAME, ""), || Between::new(gpu));
        }
        if let Some(between) = &mut self.between {
            between.by_metalfx(gpu, settings.metalfx_frames);
        }
        self.between.is_none()
    }

    /// What is to be done for the first picture of a frame. One which isn't drawn into the pair, like a photograph, comes between the others,
    /// so that the next one can't go on from the last.
    pub fn begin(&mut self, target: &wgpu::TextureView) -> Option<bool> {
        self.made = false;
        let between = self.between.as_mut()?;
        let asked = self.asked.filter(|_| between.pages().is_drawn(target));
        if asked.is_some() {
            self.asked = None;
        } else {
            between.forget();
        }
        asked
    }
}

impl Renderer {
    /// Where the next frame is to be drawn so that a window can show a picture between it and the last one: [`Renderer::render`] gets
    /// [`Pair::drawn`] as its target. `None` without [`Settings::frame_generation`], or if the card can't. The picture between is made if it
    /// is `wanted`, and the last frame was drawn for a pair of the same size and isn't cut off from this one; [`Renderer::has_made`] tells.
    /// What is to lie on the picture has to be drawn on both then.
    pub fn pair(&mut self, size: (u32, u32), format: wgpu::TextureFormat, wanted: bool) -> Option<Pair> {
        let size = (size.0.max(1), size.1.max(1));
        let between = self.pairs.between.as_mut()?;
        self.pairs.asked = Some(wanted);
        Some(between.pages().of(&self.gpu, size, format))
    }

    /// Whether pairs can be had.
    pub fn has_pairs(&self) -> bool {
        self.pairs.between.is_some()
    }

    /// Whether there is a picture between the last frame and the one before it.
    pub fn has_made(&self) -> bool {
        self.pairs.made
    }

    /// The made picture which goes with what was drawn into that target, if there is one: what is drawn over the one belongs over the other.
    pub fn made_beside(&mut self, drawn: &wgpu::TextureView) -> Option<wgpu::TextureView> {
        let pages = self.pairs.between.as_mut()?.pages();
        (self.pairs.made && pages.is_drawn(drawn)).then(|| pages.made())?
    }

    /// Brings one of the pair onto a window, which has the size and the format the pair was asked for, after all which was drawn.
    pub fn show_page(&mut self, page: Page, window: &wgpu::TextureView) {
        let Some(between) = &mut self.pairs.between else {
            return;
        };
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        between.pages().show(&self.gpu, &mut encoder, page, window);
        self.hand_in(encoder);
    }

    /// Makes what the settings want of it, and tells what is left out.
    pub(super) fn set_pairs(&mut self, settings: &Settings) {
        if self.pairs.set(&self.gpu, settings) && !self.left_out.contains(&NAME) {
            self.left_out.push(NAME);
        }
    }
}
