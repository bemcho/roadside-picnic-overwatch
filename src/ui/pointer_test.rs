//! Pointer events for the menu tests, triggered on one node as the picking
//! backend would. Test code only.

use bevy::camera::NormalizedRenderTarget;
use bevy::picking::{
    backend::HitData,
    events::Pointer,
    pointer::{Location, PointerButton, PointerId},
};
use bevy::prelude::*;

fn mouse() -> Pointer {
    Pointer::new(
        PointerId::Mouse,
        Location {
            target: NormalizedRenderTarget::None {
                width: 1,
                height: 1,
            },
            position: Vec2::ZERO,
        },
    )
}

fn nowhere() -> HitData {
    HitData::new(Entity::PLACEHOLDER, 0.0, None, None)
}

/// A click of `button` on `entity`.
pub(super) fn click(world: &mut World, entity: Entity, button: PointerButton) {
    world.trigger(PointerClick {
        entity,
        button,
        pointer: mouse(),
        hit: nowhere(),
        duration: default(),
        count: 1,
    });
}

/// The pointer moving over `entity`.
pub(super) fn hover(world: &mut World, entity: Entity) {
    world.trigger(PointerMove {
        entity,
        pointer: mouse(),
        hit: nowhere(),
        delta: Vec2::ONE,
    });
}
