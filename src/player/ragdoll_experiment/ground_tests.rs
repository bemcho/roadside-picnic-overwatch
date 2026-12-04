use super::*;

#[test]
fn avatar_proxy_tile_edge_matches_rendered_terrain() {
    let terrain = Terrain::new();
    for x in [-129.1, -127.3, 127.9, 128.1] {
        let at = Vec2::new(x, -422.7);
        let mesh = terrain.experiment_ground_mesh(tile_at(at));
        let positions = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .expect("positions")
            .as_float3()
            .expect("xyz");
        let ids: Vec<_> = mesh.indices().expect("indexed mesh").iter().collect();
        let height = ids
            .chunks_exact(3)
            .find_map(|tri| {
                let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| Vec3::from_array(positions[i]));
                let (ab, ac, p) = (b.xz() - a.xz(), c.xz() - a.xz(), at - a.xz());
                let v = p.perp_dot(ac) / ab.perp_dot(ac);
                let w = ab.perp_dot(p) / ab.perp_dot(ac);
                (v >= 0. && w >= 0. && v + w <= 1.)
                    .then_some(a.y + v * (b.y - a.y) + w * (c.y - a.y))
            })
            .expect("point is on tile");
        assert!((height - terrain.mesh_height_at(at)).abs() < 0.0001);
    }
}

#[test]
fn avatar_proxy_gathers_floor_ahead_of_fast_parts() {
    let mut tiles = HashSet::new();
    gather_tiles(&mut tiles, Vec2::new(-1., 0.), Vec2::new(33., 0.));
    for x in [-1., 0., 16., 33.] {
        assert!(tiles.contains(&tile_at(Vec2::new(x, 0.))));
    }
    assert!(tiles.len() <= 20);
}

#[test]
fn avatar_recovery_requires_nearby_support_and_full_headroom() {
    let terrain = Terrain::new();
    let at = Vec2::new(840., -108.);
    let floor = terrain.mesh_height_at(at);
    let rest = Vec3::new(at.x, floor + 0.3, at.y);
    let roof = GameCollider(&[Pillar {
        x: 0.,
        z: 0.,
        radius: 0.6,
        bottom: 0.9,
        top: 1.,
    }]);
    let pose = GlobalTransform::from_translation(Vec3::new(at.x, floor, at.y));
    assert!(clear_standing(&terrain, rest, []).is_some());
    assert!(clear_standing(&terrain, rest, [(&roof, &pose)]).is_none());
    assert!(clear_standing(&terrain, rest + Vec3::Y * 3., []).is_none());
}

#[test]
fn avatar_proxy_tracks_a_thin_moving_pillar_and_drops_a_removed_source() {
    let mut app = App::new();
    app.insert_resource(Time::<Fixed>::from_hz(120.));
    app.insert_resource(FloorTiles {
        material: Handle::default(),
        tiles: HashMap::new(),
    });
    let entity = app
        .world_mut()
        .spawn((
            GameCollider(&[Pillar {
                x: 0.,
                z: 0.,
                radius: 0.04,
                bottom: 0.,
                top: 1.,
            }]),
            Transform::IDENTITY,
            GlobalTransform::IDENTITY,
            MovingSolid,
        ))
        .id();
    app.world_mut().spawn((GroundAnchor, Transform::IDENTITY));
    app.init_resource::<SolidMirrors>()
        .add_systems(Update, mirror_solids);
    app.world_mut()
        .resource_mut::<FloorTiles>()
        .tiles
        .insert(IVec2::ZERO, entity);
    app.update();
    let proxy = app.world().resource::<SolidMirrors>().0[&(entity, 0)].entity;
    app.world_mut()
        .get_mut::<Transform>(entity)
        .expect("fixture root")
        .translation
        .x = 2.;
    app.update();
    assert_eq!(
        app.world().resource::<SolidMirrors>().0[&(entity, 0)]
            .pillar
            .x,
        2.
    );
    assert_eq!(
        app.world().get::<RigidBody>(proxy),
        Some(&RigidBody::Kinematic)
    );
    // A fixture teleport discards the old pose history immediately, even
    // when no fixed schedule will run (pause/reset).
    forget_source(app.world_mut(), entity);
    assert!(app.world().get_entity(proxy).is_err());
    assert!(app.world().resource::<SolidMirrors>().0.is_empty());
    app.update();
    let rebuilt = app.world().resource::<SolidMirrors>().0[&(entity, 0)].entity;
    assert_ne!(proxy, rebuilt);
    assert!(
        app.world()
            .get::<LinearVelocity>(rebuilt)
            .is_none_or(|v| v.0 == Vec3::ZERO)
    );
    app.world_mut().despawn(entity);
    app.update();
    assert!(app.world().get_entity(rebuilt).is_err());
}

#[test]
fn avatar_proxy_bounds_solid_mirrors_and_filters_environment_pairs() {
    let near = Pillar {
        x: 10.,
        z: 0.,
        radius: 0.3,
        bottom: 0.,
        top: 1.,
    };
    let far = Pillar { x: 20., ..near };
    assert!(!near_swept_actor(near, Vec2::ZERO, Vec2::ZERO));
    assert!(near_swept_actor(near, Vec2::ZERO, Vec2::X * 12.));
    assert!(!near_swept_actor(far, Vec2::ZERO, Vec2::X * 12.));
    let environment = environment_layers();
    assert!(!environment.interacts_with(environment));
    for i in 1..=12 {
        assert!(environment.interacts_with(CollisionLayers::from_bits(1 << i, 1)));
    }
}

#[test]
fn avatar_lifecycle_floor_mirrors_reconcile_paused_reset_and_exit() {
    let mut world = World::new();
    world.insert_resource(Terrain::new());
    world.insert_resource(Time::<Fixed>::from_hz(120.));
    world.init_resource::<Assets<Mesh>>();
    world.init_resource::<SolidMirrors>();
    world.insert_resource(FloorTiles {
        material: Handle::default(),
        tiles: HashMap::new(),
    });
    let root = world
        .spawn((GroundAnchor, Transform::from_xyz(840., 0., -108.)))
        .id();
    reset_region(&mut world);
    let baseline = world.resource::<FloorTiles>().tiles.clone();
    assert_eq!(baseline.len(), 9);
    for _ in 0..3 {
        world
            .get_mut::<Transform>(root)
            .expect("anchor")
            .translation
            .x += 100.;
        reset_region(&mut world);
        assert_eq!(world.resource::<FloorTiles>().tiles.len(), baseline.len());
        let previous = world.resource::<FloorTiles>().tiles.clone();
        world
            .get_mut::<Transform>(root)
            .expect("anchor")
            .translation
            .x -= 100.;
        reset_region(&mut world);
        assert_eq!(world.resource::<FloorTiles>().tiles.len(), baseline.len());
        assert!(previous.values().all(|&id| world.get_entity(id).is_err()));
    }
    let ids: Vec<_> = world
        .resource::<FloorTiles>()
        .tiles
        .values()
        .copied()
        .collect();
    teardown(&mut world);
    assert!(!world.contains_resource::<FloorTiles>());
    assert!(ids.into_iter().all(|id| world.get_entity(id).is_err()));
}
