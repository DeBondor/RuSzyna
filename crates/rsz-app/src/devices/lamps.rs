// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): Console/Console.cpp (SetLedState, BitsUpdate, Off)
//! Caps Lock and Scroll Lock as lamps of the cab.
//!
//! No driver is needed for it, but the lamps only go with the keys: the game presses them as the player would. So it does that only while
//! its window has the keyboard, and puts them back as they were when it loses it.

/// The two keys.
pub trait LockKeys {
    /// Whether Caps Lock and Scroll Lock are on.
    fn are_on(&self) -> [bool; 2];
    /// Presses one of them and lets it go: 0 Caps Lock, 1 Scroll Lock.
    fn press(&mut self, key: usize);
}

/// The keys as lamps.
#[derive(Default)]
pub struct KeyLamps {
    keys: Option<Box<dyn LockKeys>>,
    /// How they were before the game used them, and how it left them.
    before: Option<[bool; 2]>,
    now: [bool; 2],
}

impl KeyLamps {
    /// With these keys.
    pub fn new(keys: Box<dyn LockKeys>) -> Self {
        Self {
            keys: Some(keys),
            ..Self::default()
        }
    }

    /// Shows this. Nothing gives the keys back to the player.
    pub fn show(&mut self, wanted: Option<[bool; 2]>) {
        let Some(keys) = &mut self.keys else { return };
        let wanted = match (wanted, self.before) {
            (Some(wanted), Some(_)) => {
                if wanted == self.now {
                    return;
                }
                wanted
            }
            (Some(wanted), None) => {
                self.before = Some(keys.are_on());
                wanted
            }
            (None, Some(before)) => {
                self.before = None;
                before
            }
            (None, None) => return,
        };
        let on = keys.are_on();
        for (key, (on, wanted)) in on.into_iter().zip(wanted).enumerate() {
            if on != wanted {
                keys.press(key);
            }
        }
        self.now = wanted;
    }
}

impl Drop for KeyLamps {
    fn drop(&mut self) {
        self.show(None);
    }
}

/// The keys of this computer.
#[cfg(windows)]
#[derive(Clone, Copy, Debug, Default)]
pub struct SystemKeys;

#[cfg(windows)]
#[allow(unsafe_code, reason = "Windows has no other way to the keyboard")]
mod system {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CAPITAL,
        VK_SCROLL,
    };

    const KEYS: [u16; 2] = [VK_CAPITAL, VK_SCROLL];

    impl super::LockKeys for super::SystemKeys {
        fn are_on(&self) -> [bool; 2] {
            // SAFETY: it only reads, and takes any number.
            KEYS.map(|key| unsafe { GetKeyState(key.into()) } & 1 != 0)
        }

        fn press(&mut self, key: usize) {
            let Some(key) = KEYS.get(key) else { return };
            let input = [0, KEYEVENTF_KEYUP].map(|flags| INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: *key,
                        wScan: 0,
                        dwFlags: flags,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
            // SAFETY: the array has two inputs of the size given, and is only read. What isn't sent stays dark.
            unsafe { SendInput(input.len() as u32, input.as_ptr(), size_of::<INPUT>() as i32) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Clone, Default)]
    struct Stand(Arc<Mutex<([bool; 2], usize)>>);

    impl LockKeys for Stand {
        fn are_on(&self) -> [bool; 2] {
            self.0.lock().unwrap().0
        }

        fn press(&mut self, key: usize) {
            let mut keys = self.0.lock().unwrap();
            keys.0[key] ^= true;
            keys.1 += 1;
        }
    }

    #[test]
    fn the_player_gets_the_keys_back_as_they_were() {
        let stand = Stand::default();
        stand.0.lock().unwrap().0 = [true, false];
        let look = || *stand.0.lock().unwrap();
        let mut lamps = KeyLamps::new(Box::new(stand.clone()));
        lamps.show(None);
        assert_eq!(look(), ([true, false], 0));
        lamps.show(Some([false, true]));
        assert_eq!(look(), ([false, true], 2));
        lamps.show(Some([false, true]));
        assert_eq!(look().1, 2, "only a change presses anything");
        lamps.show(None);
        assert_eq!(look(), ([true, false], 4));
        lamps.show(Some([true, true]));
        drop(lamps);
        assert_eq!(look().0, [true, false]);
    }
}
