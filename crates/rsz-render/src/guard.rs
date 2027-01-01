// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/drivercrashguard.h (what it is asked for)
//! Protection from drivers which crash while they compile a program.
//!
//! Such a fault takes the whole game down, so all that can be done is to write down what is being made before the driver gets it, and to
//! leave that out the next time. The writing is the application's ([`DriverGuard`]); the renderer says what it is about to make, and goes
//! on without the effect when it is told that the driver crashed on it.

use crate::shaders::{ALL, Program};

/// Whoever writes down what the driver is about to compile.
pub trait DriverGuard: Send + Sync + std::fmt::Debug {
    /// Writes `key` down, calls `make`, and crosses it out again. False, and `make` is not called, if the driver crashed on that key
    /// before. A key names the thing, and has a hash of its programs, so that a changed program is tried again.
    fn run(&self, key: &str, make: &mut dyn FnMut()) -> bool;
}

/// Which of the lists of [`ALL`] has the programs of an effect; the first has those of the scene.
fn list_of(effect: &str) -> usize {
    let names = [
        "scene",
        "picture",
        "upscaling",
        "sky volume",
        "particles",
        "nature",
        "ground",
        "lamps",
        "windscreen",
        "ray tracing",
    ];
    names.iter().position(|name| *name == effect).unwrap_or(0)
}

/// The key of an effect, or of the scene, for the kind of pipelines `kind` tells of.
pub(crate) fn key(effect: &str, kind: &str) -> String {
    // FNV-1a
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut add = |bytes: &[u8]| {
        for byte in bytes {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    let programs: &[Program] = ALL[list_of(effect)];
    for program in programs {
        add(program.text(true).as_bytes());
    }
    add(kind.as_bytes());
    format!("{effect} {hash:016x}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_differ_by_the_thing_and_its_programs() {
        let keys = [
            key("scene", ""),
            key("scene", "with samples"),
            key("ground", ""),
            key("windscreen", ""),
        ];
        for (index, one) in keys.iter().enumerate() {
            assert!(keys[index + 1..].iter().all(|other| other != one), "{keys:?}");
        }
        assert_eq!(keys[2], key("ground", ""));
        assert!(keys[2].starts_with("ground "));
    }
}
