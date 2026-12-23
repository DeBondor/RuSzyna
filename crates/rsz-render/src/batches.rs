// SPDX-License-Identifier: MPL-2.0
//! Things alike put together, so that they are drawn at a time.

use crate::ids::MaterialId;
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

/// Things drawn at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Batch {
    pub way: Way,
    pub two_sided: bool,
    pub material: MaterialId,
    /// Number of the model; nothing for a person.
    pub model: u32,
    pub first_index: u32,
    pub index_count: u32,
    /// Where its records are in the order.
    pub first: u32,
    pub count: u32,
}

/// A part of a thing to be drawn, before things alike are put together.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Draw {
    /// Things with the same key are drawn at a time.
    pub key: u64,
    pub record: u32,
}

pub(crate) const PERSON: u32 = (1 << 22) - 1;

impl Draw {
    /// The way, the sides, the material, the model and its part in one number, so that sorting puts things alike together.
    pub fn key(way: Way, two_sided: bool, material: u32, model: u32, part: u32) -> u64 {
        let way = way as u64;
        way << 62
            | u64::from(two_sided) << 61
            | u64::from(material & 0x3f_ffff) << 39
            | u64::from(model & 0x3f_ffff) << 17
            | u64::from(part & 0x1_ffff)
    }

    pub fn batch(key: u64, resources: &Resources, body_indices: u32) -> Option<Batch> {
        let model = (key >> 17) as u32 & 0x3f_ffff;
        let way = [Way::Solid, Way::Holes, Way::Blended, Way::Person][(key >> 62) as usize];
        let (first_index, index_count) = if model == PERSON {
            (0, body_indices)
        } else {
            let part = resources
                .models
                .get(model as usize)?
                .model
                .parts
                .get((key & 0x1_ffff) as usize)?;
            (part.first_index, part.index_count)
        };
        Some(Batch {
            way,
            two_sided: key >> 61 & 1 != 0,
            material: MaterialId((key >> 39) as u32 & 0x3f_ffff),
            model,
            first_index,
            index_count,
            first: 0,
            count: 0,
        })
    }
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
        if last == Some(draw.key)
            && let Some(batch) = batches.last_mut()
        {
            batch.count += 1;
        } else {
            let Some(batch) = Draw::batch(draw.key, resources, body) else {
                continue;
            };
            batches.push(Batch {
                first: order.len() as u32,
                count: 1,
                ..batch
            });
            last = Some(draw.key);
        }
        order.push(draw.record);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
