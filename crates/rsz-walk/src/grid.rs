// SPDX-License-Identifier: MPL-2.0
//! Where in a vehicle a person can stand, on a grid of a few centimetres. Made once by the builder; it answers whether
//! somebody is inside, and where to put somebody down.

use crate::geom::lift;
use rsz_core::glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

/// A height at which one can stand over a cell.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GridNode {
    /// Of the floor, m.
    pub height: f32,
    /// Nodes with the same number can be reached from each other on foot. 0 is the largest area.
    pub area: u16,
    /// Under a roof, in a room of the vehicle: nothing outside can touch a person here.
    pub inside: bool,
}

/// The places to stand of a vehicle, in its own frame.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "GridData", into = "GridData")]
pub struct WalkGrid {
    origin: DVec2,
    cell: f64,
    size: [usize; 2],
    /// For every cell the first of its nodes, and the number of all nodes at the end.
    starts: Vec<u32>,
    nodes: Vec<GridNode>,
}

#[derive(Serialize, Deserialize)]
struct GridData {
    origin: DVec2,
    cell: f64,
    size: [usize; 2],
    counts: Vec<u8>,
    nodes: Vec<GridNode>,
}

impl From<WalkGrid> for GridData {
    fn from(g: WalkGrid) -> Self {
        Self {
            origin: g.origin,
            cell: g.cell,
            size: g.size,
            counts: g.starts.windows(2).map(|w| (w[1] - w[0]) as u8).collect(),
            nodes: g.nodes,
        }
    }
}

impl TryFrom<GridData> for WalkGrid {
    type Error = String;

    fn try_from(d: GridData) -> Result<Self, String> {
        let cells = d.size[0].checked_mul(d.size[1]).ok_or("the grid is too large")?;
        let count: usize = d.counts.iter().map(|c| usize::from(*c)).sum();
        if d.counts.len() != cells || d.nodes.len() != count {
            return Err("the counts of the grid don't match its nodes".into());
        }
        if !d.origin.is_finite() || !d.cell.is_finite() || (cells > 0 && d.cell <= 0.0) {
            return Err("the grid has no proper place".into());
        }
        if d.nodes.iter().any(|n| !n.height.is_finite()) {
            return Err("a height of the grid isn't a number".into());
        }
        let mut starts = Vec::with_capacity(cells + 1);
        let mut at = 0;
        starts.push(0);
        for c in d.counts {
            at += u32::from(c);
            starts.push(at);
        }
        Ok(Self {
            origin: d.origin,
            cell: d.cell,
            size: d.size,
            starts,
            nodes: d.nodes,
        })
    }
}

impl WalkGrid {
    /// `columns` holds the nodes of every cell, `x` first. At most 255 nodes of a cell are kept.
    pub(crate) fn new(origin: DVec2, cell: f64, size: [usize; 2], columns: &[Vec<GridNode>]) -> Self {
        debug_assert_eq!(columns.len(), size[0] * size[1]);
        let mut starts = vec![0];
        let mut nodes = Vec::new();
        for column in columns {
            nodes.extend(column.iter().take(255));
            starts.push(nodes.len() as u32);
        }
        Self {
            origin,
            cell,
            size,
            starts,
            nodes,
        }
    }

    /// Whether there is nowhere to stand.
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// Every place to stand, by rows along `x`.
    pub fn nodes(&self) -> &[GridNode] {
        &self.nodes
    }

    /// The edge of a cell, in metres.
    pub fn cell(&self) -> f64 {
        self.cell
    }

    fn cell_of(&self, p: DVec2) -> Option<[usize; 2]> {
        if self.nodes.is_empty() {
            return None;
        }
        let c = ((p - self.origin) / self.cell).floor();
        (c.x >= 0.0 && c.y >= 0.0 && c.x < self.size[0] as f64 && c.y < self.size[1] as f64)
            .then_some([c.x as usize, c.y as usize])
    }

    fn column(&self, x: usize, z: usize) -> &[GridNode] {
        let at = z * self.size[0] + x;
        &self.nodes[self.starts[at] as usize..self.starts[at + 1] as usize]
    }

    /// The cells around a place, with the middle of each.
    fn around(&self, p: DVec2, reach: usize) -> impl Iterator<Item = (DVec2, &[GridNode])> {
        self.cell_of(p).into_iter().flat_map(move |[cx, cz]| {
            let xs = cx.saturating_sub(reach)..=(cx + reach).min(self.size[0] - 1);
            let zs = cz.saturating_sub(reach)..=(cz + reach).min(self.size[1] - 1);
            zs.flat_map(move |z| {
                xs.clone().map(move |x| {
                    let middle = self.origin + DVec2::new(x as f64 + 0.5, z as f64 + 0.5) * self.cell;
                    (middle, self.column(x, z))
                })
            })
        })
    }

    /// The node somebody with the feet at a place stands at, looking at the cells right beside it too. `reach` is how far
    /// up and down the floor may be.
    pub fn node_near(&self, feet: DVec3, reach: f64) -> Option<GridNode> {
        let mut best: Option<(f64, GridNode)> = None;
        for (middle, column) in self.around(DVec2::new(feet.x, feet.z), 1) {
            let off = (middle - DVec2::new(feet.x, feet.z)).length();
            for n in column {
                let dy = (f64::from(n.height) - feet.y).abs();
                if dy <= reach && best.is_none_or(|b| dy + off < b.0) {
                    best = Some((dy + off, *n));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// Whether somebody with the feet at a place is in a room of the vehicle, standing or in the middle of a jump.
    pub fn is_inside(&self, feet: DVec3) -> bool {
        self.around(DVec2::new(feet.x, feet.z), 1).any(|(_, column)| {
            column
                .iter()
                .any(|n| n.inside && (-0.4..1.2).contains(&(feet.y - f64::from(n.height))))
        })
    }

    /// The floor of the room somebody is in, when they may be up on the furniture: the lowest one within `reach` metres and
    /// not more than two metres down.
    pub fn floor_below(&self, feet: DVec3, reach: f64) -> Option<f64> {
        let here = DVec2::new(feet.x, feet.z);
        let cells = (reach.max(0.0) / self.cell).ceil().min(4096.0) as usize;
        self.around(here, cells)
            .filter(|(middle, _)| middle.distance(here) <= reach)
            .flat_map(|(_, column)| column)
            .filter(|n| n.inside && (-0.1..2.0).contains(&(feet.y - f64::from(n.height))))
            .map(|n| f64::from(n.height))
            .min_by(f64::total_cmp)
    }

    /// The closest place to stand within `reach` metres. A metre of height counts as three.
    pub fn nearest(&self, feet: DVec3, reach: f64) -> Option<DVec3> {
        if self.nodes.is_empty() {
            return None;
        }
        let cells = (reach.max(0.0) / self.cell).ceil().min(4096.0) as usize;
        let here = DVec2::new(feet.x, feet.z);
        let mut best: Option<(f64, DVec3)> = None;
        for (middle, column) in self.around(here, cells) {
            let off = middle.distance(here);
            if off > reach {
                continue;
            }
            for n in column {
                let y = f64::from(n.height);
                let far = off + 3.0 * (y - feet.y).abs();
                if best.is_none_or(|b| far < b.0) {
                    best = Some((far, lift(middle, y)));
                }
            }
        }
        best.map(|b| b.1)
    }

    /// Every place to stand of one area, for choosing where to let somebody appear.
    pub fn places(&self, area: u16) -> impl Iterator<Item = DVec3> + '_ {
        (0..self.size[1])
            .flat_map(move |z| (0..self.size[0]).map(move |x| (x, z)))
            .flat_map(move |(x, z)| {
                let middle = self.origin + DVec2::new(x as f64 + 0.5, z as f64 + 0.5) * self.cell;
                self.column(x, z)
                    .iter()
                    .filter(move |n| n.area == area)
                    .map(move |n| lift(middle, f64::from(n.height)))
            })
    }

    /// The lowest floor of all.
    pub fn lowest(&self) -> Option<f64> {
        self.nodes.iter().map(|n| f64::from(n.height)).reduce(f64::min)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid() -> WalkGrid {
        let node = |height, inside| GridNode {
            height,
            area: 0,
            inside,
        };
        let mut columns = vec![Vec::new(); 20 * 10];
        for z in 0..10 {
            for x in 0..10 {
                columns[z * 20 + x] = vec![node(1.2, true)];
            }
        }
        WalkGrid::new(DVec2::new(-0.5, 0.0), 0.05, [20, 10], &columns)
    }

    #[test]
    fn knows_inside_from_outside() {
        let g = grid();
        assert!(g.is_inside(DVec3::new(-0.3, 1.2, 0.2)));
        assert!(g.is_inside(DVec3::new(-0.3, 1.7, 0.2)), "in the middle of a jump");
        assert!(!g.is_inside(DVec3::new(-0.3, 0.2, 0.2)), "under the floor");
        assert!(!g.is_inside(DVec3::new(0.3, 1.2, 0.2)));
        assert!(!g.is_inside(DVec3::new(9.0, 1.2, 0.2)));
        let there = g.nearest(DVec3::new(0.3, 1.0, 0.2), 1.0).unwrap();
        assert!((there.x - -0.025).abs() < 1e-9 && (there.y - 1.2).abs() < 1e-6);
        assert!(g.nearest(DVec3::new(0.3, 1.0, 0.2), 0.2).is_none());
        assert_eq!(g.places(0).count(), 100);
    }

    #[test]
    fn a_damaged_cache_is_an_error() {
        let g = grid();
        let text = serde_json::to_string(&g).unwrap();
        assert_eq!(serde_json::from_str::<WalkGrid>(&text).unwrap(), g);
        for (from, to) in [
            ("\"size\":[20,10]", "\"size\":[20,11]"),
            ("\"cell\":0.05", "\"cell\":-1.0"),
        ] {
            assert!(text.contains(from));
            assert!(serde_json::from_str::<WalkGrid>(&text.replace(from, to)).is_err());
        }
    }
}
