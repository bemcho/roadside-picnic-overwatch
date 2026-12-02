//! The props the stalker carried off (`zone/carry.rs`): a baked row hides,
//! without its collider, while it is carried or lies elsewhere, and each
//! placed prop is drawn where it was put, as its row would be.

use bevy::prelude::*;

use super::kit::DressingKit;
use super::rows::ROWS;
use super::{Carryable, DressingTiles, Row, dress_item};
use crate::world::collision::Collider;
use crate::world::terrain::Terrain;
use crate::zone::carry::{PlacedProps, is_moved};
use crate::zone::inventory::Inventory;

/// Hides each baked carryable row that is carried or placed, and shows it
/// again once it is not (a save loaded in place, the oldest mark past the
/// cap); also a row just streamed in.
pub(super) fn hide_moved_rows(
    mut commands: Commands,
    (inventory, placed): (Res<Inventory>, Res<PlacedProps>),
    mut rows: Query<(Entity, &Carryable, &mut Visibility, Has<Collider>)>,
    streamed: Query<(), Added<Carryable>>,
) {
    if !inventory.is_changed() && !placed.is_changed() && streamed.is_empty() {
        return;
    }
    for (entity, prop, mut visibility, solid) in &mut rows {
        if prop.placed {
            continue;
        }
        let away = is_moved(prop.row, &inventory, &placed);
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
