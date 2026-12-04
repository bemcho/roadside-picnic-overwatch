use super::*;
use crate::world::Collider as GameCollider;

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
