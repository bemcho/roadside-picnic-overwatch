//! The Golden Sphere's crater sealed on foot but for the ramp. Walkable
//! ground (no steeper than 45 degrees, as click orders take it) reaches the
//! crater's floor from the road only on the last bend before the ramp
//! grinder: by the pool the lap's inner bank is a cliff, and further on the
//! derelict excavator (`chapter_four`) stands on it. On the gentle slope
//! between, the easy way down to the Sphere, a bald waits. So every walk to
//! the Sphere passes through the grinder's reach (`orders.rs`,
//! `the_sphere_is_reached_only_past_the_ramp_grinder`); vehicles keep the
//! road's bed. A scramble down the cliffs stays possible, as anywhere. The
//! row comes after Chapter 4's, so the save's anomaly indices hold.

use super::anomalies::AnomalyKind::MosquitoBald;
use super::chapter_four::Row;

/// The sealing hazards, appended to `placements()` after `chapter_four::ROWS`.
pub(crate) const SEAL: &[Row] = &[
    // crater 430 m, 9.5 m in from the road's middle: the open slope down to
    // the pool between the cliff and the excavator
    Row::new(MosquitoBald, -1228.3, 89.0),
];

#[cfg(test)]
mod tests {
    use bevy::prelude::*;

    use super::*;
    use crate::world::crater_ramp;

    /// How far `at` lies from the middle of the road `line`.
    fn from_the_middle(line: &[Vec2], at: Vec2) -> f32 {
        line.windows(2)
            .map(|pair| {
                let (a, b) = (pair[0], pair[1]);
                let along = ((at - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                at.distance(a.lerp(b, along))
            })
            .fold(f32::INFINITY, f32::min)
    }

    #[test]
    // The road's bed (4.5 m either side of its middle) stays clear of the
    // seal's hazards, for whoever walks it.
    fn the_seal_keeps_off_the_road_s_bed() {
        const BED: f32 = 4.5;
        let crater = crater_ramp();
        for row in SEAL {
            let clear = from_the_middle(&crater, row.at) - row.reach();
            assert!(
                clear > BED,
                "the bald at {} reaches {clear:.1} m from the middle",
                row.at
            );
        }
    }
}
