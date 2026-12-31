// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightlayer.cpp (Encode, Decode), scene/heightmapterrain.cpp (encode_heights)
//! A tile of heights as bytes: those of the chunk `TERR` of the original.

use super::{HOLE, HeightTile, MOST_MATERIALS};
use crate::ground::Bytes;
use crate::heightmap::decode_heights;
use crate::planet::TileId;

/// The step the heights are kept in \[m\].
const STEP: f64 = 0.005;
/// The most heights along a side: one every quarter of a metre in the finest tiles.
const MOST_SIDE: usize = 4097;

/// The heights in steps of 5 mm, each as the difference to the one before; as they are where they span more than 327 m.
fn encode_heights(heights: &[f32], bytes: &mut Vec<u8>) {
    let range = heights
        .iter()
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), height| {
            (low.min(*height), high.max(*height))
        });
    let base = (f64::from(range.0) / STEP).floor() as i64;
    let top = (f64::from(range.1) / STEP).ceil() as i64;
    let Some(first) = i32::try_from(base).ok().filter(|_| top - base <= 0xffff) else {
        bytes.push(1);
        bytes.extend(heights.iter().flat_map(|height| height.to_le_bytes()));
        return;
    };
    bytes.push(0);
    bytes.extend(first.to_le_bytes());
    let mut before = 0_u16;
    for height in heights {
        let step = ((f64::from(*height) / STEP).round() as i64 - base).clamp(0, 0xffff) as u16;
        bytes.extend(step.wrapping_sub(before).to_le_bytes());
        before = step;
    }
}

impl HeightTile {
    /// Its bytes, without which tile it is, and whether there are holes among them.
    pub(super) fn to_bytes(&self) -> (Vec<u8>, bool) {
        let mut bytes = Vec::with_capacity(32 + self.heights.len() * 4);
        bytes.extend((self.side as u16).to_le_bytes());
        bytes.extend(self.spacing.to_le_bytes());
        encode_heights(&self.heights, &mut bytes);
        bytes.extend((self.palette.len() as u16).to_le_bytes());
        bytes.extend(self.palette.iter().flat_map(|material| material.to_le_bytes()));
        bytes.extend(&self.colour);
        bytes.extend(&self.holes);
        bytes.extend(self.low.to_le_bytes());
        bytes.extend(self.high.to_le_bytes());
        (bytes, !self.holes.is_empty())
    }

    /// From its bytes. `None` unless they are those of a whole tile: with every number one, every material in the palette, and nothing
    /// after the end.
    pub(super) fn from_bytes(id: TileId, bytes: &[u8], has_holes: bool) -> Option<Self> {
        let mut bytes = Bytes(bytes);
        let side = usize::from(bytes.u16()?);
        let spacing = bytes.f32()?;
        if !(2..=MOST_SIDE).contains(&side) || !spacing.is_finite() || spacing <= 0.0 {
            return None;
        }
        let count = side * side;
        let size = match bytes.0.first()? {
            1 => 1 + 4 * count,
            _ => 1 + 4 + 2 * count,
        };
        let heights = decode_heights(bytes.take(size)?, count)?;
        let materials = usize::from(bytes.u16()?);
        if !(1..=MOST_MATERIALS).contains(&materials) {
            return None;
        }
        let palette = (0..materials).map(|_| bytes.u32()).collect::<Option<_>>()?;
        let colour = bytes.take(count)?.to_vec();
        let holes = if has_holes {
            bytes.take(count)?.to_vec()
        } else {
            Vec::new()
        };
        let (low, high) = (bytes.f32()?, bytes.f32()?);
        let sound = colour.iter().all(|colour| usize::from(*colour) < materials)
            && holes.iter().all(|hole| [0, HOLE].contains(hole))
            && low.is_finite()
            && high.is_finite()
            && bytes.0.is_empty();
        sound.then_some(Self {
            id,
            side,
            spacing,
            heights,
            palette,
            colour,
            holes,
            low,
            high,
        })
    }
}
