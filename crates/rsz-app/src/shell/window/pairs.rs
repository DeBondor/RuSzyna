// SPDX-License-Identifier: MPL-2.0
//! Two pictures in the window for one which is drawn: the one between it and the last one, and its own.

use std::time::{Duration, Instant};

use rsz_input::PadState;
use rsz_render::{Page, Target};

use super::Shell;
use crate::game::{Game, Progress};
use crate::pace::frame_time;
use crate::pace::pairing::Took;

/// The screen is asked so seldom how many pictures it shows: the window may have gone to another one.
const ASKED: Duration = Duration::from_secs(2);
/// What a screen shows which doesn't tell.
const USUAL: f64 = 1.0 / 60.0;

/// Whether there is something between two pictures of the game, and the card can make it. Never with a headset on: it has a beat of its own. Nor with other windows
/// beside it, which would stand still for the time of two pictures.
pub(super) fn can_pair(game: &mut Game) -> bool {
    !game.is_worn() && !game.has_apart() && game.renderer().has_pairs() && game.goes_on()
}

impl Shell<'_> {
    /// Draws a frame, and shows the picture between it and the last one before it. The window is asked for its pictures after the card has
    /// got its work: while the game waits for the screen the card goes on.
    pub(super) fn draw_pair(&mut self, now: Instant, seconds: f64, pads: &[PadState]) {
        let (Some(window), Some(screen), Some(game)) = (&self.window, &mut self.screen, &mut self.game)
        else {
            return;
        };
        let size = (screen.config.width, screen.config.height);
        let Some(pair) = game.renderer().pair(size, screen.config.format, true) else {
            return;
        };
        let begun = Instant::now();
        let target = Target {
            view: &pair.drawn,
            format: pair.format,
            size: pair.size,
        };
        game.frame(&target, seconds, pads);
        let worked = begun.elapsed();
        if self.args.quit_after.is_some() {
            game.renderer().measure(self.args.passes);
            self.work.push(worked.as_secs_f64() * 1000.0);
            self.parts.add(game.measured());
            self.card.add(game.renderer().times());
        }
        let times = if game.renderer().has_made() {
            self.pairing.times()
        } else {
            0
        };
        let made = (0..times).map(|_| Page::Made);
        let mut waited = Duration::ZERO;
        for page in made.chain([Page::Drawn]) {
            let asked = Instant::now();
            let Some(texture) = screen.target(window.inner_size(), &mut self.hidden) else {
                break;
            };
            waited = asked.elapsed();
            let view = texture
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            game.renderer().show_page(page, &view);
            window.pre_present_notify();
            game.renderer().show(texture);
        }
        self.recovery.picture(now);
        if game.progress() == Some(Progress::Playing)
            && let Some(mark) = &mut self.mark
        {
            mark.enter(rsz_launcher_core::run::Phase::Running);
        }
        self.follow_pace(seconds, worked, waited);
    }

    /// Learns from a frame whether the next one is to have a picture before it. Nothing is done without the setting.
    pub(super) fn follow_pace(&mut self, seconds: f64, worked: Duration, waited: Duration) {
        let (Some(screen), Some(game)) = (&mut self.screen, &mut self.game) else {
            return;
        };
        if !game.renderer().has_pairs() {
            return;
        }
        if self.hidden || game.is_worn() || game.has_apart() || !game.goes_on() {
            // what comes after a menu is like what was before it
            return;
        }
        let now = Instant::now();
        let refresh = match self.refresh {
            Some((refresh, asked)) if now - asked < ASKED => refresh,
            _ => {
                let monitor = self.window.as_ref().and_then(|window| window.current_monitor());
                let rate = monitor.and_then(|monitor| monitor.refresh_rate_millihertz());
                let refresh = rate.map_or(USUAL, |rate| 1000.0 / f64::from(rate.max(1000)));
                self.refresh = Some((refresh, now));
                refresh
            }
        };
        let took = Took {
            whole: seconds,
            processor: worked.as_secs_f64(),
            card: game
                .renderer()
                .times()
                .map(|times| f64::from(times.whole) / 1000.0),
            least: frame_time(game.settings().graphics.max_fps).as_secs_f64(),
            waited: waited.as_secs_f64(),
            refresh,
        };
        let was = self.pairing.is_on();
        self.pairing.follow(&took);
        if was != self.pairing.is_on() {
            tracing::info!(made = !was, "pictures between the drawn ones");
        }
        if screen.config.desired_maximum_frame_latency != self.pairing.waiting() {
            // no picture may be on its way into a surface which is made anew
            game.renderer().settle();
            screen.config.desired_maximum_frame_latency = self.pairing.waiting();
            screen.surface.configure(&screen.gpu.device, &screen.config);
        }
        self.hold = (game.settings().graphics.low_latency)
            .then(|| Duration::from_secs_f64(self.pairing.hold(&took)))
            .filter(|hold| !hold.is_zero())
            .map(|hold| now + hold);
    }
}

#[cfg(test)]
mod tests {
    use rsz_launcher_core::settings::{FrameGeneration, Settings};

    use super::super::present_mode;

    /// A picture between two others needs the beat of the screen; a headset has its own, which the window may not hold up.
    #[test]
    fn the_window_keeps_the_beat_of_the_screen_but_never_with_a_headset() {
        let mut settings = Settings::default();
        settings.graphics.vsync = false;
        assert_eq!(present_mode(&settings, false), wgpu::PresentMode::AutoNoVsync);
        settings.graphics.frame_generation = FrameGeneration::X2;
        assert_eq!(present_mode(&settings, false), wgpu::PresentMode::AutoVsync);
        assert_eq!(present_mode(&settings, true), wgpu::PresentMode::AutoNoVsync);
    }
}
