// SPDX-License-Identifier: MPL-2.0
//! What a Mac does otherwise with a window: its sizes are points, of which one is four pixels on a Retina screen, and Cmd+Q ends a program,
//! as do Quit in the Dock and the end of the session of the player. Full screen is a space of its own, and most scroll with their fingers.

use rsz_input::Key;
use rsz_launcher_core::settings::WindowMode;
use winit::dpi::{LogicalSize, PhysicalSize, Size};
use winit::event::MouseScrollDelta;
use winit::window::{Fullscreen, Window};

/// The game runs on a Mac.
const IS_MAC: bool = cfg!(target_os = "macos");

/// A size as the system counts those of windows.
fn size_on(is_mac: bool, width: u32, height: u32) -> Size {
    if is_mac {
        LogicalSize::new(width, height).into()
    } else {
        PhysicalSize::new(width, height).into()
    }
}

/// The size of a window: in points on a Mac, or it would be a quarter as large on a Retina screen, and in pixels elsewhere.
pub fn sized(width: u32, height: u32) -> Size {
    size_on(IS_MAC, width, height)
}

fn closes_on(is_mac: bool, key: Key, command: bool) -> bool {
    is_mac && command && key == Key::Q
}

/// Whether this key ends the game: Q while the command key is held, on a Mac. The player is asked as with the button of the window.
pub fn closes(key: Key, command: bool) -> bool {
    closes_on(IS_MAC, key, command)
}

fn captures_on(is_mac: bool, mode: WindowMode) -> bool {
    !is_mac && mode == WindowMode::Fullscreen
}

/// Whether the screen belongs to the game alone, with a mode of its own. On a Mac a window over the whole screen has a space of its own, from
/// which the player gets to the others as always, and the screen keeps its mode; so does the C++ program.
pub fn captures(mode: WindowMode) -> bool {
    captures_on(IS_MAC, mode)
}

fn is_full_on(is_mac: bool, asked: bool, found: bool) -> bool {
    if is_mac { found } else { asked }
}

/// Whether the window is over the whole screen now. `asked` is what the game wanted last: on a Mac the player can also do it by the green
/// button or a key of the system, and the system can refuse.
pub fn is_full(window: &Window, asked: bool) -> bool {
    is_full_on(IS_MAC, asked, window.fullscreen().is_some())
}

/// A window about to open: over the whole screen at once, but on a Mac only when it is seen, with [`fill_shown`]. The system gives no space to
/// a window which isn't there.
pub fn fill_hidden(window: &Window, whole: Option<Fullscreen>) -> Option<Fullscreen> {
    if IS_MAC {
        return whole;
    }
    window.set_fullscreen(whole);
    None
}

/// The window is seen now: what [`fill_hidden`] left is done.
pub fn fill_shown(window: &Window, left: Option<Fullscreen>) {
    if left.is_some() {
        window.set_fullscreen(left);
    }
}

/// Whether the window takes a size now which was over the whole screen just before. On a Mac it is on its way back for a second, and gets the
/// size it had.
pub fn takes_size(was_full: bool) -> bool {
    !(IS_MAC && was_full)
}

/// How far fingers go for one notch of a wheel on a Mac, points: a list then goes along with them.
const POINTS: f64 = 60.0;

fn notches_on(is_mac: bool, delta: MouseScrollDelta, scale: f64) -> f32 {
    match delta {
        // a slow notch of a mouse is a tenth of a line there, and a fast one is several
        MouseScrollDelta::LineDelta(_, y) if is_mac => y.signum() * y.abs().ceil(),
        MouseScrollDelta::LineDelta(_, y) => y,
        MouseScrollDelta::PixelDelta(at) if is_mac => (at.y / scale / POINTS) as f32,
        MouseScrollDelta::PixelDelta(at) => at.y as f32 / 100.0,
    }
}

/// The notches of a wheel, up being positive, also in parts from a trackpad. `scale` is how many pixels a point of the window has.
pub fn notches(delta: MouseScrollDelta, scale: f64) -> f32 {
    notches_on(IS_MAC, delta, scale)
}

/// The menu a program has by itself would end it at once with Cmd+Q, without a question and without saving.
#[cfg(target_os = "macos")]
pub fn ask_before_quitting(events: &mut winit::event_loop::EventLoopBuilder<()>) {
    use winit::platform::macos::EventLoopBuilderExtMacOS;
    events.with_default_menu(false);
}

/// Nothing to do elsewhere.
#[cfg(not(target_os = "macos"))]
pub fn ask_before_quitting(_: &mut winit::event_loop::EventLoopBuilder<()>) {}

/// Quit in the Dock, or the player logs out: the system would end the program at once, and nothing after the loop of events would be done. It is
/// told to wait, and [`winit::application::ApplicationHandler::user_event`] comes in its place. A session which was to end goes on then, as
/// with any program which asks; the player ends it again.
#[cfg(target_os = "macos")]
pub fn hear_quitting(events: &winit::event_loop::EventLoop<()>) {
    if !quitting::hear(events.create_proxy()) {
        tracing::warn!(
            "the system ends the game without a question: winit has another delegate than expected"
        );
    }
}

/// Nothing to do elsewhere.
#[cfg(not(target_os = "macos"))]
pub fn hear_quitting(_: &winit::event_loop::EventLoop<()>) {}

#[cfg(target_os = "macos")]
mod quitting {
    use std::sync::OnceLock;

    use objc2::ffi::class_addMethod;
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::sel;
    use winit::event_loop::EventLoopProxy;

    /// Who is told. There is one loop of events in a program.
    static TOLD: OnceLock<EventLoopProxy<()>> = OnceLock::new();

    type Method = extern "C-unwind" fn(&AnyObject, Sel, *const AnyObject) -> usize;

    /// `NSTerminateCancel`
    const NOT_NOW: usize = 0;

    /// `applicationShouldTerminate:`
    extern "C-unwind" fn should_terminate(_: &AnyObject, _: Sel, _: *const AnyObject) -> usize {
        if let Some(told) = TOLD.get() {
            // a loop which has ended needs no word any more
            let _ = told.send_event(());
        }
        NOT_NOW
    }

    /// Gives the delegate of winit the method it doesn't have. Another delegate can't take its place: winit looks for its own.
    #[allow(
        unsafe_code,
        reason = "a method is given to a class of Objective-C while the program runs"
    )]
    pub fn hear(told: EventLoopProxy<()>) -> bool {
        let Some(class) = AnyClass::get(c"WinitApplicationDelegate") else {
            return false;
        };
        let _ = TOLD.set(told);
        // SAFETY: the types are those of the method: it gives an NSUInteger, and takes the object, the selector and an object
        unsafe {
            let method = std::mem::transmute::<Method, Imp>(should_terminate);
            class_addMethod(
                std::ptr::from_ref(class).cast_mut(),
                sel!(applicationShouldTerminate:),
                method,
                c"Q@:@".as_ptr(),
            )
            .as_bool()
        }
    }
}

#[cfg(test)]
mod tests {
    use winit::dpi::PhysicalPosition;

    use super::*;

    #[test]
    fn a_window_is_as_large_on_a_retina_screen_as_on_another() {
        let pixels = |is_mac, scale| {
            let size: PhysicalSize<u32> = size_on(is_mac, 1280, 720).to_physical(scale);
            (size.width, size.height)
        };
        assert_eq!(pixels(true, 1.0), (1280, 720));
        assert_eq!(pixels(true, 2.0), (2560, 1440));
        // elsewhere the player says how many pixels there are
        assert_eq!(pixels(false, 1.5), (1280, 720));
    }

    #[test]
    fn a_mac_keeps_the_mode_of_its_screen() {
        for mode in [
            WindowMode::Windowed,
            WindowMode::Borderless,
            WindowMode::Fullscreen,
        ] {
            assert!(!captures_on(true, mode));
            assert_eq!(captures_on(false, mode), mode == WindowMode::Fullscreen);
        }
    }

    #[test]
    fn a_mac_knows_by_itself_whether_a_window_is_over_the_whole_screen() {
        // the green button did it, and the system refused
        assert!(is_full_on(true, false, true) && !is_full_on(true, true, false));
        assert!(!is_full_on(false, false, true) && is_full_on(false, true, false));
    }

    #[test]
    fn fingers_scroll_as_far_on_a_retina_screen_as_on_another() {
        let pixels = |y| MouseScrollDelta::PixelDelta(PhysicalPosition::new(0.0, y));
        assert_eq!(notches_on(true, pixels(30.0), 1.0), 0.5);
        assert_eq!(notches_on(true, pixels(60.0), 2.0), 0.5);
        assert_eq!(notches_on(true, pixels(-120.0), 2.0), -1.0);
        assert_eq!(notches_on(false, pixels(50.0), 2.0), 0.5);
    }

    #[test]
    fn a_slow_notch_of_a_mouse_is_a_whole_one_on_a_mac() {
        let lines = |y| MouseScrollDelta::LineDelta(0.0, y);
        let on = |is_mac| [0.1, -0.1, 1.0, 2.4, 0.0].map(|y| notches_on(is_mac, lines(y), 2.0));
        assert_eq!(on(true), [1.0, -1.0, 1.0, 3.0, 0.0]);
        assert_eq!(on(false), [0.1, -0.1, 1.0, 2.4, 0.0]);
    }

    #[test]
    fn the_command_key_with_q_ends_the_game_on_a_mac_alone() {
        assert!(closes_on(true, Key::Q, true));
        assert!(!closes_on(true, Key::Q, false) && !closes_on(true, Key::W, true));
        assert!(!closes_on(false, Key::Q, true));
    }
}
