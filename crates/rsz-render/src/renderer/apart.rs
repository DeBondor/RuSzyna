// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/pythonscreenviewer.cpp
//! What windows beside that of the game need: a texture of the scene by itself, and something to do once the card has the pictures.

use glam::Vec2;

use super::{Renderer, Target};
use crate::ids::TextureId;

impl Renderer {
    /// Shows a part of a texture, and black where it has none: the screen of a cab in a window of its own. Nothing is drawn a second time for
    /// it. A place in the target, 0 to 1 from the left upper corner, has the place `(place + offset) / scale` of the texture.
    pub fn show_texture(
        &mut self,
        texture: Option<TextureId>,
        (offset, scale): (Vec2, Vec2),
        target: &Target<'_>,
    ) {
        let mut encoder = self
            .gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("window of a screen"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..wgpu::RenderPassDescriptor::default()
        }));
        let textures = &self.resources.textures;
        if let Some(view) = texture.and_then(|id| textures.get(id)?.view()) {
            self.eyes
                .show_part(&self.gpu, &mut encoder, view, (offset, scale), target);
        }
        self.hand_in(encoder);
    }

    /// Does something once all which was drawn has been given to the card, on the thread which gives it. It may not wait there.
    pub fn after(&mut self, then: impl FnOnce() + Send + 'static) {
        self.finisher.after(then);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use glam::Vec2;

    use crate::common::*;

    #[test]
    fn a_window_shows_the_part_of_a_screen_it_is_to_and_black_beside_it() {
        let Some(mut stage) = Stage::new((64, 64), plain_settings()) else {
            return;
        };
        let canvas = stage.renderer.resources.canvas(2, 2);
        // red and green above, blue and white below
        let texels = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 255, 255],
        ];
        assert!(stage.renderer.resources.paint(canvas, &texels.concat()));
        let mut shown = |texture, offset, scale| {
            stage
                .renderer
                .show_texture(texture, (offset, scale), &stage.target.target());
            stage.renderer.settle();
            stage.read()
        };
        let whole = shown(Some(canvas), Vec2::ZERO, Vec2::ONE);
        assert!(is_red(whole.pixel(4, 4)) && is_green(whole.pixel(60, 4)) && is_blue(whole.pixel(4, 60)));
        // the right half alone
        let half = shown(Some(canvas), Vec2::new(1.0, 0.0), Vec2::new(2.0, 1.0));
        assert!(is_green(half.pixel(40, 4)) && half.brightness(60, 60) > 600);
        // it begins in the middle of the window
        let aside = shown(Some(canvas), Vec2::new(-0.5, 0.0), Vec2::new(0.5, 1.0));
        assert_eq!(aside.brightness(16, 4), 0);
        assert!(is_red(aside.pixel(36, 4)) && is_green(aside.pixel(60, 4)));
        for (texture, scale) in [(None, Vec2::ONE), (Some(canvas), Vec2::ZERO)] {
            let black = shown(texture, Vec2::ZERO, scale);
            assert_eq!(black.brightness(32, 32), 0);
        }
    }

    #[test]
    fn what_is_to_follow_the_pictures_is_done_when_all_is_settled() {
        let Some(mut stage) = Stage::new((8, 8), plain_settings()) else {
            return;
        };
        for overlap in [false, true] {
            stage.renderer.set_overlap(overlap);
            let done = Arc::new(AtomicBool::new(false));
            let told = Arc::clone(&done);
            stage.renderer.after(move || told.store(true, Ordering::Relaxed));
            stage.renderer.settle();
            assert!(done.load(Ordering::Relaxed), "{overlap}");
        }
    }
}
