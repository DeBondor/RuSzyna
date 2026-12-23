// SPDX-License-Identifier: MPL-2.0
//! How worn and how rusty the rails are, and what of it a point of a rail shows.

/// The state of the surface of a rail, both from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wear {
    /// How bright the wheels keep the top of the head.
    pub polish: f32,
    /// How rusty everything is that no wheel touches.
    pub rust: f32,
}

impl Default for Wear {
    /// A line trains run on every day.
    fn default() -> Self {
        Self {
            polish: 0.85,
            rust: 0.55,
        }
    }
}

impl Wear {
    /// A siding hardly any wheel comes to.
    pub const FORGOTTEN: Self = Self {
        polish: 0.08,
        rust: 1.0,
    };

    /// What the name of a texture of a rail and the quality the scenery gives a track (20 for a good one, less for a worse one)
    /// tell.
    pub fn guess(texture: &str, quality: i32) -> Self {
        let name = texture
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(texture)
            .to_ascii_lowercase();
        let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
        let mut wear = Self::default();
        if has(&["unused", "nieuz", "rust", "rdza", "zardz"]) {
            wear = Self {
                polish: 0.12,
                rust: 0.95,
            };
        } else if has(&["rused", "old", "star"]) {
            wear = Self {
                polish: 0.55,
                rust: 0.85,
            };
        } else if has(&["scrub", "new", "now"]) {
            wear = Self {
                polish: 1.0,
                rust: 0.35,
            };
        }
        // from 20 down to 5
        let worse = (20_i32.saturating_sub(quality) as f32 / 15.0).clamp(0.0, 1.0);
        wear.polish *= 1.0 - 0.4 * worse;
        wear.rust += (1.0 - wear.rust) * 0.5 * worse;
        wear
    }

    /// The place across the picture of the rails (`u`) for a point with this share of the polish: 0 is rust, 0.5 dark steel, 1 bright
    /// steel.
    pub fn shade(self, polished: f64) -> f32 {
        let (polish, rust) = (self.polish.clamp(0.0, 1.0), self.rust.clamp(0.0, 1.0));
        let flank = 0.5 * (1.0 - rust);
        flank + (1.0 - flank) * polish * polished.clamp(0.0, 1.0) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worse_track_is_duller_and_rustier() {
        let good = Wear::guess("tory/rail_screw_used1", 20);
        let bad = Wear::guess("tory/rail_screw_unused1", 5);
        assert!(good.polish > bad.polish && good.rust < bad.rust);
        assert!(good.shade(1.0) > bad.shade(1.0) && good.shade(0.0) > bad.shade(0.0));
        for wear in [good, bad, Wear::guess("", i32::MIN), Wear::guess("x", i32::MAX)] {
            assert!((0.0..=1.0).contains(&wear.polish) && (0.0..=1.0).contains(&wear.rust));
            assert!((0.0..=1.0).contains(&wear.shade(1.0)) && wear.shade(1.0) >= wear.shade(0.0));
        }
    }
}
