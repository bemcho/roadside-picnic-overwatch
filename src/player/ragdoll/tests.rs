use super::*;
use crate::{player::vehicle::Vehicle, world::Collider as GameCollider};

const THIN: &[Pillar] = &[Pillar {
    x: 0.,
    z: 0.,
    radius: 0.08,
    bottom: 0.0,
    top: 1.5,
}];

fn app() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins)
        .insert_resource(Terrain::new())
        .init_resource::<LocalCollision>()
        .init_resource::<CollisionTrace>()
        .add_systems(Update, sync_local_collision);
    app
}

fn root(app: &mut App, at: Vec3) -> Entity {
    app.world_mut()
        .spawn((Player::default(), Transform::from_translation(at)))
        .id()
}

#[test]
fn avatar_proxy_matches_rendered_ground() {
    let terrain = Terrain::new();
    for tile in [IVec2::ZERO, IVec2::new(15, -14), IVec2::new(-16, 22)] {
        let (points, faces) = floor_triangles(&terrain, tile);
        for [a, b, c] in faces {
            let at = (points[a as usize] + points[b as usize] + points[c as usize]) / 3.;
            assert!((terrain.mesh_height_at(at.xz()) - at.y).abs() < 0.001);
        }
    }
}

#[test]
fn avatar_proxy_source_removed_and_thin_source_preserved() {
    let mut app = app();
    root(&mut app, Vec3::ZERO);
    let source = app
        .world_mut()
        .spawn((GameCollider(THIN), Transform::IDENTITY))
        .id();
    app.update();
    let id = app.world().resource::<LocalCollision>().solids[&(source, 0)].entity;
    assert_eq!(
        app.world().resource::<LocalCollision>().solids[&(source, 0)]
            .pillar
            .radius,
        0.08
    );
    assert!(app.world().get::<PhysicsProxySource>(id).is_some());
    app.world_mut().entity_mut(source).remove::<GameCollider>();
    app.update();
    assert!(app.world().get_entity(id).is_err());
    assert!(app.world().resource::<LocalCollision>().solids.is_empty());
}

#[test]
fn avatar_proxy_kept_until_body_clear() {
    let mut app = app();
    let player = root(&mut app, Vec3::ZERO);
    let source = app
        .world_mut()
        .spawn((GameCollider(THIN), Transform::IDENTITY))
        .id();
    let body = app
        .world_mut()
        .spawn((RagdollCollisionRegion, Transform::IDENTITY))
        .id();
    app.update();
    let id = app.world().resource::<LocalCollision>().solids[&(source, 0)].entity;
    assert!(app.world().get::<StreamAnchor>(body).is_some());
    app.world_mut()
        .get_mut::<Transform>(player)
        .expect("player pose")
        .translation
        .x = 250.;
    app.update();
    assert!(app.world().get_entity(id).is_ok());
    app.world_mut().despawn(body);
    app.update();
    assert!(app.world().get_entity(id).is_err());
    assert!(app.world().resource::<LocalCollision>().floors.len() <= 9);
}

#[test]
fn avatar_proxy_moving_vehicle() {
    let mut app = app();
    root(&mut app, Vec3::ZERO);
    let source = app
        .world_mut()
        .spawn((GameCollider(THIN), Vehicle::default(), Transform::IDENTITY))
        .id();
    app.update();
    let id = app.world().resource::<LocalCollision>().solids[&(source, 0)].entity;
    assert_eq!(
        app.world().get::<RigidBody>(id),
        Some(&RigidBody::Kinematic)
    );
    app.world_mut()
        .get_mut::<Transform>(source)
        .expect("vehicle pose")
        .translation
        .x = 0.5;
    app.update();
    let mirrored = &app.world().resource::<LocalCollision>().solids[&(source, 0)];
    assert_eq!(mirrored.entity, id);
    assert_eq!(mirrored.pillar.x, 0.5);
    assert!(
        app.world()
            .get::<LinearVelocity>(id)
            .is_some_and(|vel| vel.0.x > 0.)
    );
    app.world_mut().despawn(source);
    app.update();
    assert!(app.world().get_entity(id).is_err());
}

#[test]
fn avatar_proxy_tile_boundary_and_sweep_are_bounded() {
    let at = Vec2::new(15.9, -0.1);
    let mut tiles = HashSet::new();
    gather_tiles(&mut tiles, at, at + Vec2::new(12., 0.));
    assert!(tiles.contains(&tile_at(at)));
    assert!(tiles.contains(&tile_at(at + Vec2::new(12., 0.))));
    assert!(tiles.len() <= 16);
}

#[test]
fn avatar_proxy_moving_velocity_survives_repeated_ticks_and_teleport() {
    let mut app = app();
    root(&mut app, Vec3::ZERO);
    app.world_mut()
        .spawn((RagdollCollisionRegion, Transform::IDENTITY));
    let source = app
        .world_mut()
        .spawn((GameCollider(THIN), Vehicle::default(), Transform::IDENTITY))
        .id();
    app.update();
    app.world_mut()
        .get_mut::<Transform>(source)
        .expect("vehicle")
        .translation
        .x = 0.1;
    app.world_mut().run_schedule(Update);
    let proxy = app.world().resource::<LocalCollision>().solids[&(source, 0)].entity;
    let velocity = app
        .world()
        .get::<LinearVelocity>(proxy)
        .expect("velocity")
        .0;
    assert!(velocity.x > 0.);
    app.world_mut().run_schedule(Update);
    assert_eq!(
        app.world()
            .get::<LinearVelocity>(proxy)
            .expect("velocity")
            .0,
        velocity
    );

    // Move the player along with the source, as in a save-load teleport.
    let player = {
        let mut q = app.world_mut().query_filtered::<Entity, With<Player>>();
        q.single(app.world()).expect("player")
    };
    for entity in [player, source] {
        app.world_mut()
            .get_mut::<Transform>(entity)
            .expect("pose")
            .translation
            .x = 100.;
    }
    app.update();
    assert_eq!(
        app.world()
            .get::<LinearVelocity>(proxy)
            .expect("velocity")
            .0,
        Vec3::ZERO
    );
}

#[test]
fn avatar_lifecycle_pause_and_unseen_avatar_proxy_solves_floor_and_thin_pillar_contact() {
    use bevy::{state::app::StatesPlugin, time::TimeUpdateStrategy};
    use std::time::Duration;

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, TransformPlugin, StatesPlugin))
        .insert_resource(LaunchOptions::default())
        .insert_resource(Terrain::new())
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
        .init_state::<AppState>()
        .add_sub_state::<InGamePhase>()
        .add_plugins(crate::player::ragdoll::RagdollCollisionPlugin);
    app.finish();
    app.cleanup();
    app.world_mut()
        .resource_mut::<NextState<AppState>>()
        .set(AppState::InGame);
    app.update();

    let (x, z) = crate::world::SPAWN;
    let ground = app
        .world()
        .resource::<Terrain>()
        .mesh_height_at(Vec2::new(x, z));
    root(&mut app, Vec3::new(x, ground, z));
    app.world_mut()
        .spawn((GameCollider(THIN), Transform::from_xyz(x + 0.7, ground, z)));
    // Initialise the warm local geometry while every physics schedule set is
    // asleep, just as it runs for an ordinarily controlled player.
    app.update();
    assert_eq!(app.world().resource::<LocalCollision>().floors.len(), 9);
    assert!(app.world().resource::<Time<Physics>>().is_paused());
    let radius = 0.2;
    let body = app
        .world_mut()
        .spawn((
            RagdollCollisionRegion,
            RigidBody::Dynamic,
            avian3d::prelude::SleepingDisabled,
            PhysicsCollider::sphere(radius),
            ViewVisibility::HIDDEN,
            Transform::from_xyz(x, ground + 1., z),
        ))
        .id();
    *app.world_mut().resource_mut::<TimeUpdateStrategy>() =
        TimeUpdateStrategy::ManualDuration(Duration::from_nanos(8_333_334));
    for _ in 0..180 {
        app.update();
    }
    let at = app
        .world()
        .get::<Position>(body)
        .expect("physics position")
        .0;
    assert!(
        (at.y - ground - radius).abs() < 0.08,
        "floor contact at {at:?}, ground {ground}"
    );
    for _ in 0..80 {
        app.world_mut()
            .get_mut::<LinearVelocity>(body)
            .expect("dynamic speed")
            .0
            .x = 2.;
        app.update();
    }
    let blocked = app
        .world()
        .get::<Position>(body)
        .expect("physics position")
        .0;
    assert!(
        blocked.x > x + 0.25 && blocked.x <= x + 0.7 - radius + 0.05,
        "thin pillar contact at {blocked:?}"
    );

    let before_pause = blocked;
    app.world_mut()
        .resource_mut::<NextState<InGamePhase>>()
        .set(InGamePhase::Paused);
    app.update();
    let paused = app
        .world()
        .get::<Position>(body)
        .expect("paused physics position")
        .0;
    assert_eq!(paused, before_pause);
    for _ in 0..4 {
        app.update();
    }
    assert_eq!(
        app.world()
            .get::<Position>(body)
            .expect("physics position")
            .0,
        paused
    );
}
