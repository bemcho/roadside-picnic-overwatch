//! The stalker's keys and bodies: which key rolls which way, the postures' request, the
//! crouch and roll bodies, and the pickup's clock. The motor itself is `gt_collision`'s
//! walker, which `move_player` builds a step for.

use bevy::prelude::*;
use gt_collision::KeyState;
pub(crate) use gt_collision::{JumpPose, Posture, RollDirection, WalkAction as AvatarAction};
use gt_settings::Actions;

use super::STANDING;
use super::controls::GameAction;
use crate::world::Body;
use crate::zone::collect::Collectible;

pub(crate) const CROUCH_SPEED: f32 = 1.0;
pub(super) const CROUCH: Body = Body {
    radius: STANDING.radius,
    height: 1.15,
};
/// The tumble sweeps a wider silhouette than a standing body. A conservative
/// upright cylinder encloses the sampled skinned roll without tipping through
/// the floor or an obstacle.
pub(super) const ROLL_BODY: Body = Body {
    radius: 0.82,
    height: CROUCH.height,
};
pub(crate) const PICKUP_SECONDS: f32 = 0.8;
pub(crate) const PICKUP_CONTACT: f32 = 0.4;

/// The action that rolls the stalker each way.
fn roll_action(direction: RollDirection) -> GameAction {
    match direction {
        RollDirection::Forward => GameAction::RollForward,
        RollDirection::Back => GameAction::RollBack,
        RollDirection::Left => GameAction::RollLeft,
        RollDirection::Right => GameAction::RollRight,
    }
}

/// The roll pressed this frame, if any.
pub(crate) fn roll_pressed(actions: &Actions<GameAction>) -> Option<RollDirection> {
    RollDirection::ALL
        .into_iter()
        .find(|&direction| actions.just_pressed(roll_action(direction)))
}

/// The four roll keys, in `RollDirection::ALL` order.
pub(super) fn roll_keys(actions: &Actions<GameAction>) -> [KeyState; 4] {
    RollDirection::ALL.map(|direction| KeyState {
        held: actions.pressed(roll_action(direction)),
        released: actions.just_released(roll_action(direction)),
    })
}

/// Ctrl lies prone, Left Alt crouches.
pub(super) fn requested_posture(keys: &ButtonInput<KeyCode>) -> Posture {
    if keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) {
        Posture::Prone
    } else if keys.pressed(KeyCode::AltLeft) {
        Posture::Crouching
    } else {
        Posture::Standing
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PickupState {
    pub(crate) target: Collectible,
    pub(crate) at: Vec3,
    pub(crate) feet: Vec3,
    pub(crate) elapsed: f32,
    pub(crate) committed: bool,
}
