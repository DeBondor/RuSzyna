// SPDX-License-Identifier: MPL-2.0
//! What a Mac does otherwise with a window: its sizes are points, of which one is four pixels on a Retina screen, and Cmd+Q ends a program.

use rsz_input::Key;
use winit::dpi::{LogicalSize, PhysicalSize, Size};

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

/// The menu a program has by itself would end it at once with Cmd+Q, without a question and without saving.
#[cfg(target_os = "macos")]
pub fn ask_before_quitting(events: &mut winit::event_loop::EventLoopBuilder<()>) {
    use winit::platform::macos::EventLoopBuilderExtMacOS;
    events.with_default_menu(false);
}

/// Nothing to do elsewhere.
#[cfg(not(target_os = "macos"))]
pub fn ask_before_quitting(_: &mut winit::event_loop::EventLoopBuilder<()>) {}

#[cfg(test)]
mod tests {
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
    fn the_command_key_with_q_ends_the_game_on_a_mac_alone() {
        assert!(closes_on(true, Key::Q, true));
        assert!(!closes_on(true, Key::Q, false) && !closes_on(true, Key::W, true));
        assert!(!closes_on(false, Key::Q, true));
    }
}
