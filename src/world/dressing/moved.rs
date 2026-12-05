//! The props the stalker carried off (`zone/carry.rs`): a baked row hides,
//! without its collider, while it is carried, stashed or lies elsewhere, and each
//! placed prop is drawn where it was put, as its row would be.

use bevy::prelude::*;

use super::kit::DressingKit;
use super::rows::ROWS;
use super::{Carryable, DressingTiles, Row, dress_item};
use crate::world::collision::Collider;
use crate::world::terrain::Terrain;
use crate::zone::carry::{PlacedProps, StoneThrown, is_moved};
use crate::zone::inventory::Inventory;
use crate::zone::locker::Stored;
use crate::zone::thrown::Flight;

/// Hides each baked carryable row that is carried or placed, and shows it
/// again once it is not (a save loaded in place, the oldest mark past the
/// cap); also a row just streamed in.
pub(super) fn hide_moved_rows(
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
        let pillars = ROWS
            .get(usize::from(prop.row))
            .and_then(|row| row.look.solid());
        match (away, solid, pillars) {
            (true, true, _) => {
                commands.entity(entity).remove::<Collider>();
            }
            (false, false, Some(pillars)) => {
                commands.entity(entity).insert(Collider(pillars.pillars));
            }
            _ => {}
        }
    }
}

/// Redraws the placed props whenever the list changes: at most
/// `carry::MAX_PLACED`, so rebuilding them all is cheap.
pub(super) fn draw_placed_props(
    mut commands: Commands,
    (placed, terrain, kit, tiles): (
        Res<PlacedProps>,
        Res<Terrain>,
        Res<DressingKit>,
        Res<DressingTiles>,
    ),
    drawn: Query<(Entity, &Carryable)>,
) {
    if !placed.is_changed() {
        return;
    }
    for (entity, prop) in &drawn {
        if prop.placed {
            commands.entity(entity).despawn();
        }
    }
    for mark in placed.placed() {
        let Some(baked) = ROWS.get(usize::from(mark.row)) else {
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
            ..*baked
        };
        let pose = row.pose(&terrain, look.footprint);
        let mut item = commands.spawn((
            Name::new("placed prop"),
            pose,
            Carryable {
                row: mark.row,
                placed: true,
            },
            ChildOf(tiles.root),
        ));
        dress_item(&mut item, &row, pose, look);
    }
}

/// Sends each stone just thrown (R) flying from the stalker's hand to where
/// it was drawn, as a thrown thing flies (`zone::thrown::fly_thrown`). Runs
/// after `draw_placed_props`, so the drawn stone exists. A stone in the air is
/// not solid: its pillars would hang at the stalker's own place.
pub(super) fn launch_thrown_stones(
    mut commands: Commands,
    mut thrown: MessageReader<StoneThrown>,
    mut stones: Query<(Entity, &Carryable, &mut Transform)>,
) {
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

/// Makes a stone solid again once its flight ends (it came down, or a save
/// loaded in place cut it short), as it was drawn.
pub(super) fn solidify_landed_stones(
    mut commands: Commands,
    mut landed: RemovedComponents<Flight>,
    stones: Query<&Carryable, Without<Collider>>,
) {
    for stone in landed.read() {
        let pillars = stones
            .get(stone)
            .ok()
            .and_then(|prop| ROWS.get(usize::from(prop.row)))
            .and_then(|row| row.look.solid());
        if let Some(solid) = pillars {
            commands.entity(stone).insert(Collider(solid.pillars));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::dressing_row_count;
    use crate::zone::collect::{Collectible, Hoard};
    use crate::zone::locker::Stored;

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
            on: crate::zone::Landing::Ground,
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
}
