//! Static collision: every solid model carries a [`Collider`] made of upright
//! [`Pillar`]s, and moving bodies are pushed out of the pillars they overlap.
//! Pillars low enough to step over, or high enough to pass under, never block.
//! The pillar model and its queries are `gt_collision`'s, under the names
//! below; this file holds Roadside's step height and what gives way.
//!
//! A collider with a [`Weight`] gives way to a heavier [`Crusher`] (the stalker,
//! a car), which runs through it and knocks it down. The stalker climbs solids
//! and stands on their pillars' tops, except [`Unclimbable`] ones (the cordon
//! walls and checkpoints, trees, guards), which block at any height; a body
//! that fits under an unclimbable pillar's bottom still passes below it, as
//! the crawling stalker does through the breach under the Perimeter wall.

use bevy::prelude::*;
pub use gt_collision::{Pillar, PillarRules, Pillars as Collider, Upright as Body, posed_pillars};

/// Highest obstacle a body walks straight over, in meters.
pub const STEP_HEIGHT: f32 = 0.4;

/// How Roadside's bodies meet pillars: the step they walk over.
pub(crate) const PILLARS: PillarRules = PillarRules { step: STEP_HEIGHT };

/// What a solid object weighs, in kilograms. A heavier [`Crusher`] runs
/// through it and knocks it down; a collider without one is anchored and never
/// gives way.
#[derive(Component, Clone, Copy, Debug)]
pub struct Weight(pub f32);

/// A collider nothing climbs and no height clears, though a body small enough
/// passes under it: the cordon walls and checkpoints, trees, guards.
#[derive(Component, Default)]
pub struct Unclimbable;

/// A body moving through the world: it tramples the plants under its footprint
/// (a box `half_size` meters either side of its middle, turned with it) and
/// knocks down colliders lighter than `mass` kilograms that it touches.
#[derive(Component, Clone, Copy, Debug)]
pub struct Crusher {
    pub mass: f32,
    pub half_size: Vec2,
}

impl Crusher {
    /// Whether a collider weighing `weight` stands in this body's way.
    pub fn blocked_by(self, weight: Option<&Weight>) -> bool {
        weight.is_none_or(|weight| weight.0 >= self.mass)
    }

    /// Whether a circle of `radius` at `point` overlaps the footprint of the
    /// body posed at `pose`.
    pub fn reaches(self, pose: &Transform, point: Vec2, radius: f32) -> bool {
        let offset = point - pose.translation.xz();
        if offset.length_squared() > (self.half_size.length() + radius).powi(2) {
            return false;
        }
        let (yaw, _, _) = pose.rotation.to_euler(EulerRot::YXZ);
        let local = Vec2::from_angle(yaw).rotate(offset);
        let outside = (local.abs() - self.half_size).max(Vec2::ZERO);
        outside.length_squared() <= radius * radius
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use super::*;

    #[test]
    fn heavier_crushers_run_through_lighter_colliders_they_touch() {
        let car = Crusher {
            mass: 12_000.0,
            half_size: Vec2::new(1.5, 2.6),
        };
        assert!(!car.blocked_by(Some(&Weight(900.0))));
        assert!(car.blocked_by(Some(&Weight(20_000.0))));
        assert!(car.blocked_by(None));
        // Turned a quarter, the long footprint lies along X.
        let pose = Transform::from_rotation(Quat::from_rotation_y(FRAC_PI_2));
        assert!(car.reaches(&pose, Vec2::new(2.9, 0.0), 0.4));
        assert!(!car.reaches(&pose, Vec2::new(0.0, 2.9), 0.4));
        assert!(car.reaches(&Transform::IDENTITY, Vec2::new(0.0, 2.9), 0.4));
    }

    /// Every generated collider but the rocks' (`rocks::tests`, fitted to
    /// their stone) is pinned: regenerating a pillar file changes this hash.
    /// Measure the new collider with ColliderLab's `colliderfit.jl` first,
    /// then pin the hash the failure prints.
    #[test]
    fn the_other_pillar_files_are_pinned() {
        const PINNED: u64 = 0x0693_537c_deb1_165a;
        let mut files: Vec<_> = std::fs::read_dir("src/world/pillars")
            .expect("the pillar files")
            .map(|entry| entry.expect("a pillar file").path())
            .filter(|path| {
                !path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with("rock_"))
            })
            .collect();
        files.sort();
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for path in &files {
            let name = path.file_name().expect("a file name").to_string_lossy();
            let text = std::fs::read(path).expect("a readable pillar file");
            // FNV-1a, blind to Windows line ends.
            for &byte in name
                .as_bytes()
                .iter()
                .chain(&text)
                .filter(|&&byte| byte != b'\r')
            {
                hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
            }
        }
        assert_eq!(hash, PINNED, "a pillar file changed: pin {hash:#x}");
    }

    /// FNV-1a over a pillar file's bytes, blind to Windows line ends (the
    /// hash `tools/fit_collision_pillars.py --audit` writes).
    fn file_hash(path: &std::path::Path) -> u64 {
        std::fs::read(path)
            .expect("a pillar file")
            .iter()
            .filter(|&&byte| byte != b'\r')
            .fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
            })
    }

    /// ColliderLab's fit (`colliderfit.jl`) of every pillar-file solid is
    /// kept in `doc/collider-fit-audit.csv`, written by
    /// `tools/fit_collision_pillars.py --audit`: no solid stands more than
    /// 0.3 m off its model (plan or body band) or has more than a tenth of
    /// its footprint where the model is not, and each file is the one that
    /// was measured. Regenerate a pillar file, re-run the fit, rewrite the
    /// audit and re-pin the hash above.
    #[test]
    fn every_pillar_file_was_audited_within_the_bound() {
        let audit = std::fs::read_to_string("doc/collider-fit-audit.csv").expect("the audit");
        let mut rows = audit.lines();
        assert_eq!(
            rows.next(),
            Some("solid,pillars,hash,worst_m,off_footprint")
        );
        let mut audited = 0;
        for row in rows {
            let [solid, file, hash, worst, off]: [&str; 5] = row
                .split(',')
                .collect::<Vec<_>>()
                .try_into()
                .unwrap_or_else(|_| panic!("a malformed audit row: {row}"));
            let measured = file_hash(std::path::Path::new(file));
            assert_eq!(
                format!("{measured:016x}"),
                hash,
                "{solid}: {file} changed since the audit"
            );
            let worst: f32 = worst.parse().expect("metres");
            let off: f32 = off.parse().expect("a share");
            assert!(worst <= 0.30, "{solid} stands {worst} m off its model");
            assert!(
                off <= 0.10,
                "{solid}: {off} of its footprint is off the model"
            );
            audited += 1;
        }
        assert!(audited >= 75, "only {audited} solids audited");
    }
}
