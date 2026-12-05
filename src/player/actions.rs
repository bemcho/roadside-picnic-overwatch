//! Authoritative posture and action priority. Animation reads the resulting
//! state; only the movement controller owns displacement.

use bevy::prelude::*;

use super::{PRONE, STANDING};
use crate::world::{Body, Pillar, STEP_HEIGHT};
use crate::zone::collect::Collectible;

pub(crate) const CROUCH_SPEED: f32 = 1.0;
const CROUCH: Body = Body {
    radius: STANDING.radius,
    height: 1.15,
};
const LANDING_SECONDS: f32 = 0.2;

const ROLL_CLIP_SECONDS: f32 = 0.8;
const ROLL_SPEED: f32 = 7.5;
const FULL_ROLL_METRES: f32 = ROLL_SPEED * ROLL_CLIP_SECONDS;
const TAP_ROLL_METRES: f32 = FULL_ROLL_METRES / 3.0;
const TAP_WINDOW: f32 = 0.1;
const FULL_HOLD_SECONDS: f32 = 2.0;
/// The tumble sweeps a wider silhouette than a standing body. A conservative
/// upright cylinder encloses the sampled skinned roll without tipping through
/// the floor or an obstacle.
pub(super) const ROLL_BODY: Body = Body {
    radius: 0.82,
    height: CROUCH.height,
};
const ROLL_STEER_RATE: f32 = 0.8;
pub(crate) const PICKUP_SECONDS: f32 = 0.8;
pub(crate) const PICKUP_CONTACT: f32 = 0.4;

/// Authored roll direction relative to the avatar's facing at takeoff.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RollDirection {
    Forward,
    Back,
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct RollState {
    pub(super) direction: Vec2,
    pub(crate) pose: RollDirection,
    held_seconds: f32,
    released: bool,
    /// Progress through the single authored tumble, expressed in tap-distance metres.
    tumble_metres: f32,
}

impl RollDirection {
    pub(crate) fn pressed(keys: &ButtonInput<KeyCode>) -> Option<Self> {
        [Self::Forward, Self::Back, Self::Left, Self::Right]
            .into_iter()
            .find(|pose| keys.just_pressed(pose.key()))
    }

    fn key(self) -> KeyCode {
        match self {
            Self::Forward => KeyCode::Digit2,
            Self::Back => KeyCode::Digit3,
            Self::Left => KeyCode::KeyQ,
            Self::Right => KeyCode::KeyE,
        }
    }

    pub(super) fn start(self, facing: Vec2) -> RollState {
        let forward = facing.normalize_or(Vec2::Y);
        // The rig faces +Z; its left is local +X.
        let left = Vec2::new(forward.y, -forward.x);
        let direction = match self {
            Self::Forward => forward,
            Self::Back => -forward,
            Self::Left => left,
            Self::Right => -left,
        };
        RollState {
            direction,
            pose: self,
            held_seconds: 0.0,
            released: false,
            tumble_metres: 0.0,
        }
    }
}

impl RollState {
    pub(super) fn read_key(&mut self, keys: &ButtonInput<KeyCode>) {
        let key = self.pose.key();
        self.released |=
            !keys.pressed(key) || (self.tumble_metres > 0.0 && keys.just_released(key));
    }

    pub(super) fn finished(self) -> bool {
        self.tumble_metres >= TAP_ROLL_METRES
    }

    pub(super) fn clip_time(self) -> f32 {
        ROLL_CLIP_SECONDS * (self.tumble_metres / TAP_ROLL_METRES)
    }

    /// The opening burst and the recovery both travel at dodge speed. While
    /// held, spread the remainder of the tumble and the extra metres over 2 s.
    pub(super) fn advance(&mut self, requested: Vec2, dt: f32) -> f32 {
        let before = self.tumble_metres;
        let mut extension = 0.0;
        let step = if self.released {
            let step = dt.min((TAP_ROLL_METRES - before) / ROLL_SPEED);
            self.tumble_metres = (before + ROLL_SPEED * dt).min(TAP_ROLL_METRES);
            step
        } else {
            let old = self.held_seconds;
            self.held_seconds = (old + dt).min(FULL_HOLD_SECONDS);
            let extending = |t: f32| ((t - TAP_WINDOW) / (FULL_HOLD_SECONDS - TAP_WINDOW)).max(0.0);
            let fraction = extending(self.held_seconds);
            self.tumble_metres = self.held_seconds.min(TAP_WINDOW) * ROLL_SPEED
                + fraction * (TAP_ROLL_METRES - TAP_WINDOW * ROLL_SPEED);
            extension = (fraction - extending(old)) * (FULL_ROLL_METRES - TAP_ROLL_METRES);
            self.held_seconds - old
        };
        if before > 0.0
            && let Some(requested) = requested.try_normalize()
        {
            let angle = self.direction.angle_to(requested);
            self.direction =
                Vec2::from_angle(angle.clamp(-ROLL_STEER_RATE * step, ROLL_STEER_RATE * step))
                    .rotate(self.direction);
        }
        self.tumble_metres - before + extension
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
/// Deliberate roll and pickup advance their own clocks beneath this choice,
/// without independently moving the root or overriding the death owner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum AvatarAction {
    #[default]
    Free,
    Takeoff,
    Airborne,
    Roll,
    Pickup,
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

#[cfg(test)]
mod roll_tests {
    use super::*;

    #[test]
    fn avatar_roll_steering_changes_travel_but_not_chosen_pose() {
        let mut roll = RollDirection::Left.start(Vec2::Y);
        roll.advance(Vec2::Y, 0.1);
        assert_eq!(roll.direction, Vec2::X);
        roll.advance(Vec2::Y, 0.2);
        assert!((Vec2::X.angle_to(roll.direction) - 0.16).abs() < 1e-6);
        assert_eq!(roll.pose, RollDirection::Left);
    }
}
