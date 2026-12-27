// SPDX-License-Identifier: MPL-2.0
//! People: a skeleton, how it moves, and a simple person of few triangles made here in code.

pub mod body;
pub mod figure;
pub mod gait;
pub mod motion;
pub mod pose;
pub mod skeleton;

use glam::{DMat4, Vec3};

pub use figure::Figure;
pub use motion::Motion;
pub use skeleton::Build;

/// A person in a picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Avatar {
    /// The same in all frames the person is in, and nobody else's.
    pub id: u64,
    /// From the frame of the person (`x` to their left, `y` up, `z` ahead, the origin on the floor) to the world.
    pub transform: DMat4,
    /// What they do.
    pub motion: Motion,
    /// Seconds, for the breath and the waving. People with different times don't move alike.
    pub time: f32,
    /// What they wear.
    pub outfit: Outfit,
    /// They are inside of a vehicle or a house.
    pub inside: bool,
    /// The head is not drawn: the camera is in it.
    pub headless: bool,
}

impl Avatar {
    /// Somebody standing, dressed in one of the outfits.
    pub fn new(id: u64, transform: DMat4) -> Self {
        Self {
            id,
            transform,
            motion: Motion::default(),
            time: 0.0,
            outfit: Outfit::numbered(id as u32),
            inside: false,
            headless: false,
        }
    }
}

/// Colours of a person, as seen (sRGB, 0 to 1). `None`: they don't wear it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Outfit {
    /// Skin.
    pub skin: Vec3,
    /// Hair.
    pub hair: Vec3,
    /// Shirt or jacket.
    pub top: Vec3,
    /// Trousers.
    pub trousers: Vec3,
    /// Shoes.
    pub shoes: Vec3,
    /// A vest over the shirt.
    pub vest: Option<Vec3>,
    /// A cap.
    pub cap: Option<Vec3>,
}

impl Outfit {
    /// How many outfits there are.
    pub const COUNT: u32 = 8;

    /// One of the outfits; the numbers go round.
    pub fn numbered(number: u32) -> Self {
        let colour = |code: u32| {
            Vec3::new(
                (code >> 16 & 255) as f32,
                (code >> 8 & 255) as f32,
                (code & 255) as f32,
            ) / 255.0
        };
        // skin, hair, top, trousers, shoes, vest, cap; 0 stands for none
        let outfits: [[u32; 7]; Self::COUNT as usize] = [
            [0xD09B78, 0x4A3222, 0x2F4B7C, 0x23262E, 0x1C1A19, 0, 0x22304A],
            [0xE2B896, 0x8C6A3F, 0x6B7785, 0x3A3F4A, 0x2B211B, 0xF06A1E, 0],
            [0xC68863, 0x1E1714, 0x8E2F2B, 0x2C3440, 0x141414, 0, 0],
            [0xD9A685, 0x9A9A98, 0x3F5F46, 0x57493A, 0x3A2A1E, 0, 0x3B4A35],
            [0x8D5A3C, 0x15100E, 0xD7D2C4, 0x34507A, 0xE8E6E0, 0, 0],
            [0xD8A47F, 0xB5532A, 0x54356B, 0x1F1F24, 0x4A3528, 0, 0],
            [0xE0B596, 0x2B1D14, 0xC9A227, 0x44474D, 0x1E1E1E, 0, 0],
            [
                0xD69E78, 0x3B2A1D, 0x24282F, 0x6E6A5E, 0x211A16, 0xD8E022, 0xD0701C,
            ],
        ];
        let [skin, hair, top, trousers, shoes, vest, cap] = outfits[(number % Self::COUNT) as usize];
        let worn = |code: u32| (code != 0).then(|| colour(code));
        Self {
            skin: colour(skin),
            hair: colour(hair),
            top: colour(top),
            trousers: colour(trousers),
            shoes: colour(shoes),
            vest: worn(vest),
            cap: worn(cap),
        }
    }

    /// Linear colours by [`body::Region`]; the fourth number is 0 for what is not worn.
    pub(crate) fn palette(&self, headless: bool) -> [[f32; 4]; body::REGIONS] {
        let linear = |colour: Vec3, there: bool| {
            let colour = colour.clamp(Vec3::ZERO, Vec3::ONE).powf(2.2);
            [colour.x, colour.y, colour.z, f32::from(u8::from(there))]
        };
        let head = !headless;
        [
            linear(self.skin, true),
            linear(self.skin, head),
            linear(self.hair, head && self.cap.is_none()),
            linear(self.top, true),
            linear(self.trousers, true),
            linear(self.shoes, true),
            linear(self.vest.unwrap_or_default(), self.vest.is_some()),
            linear(self.cap.unwrap_or_default(), head && self.cap.is_some()),
            linear(Vec3::splat(0.08), head),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn outfits_differ() {
        let all: Vec<_> = (0..Outfit::COUNT).map(Outfit::numbered).collect();
        for (index, outfit) in all.iter().enumerate() {
            assert!(
                all[index + 1..].iter().all(|other| other.top != outfit.top),
                "{index}"
            );
        }
        assert_eq!(Outfit::numbered(Outfit::COUNT), all[0]);
    }

    #[test]
    fn what_is_not_worn_is_not_drawn() {
        let outfit = Outfit {
            vest: None,
            cap: None,
            ..Outfit::numbered(0)
        };
        let palette = outfit.palette(false);
        assert_eq!(palette[body::Region::Vest as usize][3], 0.0);
        assert_eq!(palette[body::Region::Hair as usize][3], 1.0);
        assert_eq!(outfit.palette(true)[body::Region::Head as usize][3], 0.0);
    }
}
