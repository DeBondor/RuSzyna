// SPDX-License-Identifier: MPL-2.0
//! The windows beside that of the game: opened when the game wants them, closed when it doesn't any more, drawn into when they have a picture
//! ready. What they do with the system is behind [`Desktop`] and [`OwnWindow`], so that all of it can be tried without a window.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_core::glam::Vec2;
use rsz_launcher_core::text::Message;
use rsz_render::{Gpu, Renderer, Target};
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::ActiveEventLoop;
use winit::window::{Fullscreen, Window, WindowId, WindowLevel};

use super::presenter::{Pictures, Presenter, Taken};
use crate::apart::monitors::Monitor;
use crate::apart::{Area, Happened, Place, Wanted, What};
use crate::game::{Event, Game};
use crate::shell::mac;
use crate::text::plain;
use crate::ui::paint::is_srgb;

/// So long a thread of a window is waited for when its card goes.
const PATIENCE: Duration = Duration::from_millis(500);
/// The monitors are looked at so often. The system tells nobody here that one was pulled out.
const LOOKS: Duration = Duration::from_secs(1);

/// What happened to which window.
type Told = Vec<(What, Happened)>;

/// What opens windows.
pub trait Desktop {
    /// What it opens.
    type Own: OwnWindow;

    /// Opens a window.
    ///
    /// # Errors
    ///
    /// Why there is none.
    fn open(&mut self, wanted: &Wanted) -> Result<Self::Own, Message>;
}

/// A window which was opened. It closes when it is dropped.
pub trait OwnWindow {
    /// What is drawn into.
    type Picture;

    /// A picture to draw into, if one is there. This never waits.
    fn take(&mut self) -> Taken<Self::Picture>;

    /// Before all other windows, or not.
    fn set_on_top(&mut self, on_top: bool);

    /// It has another size.
    fn resized(&mut self, size: (u32, u32));
}

/// All of them.
pub struct Others<W> {
    windows: Vec<(Wanted, W)>,
    /// Those which couldn't be opened: they aren't tried in each frame again, but once the game wants them otherwise.
    refused: Vec<Wanted>,
}

impl<W> Default for Others<W> {
    fn default() -> Self {
        Self {
            windows: Vec::new(),
            refused: Vec::new(),
        }
    }
}

impl<W: OwnWindow> Others<W> {
    /// Whether there is none.
    pub fn is_empty(&self) -> bool {
        self.windows.is_empty() && self.refused.is_empty()
    }

    /// Opens what is wanted and isn't there, closes what isn't wanted any more, and tells what couldn't be opened.
    pub fn follow(&mut self, desktop: &mut impl Desktop<Own = W>, wanted: &[Wanted]) -> Told {
        let same = |one: &Wanted, other: &Wanted| {
            one.what == other.what
                && match (one.place, other.place) {
                    (Place::Fills(one), Place::Fills(other)) => one == other,
                    // where it can be moved the player has the say once it is there
                    (Place::Free { .. }, Place::Free { .. }) => true,
                    _ => false,
                }
        };
        // the monitor of one may have gone: then it isn't wanted, or not there
        self.windows
            .retain(|(own, _)| wanted.iter().any(|wanted| same(own, wanted)));
        self.refused
            .retain(|own| wanted.iter().any(|wanted| same(own, wanted)));
        let mut told = Vec::new();
        for wanted in wanted {
            if let Some((own, window)) = self.windows.iter_mut().find(|(own, _)| same(own, wanted)) {
                if own.on_top != wanted.on_top {
                    own.on_top = wanted.on_top;
                    window.set_on_top(wanted.on_top);
                }
                continue;
            }
            if self.refused.iter().any(|own| same(own, wanted)) {
                continue;
            }
            match desktop.open(wanted) {
                Ok(window) => self.windows.push((wanted.clone(), window)),
                Err(why) => {
                    told.push((wanted.what.clone(), Happened::Broken(why)));
                    self.refused.push(wanted.clone());
                }
            }
        }
        told
    }

    /// A picture of each window which has one ready. The others are left out of this frame, whatever they wait for. One which was lost is
    /// closed, and told.
    pub fn take(&mut self) -> (Vec<(usize, W::Picture)>, Told) {
        let (mut pictures, mut lost) = (Vec::new(), Vec::new());
        for (number, (wanted, window)) in self.windows.iter_mut().enumerate() {
            match window.take() {
                Taken::Picture(picture) => pictures.push((number, picture)),
                Taken::Later => {}
                Taken::Lost(why) => lost.push((number, wanted.what.clone(), why)),
            }
        }
        let mut told = Vec::new();
        if !lost.is_empty() {
            // pictures which are out belong to places in the list, so nothing is taken from it while there are any
            for (_, what, why) in &lost {
                told.push((what.clone(), Happened::Broken(plain(why.clone()))));
            }
            for (number, ..) in lost.into_iter().rev() {
                let (wanted, _) = self.windows.remove(number);
                self.refused.push(wanted);
                pictures.retain_mut(|(own, _)| {
                    let stays = *own != number;
                    *own -= usize::from(*own > number);
                    stays
                });
            }
        }
        (pictures, told)
    }

    /// What one of them shows, and the window.
    pub fn get(&mut self, number: usize) -> Option<(&What, &mut W)> {
        let (wanted, window) = self.windows.get_mut(number)?;
        Some((&wanted.what, window))
    }

    /// The first one for which this holds.
    pub fn find(&mut self, is_meant: impl Fn(&W) -> bool) -> Option<(&What, &mut W)> {
        let (wanted, window) = self.windows.iter_mut().find(|(_, window)| is_meant(window))?;
        Some((&wanted.what, window))
    }

    /// Takes them all away. They are opened anew with the next picture if they are still wanted.
    pub fn clear(&mut self) -> Vec<W> {
        self.refused.clear();
        self.windows.drain(..).map(|(_, window)| window).collect()
    }
}

/// Where the monitors are, and where the picture of the game is among them.
pub fn desktop_of(window: &Window) -> (Vec<Monitor>, Area) {
    let monitors = window.available_monitors().map(|monitor| {
        let (at, size) = (monitor.position(), monitor.size());
        Monitor {
            name: monitor.name().unwrap_or_else(|| "monitor".into()),
            area: Area {
                position: (at.x, at.y),
                size: (size.width, size.height),
            },
        }
    });
    let size = window.inner_size();
    // where the system doesn't tell it the first monitor is as good as any
    let at = window.inner_position().unwrap_or_default();
    let main = Area {
        position: (at.x, at.y),
        size: (size.width, size.height),
    };
    (monitors.collect(), main)
}

/// The windows of the system, drawn by the card of the game.
pub struct System<'a> {
    /// What gives windows.
    pub events: &'a ActiveEventLoop,
    /// The card.
    pub gpu: &'a Gpu,
    /// What the window of the game is drawn in, which the others take as well if they can.
    pub format: wgpu::TextureFormat,
}

/// A window of the system.
pub struct Apart {
    window: Arc<Window>,
    presenter: Presenter<wgpu::SurfaceTexture>,
    /// What it fills once it is shown.
    unfilled: Option<Fullscreen>,
    is_shown: bool,
    /// The keyboard is here.
    pub has_focus: bool,
}

/// The surface of one, in its thread.
struct Surface {
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    gpu: Gpu,
}

/// How the pictures of a window beside that of the game are shown. Showing one holds a lock of the card, so it may never wait for a monitor as
/// it does with `Fifo`: the whole game would wait with it.
fn present_mode(known: &[wgpu::PresentMode]) -> wgpu::PresentMode {
    [wgpu::PresentMode::Mailbox, wgpu::PresentMode::Immediate]
        .into_iter()
        .find(|mode| known.contains(mode))
        .unwrap_or(wgpu::PresentMode::AutoNoVsync)
}

impl Pictures for Surface {
    type Picture = wgpu::SurfaceTexture;

    fn next(&mut self) -> Result<Option<wgpu::SurfaceTexture>, String> {
        use wgpu::CurrentSurfaceTexture as T;
        match self.surface.get_current_texture() {
            T::Success(texture) => return Ok(Some(texture)),
            T::Suboptimal(texture) => {
                drop(texture);
                self.surface.configure(&self.gpu.device, &self.config);
            }
            T::Outdated | T::Validation => self.surface.configure(&self.gpu.device, &self.config),
            T::Lost => return Err("its surface is lost".into()),
            T::Occluded | T::Timeout => {}
        }
        Ok(None)
    }

    fn show(&mut self, picture: wgpu::SurfaceTexture) {
        self.gpu.queue.present(picture);
    }

    fn resize(&mut self, (width, height): (u32, u32)) {
        if width > 0 && height > 0 && (width, height) != (self.config.width, self.config.height) {
            (self.config.width, self.config.height) = (width, height);
            self.surface.configure(&self.gpu.device, &self.config);
        }
    }
}

fn level(on_top: bool) -> WindowLevel {
    if on_top {
        WindowLevel::AlwaysOnTop
    } else {
        WindowLevel::Normal
    }
}

impl Desktop for System<'_> {
    type Own = Apart;

    fn open(&mut self, wanted: &Wanted) -> Result<Apart, Message> {
        let mut attributes = Window::default_attributes()
            .with_title(wanted.title.clone())
            .with_window_level(level(wanted.on_top))
            // the keyboard stays with the game, and it is shown with its first picture
            .with_active(false)
            .with_visible(false);
        let mut whole = None;
        match wanted.place {
            Place::Fills(area) => {
                let mut monitors = self.events.available_monitors();
                let monitor = monitors.find(|monitor| {
                    let at = monitor.position();
                    (at.x, at.y) == area.position
                });
                let monitor = monitor.ok_or_else(|| plain("its monitor is gone"))?;
                attributes = attributes.with_position(monitor.position());
                whole = Some(Fullscreen::Borderless(Some(monitor)));
            }
            Place::Free { position, size } => {
                attributes = attributes.with_inner_size(PhysicalSize::new(size.0, size.1));
                if let Some((x, y)) = position {
                    attributes = attributes.with_position(PhysicalPosition::new(x, y));
                }
            }
        }
        let wrong = |error: String| plain(error);
        let window = self
            .events
            .create_window(attributes)
            .map_err(|error| wrong(error.to_string()))?;
        if whole.is_some() {
            // one which fills its monitor from the start takes the keyboard away from the game on Windows
            whole = mac::fill_hidden(&window, whole);
        }
        let window = Arc::new(window);
        let surface = self
            .gpu
            .instance
            .create_surface(Arc::clone(&window))
            .map_err(|error| wrong(error.to_string()))?;
        let size = window.inner_size();
        let can = surface.get_capabilities(&self.gpu.adapter);
        let mut config = surface
            .get_default_config(&self.gpu.adapter, size.width.max(1), size.height.max(1))
            .ok_or_else(|| plain("the card of the game can't draw into it"))?;
        let first = can.formats.iter().find(|format| is_srgb(**format));
        config.format = if can.formats.contains(&self.format) {
            self.format
        } else {
            first.copied().unwrap_or(config.format)
        };
        config.present_mode = present_mode(&can.present_modes);
        config.desired_maximum_frame_latency = 2;
        surface.configure(&self.gpu.device, &config);
        let gpu = self.gpu.clone();
        let presenter =
            Presenter::start(Surface { surface, config, gpu }).map_err(|error| wrong(error.to_string()))?;
        Ok(Apart {
            window,
            presenter,
            unfilled: whole,
            is_shown: false,
            has_focus: false,
        })
    }
}

impl OwnWindow for Apart {
    type Picture = wgpu::SurfaceTexture;

    fn take(&mut self) -> Taken<wgpu::SurfaceTexture> {
        self.presenter.take()
    }

    fn set_on_top(&mut self, on_top: bool) {
        self.window.set_window_level(level(on_top));
    }

    fn resized(&mut self, size: (u32, u32)) {
        self.presenter.resize(size);
    }
}

impl Apart {
    /// Whether an event is of this window.
    pub fn is(&self, id: WindowId) -> bool {
        self.window.id() == id
    }

    /// Its size, pixels.
    pub fn size(&self) -> (u32, u32) {
        let size = self.window.inner_size();
        (size.width, size.height)
    }

    /// Shows a picture once the card has all which was drawn into it. The card's own thread only hands it on: this window shows it itself, so
    /// whatever holds it up holds up nobody else.
    fn show(&mut self, picture: wgpu::SurfaceTexture, renderer: &mut Renderer) {
        let back = self.presenter.sender();
        renderer.after(move || back.show(picture));
        if !std::mem::replace(&mut self.is_shown, true) {
            self.window.set_visible(true);
            mac::fill_shown(&self.window, self.unfilled.take());
        }
    }
}

impl Drop for Apart {
    fn drop(&mut self) {
        // its surface may live a moment longer in its thread
        self.window.set_visible(false);
    }
}

/// The pictures of a frame, and how they are drawn into.
pub struct Ready {
    pictures: Vec<(usize, wgpu::SurfaceTexture, wgpu::TextureView)>,
}

impl Ready {
    /// Of these windows, those which can be drawn into now.
    pub fn new(pictures: Vec<(usize, wgpu::SurfaceTexture)>) -> Self {
        let pictures = pictures.into_iter().map(|(number, picture)| {
            let view = picture
                .texture
                .create_view(&wgpu::TextureViewDescriptor::default());
            (number, picture, view)
        });
        Self {
            pictures: pictures.collect(),
        }
    }

    /// What is drawn where.
    pub fn targets<'t>(&'t self, others: &'t Others<Apart>) -> Vec<(&'t What, Target<'t>)> {
        let of = |(number, picture, view): &'t (usize, wgpu::SurfaceTexture, wgpu::TextureView)| {
            let (wanted, _) = others.windows.get(*number)?;
            let target = Target {
                view,
                format: picture.texture.format(),
                size: (picture.texture.width(), picture.texture.height()),
            };
            Some((&wanted.what, target))
        };
        self.pictures.iter().filter_map(of).collect()
    }

    /// Shows them, after the picture of the game.
    pub fn show(self, others: &mut Others<Apart>, renderer: &mut Renderer) {
        for (number, picture, _) in self.pictures {
            if let Some((_, window)) = others.get(number) {
                window.show(picture, renderer);
            }
        }
    }
}

/// What the window of the game keeps of those beside it.
#[derive(Default)]
pub struct Beside {
    others: Others<Apart>,
    /// When the monitors were looked at last.
    looked: Option<Instant>,
    /// What the game knows of the keyboard: whether one of its windows has it.
    told_focus: Option<bool>,
    /// The player holds one of them by its frame, and the system lets nothing else happen but what the windows are told.
    moves: bool,
}

impl Beside {
    /// Opens and closes what the game wants, and gives those which can be drawn into now. Nothing where there are none, as the game comes.
    pub fn prepare(
        &mut self,
        system: &mut System<'_>,
        window: &Window,
        game: &mut Game,
        now: Instant,
    ) -> Option<Ready> {
        if !game.has_apart() && self.others.is_empty() {
            return None;
        }
        if self
            .looked
            .is_none_or(|looked| now.duration_since(looked) > LOOKS)
        {
            self.looked = Some(now);
            let (monitors, main) = desktop_of(window);
            game.set_desktop(monitors, main);
        }
        let mut told = self.others.follow(system, game.apart());
        let (pictures, lost) = self.others.take();
        told.extend(lost);
        for (what, happened) in told {
            game.of_apart(&what, happened);
        }
        Some(Ready::new(pictures))
    }

    /// The loop goes on by itself, and everything the system had to say was said. The keyboard may have gone from one window of the game to
    /// another: only when none of them has it, it is somewhere else.
    pub fn calm(&mut self, game: Option<&mut Game>, has_focus: bool) {
        self.moves = false;
        let Some(game) = game.filter(|_| !self.others.is_empty() || self.told_focus.is_some()) else {
            return;
        };
        let has = has_focus || self.others.find(|window| window.has_focus).is_some();
        if self.told_focus != Some(has) {
            self.told_focus = Some(has);
            game.event(Event::Focus(has));
        }
    }

    /// The window of the game has the keyboard or lost it. True when the game is to hear of it at once.
    pub fn focus(&mut self, focused: bool) -> bool {
        let at_once = self.others.is_empty();
        if at_once {
            self.told_focus = Some(focused);
        }
        at_once
    }

    /// What is drawn where.
    pub fn targets<'t>(&'t self, ready: &'t Ready) -> Vec<(&'t What, Target<'t>)> {
        ready.targets(&self.others)
    }

    /// Shows what was drawn, after the picture of the game.
    pub fn show(&mut self, ready: Ready, renderer: &mut Renderer) {
        ready.show(&mut self.others, renderer);
    }

    /// Takes an event of one of them. What is typed there comes back, for the train is driven on with it, and so does what is none of theirs.
    pub fn event(
        &mut self,
        (id, event): (WindowId, WindowEvent),
        main: &Window,
        game: &mut Game,
    ) -> Option<WindowEvent> {
        if id == main.id() {
            return Some(event);
        }
        let (what, window) = self.others.find(|window| window.is(id))?;
        let happened = match event {
            WindowEvent::Focused(focused) => {
                window.has_focus = focused;
                return None;
            }
            WindowEvent::KeyboardInput { .. } | WindowEvent::ModifiersChanged(_) => return Some(event),
            WindowEvent::Resized(size) => {
                let size = (size.width, size.height);
                window.resized(size);
                Happened::Resized(size)
            }
            WindowEvent::Moved(at) => Happened::Moved((at.x, at.y)),
            WindowEvent::CloseRequested => Happened::Closed,
            WindowEvent::CursorMoved { position, .. } => {
                let (wide, high) = window.size();
                let share = |at: f64, side: u32| (at / f64::from(side.max(1))) as f32;
                Happened::Pointer(Vec2::new(share(position.x, wide), share(position.y, high)))
            }
            WindowEvent::CursorLeft { .. } => Happened::PointerGone,
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => Happened::Button(state == ElementState::Pressed),
            WindowEvent::MouseWheel { delta, .. } => {
                Happened::Wheel(mac::notches(delta, window.window.scale_factor()))
            }
            _ => return None,
        };
        if matches!(happened, Happened::Moved(_) | Happened::Resized(_)) {
            // while it is held by its frame the loop stands, and only the redrawing of a window comes through
            self.moves = true;
            main.request_redraw();
        }
        game.of_apart(what, happened);
        None
    }

    /// What one of them shows, by an event of it.
    pub fn what(&mut self, id: WindowId) -> Option<What> {
        let (what, _) = self.others.find(|window| window.is(id))?;
        Some(what.clone())
    }

    /// Whether the window of the game has to ask for its next picture itself.
    pub fn is_held(&self) -> bool {
        self.moves
    }

    /// The card goes: none of them may hold it any more. All which was drawn has to be shown before.
    pub fn clear(&mut self) {
        end(self.others.clear());
    }
}

/// Ends the threads of windows whose card goes.
fn end(windows: Vec<Apart>) {
    for window in windows {
        window.presenter.end(PATIENCE);
    }
}

#[cfg(test)]
mod tests;
