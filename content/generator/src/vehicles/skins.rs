// SPDX-License-Identifier: MPL-2.0
//! The colours of the vehicles, which are nobody's: a skin is a palette with a few pictures beside it.

use crate::image::{Image, shade, solid};
use crate::math::Dice;
use crate::mesh::Paint;
use crate::palette::{COLOURS, cell, piece};
use crate::textures::palette;

const SIZE: (f64, f64) = (256.0, 256.0);

/// The type and the number of the vehicle, in large letters.
pub fn name() -> Paint {
    piece(SIZE, [129.0, 1.0, 255.0, 31.0])
}

/// A second line of letters, smaller: what the vehicle is for.
pub fn note() -> Paint {
    piece(SIZE, [129.0, 33.0, 255.0, 47.0])
}

/// A grille with louvres.
pub fn grille() -> Paint {
    piece(SIZE, [129.0, 49.0, 191.0, 111.0])
}

/// A round sign with a picture of the animal the type is called after.
pub fn animal() -> Paint {
    piece(SIZE, [193.0, 49.0, 255.0, 111.0])
}

/// Boards beside each other, for the walls of wagons.
pub fn boards() -> Paint {
    piece(SIZE, [1.0, 129.0, 127.0, 255.0])
}

/// The colours of a vehicle and what is written on it.
#[derive(Clone, Copy, Debug)]
pub struct Livery {
    /// The name of the skin, as a trainset gives it.
    pub skin: &'static str,
    pub name: &'static str,
    pub note: &'static str,
    pub body: [u8; 3],
    pub low: [u8; 3],
    pub stripe: [u8; 3],
    pub roof: [u8; 3],
    pub door: [u8; 3],
    pub front: [u8; 3],
    animal: Animal,
}

#[derive(Clone, Copy, Debug)]
enum Animal {
    Bumblebee,
    Oriole,
    None,
}

const CREAM: [u8; 3] = [238, 226, 196];

/// All skins.
pub const LIVERIES: [Livery; 5] = [
    Livery {
        skin: "tek4_sliwka",
        name: "TEK4-007",
        note: "TRZMIEL",
        body: [104, 48, 96],
        low: [66, 34, 66],
        stripe: CREAM,
        roof: [118, 120, 124],
        door: [104, 48, 96],
        front: [236, 178, 52],
        animal: Animal::Bumblebee,
    },
    Livery {
        skin: "tek4_mieta",
        name: "TEK4-012",
        note: "TRZMIEL",
        body: [72, 150, 128],
        low: [44, 84, 78],
        stripe: CREAM,
        roof: [118, 120, 124],
        door: [72, 150, 128],
        front: [226, 110, 74],
        animal: Animal::Bumblebee,
    },
    Livery {
        skin: "twp2_wilga",
        name: "TWP2 WILGA",
        note: "KLASA 2 CLASS",
        body: [228, 168, 44],
        low: [88, 44, 82],
        stripe: CREAM,
        roof: [150, 152, 154],
        door: [88, 44, 82],
        front: [228, 168, 44],
        animal: Animal::Oriole,
    },
    Livery {
        skin: "twe1_rdza",
        name: "TWE1 0231",
        note: "25 T  36 M3",
        body: [132, 76, 58],
        low: [96, 58, 46],
        stripe: [222, 218, 206],
        roof: [110, 110, 112],
        door: [112, 64, 50],
        front: [132, 76, 58],
        animal: Animal::None,
    },
    Livery {
        skin: "twk1_oliwka",
        name: "TWK1 0118",
        note: "22 T  48 M3",
        body: [112, 116, 72],
        low: [78, 82, 54],
        stripe: [222, 218, 206],
        roof: [138, 138, 136],
        door: [94, 98, 60],
        front: [112, 116, 72],
        animal: Animal::None,
    },
];

/// The picture of a skin.
pub fn picture(l: &Livery) -> Image {
    let mut colours = COLOURS;
    for (which, colour) in [
        (cell::BODY, l.body),
        (cell::BODY_LOW, l.low),
        (cell::STRIPE, l.stripe),
        (cell::ROOF, l.roof),
        (cell::DOOR, l.door),
        (cell::FRONT, l.front),
    ] {
        colours[usize::from(which)] = colour;
    }
    let mut p = palette(&colours);
    let (glass, side) = (i64::from(cell::GLASS), p.width as i64 / 16);
    p.rect(glass % 8 * side, glass / 8 * side, side, side, [44, 54, 64, 90]);
    let letters = solid([250, 246, 232]);
    p.rect(128, 0, 128, 32, solid(l.body));
    p.text_in([130, 2, 124, 28], l.name, letters);
    p.rect(128, 32, 128, 16, solid(l.body));
    p.text_in([130, 34, 124, 12], l.note, letters);
    let steel = [128, 130, 134];
    p.rect(128, 48, 64, 64, solid(shade(steel, -0.45)));
    for y in 0..16 {
        p.rect(130, 50 + y * 4, 60, 2, solid(steel));
    }
    p.frame([128, 48, 64, 64], 2, solid(shade(steel, 0.2)));
    p.rect(192, 48, 64, 64, solid(l.body));
    draw_animal(&mut p, l.animal);
    // boards
    let mut dice = Dice::new(l.skin.len() as u64);
    for i in 0..8 {
        let c = shade(l.body, [-0.12, -0.04, 0.03, 0.09][dice.below(4)]);
        p.rect(i * 16, 128, 16, 128, solid(c));
        p.rect(i * 16, 128, 1, 128, solid(shade(l.body, -0.45)));
        for _ in 0..12 {
            let (x, y) = (i * 16 + 2 + dice.below(12) as i64, 128 + dice.below(110) as i64);
            p.rect(x, y, 1, 6 + dice.below(12) as i64, solid(shade(c, -0.15)));
        }
    }
    p
}

fn draw_animal(p: &mut Image, animal: Animal) {
    let (white, black, yellow) = (solid([246, 242, 230]), solid([34, 30, 34]), solid([244, 190, 40]));
    if matches!(animal, Animal::None) {
        return;
    }
    p.disc(224, 80, 30, white);
    match animal {
        Animal::Bumblebee => {
            // wings, a round striped body, a head
            for (x, y) in [(214, 66), (224, 62)] {
                p.disc(x, y, 9, solid([190, 214, 226]));
            }
            p.disc(222, 84, 15, black);
            for y in 70..99_i64 {
                for x in 207..238_i64 {
                    let inside = (x - 222).pow(2) + (y - 84).pow(2) <= 15 * 15;
                    if inside && (x - 210).rem_euclid(12) < 5 {
                        p.set(x, y, yellow);
                    }
                }
            }
            p.disc(239, 86, 7, black);
            p.disc(241, 84, 1, white);
            for i in 0..6 {
                p.set(242 + i, 78 - i, black);
            }
        }
        Animal::Oriole => {
            // a yellow bird with a black wing and a red beak
            p.disc(222, 82, 13, yellow);
            p.disc(236, 70, 8, yellow);
            for i in 0..14 {
                p.rect(200 + i, 88 - i / 3, 1, 5, black);
            }
            for i in 0..9 {
                p.rect(212 + i, 78 + i / 2, 9, 2, black);
            }
            p.disc(238, 69, 1, black);
            for i in 0..6 {
                p.rect(243 + i, 70 + i / 3, 1, 3 - i / 2, solid([206, 70, 40]));
            }
        }
        Animal::None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skin_has_the_colours_of_its_livery() {
        for l in &LIVERIES {
            let p = picture(l);
            // the cell of the body is the first one in the fourth row
            assert_eq!(p.get(8, 3 * 16 + 8), solid(l.body), "{}", l.skin);
            let (glass, side) = (usize::from(cell::GLASS), p.width / 16);
            assert_eq!(
                p.get(glass % 8 * side + side / 2, glass / 8 * side + side / 2)[3],
                90,
                "{}",
                l.skin
            );
        }
    }
}
