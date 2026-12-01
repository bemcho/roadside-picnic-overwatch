//! Vehicle wrecks, part two: what an anomaly leaves of a hull it takes.
//! A wrecked vehicle becomes a disabled placeholder (no seat, no collider,
//! hidden) and a separate wreck entity shows its deformed mesh where it fell.

use bevy::prelude::*;

/// A vehicle the anomalies have wrecked: a hidden placeholder without its
/// seat until a hangar respawn replaces it (the car) or the chapter berths
/// it again (the galosh).
#[derive(Component)]
pub(crate) struct Wrecked;
