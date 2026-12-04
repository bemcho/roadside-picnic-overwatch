//! Authoritative posture and action priority. Animation reads the resulting
//! state; only the movement controller owns displacement.

use bevy::prelude::*;

use super::{PRONE, STANDING};
use crate::world::{Body, Pillar, STEP_HEIGHT};

pub(crate) const CROUCH_SPEED: f32 = 1.0;
const CROUCH: Body = Body {
    radius: STANDING.radius,
    height: 1.15,
};
const LANDING_SECONDS: f32 = 0.2;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Posture {
    #[default]
    Standing,
    Crouching,
    Prone,
}

impl Posture {
    pub(crate) fn body(self) -> Body {
        match self {
            Self::Standing => STANDING,
            Self::Crouching => CROUCH,
            Self::Prone => PRONE,
        }
    }

    pub(super) fn requested(keys: &ButtonInput<KeyCode>) -> Self {
        if keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]) {
            Self::Prone
        } else if keys.pressed(KeyCode::AltLeft) {
            Self::Crouching
        } else {
            Self::Standing
        }
    }

    /// Prefer the requested posture, then the highest lower posture that
    /// fits at the actual feet. Revalidate even an unchanged standing request:
    /// saves store feet only and a collider can stream in after a restore.
    /// If nothing fits, let the normal collision solver separate the body.
    pub(super) fn resolve(self, requested: Self, fits: impl Fn(Body) -> bool) -> Self {
        if fits(requested.body()) {
            requested
        } else if requested == Self::Standing && fits(CROUCH) {
            Self::Crouching
        } else if requested != Self::Prone && fits(PRONE) {
            Self::Prone
        } else if requested.body().height <= self.body().height {
            requested
        } else {
            self
        }
    }
}

/// The exclusive owner for this controller update. Takeoff outranks the
/// ordinary traversal/climb choice. Airborne steering stays responsive.
/// A landing's presentation is deliberately not an action owner.
/// Future roll/pickup actions extend this single choice and state instead of
/// independently moving the root or claiming a pose from another system.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AvatarAction {
    #[default]
    Free,
    Takeoff,
    Airborne,
    Overridden,
}

impl AvatarAction {
    pub(super) fn choose(overridden: bool, grounded: bool, jump: bool) -> Self {
        if overridden {
            Self::Overridden
        } else if !grounded {
            Self::Airborne
        } else if jump {
            Self::Takeoff
        } else {
            Self::Free
        }
    }
}

/// Presentation follows actual vertical movement. This clock can never lock
/// ordinary movement or a new valid jump.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum JumpPose {
    #[default]
    Grounded,
    Rising,
    Falling,
    Landing {
        age: f32,
    },
}

impl JumpPose {
    pub(super) fn advance(self, was_grounded: bool, grounded: bool, speed: f32, dt: f32) -> Self {
        if !grounded {
            if speed > 0.0 {
                Self::Rising
            } else {
                Self::Falling
            }
        } else if !was_grounded {
            Self::Landing { age: 0.0 }
        } else if let Self::Landing { age } = self
            && age + dt < LANDING_SECONDS
        {
            Self::Landing { age: age + dt }
        } else {
            Self::Grounded
        }
    }
}

fn overlaps(feet: Vec3, body: Body, pillar: Pillar) -> bool {
    feet.xz().distance_squared(pillar.xz()) < (body.radius + pillar.radius).powi(2)
}

/// All stock postures have the same radius. Pose the local solids only once
/// per grounded update and retain the lowest overlapping obstruction that
/// can limit any of those postures.
pub(super) fn headroom_obstruction(
    feet: Vec3,
    solids: impl Iterator<Item = Pillar>,
) -> Option<Pillar> {
    solids
        .filter(|pillar| {
            pillar.top > feet.y + STEP_HEIGHT
                && pillar.bottom < feet.y + STANDING.height
                && overlaps(feet, STANDING, *pillar)
        })
        .min_by(|a, b| a.bottom.total_cmp(&b.bottom))
}

/// Same cylinder and step-height convention as the traversal solver.
pub(crate) fn can_stand(feet: Vec3, solids: impl Iterator<Item = Pillar>) -> bool {
    body_fits(feet, STANDING, solids)
}

pub(super) fn body_fits(feet: Vec3, body: Body, mut solids: impl Iterator<Item = Pillar>) -> bool {
    !solids.any(|pillar| {
        pillar.top > feet.y + STEP_HEIGHT
            && pillar.bottom < feet.y + body.height
            && overlaps(feet, body, pillar)
    })
}

/// The lowest clear overhead surface at the proposed footprint. Restrict to
/// pillars above the previous head: a wall being stepped onto or climbed is
/// not a ceiling. Used before rising into any overhead surface.
pub(super) fn ceiling_feet(
    feet: Vec3,
    body: Body,
    solids: impl Iterator<Item = Pillar>,
) -> Option<f32> {
    solids
        .filter(|pillar| {
            pillar.bottom >= feet.y + body.height - 1e-4 && overlaps(feet, body, *pillar)
        })
        .map(|pillar| pillar.bottom - body.height)
        .reduce(f32::min)
}
