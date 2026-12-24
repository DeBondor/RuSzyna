// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/languageguard.cpp, application/windows.cpp (WndProc)
//! Shortcuts leave the language of the keyboard alone.
//!
//! Windows changes the language on Alt+Shift and the layout on Ctrl+Shift, when these keys are let go, also if they were held for a
//! shortcut such as Ctrl+Shift+A. Pressed alone they still change it, as the player wants it then.

/// Tells a press of the modifiers alone from a shortcut.
#[derive(Clone, Copy, Debug, Default)]
pub struct LanguageGuard {
    /// Another key went down while the modifiers were held.
    shortcut: bool,
}

impl LanguageGuard {
    /// A key went down. `modifier`: it is Ctrl, Alt or Shift. `held`: one of these was held already.
    pub fn key_down(&mut self, modifier: bool, held: bool) {
        if !held {
            // the first modifier of a new press, or a key alone: what was held before is over
            self.shortcut = false;
        } else if !modifier {
            self.shortcut = true;
        }
    }

    /// The system wants to change the language because of these keys. Whether it is refused; the answer counts once.
    pub fn refuses(&mut self) -> bool {
        std::mem::take(&mut self.shortcut)
    }
}

/// The messages of Windows which matter here, by their numbers in its headers.
#[cfg(any(windows, test))]
mod message {
    pub const KEYDOWN: u32 = 0x0100;
    pub const SYSKEYDOWN: u32 = 0x0104;
    pub const INPUTLANGCHANGEREQUEST: u32 = 0x0050;
    /// Forward or backward in the list of the languages: asked for by keys, not by the mouse.
    pub const BY_KEYS: usize = 0x2 | 0x4;
}

/// What a message to the window is to come to. True: it is not passed on.
///
/// `held` tells whether a key is down by its virtual code. The menu of the window needs nothing here: `winit` 0.30 answers for Windows
/// when Alt or F10 is let go and when Alt+Space gives its letter (`WM_SYSKEYUP` and `WM_SYSCHAR` in its `event_loop.rs` and
/// `keyboard.rs`), so no menu opens. A letter taken away here would lose the press for the game.
#[cfg(any(windows, test))]
fn takes(guard: &mut LanguageGuard, message: u32, key: usize, held: impl Fn(u16) -> bool) -> bool {
    const SHIFT: u16 = 0x10;
    const CONTROL: u16 = 0x11;
    const ALT: u16 = 0x12;
    match message {
        message::KEYDOWN | message::SYSKEYDOWN => {
            // each has a code for either side as well
            let of = |modifier: u16| {
                let left = 0xA0 + (modifier - SHIFT) * 2;
                [modifier, left, left + 1].map(usize::from).contains(&key)
            };
            let all = [SHIFT, CONTROL, ALT];
            let is_modifier = all.into_iter().any(of);
            let any_held = all.into_iter().any(|modifier| !of(modifier) && held(modifier));
            guard.key_down(is_modifier, any_held);
            false
        }
        message::INPUTLANGCHANGEREQUEST => key & message::BY_KEYS != 0 && guard.refuses(),
        _ => false,
    }
}

/// Puts the guard before the window.
#[cfg(windows)]
#[allow(
    unsafe_code,
    reason = "the message comes as a bare pointer from winit, and the state of the keys from the system"
)]
pub fn guard(events: &mut winit::event_loop::EventLoopBuilder<()>) {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
    use windows_sys::Win32::UI::WindowsAndMessaging::MSG;
    use winit::platform::windows::EventLoopBuilderExtWindows;

    let mut guard = LanguageGuard::default();
    events.with_msg_hook(move |message| {
        // SAFETY: winit gives a pointer to the `MSG` it just got from the system, which it keeps until this returns.
        let Some(message) = (unsafe { message.cast::<MSG>().as_ref() }) else {
            return false;
        };
        // SAFETY: it only reads, and takes any number.
        let held = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
        takes(&mut guard, message.message, message.wParam, held)
    });
}

/// Elsewhere a shortcut does nothing to the language.
#[cfg(not(windows))]
pub fn guard(_: &mut winit::event_loop::EventLoopBuilder<()>) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alt_and_shift_alone_change_the_language() {
        let mut guard = LanguageGuard::default();
        guard.key_down(true, false);
        guard.key_down(true, true);
        assert!(!guard.refuses());
    }

    #[test]
    fn a_shortcut_with_two_modifiers_does_not() {
        let mut guard = LanguageGuard::default();
        guard.key_down(true, false);
        guard.key_down(true, true);
        guard.key_down(false, true);
        assert!(guard.refuses());
        // once: the next change asked for goes through
        assert!(!guard.refuses());
    }

    #[test]
    fn a_shortcut_held_long_and_then_the_modifiers_alone() {
        let mut guard = LanguageGuard::default();
        for (modifier, held) in [(true, false), (true, true), (false, true), (false, true)] {
            guard.key_down(modifier, held);
        }
        assert!(guard.refuses());
        guard.key_down(true, false);
        guard.key_down(true, true);
        assert!(!guard.refuses());
    }

    #[test]
    fn a_shortcut_nobody_asked_about_leaves_the_next_press_alone() {
        let mut guard = LanguageGuard::default();
        guard.key_down(true, false);
        guard.key_down(false, true);
        guard.key_down(true, false);
        guard.key_down(true, true);
        assert!(!guard.refuses());
    }

    #[test]
    fn keys_without_modifiers_change_nothing() {
        let mut guard = LanguageGuard::default();
        guard.key_down(false, false);
        guard.key_down(false, false);
        assert!(!guard.refuses());
    }

    /// The messages as Windows sends them.
    #[test]
    fn the_messages_of_a_shortcut() {
        let mut guard = LanguageGuard::default();
        let mut send =
            |message, key, held: &[u16]| takes(&mut guard, message, key, |key| held.contains(&key));
        // Ctrl, Shift, A, and then the request
        assert!(!send(message::KEYDOWN, 0x11, &[0x11]));
        assert!(!send(message::KEYDOWN, 0x10, &[0x11, 0x10]));
        assert!(!send(message::KEYDOWN, 0x41, &[0x11, 0x10]));
        assert!(send(message::INPUTLANGCHANGEREQUEST, 2, &[]));
        // Alt and Shift by themselves; a held key comes again and again
        assert!(!send(message::SYSKEYDOWN, 0x12, &[0x12]));
        assert!(!send(message::SYSKEYDOWN, 0x12, &[0x12]));
        assert!(!send(message::SYSKEYDOWN, 0xA0, &[0x12, 0x10]));
        assert!(!send(message::INPUTLANGCHANGEREQUEST, 4, &[]));
        // the player clicks on another language after a shortcut
        send(message::KEYDOWN, 0x10, &[0x10]);
        send(message::KEYDOWN, 0x53, &[0x10]);
        assert!(!send(message::INPUTLANGCHANGEREQUEST, 0, &[]));
        // the letter of Alt+Space goes on to winit, which keeps the menu shut
        assert!(!send(0x0106, 0x20, &[0x12]));
    }
}
