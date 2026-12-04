//! A stopped, struck autonomous hull can be the sole obstruction to rising.
//! Retreat incrementally on its existing lane; never move the avatar or
//! delete a hull to manufacture standing clearance.
use bevy::prelude::*;

use crate::{
    player::vehicle::{Carrier, ImpactYield, Patrol, Traffic},
    world::{Collider, Pedestrian, Pillar, TOWNSFOLK_BODY, Terrain},
};

use super::{collision::nearby_game_sources, placement::clear_recovery};

pub(super) const MAX_RETREAT: f32 = 1.25;
const RETREAT_SPEED: f32 = 0.65;
const MAX_STEP: f32 = 0.05;

type Source = (Entity, Collider, GlobalTransform);

/// Removing the hypothetical source from the clearance *query* must make
/// the current supported stand fit. Actual game colliders are never removed.
fn sole_blocker(
    terrain: &Terrain,
    rest: Vec3,
    sources: &[Source],
    held: &[Entity],
) -> Option<Source> {
    if clear_recovery(terrain, rest, sources.iter().map(|(_, c, p)| (c, p))).is_some() {
        return None;
    }
    sources.iter().copied().find(|(source, _, _)| {
        held.contains(source)
            && clear_recovery(
                terrain,
                rest,
                sources
                    .iter()
                    .filter(|(entity, ..)| entity != source)
                    .map(|(_, c, p)| (c, p)),
            )
            .is_some()
    })
}

pub(super) fn try_retreat(world: &mut World, rest: Vec3, body: &[(Vec3, f32)]) {
    if body.is_empty() {
        return;
    }
    let mut yields = world.query::<(Entity, &ImpactYield)>();
    let held: Vec<_> = yields
        .iter(world)
        .filter(|(_, hold)| hold.remaining > 1e-4)
        .map(|(entity, _)| entity)
        .collect();
    if held.is_empty() {
        return;
    }
    let solids = nearby_game_sources(world, rest.xz(), 2.5);
    let Some((entity, collider, _)) =
        sole_blocker(world.resource::<Terrain>(), rest, &solids, &held)
    else {
        return;
    };
    let Some(hold) = world.get::<ImpactYield>(entity) else {
        return;
    };
    let remaining = hold.remaining;
    let step = (world.resource::<Time>().delta_secs() * RETREAT_SPEED)
        .min(MAX_STEP)
        .min(remaining);
    if step <= 1e-4 {
        return;
    }
    let Some(before) = world.get::<Transform>(entity).copied() else {
        return;
    };
    let extent = collider
        .posed(&GlobalTransform::from(before))
        .map(|p| p.xz().distance(before.translation.xz()) + p.radius)
        .fold(0.0_f32, f32::max);
    let obstacles = obstacle_pillars(world, entity, before.translation.xz(), extent + 0.3);
    let fits = |candidate: &Transform| {
        retreat_fits(collider, before, *candidate, rest.xz(), body, &obstacles)
    };
    let moved = world.resource_scope(|world, terrain: Mut<Terrain>| {
        if let Ok((mut traffic, mut pose)) = world
            .query::<(&mut Traffic, &mut Transform)>()
            .get_mut(world, entity)
        {
            traffic.retreat_if_clear(&mut pose, &terrain, step, fits)
        } else if let Ok((mut patrol, mut pose)) = world
            .query::<(&mut Patrol, &mut Transform)>()
            .get_mut(world, entity)
        {
            patrol.retreat_if_clear(&mut pose, &terrain, step, fits)
        } else if let Ok((mut carrier, mut pose)) = world
            .query::<(&mut Carrier, &mut Transform)>()
            .get_mut(world, entity)
        {
            carrier.retreat_if_clear(&mut pose, &terrain, step, fits)
        } else {
            false
        }
    });
    if let Some(mut hold) = world.get_mut::<ImpactYield>(entity) {
        if moved {
            hold.remaining = (remaining - step).max(0.0);
            if remaining == MAX_RETREAT {
                info!(
                    "Avatar A10: beginning checked clearance retreat for {entity:?} beside resting avatar"
                );
            }
            hold.reported_unsafe_retreat = false;
        } else if !hold.reported_unsafe_retreat {
            info!(
                "Avatar A10: clearance retreat unavailable for {entity:?}; keeping physical rest"
            );
            hold.reported_unsafe_retreat = true;
        }
    }
}

fn obstacle_pillars(world: &mut World, source: Entity, at: Vec2, extent: f32) -> Vec<Pillar> {
    let mut obstacles = Vec::new();
    for (entity, collider, pose) in nearby_game_sources(world, at, extent) {
        if entity != source {
            obstacles.extend(collider.posed(&pose));
        }
    }
    // Keep ordinary traffic's courtesy even for a pedestrian whose detailed
    // collider is temporarily absent.
    let mut people = world.query_filtered::<&Transform, (With<Pedestrian>, Without<Collider>)>();
    for pose in people
        .iter(world)
        .filter(|pose| pose.translation.xz().distance(at) < extent + 1.0)
    {
        obstacles.extend(Collider(TOWNSFOLK_BODY).posed(&GlobalTransform::from(*pose)));
    }
    obstacles
}

fn gap(pillars: &[Pillar], point: Vec2) -> f32 {
    pillars
        .iter()
        .map(|p| p.xz().distance(point) - p.radius)
        .fold(f32::INFINITY, f32::min)
}

fn segment_distance(point: Vec2, start: Vec2, end: Vec2) -> f32 {
    let delta = end - start;
    let fraction = if delta.length_squared() > 1e-10 {
        ((point - start).dot(delta) / delta.length_squared()).clamp(0.0, 1.0)
    } else {
        0.0
    };
    point.distance(start + delta * fraction)
}

fn swept_overlap(from: Pillar, to: Pillar, point: Vec2, bottom: f32, top: f32, radius: f32) -> f32 {
    if top <= from.bottom.min(to.bottom) || bottom >= from.top.max(to.top) {
        return 0.0;
    }
    (from.radius.max(to.radius) + radius - segment_distance(point, from.xz(), to.xz())).max(0.0)
}

fn body_overlap(pillar: Pillar, point: Vec3, radius: f32) -> f32 {
    if point.y + radius <= pillar.bottom || point.y - radius >= pillar.top {
        return 0.0;
    }
    (pillar.radius + radius - pillar.xz().distance(point.xz())).max(0.0)
}

/// The controller previews its actual next route pose. Reject a warp, a
/// step toward the hips, or a sampled hull collision with another source.
/// Existing contacts on the prone skin may only separate.
fn retreat_fits(
    collider: Collider,
    before: Transform,
    after: Transform,
    rest: Vec2,
    body: &[(Vec3, f32)],
    obstacles: &[Pillar],
) -> bool {
    if before.translation.distance(after.translation) > 0.1
        || before.rotation.angle_between(after.rotation) > 0.06
    {
        return false;
    }
    let first: Vec<_> = collider.posed(&GlobalTransform::from(before)).collect();
    let last: Vec<_> = collider.posed(&GlobalTransform::from(after)).collect();
    if gap(&last, rest) <= gap(&first, rest) + 1e-5 {
        return false;
    }
    let midway = Transform {
        translation: before.translation.lerp(after.translation, 0.5),
        rotation: before.rotation.slerp(after.rotation, 0.5),
        scale: before.scale.lerp(after.scale, 0.5),
    };
    let middle: Vec<_> = collider.posed(&GlobalTransform::from(midway)).collect();
    first
        .iter()
        .zip(&middle)
        .zip(&last)
        .all(|((old, mid), end)| {
            [(old, mid), (mid, end)].into_iter().all(|(from, to)| {
                !obstacles.iter().any(|obstacle| {
                    // Bound curvature between the sampled rotations by a small
                    // clearance margin on the continuous horizontal chord.
                    swept_overlap(
                        *from,
                        *to,
                        obstacle.xz(),
                        obstacle.bottom,
                        obstacle.top,
                        obstacle.radius + 0.004,
                    ) > 0.0
                }) && body.iter().all(|(point, radius)| {
                    swept_overlap(
                        *from,
                        *to,
                        point.xz(),
                        point.y - radius,
                        point.y + radius,
                        *radius,
                    ) <= body_overlap(*old, *point, *radius) + 0.001
                })
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const HULL: &[Pillar] = &[Pillar {
        x: 0.,
        z: 0.,
        radius: 1.0,
        bottom: 0.,
        top: 1.5,
    }];
    const ROOF: &[Pillar] = &[Pillar {
        x: 0.,
        z: 0.,
        radius: 1.5,
        bottom: 1.1,
        top: 1.25,
    }];

    #[test]
    fn avatar_impact_clearance_requires_sole_held_autonomous_hull() {
        let mut world = World::new();
        let car = world.spawn_empty().id();
        let roof = world.spawn_empty().id();
        let terrain = Terrain::new();
        let at = Vec2::new(994.444, -161.953);
        let ground = terrain.mesh_height_at(at);
        let rest = Vec3::new(at.x, ground + 0.2, at.y);
        let hull = (
            car,
            Collider(HULL),
            GlobalTransform::from_translation(rest.with_y(ground) - Vec3::X * 1.5),
        );
        let ceiling = (
            roof,
            Collider(ROOF),
            GlobalTransform::from_translation(rest.with_y(ground)),
        );
        assert!(
            sole_blocker(&terrain, rest, &[hull], &[]).is_none(),
            "parked/uninvolved hull"
        );
        assert_eq!(
            sole_blocker(&terrain, rest, &[hull], &[car]).map(|x| x.0),
            Some(car)
        );
        assert!(
            sole_blocker(&terrain, rest, &[hull, ceiling], &[car]).is_none(),
            "real ceiling remains blocked"
        );
    }

    #[test]
    fn avatar_impact_clearance_path_rejects_obstacle_actor_and_approach() {
        let before = Transform::from_xyz(993.0, 1.95, -162.0);
        let after = Transform::from_xyz(992.95, 1.95, -162.0);
        let rest = Vec2::new(994.444, -161.953);
        let skin = [(Vec3::new(994.15, 2.2, -162.0), 0.2)];
        let hull = Collider(HULL);
        assert!(retreat_fits(hull, before, after, rest, &skin, &[]));
        let obstacle = Pillar {
            x: 991.89,
            z: -162.,
            radius: 0.1,
            bottom: 1.9,
            top: 3.2,
        };
        assert!(!retreat_fits(hull, before, after, rest, &skin, &[obstacle]));
        let limb = [(Vec3::new(991.89, 2.2, -162.), 0.1)];
        assert!(!retreat_fits(hull, before, after, rest, &limb, &[]));
        assert!(!retreat_fits(hull, after, before, rest, &skin, &[]));
    }
}
