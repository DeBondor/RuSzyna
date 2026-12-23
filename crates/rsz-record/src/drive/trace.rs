// SPDX-License-Identifier: MPL-2.0
//! The speed along the way, for a picture of the drive.

use serde::{Deserialize, Serialize};

/// The most points there are; beyond it every other one goes.
const MOST: usize = 1000;

/// A point of the drive.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TracePoint {
    /// The way since the beginning \[km\], also what the computer drove.
    pub km: f64,
    /// The speed \[km/h\].
    pub speed_kmh: f32,
    /// The limit there \[km/h\], if one is known.
    pub limit_kmh: Option<f32>,
}

/// The speed along the way: never more than a thousand points, however long the drive.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trace {
    points: Vec<TracePoint>,
    /// The way between two points \[km\].
    step: f64,
}

impl Default for Trace {
    fn default() -> Self {
        Self {
            points: Vec::new(),
            step: 0.005,
        }
    }
}

impl Trace {
    /// The points in their order.
    pub fn points(&self) -> &[TracePoint] {
        &self.points
    }

    pub(super) fn add(&mut self, point: TracePoint) {
        let Some(last) = self.points.last_mut() else {
            self.points.push(point);
            return;
        };
        if point.km - last.km < self.step {
            // a stop is between two points: the picture has to go down to it
            if point.speed_kmh < last.speed_kmh {
                last.speed_kmh = point.speed_kmh;
            }
            return;
        }
        self.points.push(point);
        if self.points.len() > MOST {
            let slower = |one: TracePoint, other: Option<&TracePoint>| TracePoint {
                speed_kmh: other.map_or(one.speed_kmh, |other| one.speed_kmh.min(other.speed_kmh)),
                ..one
            };
            self.points = self
                .points
                .chunks(2)
                .filter_map(|pair| pair.first().map(|first| slower(*first, pair.get(1))))
                .collect();
            self.step *= 2.0;
        }
    }
}
