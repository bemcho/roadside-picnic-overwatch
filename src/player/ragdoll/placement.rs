//! Shared supported standing and continuous recovery clearance queries.
use bevy::prelude::*;

use crate::player::STANDING;
use crate::world::{Collider, TERRAIN_HALF_SIZE, Terrain, support_height};

/// Choose support under the resting pelvis; the whole standing cylinder must
/// fit in place through the rise. A roof above the pelvis is never a floor.
pub(in crate::player) fn clear_standing<'a>(
    terrain: &Terrain,
    rest: Vec3,
    solids: impl IntoIterator<Item = (&'a Collider, &'a GlobalTransform)>,
) -> Option<Vec3> {
    let at = rest.xz();
    if !rest.is_finite() || at.abs().max_element() > TERRAIN_HALF_SIZE {
        return None;
    }
    let solids: Vec<_> = solids.into_iter().collect();
    let ground = terrain.mesh_height_at(at);
    let floor = support_height(
        at,
        rest.y - crate::world::STEP_HEIGHT,
        STANDING.radius,
        solids.iter().copied(),
    )
    .unwrap_or(ground)
    .max(ground);
    if !(-0.15..=1.1).contains(&(rest.y - floor)) {
        return None;
    }
    if floor <= ground + 0.08
        && (terrain.water_depth_at(at.x, at.y) > 1.05
            || terrain.mesh_patch(at - 0.1, at + 0.1).grade_at(at) > 1.)
    {
        return None;
    }
    let blocked = solids.into_iter().any(|(solid, pose)| {
        solid.posed(pose).any(|p| {
            p.xz().distance_squared(at) < (STANDING.radius + p.radius).powi(2)
                && p.top > floor + 0.015
                && p.bottom < floor + STANDING.height
        })
    });
    (!blocked).then_some(Vec3::new(at.x, floor, at.y))
}

/// Reserve the whole recovery envelope around the supported root. Knees and
/// arms can extend outside the ordinary standing cylinder during a rise.
pub(in crate::player) fn clear_recovery<'a>(
    terrain: &Terrain,
    rest: Vec3,
    solids: impl IntoIterator<Item = (&'a Collider, &'a GlobalTransform)>,
) -> Option<Vec3> {
    let solids: Vec<_> = solids.into_iter().collect();
    let stand = clear_standing(terrain, rest, solids.iter().copied())?;
    let blocked = solids.into_iter().any(|(collider, global)| {
        collider.posed(global).any(|pillar| {
            (pillar.xz() - stand.xz()).length_squared() < (pillar.radius + 0.85).powi(2)
                && pillar.top > stand.y + 0.02
                && pillar.bottom < stand.y + 1.85
        })
    });
    (!blocked).then_some(stand)
}

/// Validate all support and volume samples at each step of the rise. Reject a
/// path that would put the visible pose through terrain or nearby solids.
pub(in crate::player) fn proposed_pose_clear<'a>(
    terrain: &Terrain,
    stand: Vec3,
    points: &[Vec3],
    samples: &[(Vec3, f32)],
    solids: impl IntoIterator<Item = (&'a Collider, &'a GlobalTransform)>,
) -> bool {
    if points
        .iter()
        .any(|point| point.y < terrain.mesh_height_at(point.xz()) - 0.05)
    {
        return false;
    }
    solids.into_iter().all(|(solid, pose)| {
        solid.posed(pose).all(|pillar| {
            if pillar.top <= stand.y + 0.02 {
                return true;
            }
            samples.iter().all(|(center, radius)| {
                center.y + radius <= pillar.bottom
                    || center.y - radius >= pillar.top
                    || center.xz().distance_squared(pillar.xz()) >= (pillar.radius + radius).powi(2)
            })
        })
    })
}

/// Save a clear logical standing location close to the actual displaced
/// body. Never serialize its joints, velocities, or an obstructed pose.
pub(crate) fn safe_save_point<'a>(
    terrain: &Terrain,
    root: Vec3,
    solids: impl IntoIterator<Item = (&'a Collider, &'a GlobalTransform)>,
) -> Vec3 {
    let solids: Vec<_> = solids.into_iter().collect();
    if let Some(at) = clear_standing(terrain, root + Vec3::Y * 0.85, solids.iter().copied()) {
        return at;
    }
    for radius in [0.5, 1.0, 2.0, 3.0, 4.0] {
        for i in 0..8 {
            let at = root.xz() + Vec2::from_angle(i as f32 * std::f32::consts::FRAC_PI_4) * radius;
            let rest = Vec3::new(at.x, terrain.mesh_height_at(at) + 0.85, at.y);
            if let Some(stand) = clear_standing(terrain, rest, solids.iter().copied()) {
                return stand;
            }
        }
    }
    // A deeply trapped avatar has no compatible standing save pose nearby.
    // The stock recovery spawn is the same fallback as authored deaths.
    crate::player::spawn_transform(terrain).translation
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Pillar;

    #[test]
    fn avatar_lifecycle_save_near_displaced_body_but_clear_of_ceiling() {
        const ROOF: &[Pillar] = &[Pillar {
            x: 0.0,
            z: 0.0,
            radius: 1.0,
            bottom: 1.0,
            top: 1.15,
        }];
        let terrain = Terrain::new();
        let at = Vec2::new(840., -108.);
        let root = Vec3::new(at.x, terrain.mesh_height_at(at), at.y);
        let obstacle = Collider(ROOF);
        let pose = GlobalTransform::from_translation(root);
        assert_eq!(safe_save_point(&terrain, root, []), root);
        let saved = safe_save_point(&terrain, root, [(&obstacle, &pose)]);
        assert!(saved.distance(root) >= 1.35 && saved.distance(root) <= 4.1);
        assert_eq!(
            clear_standing(&terrain, saved + Vec3::Y * 0.85, [(&obstacle, &pose)]),
            Some(saved)
        );
        let progress = crate::save::Progress {
            stalker: saved,
            ..crate::save::progress_sample()
        };
        let restored =
            crate::save::Progress::from_text(&progress.to_text()).expect("stock progress");
        assert!(restored.stalker.distance(saved) < 0.002);
    }

    #[test]
    fn avatar_recovery_reserves_space_for_the_rise() {
        const SIDE: &[Pillar] = &[Pillar {
            x: 0.7,
            z: 0.0,
            radius: 0.08,
            bottom: 0.0,
            top: 1.5,
        }];
        let terrain = Terrain::new();
        let at = Vec2::new(840., -108.);
        let floor = terrain.mesh_height_at(at);
        let stand = Vec3::new(at.x, floor, at.y);
        let rest = stand + Vec3::Y * 0.35;
        let obstacle = Collider(SIDE);
        let pose = GlobalTransform::from_translation(stand);
        assert_eq!(clear_recovery(&terrain, rest, []), Some(stand));
        assert!(clear_standing(&terrain, rest, [(&obstacle, &pose)]).is_some());
        assert!(clear_recovery(&terrain, rest, [(&obstacle, &pose)]).is_none());
    }

    #[test]
    fn avatar_recovery_samples_reject_obstruction_or_floor_penetration() {
        const ROOF: &[Pillar] = &[Pillar {
            x: 0.,
            z: 0.,
            radius: 0.5,
            bottom: 1.0,
            top: 1.15,
        }];
        let terrain = Terrain::new();
        let at = Vec2::new(840., -108.);
        let stand = Vec3::new(at.x, terrain.mesh_height_at(at), at.y);
        let obstacle = Collider(ROOF);
        let pose = GlobalTransform::from_translation(stand);
        let safe = [(stand + 0.25 * Vec3::Y, 0.1)];
        assert!(proposed_pose_clear(
            &terrain,
            stand,
            &[stand],
            &safe,
            [(&obstacle, &pose)]
        ));
        let blocked = [(stand + 0.95 * Vec3::Y, 0.1)];
        assert!(!proposed_pose_clear(
            &terrain,
            stand,
            &[stand],
            &blocked,
            [(&obstacle, &pose)]
        ));
        assert!(!proposed_pose_clear(
            &terrain,
            stand,
            &[stand - 0.08 * Vec3::Y],
            &safe,
            []
        ));
    }
}
