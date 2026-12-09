//! Roadside's stalker on `gt_ragdoll`'s body: the crate's humanoid with its default rules.
//! The shipped animation rig is read, never modified on disk.
use bevy::prelude::*;
use gt_ragdoll::{RagdollBody, RagdollRules};

pub(in crate::player) use gt_ragdoll::Ragdoll as Rig;

/// The stalker's ragdoll on his model's named bones; `None` when one is missing.
pub(in crate::player) fn resolve(world: &World, root: Entity) -> Option<Rig> {
    Rig::resolve(
        world,
        root,
        RagdollBody::humanoid(),
        RagdollRules::default(),
    )
}

/// Only playable-world segments participate in the streamed collision bridge.
pub(in crate::player) fn set_collision_regions(world: &mut World, rig: &Rig) {
    for entity in rig.bodies() {
        if let Ok(mut entity) = world.get_entity_mut(entity) {
            entity.insert(super::collision::RagdollCollisionRegion);
        }
    }
}

#[cfg(test)]
pub(in crate::player) mod tests {
    use avian3d::prelude::*;
    use gt_ragdoll::RestRules;

    use super::*;

    #[test]
    fn avatar_recovery_stock_regions_keep_exact_segment_layers() {
        use crate::player::ragdoll::collision::RagdollCollisionRegion;
        let mut app = proof_app();
        let root = stalker_fixture(app.world_mut());
        let mut rig = resolve(app.world(), root).expect("fixture rig");
        rig.activate(
            app.world_mut(),
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::ZERO,
        );
        for entity in rig.bodies() {
            assert!(app.world().get::<RagdollCollisionRegion>(entity).is_none());
        }
        set_collision_regions(app.world_mut(), &rig);
        for (index, entity) in rig.bodies().enumerate() {
            assert!(app.world().get::<RagdollCollisionRegion>(entity).is_some());
            let (membership, filter) = RagdollBody::humanoid().layers(index);
            assert_eq!(
                app.world().get::<CollisionLayers>(entity),
                Some(&CollisionLayers::from_bits(membership, filter))
            );
        }
        rig.teardown(app.world_mut());
        assert_eq!(
            app.world_mut()
                .query::<&RagdollCollisionRegion>()
                .iter(app.world())
                .count(),
            0
        );
    }

    // Bind transforms sampled from the shipped GLB (meters at unit scale).
    // Deliberately include nonidentity arm and leg rotations.
    pub(in crate::player) fn stalker_fixture(world: &mut World) -> Entity {
        let root = world.spawn(Transform::from_xyz(0.0, 1.0, 0.0)).id();
        let model = world
            .spawn((Transform::from_scale(Vec3::splat(1.84)), ChildOf(root)))
            .id();
        let rows: [(Option<usize>, [f32; 3], [f32; 4]); 19] = [
            (None, [0.0, 0.488663, 0.0], [0.0, 0.0, 0.0, 1.0]),
            (Some(0), [0.0, 0.078186, 0.0], [0.0, 0.0, 0.0, 1.0]),
            (Some(1), [0.0, 0.097733, 0.0], [0.0, 0.0, 0.0, 1.0]),
            (Some(2), [0.0, 0.107506, 0.0], [0.0, 0.0, 0.0, 1.0]),
            (Some(3), [0.0, 0.048866, 0.0], [0.0, 0.0, 0.0, 1.0]),
            (
                Some(2),
                [0.03, 0.092846, 0.0],
                [-0.573943, -0.413025, -0.413025, 0.573943],
            ),
            (
                Some(5),
                [0.0, 0.113449, 0.0],
                [-0.541227, -0.389481, 0.319863, 0.673101],
            ),
            (
                Some(6),
                [0.0, 0.144935, 0.0],
                [-0.24796, -0.096009, 0.055908, 0.962379],
            ),
            (
                Some(7),
                [0.0, 0.154683, 0.0],
                [0.214809, -0.049017, 0.038138, 0.974679],
            ),
            (
                Some(2),
                [-0.03, 0.092846, 0.0],
                [-0.573943, 0.413025, 0.413025, 0.573943],
            ),
            (
                Some(9),
                [0.0, 0.113449, 0.0],
                [-0.541227, 0.389481, -0.319863, 0.673101],
            ),
            (
                Some(10),
                [0.0, 0.144935, 0.0],
                [-0.24796, 0.096009, -0.055908, 0.962379],
            ),
            (
                Some(11),
                [0.0, 0.154683, 0.0],
                [0.214809, 0.049017, -0.038138, 0.974679],
            ),
            (
                Some(0),
                [0.072949, 0.0, 0.002909],
                [0.998809, 0.024372, 0.024381, 0.034523],
            ),
            (
                Some(13),
                [0.0, 0.215782, 0.0],
                [0.130561, 0.012403, -0.005413, 0.991348],
            ),
            (
                Some(14),
                [0.0, 0.19462, 0.0],
                [-0.573375, -0.045223, 0.012535, 0.817948],
            ),
            (
                Some(0),
                [-0.072949, 0.0, 0.002909],
                [0.998809, -0.024372, -0.024381, 0.034523],
            ),
            (
                Some(16),
                [0.0, 0.215782, 0.0],
                [0.130561, -0.012403, 0.005413, 0.991348],
            ),
            (
                Some(17),
                [0.0, 0.19462, 0.0],
                [-0.573375, 0.045223, -0.012535, 0.817948],
            ),
        ];
        let mut bones = Vec::new();
        let names = RagdollBody::humanoid().bones;
        for (name, (parent, translation, rotation)) in names.into_iter().zip(rows) {
            let parent = parent.map_or(model, |i| bones[i]);
            bones.push(
                world
                    .spawn((
                        Name::new(name),
                        Transform::from_translation(Vec3::from_array(translation))
                            .with_rotation(Quat::from_array(rotation).normalize()),
                        ChildOf(parent),
                    ))
                    .id(),
            );
        }
        root
    }

    pub(in crate::player) fn proof_app() -> App {
        use bevy::app::{TaskPoolOptions, TaskPoolPlugin};
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins.set(TaskPoolPlugin {
                task_pool_options: TaskPoolOptions::with_num_threads(2),
            }),
            TransformPlugin,
            PhysicsPlugins::default(),
        ))
        .insert_resource(Time::<Fixed>::from_hz(120.0))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
        .insert_resource(SubstepCount(6))
        .insert_resource(Gravity(Vec3::ZERO));
        app.finish();
        app.cleanup();
        app.update();
        *app.world_mut().resource_mut::<TimeUpdateStrategy>() =
            TimeUpdateStrategy::ManualDuration(Duration::from_nanos(8_333_334));
        app
    }

    // Roadside rides on the crate's defaults; a template change to them must be a
    // decision here. `humanoid()` is pinned by the golden trace.
    #[test]
    fn roadside_ragdoll_keeps_its_numbers() {
        assert_eq!(
            RagdollRules::default(),
            RagdollRules {
                density: 800.0,
                inertia_scale: 6.0,
                linear_damping: 0.5,
                angular_damping: 12.0,
                sleep_linear: 0.12,
                sleep_angular: 0.8,
                friction: 0.8,
                restitution: 0.0,
                joint_damping: 3.0,
                hit_max_speed: 4.0,
                hit_max_lever: 0.22,
                hit_max_part_speed: 7.0,
                hit_max_spin: 14.0,
            }
        );
        assert_eq!(
            RestRules::default(),
            RestRules {
                max_linear: 0.50,
                max_angular: 4.0,
                max_core_drift: 0.035,
                max_limb_drift: 0.055,
            }
        );
    }
}
