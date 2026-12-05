//! The props the stalker carried off (`zone/carry.rs`): a baked row hides,
//! without its collider, while it is carried, stashed or lies elsewhere, and each
//! placed prop is drawn where it was put, as its row would be.

use bevy::prelude::*;

use super::kit::DressingKit;
use super::{Carryable, DressingTiles, Row, baked_row, dress_item, row_pillars};
use crate::world::collision::Collider;
use crate::world::terrain::Terrain;
use crate::zone::carry::{PlacedProps, is_moved};
use crate::zone::inventory::Inventory;
use crate::zone::locker::Stored;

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

#[cfg(test)]
mod tests {
    use super::super::rows::ROWS;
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
