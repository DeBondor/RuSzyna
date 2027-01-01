// SPDX-License-Identifier: MPL-2.0
//! Things alike put together, so that they are drawn at a time.

use crate::effects::Switches;
use crate::ids::MaterialId;
use crate::material::Features;
use crate::resources::Resources;

/// Which program draws a thing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) enum Way {
    /// All of it.
    Solid,
    /// With holes, or in parts.
    Holes,
    /// Translucent.
    Blended,
    /// A person.
    Person,
}

/// What is known of a surface before it is drawn: the features of its material and where it is. A pipeline made for it leaves out of its
/// program all the rest ([`Kinds`](crate::kinds::Kinds)).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Known(pub u32);

impl Known {
    /// Nothing is known.
    pub const NOTHING: Self = Self(1 << 31);
    /// Only the places of the corners matter, which lie as they are in the model.
    pub const LAID: Self = Self(1 << 30);
    /// `Surrounding::Inside`; the numbers are in surface.wgsl too.
    const INSIDE: u32 = 1 << 24;
    /// It shows the picture of a screen.
    const SCREEN: u32 = 1 << 25;
    /// It follows bones.
    const BENDS: u32 = 1 << 26;
    /// Those the program doesn't ask for: they decide over the way and the sides.
    const ELSEWHERE: u32 = Features::TWO_SIDED.0 | Features::WHOLE.0 | Features::CUT_OUT.0;

    pub fn of(features: Features, inside: bool, screen: bool, bends: bool) -> Self {
        let bit = |on: bool, bit: u32| if on { bit } else { 0 };
        Self(
            features.0 & !Self::ELSEWHERE
                | bit(inside, Self::INSIDE)
                | bit(screen, Self::SCREEN)
                | bit(bends, Self::BENDS),
        )
    }

    fn has(self, features: Features) -> bool {
        Features(self.0).has(features)
    }

    /// Whether it is glass with drops and dirt on it.
    pub fn is_pane(self) -> bool {
        self != Self::NOTHING && self != Self::LAID && self.has(Features::WIPED)
    }

    /// The switches whose functions do nothing for such a surface.
    pub fn needless(self) -> Switches {
        let lit_from_walls = self.0 & Self::INSIDE != 0 || self.has(Features::SUNLESS);
        let plant =
            self.has(Features::NORMAL) && (self.has(Features::SUNLESS) || self.has(Features::SHADOWLESS));
        [
            (self.has(Features::WATER), Switches::LAKE),
            (self.has(Features::WIPED), Switches::GLASS),
            (self.has(Features::SWAYS), Switches::SWAY),
            (self.has(Features::PASSES), Switches::TRACK),
            (lit_from_walls, Switches::CAB_LIGHT),
            (plant, Switches::PLANTS),
            (self.has(Features::LINE_PART), Switches::LINE_DUST),
            (!lit_from_walls, Switches::RAYS),
        ]
        .into_iter()
        .filter(|(needed, _)| !needed)
        .fold(Switches::NONE, |all, (_, switch)| all | switch)
    }
}

/// Things drawn at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Batch {
    pub way: Way,
    pub two_sided: bool,
    pub known: Known,
    pub material: MaterialId,
    /// The page of the geometry their model is in, or [`BODY`].
    pub page: u32,
    /// The first corner of the model there, from which its indices count.
    pub base: u32,
    pub first_index: u32,
    pub index_count: u32,
    /// Where its records are in the order.
    pub first: u32,
    pub count: u32,
}

/// In the place of a page: the corners of a person.
pub(crate) const BODY: u32 = u32::MAX;

impl Batch {
    /// Whether the same pipeline draws both.
    pub fn is_drawn_as(&self, other: &Self) -> bool {
        (self.way, self.two_sided, self.known) == (other.way, other.two_sided, other.known)
    }
}

/// A part of a thing to be drawn, before things alike are put together.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Draw {
    /// The way, the sides, what is known and the page: those with the same number are drawn out of the same buffers by the same program.
    rank: u64,
    /// Things with the same key and rank are drawn at a time.
    pub key: u64,
    pub record: u32,
    /// The same for all things of a material and a part, where it isn't left out.
    pub known: Known,
}

pub(crate) const PERSON: u32 = (1 << 22) - 1;
/// Pages are told apart by so many bits. Some hundred GB of models would take more.
const PAGES: u64 = (1 << 16) - 1;

impl Draw {
    /// `page`: that of the model.
    pub fn new(key: u64, known: Known, page: u32, record: u32) -> Self {
        Self {
            rank: rank(key, known, u64::from(page) & PAGES),
            key,
            record,
            known,
        }
    }

    /// Things drawn by the same program follow each other, then those out of the same buffers, then those of the same material.
    pub fn order(&self) -> (u64, u64, u32) {
        (self.rank, self.key, self.record)
    }

    /// The same for a picture of the depth alone: that of the scene, or a map of `shadows`, which has both sides of everything. Of what has no
    /// holes the material doesn't matter there unless it moves the corners, so more things go together.
    pub fn deep(mut self, shadows: bool) -> Self {
        let known = self.known;
        self.known = Known::NOTHING;
        // the shadow of a trunk which sways stands still
        let moves = known.has(Features::VERTEX_ANIMATION) || known.has(Features::SWAYS) && !shadows;
        if self.key >> 62 == Way::Solid as u64 && !moves {
            self.key &= !(0x3f_ffff << 39);
            if known.0 & Known::BENDS == 0 {
                self.known = Known::LAID;
            }
        }
        if shadows {
            self.key |= 1 << 61;
        }
        self.rank = rank(self.key, self.known, self.rank & PAGES);
        self
    }

    /// The same for a map of shadows with a part of a generated tree: its trunk and its branches go with the leaves, or they would stand in the
    /// shadow of themselves.
    pub fn deep_swaying(mut self) -> Self {
        self.key |= 1 << 61;
        self.unknown()
    }

    /// With nothing known of it.
    pub fn unknown(mut self) -> Self {
        self.known = Known::NOTHING;
        self.rank = rank(self.key, self.known, self.rank & PAGES);
        self
    }

    /// The largest number of a part which fits into a key.
    pub const LAST_PART: u32 = 0x1_ffff;

    /// The way, the sides, the material, the model and its part in one number, so that sorting puts things alike together.
    pub fn key(way: Way, two_sided: bool, material: u32, model: u32, part: u32) -> u64 {
        let way = way as u64;
        way << 62
            | u64::from(two_sided) << 61
            | u64::from(material & 0x3f_ffff) << 39
            | u64::from(model & 0x3f_ffff) << 17
            | u64::from(part & Self::LAST_PART)
    }

    fn batch(&self, resources: &Resources, body_indices: u32) -> Option<Batch> {
        let key = self.key;
        let model = (key >> 17) as u32 & 0x3f_ffff;
        let way = [Way::Solid, Way::Holes, Way::Blended, Way::Person][(key >> 62) as usize];
        let (page, base, first_index, index_count) = if model == PERSON {
            (BODY, 0, 0, body_indices)
        } else {
            let slot = resources.models.get(model as usize)?;
            let (place, (first, count)) = (slot.place()?, slot.model.range_of((key & 0x1_ffff) as u32)?);
            (place.page, place.first_corner, place.first_index + first, count)
        };
        Some(Batch {
            way,
            two_sided: key >> 61 & 1 != 0,
            known: self.known,
            material: MaterialId((key >> 39) as u32 & 0x3f_ffff),
            page,
            base,
            first_index,
            index_count,
            first: 0,
            count: 0,
        })
    }
}

fn rank(key: u64, known: Known, page: u64) -> u64 {
    // 22 bits of features, 3 of `Known` and its 2 highest
    let bits = u64::from(known.0);
    let known = bits & 0x3f_ffff | (bits >> 24 & 7) << 22 | (bits >> 30 & 3) << 25;
    key >> 61 << 61 | known << 16 | page
}

/// Puts draws which follow each other and are alike into batches.
pub(crate) fn gather(
    draws: impl Iterator<Item = Draw>,
    order: &mut Vec<u32>,
    batches: &mut Vec<Batch>,
    resources: &Resources,
    body: u32,
) {
    let mut last = None;
    for draw in draws {
        if last == Some((draw.rank, draw.key))
            && let Some(batch) = batches.last_mut()
        {
            batch.count += 1;
        } else {
            let Some(batch) = draw.batch(resources, body) else {
                continue;
            };
            batches.push(Batch {
                first: order.len() as u32,
                count: 1,
                ..batch
            });
            last = Some((draw.rank, draw.key));
        }
        order.push(draw.record);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_drawn_by_a_program_follows_each_other() {
        let draw = |way, material, features, page| {
            let known = Known::of(features, false, false, false);
            Draw::new(Draw::key(way, false, material, 7, 0), known, page, material)
        };
        let mut draws = [
            draw(Way::Holes, 1, Features::MATTE, 0),
            draw(Way::Solid, 4, Features::MATTE, 0),
            draw(Way::Solid, 3, Features::NORMAL, 0),
            draw(Way::Solid, 5, Features::MATTE, 1),
            draw(Way::Solid, 2, Features::MATTE | Features::WHOLE, 0),
        ];
        draws.sort_unstable_by_key(Draw::order);
        assert_eq!(draws.map(|draw| draw.record), [2, 4, 5, 3, 1]);
        let inside = Known::of(Features::NORMAL, true, false, false);
        assert_ne!(inside, draws[3].known);
        assert!(inside.needless().has(Switches::LAKE) && !inside.needless().has(Switches::CAB_LIGHT));
    }

    #[test]
    fn a_depth_needs_the_material_only_of_what_has_holes_or_moves() {
        let deep = |way, features, bends, shadows| {
            let known = Known::of(features, false, false, bends);
            let draw = Draw::new(Draw::key(way, false, 5, 7, 3), known, 9, 1);
            let deep = draw.deep(shadows);
            assert_eq!(deep.key >> 61 & 1 != 0, shadows);
            assert_eq!(deep.rank & PAGES, 9);
            assert_eq!(deep.key & 0x7f_ffff_ffff, draw.key & 0x7f_ffff_ffff);
            (deep.key >> 39 & 0x3f_ffff, deep.known)
        };
        let (plain, sways) = (Features::NORMAL, Features::SWAYS);
        assert_eq!(deep(Way::Solid, plain, false, false), (0, Known::LAID));
        assert_eq!(deep(Way::Solid, plain, true, false), (0, Known::NOTHING));
        assert_eq!(deep(Way::Holes, plain, false, true), (5, Known::NOTHING));
        assert_eq!(deep(Way::Solid, sways, false, false), (5, Known::NOTHING));
        assert_eq!(deep(Way::Solid, sways, false, true), (0, Known::LAID));
        let moved = Features::VERTEX_ANIMATION;
        assert_eq!(deep(Way::Solid, moved, false, true), (5, Known::NOTHING));
    }

    #[test]
    fn a_key_keeps_all_it_is_made_of() {
        let key = Draw::key(Way::Blended, true, 0x12_3456, 0x3a_bcde, 0x1_f00d);
        assert_eq!(key >> 62, Way::Blended as u64);
        assert_eq!(key >> 61 & 1, 1);
        assert_eq!(key >> 39 & 0x3f_ffff, 0x12_3456);
        assert_eq!(key >> 17 & 0x3f_ffff, 0x3a_bcde);
        assert_eq!(key & 0x1_ffff, 0x1_f00d);
        assert_eq!(
            Draw::key(Way::Person, false, 0, PERSON, 0) >> 17 & 0x3f_ffff,
            u64::from(PERSON)
        );
    }
}
