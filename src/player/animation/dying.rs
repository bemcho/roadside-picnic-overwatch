//! How a body dies in the Zone: a short procedural motion per anomaly, laid
//! over the rig's clip (no authored death clips, no ragdoll). [`pose`] is a
//! pure curve: the body's root offset, turn and scale, and a turn for each
//! [`BoneRole`], `t` seconds into the death. `death_rig` applies it to a rig.
//!
//! Every turn is in the model's own axes as it stood at death (+Z forward,
//! +X its left, +Y up), so one curve means the same on every rig. A role's
//! turn is carried by its parents': the shin's is about the knee as the leg
//! hung, then swung with the thigh.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;

use super::PRONE_PITCH;

/// The hips above the soles of a standing body, in meters (the stalker's
/// 0.90, Arthur's 0.97 at their 1.84 scale): what the body turns about.
pub(super) const HIP_HEIGHT: f32 = 0.9;
/// The hips above the ground of a body lying flat, front or back.
pub(super) const LIE_HIPS: f32 = 0.25;
const GRAVITY: f32 = 9.81;

/// Seconds the Zone has run outside the pause menu: the death motions'
/// clock. Game time runs on under the pause menu (the world clock and the
/// anomalies' cycles read it), but a dying body holds still there.
#[derive(Resource, Clone, Copy, Debug, Default)]
pub struct DeathClock(pub f32);

/// A body dying in the Zone. Added when `Died` is written for it (or by a
/// scripted death), and taken off by a respawn or its despawn.
#[derive(Component, Clone, Copy, Debug)]
pub struct Dying {
    pub motion: DeathMotion,
    /// When it began, on the [`DeathClock`].
    pub t0: f32,
    /// Where the body stood, for the remains it leaves.
    pub at: Vec3,
    /// The heading the motion throws or draws the body along, about +Y as
    /// the body's own: its facing, or away from a bolt.
    pub yaw: f32,
}

impl Dying {
    /// Seconds into the motion.
    pub(crate) fn age(&self, now: f32) -> f32 {
        (now - self.t0).max(0.0)
    }
}

/// The death motion, one per way the Zone kills; `Died`'s cause picks it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeathMotion {
    /// Mosquito bald: pressed flat in two frames.
    Bald,
    /// Meat grinder: lifted and wrung, then dropped.
    Grinder,
    /// Merry ghost: thrown high, tumbling, and dropped face down.
    Ghost,
    /// Lightning: thrown back onto its back.
    Lightning,
    /// Heat patch: staggers, drops to its knees, then face down.
    Heat,
    /// Crawling shimmer: drawn out along the drift (it fades elsewhere).
    Shimmer,
    /// Witch's jelly: sinks, legs wobbling, arms reaching up.
    Jelly,
    /// Heart failure, the cobweb's or none: knees buckle, face down.
    Slump,
}

impl DeathMotion {
    #[cfg(test)]
    pub const ALL: [Self; 8] = [
        Self::Bald,
        Self::Grinder,
        Self::Ghost,
        Self::Lightning,
        Self::Heat,
        Self::Shimmer,
        Self::Jelly,
        Self::Slump,
    ];

    /// Seconds until the body holds still in its last pose.
    pub fn length(self) -> f32 {
        match self {
            Self::Bald => 0.05,
            Self::Grinder => 2.4,
            Self::Ghost => 2.0,
            Self::Lightning => 0.6,
            Self::Heat => 2.4,
            Self::Shimmer => 1.5,
            Self::Jelly => 2.5,
            Self::Slump => 1.2,
        }
    }

    /// Seconds into the motion when the death splash starts to drain: it
    /// has shown what killed the body by then (a bald's press is over at
    /// once, but the eye needs a moment to catch it).
    pub fn beat(self) -> f32 {
        match self {
            Self::Bald => 0.15,
            Self::Grinder => 2.4,
            Self::Ghost => 1.8,
            Self::Lightning => 0.6,
            Self::Heat => 1.6,
            Self::Shimmer => 1.0,
            Self::Jelly => 2.0,
            Self::Slump => 0.5,
        }
    }

    /// The pose it holds at the end, where the remains go.
    pub fn final_pose(self) -> DyingPose {
        pose(self, self.length())
    }

    /// It takes a standing body down to the ground; a body already lying
    /// skips its fall and only moves its limbs.
    pub(super) fn topples(self) -> bool {
        matches!(
            self,
            Self::Ghost | Self::Lightning | Self::Heat | Self::Slump
        )
    }
}

/// The posable bones every human rig has; `death_rig::Rig` names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoneRole {
    Hips,
    Spine,
    Chest,
    Head,
    UpperArmL,
    ForearmL,
    UpperArmR,
    ForearmR,
    ThighL,
    ShinL,
    FootL,
    ThighR,
    ShinR,
    FootR,
}

impl BoneRole {
    pub const COUNT: usize = 14;
    pub const ALL: [Self; Self::COUNT] = [
        Self::Hips,
        Self::Spine,
        Self::Chest,
        Self::Head,
        Self::UpperArmL,
        Self::ForearmL,
        Self::UpperArmR,
        Self::ForearmR,
        Self::ThighL,
        Self::ShinL,
        Self::FootL,
        Self::ThighR,
        Self::ShinR,
        Self::FootR,
    ];

    /// The same bone on the body's right side, or left.
    fn mirror(self) -> Self {
        match self {
            Self::UpperArmL => Self::UpperArmR,
            Self::ForearmL => Self::ForearmR,
            Self::ThighL => Self::ThighR,
            Self::ShinL => Self::ShinR,
            Self::FootL => Self::FootR,
            Self::UpperArmR => Self::UpperArmL,
            Self::ForearmR => Self::ForearmL,
            Self::ThighR => Self::ThighL,
            Self::ShinR => Self::ShinL,
            Self::FootR => Self::FootL,
            middle => middle,
        }
    }
}

/// A dying body's pose at one moment, relative to how it stood at death.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DyingPose {
    /// How far the model's origin (its soles) moves, in meters, with +Z
    /// along `Dying::yaw`.
    pub offset: Vec3,
    /// The whole body's turn about its origin.
    pub turn: Quat,
    /// The model's scale, times its own.
    pub scale: Vec3,
    bones: [Quat; BoneRole::COUNT],
}

impl DyingPose {
    const STILL: Self = Self {
        offset: Vec3::ZERO,
        turn: Quat::IDENTITY,
        scale: Vec3::ONE,
        bones: [Quat::IDENTITY; BoneRole::COUNT],
    };

    /// A role's turn, in the model's axes.
    pub fn bone(&self, role: BoneRole) -> Quat {
        self.bones[role as usize]
    }

    /// Where the hips are, relative to the soles' place at death: where
    /// the remains lie. The scale squashes about the soles, so a flattened
    /// body's hips lie low.
    pub fn hips(&self) -> Vec3 {
        self.offset + self.turn * (self.scale * Vec3::Y * HIP_HEIGHT)
    }

    /// The body turned by `turn` about its hips, which move to `hips`.
    fn about_hips(mut self, hips: Vec3, turn: Quat) -> Self {
        self.turn = turn;
        self.offset = hips - turn * Vec3::Y * HIP_HEIGHT;
        self
    }

    fn with(mut self, role: BoneRole, turn: Quat) -> Self {
        self.bones[role as usize] = turn;
        self
    }

    /// A left-side role's turn, and its mirror image on the right.
    fn both(self, left: BoneRole, turn: Quat) -> Self {
        let mirrored = Quat::from_xyzw(turn.x, -turn.y, -turn.z, turn.w);
        self.with(left, turn).with(left.mirror(), mirrored)
    }
}

/// The pose `t` seconds into `motion`: the living pose at 0, held still from
/// `motion.length()` on.
pub fn pose(motion: DeathMotion, t: f32) -> DyingPose {
    let t = t.clamp(0.0, motion.length());
    match motion {
        DeathMotion::Bald => bald(t),
        DeathMotion::Grinder => grinder(t),
        DeathMotion::Ghost => ghost(t),
        DeathMotion::Lightning => lightning(t),
        DeathMotion::Heat => heat(t),
        DeathMotion::Shimmer => shimmer(t),
        DeathMotion::Jelly => jelly(t),
        DeathMotion::Slump => slump(t),
    }
}

/// 0 before `from`, 1 after `to`, linear between.
fn ramp(t: f32, from: f32, to: f32) -> f32 {
    ((t - from) / (to - from)).clamp(0.0, 1.0)
}

/// 0 before `from`, 1 after `to`, easing in and out between.
fn ease(t: f32, from: f32, to: f32) -> f32 {
    let u = ramp(t, from, to);
    u * u * (3.0 - 2.0 * u)
}

/// Bending forward (a hanging limb swings back), about the model's +X.
fn pitch(angle: f32) -> Quat {
    Quat::from_rotation_x(angle)
}

/// Turning about the spine, toward the left for positive angles.
fn twist(angle: f32) -> Quat {
    Quat::from_rotation_y(angle)
}

/// Tipping toward the body's right; a hanging left limb swings out.
fn roll(angle: f32) -> Quat {
    Quat::from_rotation_z(angle)
}

/// The hips standing, where every motion starts.
const STANDING: Vec3 = Vec3::new(0.0, HIP_HEIGHT, 0.0);

/// Pressed flat in two frames, limbs thrown out.
fn bald(t: f32) -> DyingPose {
    let s = ramp(t, 0.0, DeathMotion::Bald.length());
    DyingPose {
        scale: Vec3::new(1.0 + 0.5 * s, 1.0 - 0.96 * s, 1.0 + 0.5 * s),
        ..DyingPose::STILL
    }
    .both(BoneRole::UpperArmL, roll(1.2 * s))
    .both(BoneRole::ThighL, roll(0.4 * s))
}

/// Lifted 1.5 m in 0.8 s and wrung, the chest turning 540 degrees against
/// the hips by 2 s with the arms wrapped about it, then dropped.
fn grinder(t: f32) -> DyingPose {
    let fall = ramp(t, 2.0, 2.4);
    let lift = 1.5 * ease(t, 0.0, 0.8) - 1.5 * fall * fall;
    let wrung = 3.0 * PI * ease(t, 0.1, 2.0);
    let wrap = ease(t, 0.2, 1.2);
    DyingPose::STILL
        .about_hips(STANDING + Vec3::Y * lift, Quat::IDENTITY)
        .with(BoneRole::Hips, twist(-0.5 * wrung))
        .with(BoneRole::Spine, twist(0.4 * wrung))
        .with(BoneRole::Chest, twist(0.6 * wrung))
        .with(BoneRole::Head, pitch(0.5 * wrap))
        .both(BoneRole::UpperArmL, twist(-0.8 * wrap) * pitch(-1.2 * wrap))
        .both(BoneRole::ForearmL, pitch(-1.3 * wrap))
        .both(BoneRole::ThighL, roll(0.3 * wrap))
        .both(BoneRole::ShinL, pitch(0.6 * wrap))
        .both(BoneRole::FootL, pitch(0.5 * wrap))
}

/// The ghost's throw: up 5 m in 0.7 s, then a ballistic fall.
const GHOST_PEAK: f32 = 5.0;
const GHOST_RISE: f32 = 0.7;

/// When the thrown body lands, its hips falling from the peak to the ground.
fn ghost_landing() -> f32 {
    GHOST_RISE + (2.0 * (GHOST_PEAK + HIP_HEIGHT - LIE_HIPS) / GRAVITY).sqrt()
}

/// Thrown 5 m up and 1.5 m on, tumbling two and a quarter turns, and
/// dropped face down with the limbs splayed.
fn ghost(t: f32) -> DyingPose {
    let landing = ghost_landing();
    let up = if t < GHOST_RISE {
        let u = 1.0 - t / GHOST_RISE;
        GHOST_PEAK * (1.0 - u * u)
    } else {
        let fall = t.min(landing) - GHOST_RISE;
        GHOST_PEAK - 0.5 * GRAVITY * fall * fall
    };
    let on = 1.5 * ramp(t, 0.0, landing);
    let tumble = (2.0 * TAU + PRONE_PITCH) * ease(t, 0.0, landing);
    let flail = ease(t, 0.0, 0.3);
    let splay = ease(t, landing, landing + 0.2);
    DyingPose::STILL
        .about_hips(STANDING + Vec3::new(0.0, up, on), pitch(tumble))
        .both(BoneRole::UpperArmL, roll(1.3 * flail + 0.2 * splay))
        .both(BoneRole::ForearmL, pitch(-0.6 * flail * (1.0 - splay)))
        .both(BoneRole::ThighL, roll(0.35 * splay))
        .both(BoneRole::ShinL, pitch(0.5 * flail * (1.0 - splay)))
}

/// Thrown 2 m back in an arc, landing on its back by 0.5 s, arms flung out
/// and the head knocked back.
fn lightning(t: f32) -> DyingPose {
    let u = ramp(t, 0.0, 0.5);
    let back = 2.0 * (1.0 - (1.0 - u) * (1.0 - u));
    let height = HIP_HEIGHT + (LIE_HIPS - HIP_HEIGHT) * u + 0.7 * (PI * u).sin();
    let flung = ease(t, 0.0, 0.3);
    DyingPose::STILL
        .about_hips(
            Vec3::new(0.0, height, -back),
            pitch(-PRONE_PITCH * ease(t, 0.0, 0.5)),
        )
        .with(BoneRole::Head, pitch(-0.5 * flung))
        .both(BoneRole::UpperArmL, roll(1.6 * flung))
        .both(BoneRole::ForearmL, pitch(-0.4 * flung))
        .both(BoneRole::ThighL, roll(0.25 * flung))
}

/// Staggers for a step (where the clip would slow), drops to its knees by
/// 1.4 s, and falls face down by 2.2 s.
fn heat(t: f32) -> DyingPose {
    let step = (TAU * t / 0.9).sin() * if t < 0.9 { 1.0 } else { 0.0 };
    let knees = ease(t, 0.9, 1.4);
    let down = ease(t, 1.4, 2.2);
    let kneeling = HIP_HEIGHT - 0.45 * knees;
    let hips = Vec3::new(
        0.0,
        kneeling + (LIE_HIPS - kneeling) * down,
        0.1 * knees + 0.4 * down,
    );
    DyingPose::STILL
        .about_hips(hips, pitch(PRONE_PITCH * down) * roll(0.18 * step))
        .with(
            BoneRole::Spine,
            pitch(0.3 * ease(t, 0.0, 0.9) * (1.0 - down)),
        )
        .with(BoneRole::ThighL, pitch(-0.3 * step))
        .with(BoneRole::ThighR, pitch(0.3 * step))
        .both(BoneRole::ShinL, pitch(1.45 * knees - 1.15 * down))
        .both(BoneRole::FootL, pitch(0.6 * knees))
        .both(
            BoneRole::UpperArmL,
            pitch(-0.5 * ease(t, 0.0, 0.9)) * roll(0.4 * down),
        )
}

/// Drawn out three times along the drift and thinned, drifting on.
fn shimmer(t: f32) -> DyingPose {
    let drawn = ease(t, 0.0, DeathMotion::Shimmer.length());
    DyingPose {
        offset: Vec3::Z * 0.6 * drawn,
        scale: Vec3::new(1.0 - 0.4 * drawn, 1.0 - 0.1 * drawn, 1.0 + 2.0 * drawn),
        ..DyingPose::STILL
    }
}

/// Sinks 1.2 m over 2.5 s, the legs wobbling soft, the arms reaching up.
fn jelly(t: f32) -> DyingPose {
    let sink = ease(t, 0.0, DeathMotion::Jelly.length());
    let soft = ramp(t, 0.0, 0.4) * (1.0 - ramp(t, 1.8, 2.5));
    let wobble = 0.3 * soft * (9.0 * t).sin();
    let reach = ease(t, 0.0, 1.2);
    DyingPose::STILL
        .about_hips(STANDING - Vec3::Y * 1.2 * sink, Quat::IDENTITY)
        .with(BoneRole::Spine, pitch(0.35 * ease(t, 0.3, 2.5)))
        .with(BoneRole::Head, pitch(-0.4 * reach))
        .with(BoneRole::ShinL, pitch(wobble))
        .with(BoneRole::ShinR, pitch(-wobble))
        .both(BoneRole::ThighL, roll(0.15 * soft * (7.0 * t).sin()))
        .both(BoneRole::UpperArmL, pitch(-1.6 * reach))
}

/// The knees buckle by 0.5 s, then the body folds forward, face down, where
/// it stood.
fn slump(t: f32) -> DyingPose {
    let buckle = ease(t, 0.0, 0.5);
    let fold = ease(t, 0.4, 1.2);
    let sunk = HIP_HEIGHT - 0.35 * buckle;
    let hips = Vec3::new(0.0, sunk + (LIE_HIPS - sunk) * fold, 0.3 * fold);
    DyingPose::STILL
        .about_hips(
            hips,
            pitch(PRONE_PITCH * fold) * roll(0.3 * (PI * fold).sin()),
        )
        .with(BoneRole::Spine, pitch(0.4 * buckle * (1.0 - fold)))
        .with(BoneRole::Head, pitch(0.5 * buckle))
        .both(BoneRole::ThighL, pitch(-0.6 * buckle * (1.0 - fold)))
        .both(BoneRole::ShinL, pitch(1.0 * buckle - 0.7 * fold))
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    /// The same turn: `angle_between` reads ~3e-4 rad for equal f32 turns.
    fn same(a: Quat, b: Quat) -> bool {
        a.dot(b).abs() > 1.0 - 1e-6
    }

    const STEP: f32 = 1.0 / 240.0;

    fn close(a: f32, b: f32, tolerance: f32) -> bool {
        (a - b).abs() <= tolerance
    }

    /// Lying flat: the body's front (model +Z) points down when face down,
    /// up when on its back, and the hips rest on the ground.
    fn lies(pose: &DyingPose, face_down: bool) -> bool {
        let front = pose.turn * Vec3::Z;
        let facing = if face_down { -front.y } else { front.y };
        facing > 0.95 && close(pose.hips().y, LIE_HIPS, 0.02)
    }

    #[test]
    fn every_motion_starts_from_the_living_pose() {
        for motion in DeathMotion::ALL {
            let start = pose(motion, 0.0);
            assert_eq!(start.offset, Vec3::ZERO, "{motion:?}");
            assert!(same(start.turn, Quat::IDENTITY), "{motion:?}");
            assert_eq!(start.scale, Vec3::ONE, "{motion:?}");
            for role in BoneRole::ALL {
                let turn = start.bone(role);
                assert!(same(turn, Quat::IDENTITY), "{motion:?} {role:?}");
            }
        }
    }

    #[test]
    fn every_motion_holds_its_last_pose() {
        for motion in DeathMotion::ALL {
            let end = pose(motion, motion.length());
            let later = pose(motion, motion.length() + 3.0);
            assert!(end.offset.distance(later.offset) < 1e-4, "{motion:?}");
            assert!(same(end.turn, later.turn), "{motion:?}");
            assert!(end.scale.distance(later.scale) < 1e-4, "{motion:?}");
            for role in BoneRole::ALL {
                assert!(same(end.bone(role), later.bone(role)));
            }
            assert_eq!(motion.final_pose().offset, end.offset);
        }
    }

    #[test]
    fn motions_are_brief() {
        for motion in DeathMotion::ALL {
            assert!((0.0..=3.0).contains(&motion.length()), "{motion:?}");
        }
    }

    /// When the death splash starts to drain: the moment the motion has
    /// shown what killed the body.
    #[test]
    fn each_death_has_its_beat() {
        let beats = DeathMotion::ALL.map(DeathMotion::beat);
        assert_eq!(beats, [0.15, 2.4, 1.8, 0.6, 1.6, 1.0, 2.0, 0.5]);
    }

    /// No jumps: the hips never move faster than a falling body, nor the body
    /// spin faster than the ghost's tumble.
    #[test]
    fn the_root_moves_continuously() {
        for motion in DeathMotion::ALL {
            let mut t = 0.0;
            let mut last = pose(motion, 0.0);
            while t < motion.length() + 0.1 {
                t += STEP;
                let next = pose(motion, t);
                let moved = next.hips().distance(last.hips());
                assert!(moved <= 30.0 * STEP, "{motion:?} jumps {moved} m at {t}");
                let turned = next.turn.angle_between(last.turn);
                assert!(
                    turned <= 30.0 * STEP,
                    "{motion:?} snaps {turned} rad at {t}"
                );
                last = next;
            }
        }
    }

    #[test]
    fn the_bald_presses_the_body_flat() {
        let half = pose(DeathMotion::Bald, DeathMotion::Bald.length() / 2.0);
        assert!(half.scale.y < 1.0 && half.scale.y > 0.04);
        let end = DeathMotion::Bald.final_pose();
        assert!(close(end.scale.y, 0.04, 1e-4));
        assert!(close(end.scale.x, 1.5, 1e-4) && close(end.scale.z, 1.5, 1e-4));
        assert_eq!(end.offset, Vec3::ZERO);
    }

    #[test]
    fn the_grinder_lifts_and_wrings_the_body() {
        assert!(close(pose(DeathMotion::Grinder, 0.8).offset.y, 1.5, 1e-3));
        // The chest turns 540 degrees against the hips by 2 s, about the spine:
        // summed frame by frame, since a quaternion forgets whole turns. Each
        // role's turn is carried by its parents', so the chest's against the
        // hips is the spine's and its own.
        let wrung = |t| {
            let p = pose(DeathMotion::Grinder, t);
            p.bone(BoneRole::Spine) * p.bone(BoneRole::Chest)
        };
        let hips = pose(DeathMotion::Grinder, 2.0).bone(BoneRole::Hips);
        assert!(
            hips.angle_between(Quat::IDENTITY) > 0.5,
            "the hips counter-turn"
        );
        let (axis, _) = wrung(1.0).to_axis_angle();
        assert!(axis.y.abs() > 0.99);
        let mut twist = 0.0;
        let mut t = 0.0;
        while t < 2.0 - STEP / 2.0 {
            twist += wrung(t).angle_between(wrung(t + STEP));
            t += STEP;
        }
        assert!(close(twist, 3.0 * PI, 0.01), "{twist}");
        assert!(same(wrung(2.0), wrung(3.0)));
        // The candle stands where the body was lifted from.
        assert!(close(DeathMotion::Grinder.final_pose().offset.y, 0.0, 1e-4));
    }

    #[test]
    fn the_ghost_throws_the_body_high_and_drops_it_prone() {
        let peak = (0..=200)
            .map(|i| pose(DeathMotion::Ghost, i as f32 * 0.01).hips().y)
            .fold(f32::MIN, f32::max);
        assert!((4.0..=6.0).contains(&(peak - HIP_HEIGHT)), "{peak}");
        assert!(lies(&DeathMotion::Ghost.final_pose(), true));
    }

    #[test]
    fn lightning_throws_the_body_back_onto_its_back() {
        let end = DeathMotion::Lightning.final_pose();
        assert!(lies(&end, false));
        assert!(close(end.hips().z, -2.0, 0.3), "{}", end.hips().z);
        assert!(pose(DeathMotion::Lightning, 0.25).hips().y > HIP_HEIGHT);
    }

    #[test]
    fn heat_drops_the_body_to_its_knees_then_prone() {
        let kneeling = pose(DeathMotion::Heat, 1.3);
        assert!(kneeling.hips().y < HIP_HEIGHT - 0.3);
        assert!(kneeling.bone(BoneRole::ShinL).angle_between(Quat::IDENTITY) > 1.0);
        assert!(lies(&DeathMotion::Heat.final_pose(), true));
    }

    #[test]
    fn the_shimmer_draws_the_body_out() {
        let half = pose(DeathMotion::Shimmer, DeathMotion::Shimmer.length() / 2.0);
        assert!(half.scale.z > 1.0 && half.scale.z < 3.0);
        assert!(close(DeathMotion::Shimmer.final_pose().scale.z, 3.0, 1e-4));
    }

    #[test]
    fn the_jelly_swallows_the_body_with_a_wobble_in_the_legs() {
        let sinking = pose(DeathMotion::Jelly, 1.0);
        assert!(sinking.offset.y < 0.0 && sinking.offset.y > -1.2);
        assert!(sinking.bone(BoneRole::ShinL).angle_between(Quat::IDENTITY) > 0.01);
        assert!(close(DeathMotion::Jelly.final_pose().offset.y, -1.2, 1e-4));
    }

    #[test]
    fn the_slump_folds_the_body_where_it_stood() {
        let end = DeathMotion::Slump.final_pose();
        assert!(lies(&end, true));
        assert!(end.hips().xz().length() < 1.0);
    }

    #[test]
    fn a_motion_leaves_the_roles_it_does_not_move_alone() {
        // The shimmer moves the whole body, not its limbs.
        let end = DeathMotion::Shimmer.final_pose();
        for role in BoneRole::ALL {
            assert_eq!(end.bone(role), Quat::IDENTITY, "{role:?}");
        }
    }

    #[test]
    // Where the remains go: a bald squashes the body flat, so its hips lie
    // on the ground, not where a standing body's would be.
    fn the_hips_follow_the_body_s_squash() {
        let flat = DeathMotion::Bald.final_pose();
        assert!(
            close(flat.hips().y, 0.04 * HIP_HEIGHT, 1e-4),
            "{}",
            flat.hips().y
        );
        let drawn = DeathMotion::Shimmer.final_pose();
        assert!(drawn.hips().y < HIP_HEIGHT, "{}", drawn.hips().y);
    }
}
