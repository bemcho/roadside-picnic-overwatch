//! The props the stalker carried off (`zone/carry.rs`): a baked row hides,
//! without its collider, while it is carried, stashed or lies elsewhere, and each
//! placed prop is drawn where it was put, as its row would be.

use bevy::prelude::*;
use bevy::transform::TransformSystems;

use super::kit::DressingKit;
use super::{Carryable, DressingTiles, Row, baked_row, dress_item, row_pillars};
use crate::save::{RestoreProgress, SaveRestored};
use crate::world::collision::Collider;
use crate::world::terrain::Terrain;
use crate::zone::carry::{Placed, PlacedProps, StoneThrown, is_moved};
use crate::zone::inventory::Inventory;
use crate::zone::locker::Stored;
use crate::zone::thrown::Flight;

pub(super) fn add_systems(app: &mut App) {
    // Update publishes placements and advances flights. A save restores the
    // marks in PostUpdate. Reconcile both before propagating their poses,
    // including while paused so a loaded save always settles its props.
    app.add_systems(
        PostUpdate,
        (
            hide_moved_rows,
            (
                draw_placed_props,
                launch_thrown_stones,
                solidify_landed_stones,
            )
                .chain(),
        )
            .after(RestoreProgress)
            .before(TransformSystems::Propagate)
            .run_if(resource_exists::<DressingTiles>)
            .run_if(resource_exists::<Inventory>)
            .run_if(resource_exists::<PlacedProps>)
            .run_if(resource_exists::<Stored>),
    );
}

/// Hides each baked carryable row that is carried or placed, and shows it
/// again once it is not (a save loaded in place, the oldest mark past the
/// cap); also a row just streamed in.
fn hide_moved_rows(
    mut commands: Commands,
    (inventory, placed, stored): (Res<Inventory>, Res<PlacedProps>, Res<Stored>),
    mut rows: Query<(Entity, &Carryable, &mut Visibility, Has<Collider>)>,
    streamed: Query<(), Added<Carryable>>,
) {
    if !inventory.is_changed()
        && !placed.is_changed()
        && !stored.is_changed()
        && streamed.is_empty()
    {
        return;
    }
    for (entity, prop, mut visibility, solid) in &mut rows {
        if prop.placed {
            continue;
        }
        let away = is_moved(prop.row, &inventory, &placed, &stored);
        visibility.set_if_neq(if away {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
        // A hidden cairn stone must not block the way it no longer stands in.
        match (away, solid, row_pillars(prop.row)) {
            (true, true, _) => {
                commands.entity(entity).remove::<Collider>();
            }
            (false, false, Some(pillars)) => {
                commands.entity(entity).insert(Collider(pillars));
            }
            _ => {}
        }
    }
}

/// Reconciles the displayed marks with their saved placements. An unchanged
/// mark keeps its entity and any flight. A restore seats every saved mark.
fn draw_placed_props(
    mut commands: Commands,
    (placed, terrain, kit, tiles): (
        Res<PlacedProps>,
        Res<Terrain>,
        Res<DressingKit>,
        Res<DressingTiles>,
    ),
    drawn: Query<(Entity, &Placed)>,
    mut restores: MessageReader<SaveRestored>,
) {
    let restored = restores.read().count() > 0;
    if !restored && !placed.is_changed() {
        return;
    }
    let mut retained = Vec::new();
    for (entity, mark) in &drawn {
        if !restored && placed.placed().contains(mark) {
            retained.push(mark);
        } else {
            commands.entity(entity).despawn();
        }
    }
    for mark in placed.placed() {
        if retained.contains(&mark) {
            continue;
        }
        let Some(baked) = baked_row(mark.row) else {
            continue;
        };
        let Some(look) = kit.look(baked.look) else {
            continue;
        };
        // On the ground where it was put: a rise was the baked spot's.
        let row = Row {
            at: mark.at,
            rise: 0.0,
            yaw: mark.yaw,
            ..baked
        };
        let pose = row.pose(&terrain, look.footprint);
        let mut item = commands.spawn((
            Name::new("placed prop"),
            *mark,
            pose,
            Carryable {
                row: mark.row,
                placed: true,
            },
            ChildOf(tiles.root),
        ));
        dress_item(&mut item, &row, pose, look);
        // A big loose prop of the hangar stays solid wherever it is put.
        if row.look.solid().is_none()
            && let Some(pillars) = row_pillars(mark.row)
        {
            item.insert(Collider(pillars));
        }
    }
}

/// Sends each stone just thrown (R or J) flying from the stalker's hand to where
/// it was drawn, as a thrown thing flies (`zone::thrown::fly_thrown`). Runs
/// after `draw_placed_props`, so the drawn stone exists. A stone in the air is
/// not solid: its pillars would hang at the stalker's own place.
fn launch_thrown_stones(
    mut commands: Commands,
    mut thrown: MessageReader<StoneThrown>,
    mut restores: MessageReader<SaveRestored>,
    mut stones: Query<(Entity, &Carryable, &mut Transform)>,
) {
    if restores.read().count() > 0 {
        thrown.clear();
        return;
    }
    for &StoneThrown { row, from, on } in thrown.read() {
        let Some((stone, _, mut pose)) = stones
            .iter_mut()
            .find(|(_, prop, _)| prop.placed && prop.row == row)
        else {
            continue;
        };
        commands
            .entity(stone)
            .insert(Flight::new(from, pose.translation, on))
            .remove::<Collider>();
        pose.translation = from;
    }
}

/// Makes a stone solid again once its flight ends.
fn solidify_landed_stones(
    mut commands: Commands,
    mut landed: RemovedComponents<Flight>,
    stones: Query<&Carryable, Without<Collider>>,
) {
    for stone in landed.read() {
        let pillars = stones
            .get(stone)
            .ok()
            .and_then(|prop| row_pillars(prop.row));
        if let Some(pillars) = pillars {
            commands.entity(stone).insert(Collider(pillars));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::rows::ROWS;
    use super::*;
    use crate::world::dressing_row_count;
    use crate::zone::collect::{Collectible, Hoard};
    use crate::zone::{Landing, NutLanded};
    use bevy::ecs::schedule::common_conditions::run_once;

    fn prop(row: u16) -> Collectible {
        Collectible {
            hoard: Hoard::Prop,
            id: row,
        }
    }

    fn app() -> (App, u16, Entity) {
        let row = (0..dressing_row_count())
            .find(|&id| crate::world::carryable(id).is_some())
            .expect("a carryable row");
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Inventory>()
            .init_resource::<PlacedProps>()
            .init_resource::<Stored>()
            .add_systems(Update, hide_moved_rows);
        let entity = app
            .world_mut()
            .spawn((Carryable { row, placed: false }, Visibility::default()))
            .id();
        app.update();
        (app, row, entity)
    }

    fn hidden(app: &App, entity: Entity) -> bool {
        *app.world()
            .get::<Visibility>(entity)
            .expect("visible or not")
            == Visibility::Hidden
    }

    #[test]
    // The collider goes with the hiding for a stashed prop, and comes back
    // with it, apart from the visibility the same flag drives.
    fn a_stashed_solid_prop_loses_its_collider_and_gets_it_back() {
        let row = (0..dressing_row_count())
            .find(|&id| {
                crate::world::carryable(id).is_some()
                    && ROWS
                        .get(usize::from(id))
                        .is_some_and(|row| row.look.solid().is_some())
            })
            .expect("a solid carryable row");
        let pillars = ROWS[usize::from(row)].look.solid().expect("solid").pillars;
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Inventory>()
            .init_resource::<PlacedProps>()
            .init_resource::<Stored>()
            .add_systems(Update, hide_moved_rows);
        let entity = app
            .world_mut()
            .spawn((
                Carryable { row, placed: false },
                Visibility::default(),
                Collider(pillars),
            ))
            .id();
        app.update();
        assert!(app.world().get::<Collider>(entity).is_some(), "it stands");
        *app.world_mut().resource_mut::<Stored>() = [prop(row)].into_iter().collect();
        app.update();
        assert!(hidden(&app, entity));
        assert!(
            app.world().get::<Collider>(entity).is_none(),
            "no longer solid"
        );
        *app.world_mut().resource_mut::<Stored>() = Stored::default();
        app.update();
        assert!(!hidden(&app, entity));
        assert!(app.world().get::<Collider>(entity).is_some(), "solid again");
    }

    #[test]
    // A prop in the locker is neither carried nor placed, yet its baked row
    // stays hidden: taken out again it is carried and still hidden; a save
    // loaded in place rebuilds the stash and the row hides again.
    fn a_stashed_prop_stays_hidden_from_stash_to_hands_and_after_a_load() {
        let (mut app, row, entity) = app();
        assert!(!hidden(&app, entity), "lies at its baked spot");
        *app.world_mut().resource_mut::<Stored>() = [prop(row)].into_iter().collect();
        app.update();
        assert!(hidden(&app, entity), "in the locker");
        *app.world_mut().resource_mut::<Stored>() = Stored::default();
        app.world_mut()
            .resource_mut::<Inventory>()
            .take(prop(row), true)
            .expect("room");
        app.update();
        assert!(hidden(&app, entity), "taken back out, carried");
        app.world_mut().resource_mut::<Inventory>().drop_all();
        app.update();
        assert!(!hidden(&app, entity), "let go with nowhere: it lies again");
        let loaded: Stored = [prop(row)].into_iter().collect();
        *app.world_mut().resource_mut::<Stored>() = loaded;
        app.update();
        assert!(hidden(&app, entity), "after a load with the prop stashed");
    }

    fn flight_app() -> (App, u16, u16) {
        use crate::assets::zone::ZoneProp;
        use crate::player::{Player, PlayerCamera};
        use crate::world::dressing::Look;
        use crate::zone::carry::add_carry_test_system;
        use crate::zone::thrown::fly_thrown;
        use bevy::camera::{CameraProjection, RenderTargetInfo};
        use bevy::window::{PrimaryWindow, WindowResolution};

        let stone = Look::Prop(ZoneProp::CairnStone);
        let mut rows = ROWS.iter().enumerate().filter(|(_, row)| row.look == stone);
        let row = rows.next().expect("a cairn stone").0 as u16;
        let other = rows.next().expect("another cairn stone").0 as u16;
        let mut app = App::new();
        let root = app.world_mut().spawn_empty().id();
        let terrain = Terrain::new();
        let feet = Vec2::new(-50.0, 90.0);
        let at = Vec3::new(feet.x, terrain.mesh_height_at(feet), feet.y);
        app.init_resource::<Time>()
            .insert_resource(terrain)
            .insert_resource(DressingKit::test_kit(stone))
            .insert_resource(DressingTiles {
                root,
                index: default(),
                seeded: default(),
                active: default(),
            })
            .init_resource::<PlacedProps>()
            .init_resource::<Inventory>()
            .init_resource::<Stored>()
            .add_message::<SaveRestored>()
            .add_message::<NutLanded>()
            .add_systems(Update, fly_thrown);
        add_carry_test_system(&mut app);
        add_systems(&mut app);
        let world = app.world_mut();
        world.spawn((Player::default(), Transform::from_translation(at)));
        let mut window = Window {
            resolution: WindowResolution::new(100, 100),
            ..default()
        };
        window.set_cursor_position(Some(Vec2::splat(50.0)));
        world.spawn((window, PrimaryWindow));
        // The centered cursor projects straight down, 5 m from the stalker.
        let eye = Transform::from_translation(at + Vec3::new(5.0, 50.0, 0.0))
            .looking_to(Vec3::NEG_Y, Vec3::Z);
        let mut camera = Camera::default();
        camera.computed.target_info = Some(RenderTargetInfo {
            physical_size: UVec2::splat(100),
            ..default()
        });
        camera.computed.clip_from_view = PerspectiveProjection::default().get_clip_from_view();
        world.spawn((camera, GlobalTransform::from(eye), PlayerCamera));
        world
            .resource_mut::<Inventory>()
            .take(prop(row), false)
            .unwrap();
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyR);
        (app, row, other)
    }

    fn placed_entity(app: &mut App, row: u16) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &Carryable)>()
            .iter(world)
            .find_map(|(entity, prop)| (prop.placed && prop.row == row).then_some(entity))
            .expect("the mark was drawn")
    }

    fn advance(app: &mut App, millis: u64) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(millis));
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
    }

    #[test]
    fn editing_another_mark_during_a_stone_throw_keeps_its_arc_and_landing() {
        let (mut app, row, other) = flight_app();
        advance(&mut app, 0);
        let stone = placed_entity(&mut app, row);
        let target = app
            .world()
            .get::<Flight>(stone)
            .expect("first-frame arc")
            .to();
        advance(&mut app, 250);
        app.world_mut().resource_mut::<PlacedProps>().put(Placed {
            row: other,
            at: Vec2::new(-40.0, 90.0),
            yaw: 0.0,
        });
        advance(&mut app, 250);
        let pose = app
            .world()
            .get::<Transform>(stone)
            .expect("stone is still in the air");
        assert_ne!(pose.translation, target);
        assert!(app.world().get::<Collider>(stone).is_none());
        assert!(app.world().get::<Flight>(stone).is_some());
        assert_ne!(placed_entity(&mut app, other), stone);
        advance(&mut app, 350);
        let landed = app.world().get::<Transform>(stone).unwrap().translation;
        assert!(landed.distance(target) < 1e-5);
        assert!(app.world().get::<Collider>(stone).is_some());
        let sounds: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<NutLanded>>()
            .drain()
            .collect();
        assert_eq!(sounds.len(), 1);
        assert_eq!(sounds[0].at, target);
    }

    #[test]
    fn restoring_the_identical_mark_sets_a_flying_stone_at_its_saved_position() {
        let (mut app, row, _) = flight_app();
        advance(&mut app, 0);
        let stone = placed_entity(&mut app, row);
        let target = app
            .world()
            .get::<Flight>(stone)
            .expect("first-frame arc")
            .to();
        advance(&mut app, 250);
        app.add_systems(
            PostUpdate,
            (move |mut restored: MessageWriter<SaveRestored>,
                   mut thrown: MessageWriter<StoneThrown>| {
                restored.write(SaveRestored);
                thrown.write(StoneThrown {
                    row,
                    from: Vec3::Y * 10.0,
                    on: Landing::Ground,
                });
            })
            .in_set(RestoreProgress)
            .run_if(run_once),
        );
        advance(&mut app, 0);
        let stone = placed_entity(&mut app, row);
        assert_eq!(
            app.world().get::<Transform>(stone).unwrap().translation,
            target
        );
        assert!(app.world().get::<Collider>(stone).is_some());
        assert!(app.world().get::<Flight>(stone).is_none());
        advance(&mut app, 800);
        assert!(
            app.world_mut()
                .resource_mut::<Messages<NutLanded>>()
                .drain()
                .next()
                .is_none()
        );
    }

    #[test]
    fn an_inventory_stone_throw_draws_a_flight_and_clinks_once_at_the_mark() {
        use crate::zone::thrown::{ThrowItem, add_throw_test_systems};

        let (mut app, row, _) = flight_app();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        add_throw_test_systems(&mut app);
        app.world_mut().write_message(ThrowItem(prop(row)));
        advance(&mut app, 0);

        let stone = placed_entity(&mut app, row);
        let target = app
            .world()
            .get::<Flight>(stone)
            .expect("J launches the stone")
            .to();
        assert!(app.world().resource::<Inventory>().carried().is_empty());
        assert!(app.world().get::<Collider>(stone).is_none());
        assert!(
            app.world_mut()
                .resource_mut::<Messages<NutLanded>>()
                .drain()
                .next()
                .is_none()
        );

        advance(&mut app, 400);
        let midway = app.world().get::<Transform>(stone).unwrap().translation;
        assert!(midway.y > target.y, "the stone arcs above its landing spot");
        advance(&mut app, 425);
        assert_eq!(
            app.world().get::<Transform>(stone).unwrap().translation,
            target
        );
        assert!(app.world().get::<Flight>(stone).is_none());
        assert!(app.world().get::<Collider>(stone).is_some());
        let sounds: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<NutLanded>>()
            .drain()
            .collect();
        assert_eq!(sounds.len(), 1);
        assert_eq!(sounds[0].at, target);
    }

    #[test]
    // A stone thrown with R leaves the hand and flies to where it was drawn,
    // not solid in the air; its flight over, it stands solid as drawn.
    fn a_thrown_stone_flies_unsolid_and_comes_down_solid() {
        let (row, pillars) = (0..dressing_row_count())
            .find_map(|id| {
                crate::world::carryable(id)?;
                Some((id, ROWS.get(usize::from(id))?.look.solid()?.pillars))
            })
            .expect("a solid carryable row");
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<StoneThrown>()
            .add_message::<SaveRestored>()
            .add_systems(
                Update,
                (launch_thrown_stones, solidify_landed_stones).chain(),
            );
        let (hand, landing) = (Vec3::new(1.0, 1.5, 2.0), Vec3::new(9.0, 0.2, 2.0));
        let spawn = |app: &mut App, row: u16, placed: bool| {
            app.world_mut()
                .spawn((
                    Carryable { row, placed },
                    Transform::from_translation(landing),
                    Collider(pillars),
                ))
                .id()
        };
        // The baked row of the same number is no stone of the throw's.
        let baked = spawn(&mut app, row, false);
        let stone = spawn(&mut app, row, true);
        app.world_mut().write_message(StoneThrown {
            row,
            from: hand,
            on: Landing::Ground,
        });
        app.update();
        let flight = app.world().get::<Flight>(stone).expect("it flies");
        assert_eq!(flight.to(), landing, "to where it was drawn");
        assert_eq!(
            app.world().get::<Transform>(stone).expect("it").translation,
            hand
        );
        assert!(
            app.world().get::<Collider>(stone).is_none(),
            "not solid in the air"
        );
        assert!(
            app.world().get::<Flight>(baked).is_none(),
            "the baked row stays"
        );
        assert!(app.world().get::<Collider>(baked).is_some());
        app.world_mut().entity_mut(stone).remove::<Flight>();
        app.update();
        assert!(app.world().get::<Collider>(stone).is_some(), "solid again");
    }

    #[test]
    // A big loose prop of the hangar is hidden and not solid while carried,
    // and stands solid again once let go: its pillars come from the hangar's
    // table, not from its look.
    fn a_big_loose_prop_loses_its_collider_while_carried_and_gets_it_back() {
        let row = (crate::world::dressing::LOOSE_FIRST..)
            .zip(crate::world::dressing::LOOSE_PROPS)
            .find(|(id, _)| row_pillars(*id).is_some())
            .map(|(id, _)| id)
            .expect("a big loose prop");
        let pillars = row_pillars(row).expect("solid");
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Inventory>()
            .init_resource::<PlacedProps>()
            .init_resource::<Stored>()
            .add_systems(Update, hide_moved_rows);
        let entity = app
            .world_mut()
            .spawn((
                Carryable { row, placed: false },
                Visibility::default(),
                Collider(pillars),
            ))
            .id();
        app.update();
        assert!(app.world().get::<Collider>(entity).is_some(), "it stands");
        app.world_mut()
            .resource_mut::<Inventory>()
            .take(prop(row), true)
            .expect("room and a helper");
        app.update();
        assert!(hidden(&app, entity));
        assert!(app.world().get::<Collider>(entity).is_none());
        app.world_mut().resource_mut::<Inventory>().drop_all();
        app.update();
        assert!(!hidden(&app, entity));
        assert!(app.world().get::<Collider>(entity).is_some(), "solid again");
    }
}
