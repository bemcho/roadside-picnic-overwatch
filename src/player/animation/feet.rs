//! Bounded two-bone corrections for the player's planted feet.

use bevy::prelude::*;

use super::{
    BLEND, Dying, ExclusiveAvatarPose, Gait, Pose, StalkerAnimations, StalkerAnimator,
    StalkerModel, visual_pose,
};
use crate::player::{Driving, Locomotion, STALKER};
use crate::states::InGamePhase;
use crate::world::{Collider, PILLARS, Slung, Terrain, Unclimbable, Weight};

const CONTACT_RADIUS: f32 = 0.04;
const MAX_CORRECTION: f32 = 0.18;
const MAX_HOLD: f32 = 0.45;
const MAX_FOOT_TURN: f32 = 0.6;
const PLANT_RATE: f32 = 12.0;
const WALK_WIDTH_REDUCTION: f32 = 0.25;

#[derive(Clone)]
struct Plant {
    /// Contact point and foot orientation, in the support's space or world space.
    point: Vec3,
    rotation: Quat,
    support: Option<Entity>,
    weight: f32,
}

#[derive(Clone)]
struct Leg {
    thigh: Entity,
    shin: Entity,
    foot: Entity,
    /// Bind-pose ankle height over the sole, in world meters.
    sole: f32,
    plant: Option<Plant>,
}

#[derive(Clone, Copy)]
struct DisplayedPose {
    model: Transform,
    hips: Option<Transform>,
    legs: [[Transform; 3]; 2],
}

#[derive(Clone, Copy)]
struct IdleRelease {
    elapsed: f32,
    contact: [f32; 2],
    from_walk: bool,
}

#[derive(Component, Clone)]
pub(in crate::player) struct FootRig {
    model: Entity,
    hips: Option<Entity>,
    legs: [Leg; 2],
    last_gait: Option<Gait>,
    last_phase: f32,
    idle_release: Option<IdleRelease>,
    walk_settle: f32,
    displayed: Option<DisplayedPose>,
    death_handoff: bool,
    await_graph_pose: bool,
}

impl FootRig {
    fn new(model: Entity, hips: Option<Entity>, legs: [Leg; 2]) -> Self {
        Self {
            model,
            hips,
            legs,
            last_gait: None,
            last_phase: 0.0,
            idle_release: None,
            walk_settle: 0.0,
            displayed: None,
            death_handoff: false,
            await_graph_pose: false,
        }
    }

    fn release(&mut self) {
        for leg in &mut self.legs {
            leg.plant = None;
        }
    }

    fn reset_contacts(&mut self) {
        self.release();
        self.last_gait = None;
        self.idle_release = None;
        self.walk_settle = 0.0;
    }
}

/// Finds both legs at scene readiness, before any clip has posed the bind rig.
pub(in crate::player) fn bind_feet(
    model: Entity,
    children: &Query<&Children>,
    names: &Query<&Name>,
    transforms: &TransformHelper,
) -> Option<FootRig> {
    let mut parts = [[None; 3]; 2];
    let mut hips = None;
    for entity in children.iter_descendants(model) {
        let Ok(name) = names.get(entity) else {
            continue;
        };
        if name.as_str() == "hips" {
            hips = Some(entity);
            continue;
        }
        let Some((part, side)) = name.as_str().split_once('.') else {
            continue;
        };
        let side = match side {
            "L" => 0,
            "R" => 1,
            _ => continue,
        };
        let part = match part {
            "thigh" => 0,
            "shin" => 1,
            "foot" => 2,
            _ => continue,
        };
        parts[side][part] = Some(entity);
    }
    let model_pose = transforms.compute_global_transform(model).ok()?;
    let (scale, _, _) = model_pose.to_scale_rotation_translation();
    let model_from_world = model_pose.affine().inverse();
    let leg = |parts: [Option<Entity>; 3]| {
        let [Some(thigh), Some(shin), Some(foot)] = parts else {
            return None;
        };
        let ankle = transforms
            .compute_global_transform(foot)
            .ok()?
            .translation();
        let sole = model_from_world.transform_point3(ankle).y * scale.y.abs();
        if !sole.is_finite() || !(0.0..0.5).contains(&sole) {
            return None;
        }
        Some(Leg {
            thigh,
            shin,
            foot,
            sole,
            plant: None,
        })
    };
    Some(FootRig::new(model, hips, [leg(parts[0])?, leg(parts[1])?]))
}

pub(super) fn plant_enabled(gait: Gait, grounded: bool, exclusive: bool, pitch: f32) -> bool {
    grounded
        && !exclusive
        && pitch.abs() < 0.03
        && matches!(
            gait,
            Gait::Idle | Gait::Walk | Gait::Run | Gait::CrouchIdle | Gait::CrouchWalk
        )
}

/// The two world-space joint turns needed to approach a bounded ankle target.
pub(super) fn solve_leg(
    hip: Vec3,
    knee: Vec3,
    ankle: Vec3,
    target: Vec3,
    forward: Vec3,
) -> Option<(Quat, Quat)> {
    let target = ankle + (target - ankle).clamp_length_max(MAX_CORRECTION);
    solve_two_link(hip, knee, ankle, target, forward)
}

/// Rotate two bones toward a reachable point, keeping both segment lengths.
pub(super) fn solve_two_link(
    hip: Vec3,
    knee: Vec3,
    ankle: Vec3,
    target: Vec3,
    forward: Vec3,
) -> Option<(Quat, Quat)> {
    let upper = knee - hip;
    let lower = ankle - knee;
    let (a, b) = (upper.length(), lower.length());
    if !a.is_finite() || !b.is_finite() || a < 1e-4 || b < 1e-4 || !target.is_finite() {
        return None;
    }
    let toward = target - hip;
    let old_axis = (ankle - hip).try_normalize().unwrap_or(Vec3::NEG_Y);
    let direction = toward.try_normalize().unwrap_or(old_axis);
    let minimum = (a - b).abs() + 1e-4;
    let maximum = a + b - 1e-4;
    if minimum >= maximum {
        return None;
    }
    let distance = toward.length().clamp(minimum, maximum);
    let target = hip + direction * distance;

    let mut bend = upper - old_axis * upper.dot(old_axis);
    bend -= direction * bend.dot(direction);
    if bend.length_squared() < 1e-8 {
        bend = forward - direction * forward.dot(direction);
    }
    if bend.length_squared() < 1e-8 {
        let axis = if direction.y.abs() > 0.9 {
            Vec3::Z
        } else {
            Vec3::Y
        };
        bend = axis - direction * axis.dot(direction);
    }
    if bend.dot(forward) < 0.0 {
        bend = -bend;
    }
    let bend = bend.normalize();
    let along = (a * a + distance * distance - b * b) / (2.0 * distance);
    let height = (a * a - along * along).max(0.0).sqrt();
    let posed_knee = hip + direction * along + bend * height;
    let thigh = Quat::from_rotation_arc(upper / a, (posed_knee - hip).normalize());
    let shin = Quat::from_rotation_arc(
        (thigh * lower).normalize(),
        (target - posed_knee).normalize(),
    );
    Some((thigh, shin))
}

#[derive(Clone, Copy)]
pub(super) struct Support {
    pub(super) height: f32,
    collider: Option<(Entity, GlobalTransform)>,
}

/// Uses the same posed pillar tops as movement, above the rendered terrain.
pub(super) fn support_at<'a>(
    terrain: &Terrain,
    at: Vec2,
    feet_y: f32,
    colliders: impl IntoIterator<Item = (Entity, &'a Collider, &'a GlobalTransform)>,
) -> Support {
    let mut best = Support {
        height: terrain.mesh_height_at(at),
        collider: None,
    };
    for (entity, collider, pose) in colliders {
        if let Some(top) = PILLARS.support_height(at, feet_y, CONTACT_RADIUS, collider.posed(pose))
            && top > best.height
        {
            best = Support {
                height: top,
                collider: Some((entity, *pose)),
            };
        }
    }
    best
}

pub(in crate::player) type FootSolids<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Collider,
        &'static GlobalTransform,
        Option<&'static Weight>,
        Has<Unclimbable>,
    ),
>;

pub(in crate::player) type FootOwners<'w, 's> = Query<
    'w,
    's,
    (
        &'static Locomotion,
        Has<Dying>,
        Has<Driving>,
        Has<Slung>,
        Has<ExclusiveAvatarPose>,
    ),
>;

fn walkable<'a>(
    colliders: &'a FootSolids,
) -> impl Iterator<Item = (Entity, &'a Collider, &'a GlobalTransform)> {
    colliders
        .iter()
        .filter(|(_, _, _, weight, fence)| !*fence && STALKER.blocked_by(*weight))
        .map(|(entity, collider, pose, _, _)| (entity, collider, pose))
}

fn smooth(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn contact_weight(gait: Gait, phase: f32, side: usize) -> f32 {
    let (start, end) = match gait {
        Gait::Idle | Gait::CrouchIdle => return 1.0,
        Gait::Walk | Gait::CrouchWalk => (0.25, 0.75),
        Gait::Run => (0.35, 0.65),
        _ => return 0.0,
    };
    let p = (phase + if side == 0 { 0.0 } else { 0.5 }).rem_euclid(1.0);
    let fade = 0.03;
    smooth(start - fade, start + fade, p) * (1.0 - smooth(end - fade, end + fade, p))
}

/// Extra lift for sticky ground, starting gently as the boot extracts.
/// It is zero through the authored stance and at both swing boundaries.
fn swing_lift(gait: Gait, phase: f32, side: usize, mud_effort: f32) -> f32 {
    let (start, end) = match gait {
        Gait::Walk | Gait::CrouchWalk => (0.25, 0.75),
        Gait::Run => (0.35, 0.65),
        _ => return 0.0,
    };
    let p = (phase + if side == 0 { 0.0 } else { 0.5 }).rem_euclid(1.0);
    let swing = ((p - end).rem_euclid(1.0)) / (1.0 - (end - start));
    if swing >= 1.0 {
        return 0.0;
    }
    let envelope = (std::f32::consts::PI * swing.powf(1.3)).sin().powi(2);
    0.07 * mud_effort.clamp(0.0, 1.0) * envelope
}

fn new_plant(foot: Vec3, rotation: Quat, support: Support) -> Plant {
    let contact = Vec3::new(foot.x, support.height, foot.z);
    if let Some((entity, pose)) = support.collider {
        let local = pose.affine().inverse().transform_point3(contact);
        if local.is_finite() {
            let (_, frame, _) = pose.to_scale_rotation_translation();
            return Plant {
                point: local,
                rotation: frame.inverse() * rotation,
                support: Some(entity),
                weight: 0.0,
            };
        }
    }
    Plant {
        point: contact,
        rotation,
        support: None,
        weight: 0.0,
    }
}

fn planted_pose(
    plant: &Plant,
    feet_y: f32,
    terrain: &Terrain,
    colliders: &FootSolids,
    transforms: &TransformHelper,
) -> Option<(Vec3, Quat)> {
    let Some(entity) = plant.support else {
        return Some((plant.point, plant.rotation));
    };
    let (_, collider, previous_pose, weight, fence) = colliders.get(entity).ok()?;
    if fence || !STALKER.blocked_by(weight) {
        return None;
    }
    let pose = transforms
        .compute_global_transform(entity)
        .unwrap_or(*previous_pose);
    let mut contact = pose.transform_point(plant.point);
    let top =
        PILLARS.support_height(contact.xz(), feet_y, CONTACT_RADIUS, collider.posed(&pose))?;
    if top < terrain.mesh_height_at(contact.xz()) {
        return None;
    }
    contact.y = top;
    let (_, frame, _) = pose.to_scale_rotation_translation();
    Some((contact, frame * plant.rotation))
}

fn displayed_pose(rig: &FootRig, transforms: &Query<&Transform>) -> Option<DisplayedPose> {
    let hips = match rig.hips {
        Some(hips) => Some(*transforms.get(hips).ok()?),
        None => None,
    };
    let leg_pose = |leg: &Leg| {
        Some([
            *transforms.get(leg.thigh).ok()?,
            *transforms.get(leg.shin).ok()?,
            *transforms.get(leg.foot).ok()?,
        ])
    };
    Some(DisplayedPose {
        model: *transforms.get(rig.model).ok()?,
        hips,
        legs: [leg_pose(&rig.legs[0])?, leg_pose(&rig.legs[1])?],
    })
}

fn restore_displayed_pose(rig: &FootRig, transforms: &mut Query<&mut Transform>) {
    let Some(pose) = rig.displayed else {
        return;
    };
    if let Ok(mut model) = transforms.get_mut(rig.model) {
        *model = pose.model;
    }
    if let (Some(hips), Some(held)) = (rig.hips, pose.hips)
        && let Ok(mut transform) = transforms.get_mut(hips)
    {
        *transform = held;
    }
    for (leg, held) in rig.legs.iter().zip(pose.legs) {
        if let Ok([mut thigh, mut shin, mut foot]) =
            transforms.get_many_mut([leg.thigh, leg.shin, leg.foot])
        {
            *thigh = held[0];
            *shin = held[1];
            *foot = held[2];
        }
    }
}

/// Records the pose actually displayed, after all transform writers.
pub(in crate::player) fn remember_stalker_pose(
    (phase, animations): (Res<State<InGamePhase>>, Res<StalkerAnimations>),
    owners: FootOwners,
    models: Query<&StalkerModel>,
    mut rigs: Query<(
        &StalkerAnimator,
        &mut FootRig,
        Option<&AnimationGraphHandle>,
    )>,
    transforms: Query<&Transform>,
) {
    if *phase.get() != InGamePhase::Running {
        return;
    }
    for (animator, mut rig, graph) in &mut rigs {
        let Ok((locomotion, dying, driving, slung, exclusive)) = owners.get(animator.player) else {
            rig.displayed = None;
            continue;
        };
        if dying {
            continue;
        }
        if driving || slung || exclusive {
            rig.displayed = None;
            continue;
        }
        if graph.is_none() || animations.invalid {
            continue;
        }
        let Ok(model) = models.get(rig.model) else {
            rig.displayed = None;
            continue;
        };
        if !plant_enabled(locomotion.gait, locomotion.grounded, false, model.pitch)
            || matches!(
                visual_pose(locomotion),
                Pose::Land | Pose::Roll(_) | Pose::Pickup
            )
        {
            rig.displayed = None;
            continue;
        }
        rig.displayed = displayed_pose(&rig, &transforms);
    }
}

/// Applies the correction after the clip, but before any death/physics owner.
pub(in crate::player) fn plant_stalker_feet(
    (time, terrain, animations, phase): (
        Res<Time>,
        Res<Terrain>,
        Res<StalkerAnimations>,
        Res<State<InGamePhase>>,
    ),
    colliders: FootSolids,
    owners: FootOwners,
    models: Query<&StalkerModel>,
    mut rigs: Query<(
        &StalkerAnimator,
        &mut FootRig,
        Option<Ref<AnimationGraphHandle>>,
    )>,
    mut transforms: ParamSet<(TransformHelper, Query<&mut Transform>)>,
) {
    for (animator, mut rig, graph) in &mut rigs {
        let Ok((locomotion, dying, driving, slung, exclusive)) = owners.get(animator.player) else {
            rig.release();
            continue;
        };
        let Ok(model) = models.get(rig.model) else {
            rig.release();
            continue;
        };
        // The body can pitch while its graph is culled, even on the death frame.
        if graph.is_none()
            && (!plant_enabled(locomotion.gait, locomotion.grounded, false, model.pitch)
                || matches!(
                    visual_pose(locomotion),
                    Pose::Land | Pose::Roll(_) | Pose::Pickup
                ))
        {
            rig.reset_contacts();
            rig.displayed = None;
        }
        if dying {
            if !rig.death_handoff {
                restore_displayed_pose(&rig, &mut transforms.p1());
                rig.death_handoff = true;
                rig.reset_contacts();
            }
            continue;
        }
        if rig.death_handoff {
            rig.death_handoff = false;
            rig.reset_contacts();
            if *phase.get() == InGamePhase::Running {
                continue;
            }
        }
        if driving || slung || exclusive {
            rig.reset_contacts();
            rig.displayed = None;
            continue;
        }
        if *phase.get() != InGamePhase::Running {
            restore_displayed_pose(&rig, &mut transforms.p1());
            continue;
        }
        if graph.is_none() || animations.invalid {
            rig.release();
            rig.await_graph_pose = true;
            continue;
        }
        if !plant_enabled(locomotion.gait, locomotion.grounded, false, model.pitch)
            || matches!(
                visual_pose(locomotion),
                Pose::Land | Pose::Roll(_) | Pose::Pickup
            )
        {
            rig.reset_contacts();
            continue;
        }
        if graph.as_ref().is_some_and(|graph| graph.is_added()) || rig.await_graph_pose {
            rig.await_graph_pose = false;
            continue;
        }
        let gait = locomotion.gait;
        let crouched = |gait| matches!(gait, Gait::CrouchIdle | Gait::CrouchWalk);
        if rig
            .last_gait
            .is_some_and(|old| crouched(old) != crouched(gait))
        {
            rig.reset_contacts();
            if !crouched(gait) {
                rig.walk_settle = BLEND.as_secs_f32();
            }
        }
        if matches!(gait, Gait::Idle | Gait::CrouchIdle)
            && let Some(previous @ (Gait::Walk | Gait::Run | Gait::CrouchWalk)) = rig.last_gait
        {
            rig.walk_settle = 0.0;
            rig.idle_release = Some(IdleRelease {
                elapsed: 0.0,
                contact: [
                    contact_weight(previous, rig.last_phase, 0),
                    contact_weight(previous, rig.last_phase, 1),
                ],
                from_walk: previous == Gait::Walk,
            });
        } else if matches!(gait, Gait::Walk | Gait::Run | Gait::CrouchWalk)
            && matches!(rig.last_gait, Some(Gait::Idle | Gait::CrouchIdle))
        {
            rig.release();
            rig.idle_release = None;
            rig.walk_settle = BLEND.as_secs_f32();
        }
        rig.last_gait = Some(gait);
        rig.last_phase = animator.phase;
        rig.walk_settle = (rig.walk_settle - time.delta_secs()).max(0.0);
        let settling = rig.walk_settle > 0.0;
        let fade = if let Some(release) = rig.idle_release.as_mut() {
            release.elapsed += time.delta_secs();
            let remaining = 1.0 - release.elapsed / BLEND.as_secs_f32();
            if remaining > 0.0 {
                Some((*release, remaining))
            } else {
                rig.release();
                rig.idle_release = None;
                None
            }
        } else {
            None
        };
        let Ok(root) = transforms.p0().compute_global_transform(animator.player) else {
            rig.release();
            continue;
        };
        let (_, root_rotation, root_position) = root.to_scale_rotation_translation();
        let forward = root_rotation * Vec3::Z;
        let lateral = Vec3::Y.cross(forward).normalize_or_zero();
        let narrowing = match (gait, fade) {
            (Gait::Walk, _) => WALK_WIDTH_REDUCTION,
            (_, Some((release, remaining))) if release.from_walk => {
                WALK_WIDTH_REDUCTION * smooth(0.0, 1.0, remaining)
            }
            _ => 0.0,
        };
        for (side, leg) in rig.legs.iter_mut().enumerate() {
            // Only establish contacts once the walk clip has blended in. The
            // width correction begins on the first frame of the stride.
            let contact = match fade {
                Some((release, remaining)) if leg.plant.is_some() => {
                    release.contact[side] * remaining
                }
                None if !settling => contact_weight(gait, animator.phase, side),
                _ => 0.0,
            };
            let lift = if !settling && fade.is_none() {
                swing_lift(gait, animator.phase, side, locomotion.mud_effort)
            } else {
                0.0
            };
            if contact <= 0.0 {
                leg.plant = None;
                if lift <= 0.0 && narrowing == 0.0 {
                    continue;
                }
            }
            let world = {
                let helper = transforms.p0();
                (
                    helper.compute_global_transform(leg.thigh),
                    helper.compute_global_transform(leg.shin),
                    helper.compute_global_transform(leg.foot),
                )
            };
            let (Ok(hip), Ok(knee), Ok(foot)) = world else {
                leg.plant = None;
                continue;
            };
            let (_, hip_rotation, hip_position) = hip.to_scale_rotation_translation();
            let (_, knee_rotation, knee_position) = knee.to_scale_rotation_translation();
            let (_, foot_rotation, foot_position) = foot.to_scale_rotation_translation();
            let lateral_offset = (foot_position - root_position).dot(lateral);
            let stride_position = foot_position - lateral * (lateral_offset * narrowing);
            let mut desired = stride_position + Vec3::Y * lift;
            let mut desired_rotation = foot_rotation;
            if contact > 0.0 {
                let plant = leg.plant.get_or_insert_with(|| {
                    let support = support_at(
                        &terrain,
                        stride_position.xz(),
                        root_position.y,
                        walkable(&colliders),
                    );
                    new_plant(stride_position, foot_rotation, support)
                });
                let planted = {
                    let helper = transforms.p0();
                    planted_pose(plant, root_position.y, &terrain, &colliders, &helper)
                }
                .map(|(point, rotation)| (point + Vec3::Y * leg.sole, rotation))
                .filter(|(target, _)| {
                    target.distance_squared(foot_position) <= MAX_HOLD * MAX_HOLD
                });
                if let Some((target, rotation)) = planted {
                    if fade.is_none() {
                        plant.weight = (plant.weight + PLANT_RATE * time.delta_secs()).min(1.0);
                    }
                    let weight = contact * plant.weight;
                    let angle = foot_rotation.angle_between(rotation);
                    let foot_weight = if angle > MAX_FOOT_TURN {
                        weight * MAX_FOOT_TURN / angle
                    } else {
                        weight
                    };
                    desired = stride_position.lerp(target, weight);
                    desired_rotation = foot_rotation.slerp(rotation, foot_weight);
                } else {
                    leg.plant = None;
                    if narrowing == 0.0 {
                        continue;
                    }
                }
            }
            let Some((thigh_turn, shin_turn)) =
                solve_leg(hip_position, knee_position, foot_position, desired, forward)
            else {
                continue;
            };

            let mut poses = transforms.p1();
            let Ok([mut thigh, mut shin, mut ankle]) =
                poses.get_many_mut([leg.thigh, leg.shin, leg.foot])
            else {
                continue;
            };
            let thigh_parent = hip_rotation * thigh.rotation.inverse();
            let shin_parent = thigh_turn * knee_rotation * shin.rotation.inverse();
            let ankle_parent = shin_turn * thigh_turn * foot_rotation * ankle.rotation.inverse();
            thigh.rotation =
                (thigh_parent.inverse() * thigh_turn * thigh_parent * thigh.rotation).normalize();
            shin.rotation =
                (shin_parent.inverse() * shin_turn * shin_parent * shin.rotation).normalize();
            ankle.rotation = (ankle_parent.inverse() * desired_rotation).normalize();
        }
    }
}

#[cfg(test)]
#[path = "feet_regression.rs"]
mod regression;

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::system::SystemState;
    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::player::DeathMotion;
    use crate::world::Pillar;

    #[test]
    fn avatar_actions_crouch_uses_planted_stride_contacts_only_while_supported() {
        assert!(plant_enabled(Gait::CrouchIdle, true, false, 0.0));
        assert!(plant_enabled(Gait::CrouchWalk, true, false, 0.0));
        assert!(!plant_enabled(Gait::CrouchWalk, false, false, 0.0));
        assert_eq!(contact_weight(Gait::CrouchIdle, 0.0, 0), 1.0);
        assert_eq!(contact_weight(Gait::CrouchWalk, 0.0, 0), 0.0);
        assert_eq!(contact_weight(Gait::CrouchWalk, 0.0, 1), 1.0);
        assert_eq!(contact_weight(Gait::CrouchWalk, 0.5, 0), 1.0);
        assert_eq!(swing_lift(Gait::CrouchWalk, 0.5, 0, 1.0), 0.0);
    }

    #[test]
    fn avatar_effort_mud_swing_lift_spares_stance_and_stays_bounded() {
        // Left walk stance is .25..75; the right is half a cycle later.
        assert_eq!(swing_lift(Gait::Walk, 0.5, 0, 1.0), 0.0);
        assert_eq!(swing_lift(Gait::Walk, 0.0, 1, 1.0), 0.0);
        assert_eq!(swing_lift(Gait::Walk, 0.75, 0, 1.0), 0.0);
        assert!(swing_lift(Gait::Walk, 0.0, 0, 1.0) > 0.05);
        assert_eq!(swing_lift(Gait::Walk, 0.0, 0, 0.0), 0.0);
        for gait in [Gait::Walk, Gait::Run] {
            for tick in 0..1000 {
                let phase = tick as f32 / 1000.0;
                let lift = swing_lift(gait, phase, 0, 1.0);
                assert!((0.0..=0.07001).contains(&lift));
                if contact_weight(gait, phase, 0) >= 1.0 {
                    assert_eq!(lift, 0.0);
                }
            }
        }
        for gait in [Gait::Idle, Gait::Jump, Gait::Prone, Gait::Climb] {
            assert_eq!(swing_lift(gait, 0.0, 0, 1.0), 0.0);
        }
    }

    const PLATFORM: [Pillar; 1] = [Pillar {
        x: 0.0,
        z: 0.0,
        radius: 1.0,
        bottom: 0.0,
        top: 1.0,
    }];

    fn posed_ankle(hip: Vec3, knee: Vec3, ankle: Vec3, turns: (Quat, Quat)) -> Vec3 {
        let (thigh, shin) = turns;
        let posed_knee = hip + thigh * (knee - hip);
        posed_knee + shin * (thigh * (ankle - knee))
    }

    #[test]
    fn avatar_clips_foot_ik_limits() {
        let hip = Vec3::new(0.0, 0.9, 0.0);
        let knee = Vec3::new(0.0, 0.52, 0.15);
        let ankle = Vec3::new(0.0, 0.15, 0.0);
        let support = Vec3::new(0.0, 0.18, 0.04);
        let turns = solve_leg(hip, knee, ankle, support, Vec3::Z).expect("a reachable foot");
        let solved = posed_ankle(hip, knee, ankle, turns);
        assert!(solved.distance(support) < 1e-4, "{solved:?} != {support:?}");

        let far_below = Vec3::new(0.0, -4.0, 0.0);
        let turns = solve_leg(hip, knee, ankle, far_below, Vec3::Z).expect("clamped foot");
        let solved = posed_ankle(hip, knee, ankle, turns);
        let reach = hip.distance(knee) + knee.distance(ankle);
        assert!(solved.y < ankle.y, "the foot should approach the support");
        assert!(
            hip.distance(solved) < reach,
            "the knee must not hyperextend"
        );
        assert!(
            ankle.distance(solved) <= 0.2,
            "correction must stay bounded"
        );
        assert!(solve_leg(hip, hip, ankle, support, Vec3::Z).is_none());

        assert!(plant_enabled(Gait::Walk, true, false, 0.0));
        for gait in [Gait::Prone, Gait::Crawl, Gait::Jump, Gait::Climb] {
            assert!(!plant_enabled(gait, true, false, 0.0), "{gait:?}");
        }
        assert!(!plant_enabled(Gait::Run, false, false, 0.0), "airborne");
        assert!(
            !plant_enabled(Gait::Walk, true, true, 0.0),
            "exclusive owner"
        );
        assert!(
            !plant_enabled(Gait::Idle, true, false, 0.4),
            "body still prone"
        );
    }

    #[test]
    fn avatar_clips_foot_support_uses_the_platform_above_terrain() {
        let terrain = Terrain::new();
        let at = Vec2::new(40.0, -60.0);
        let ground = terrain.mesh_height_at(at);
        let platform = Collider(&PLATFORM);
        let pose = GlobalTransform::from_xyz(at.x, ground, at.y);
        let top = support_at(
            &terrain,
            at,
            ground + 1.0,
            [(Entity::PLACEHOLDER, &platform, &pose)],
        );
        assert!((top.height - (ground + 1.0)).abs() < 1e-4);

        let beside = at + Vec2::X * 3.0;
        let top = support_at(
            &terrain,
            beside,
            ground + 1.0,
            [(Entity::PLACEHOLDER, &platform, &pose)],
        );
        assert!((top.height - terrain.mesh_height_at(beside)).abs() < 1e-4);
    }

    #[test]
    fn avatar_clips_stance_tracks_each_leg_and_running_flight() {
        assert_eq!(contact_weight(Gait::Walk, 0.0, 0), 0.0);
        assert_eq!(contact_weight(Gait::Walk, 0.0, 1), 1.0);
        assert_eq!(contact_weight(Gait::Walk, 0.5, 0), 1.0);
        assert_eq!(contact_weight(Gait::Walk, 0.5, 1), 0.0);
        assert_eq!(contact_weight(Gait::Run, 0.25, 0), 0.0);
        assert_eq!(contact_weight(Gait::Run, 0.25, 1), 0.0);
    }

    fn leg(world: &mut World, model: Entity, x: f32) -> Leg {
        let thigh = world
            .spawn((Transform::from_xyz(x, 0.8, 0.0), ChildOf(model)))
            .id();
        let shin = world
            .spawn((Transform::from_xyz(0.0, -0.3, 0.16), ChildOf(thigh)))
            .id();
        let foot = world
            .spawn((Transform::from_xyz(0.0, -0.3, -0.16), ChildOf(shin)))
            .id();
        Leg {
            thigh,
            shin,
            foot,
            sole: 0.15,
            plant: None,
        }
    }

    #[test]
    fn avatar_clips_bind_leg_height_in_model_space_even_if_prone() {
        let mut world = World::new();
        let owner = world.spawn(Transform::default()).id();
        let model = world
            .spawn((
                StalkerModel {
                    player: owner,
                    pitch: 1.0,
                },
                Transform::from_xyz(0.0, 0.22, 0.0)
                    .with_rotation(Quat::from_rotation_x(1.0))
                    .with_scale(Vec3::splat(1.84)),
                ChildOf(owner),
            ))
            .id();
        for (side, x) in [("L", 0.15), ("R", -0.15)] {
            let leg = leg(&mut world, model, x);
            for (entity, part) in [(leg.thigh, "thigh"), (leg.shin, "shin"), (leg.foot, "foot")] {
                world
                    .entity_mut(entity)
                    .insert(Name::new(format!("{part}.{side}")));
            }
        }
        let mut state: SystemState<(Query<&Children>, Query<&Name>, TransformHelper)> =
            SystemState::new(&mut world);
        let (children, names, transforms) = state.get(&world).expect("rig queries");
        let rig = bind_feet(model, &children, &names, &transforms).expect("both legs");
        for leg in rig.legs {
            assert!((leg.sole - 0.368).abs() < 1e-5, "bind height: {}", leg.sole);
        }
    }

    #[test]
    fn avatar_clips_both_feet_follow_support_and_yield_to_other_pose_owners() {
        let terrain = Terrain::new();
        let at = Vec2::new(40.0, -60.0);
        let ground = terrain.mesh_height_at(at);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )))
            .insert_resource(terrain)
            .insert_resource(State::new(InGamePhase::Running))
            .insert_resource(StalkerAnimations {
                file: Handle::default(),
                graph: None,
                nodes: vec![],
                invalid: false,
            })
            .add_systems(Update, plant_stalker_feet);
        let world = app.world_mut();
        let platform_pose = Transform::from_xyz(at.x, ground, at.y);
        let platform = world
            .spawn((
                Collider(&PLATFORM),
                platform_pose,
                GlobalTransform::from(platform_pose),
            ))
            .id();
        let owner = world
            .spawn((
                Locomotion {
                    motion: gt_collision::Walker {
                        grounded: true,
                        gait: Gait::Idle,
                        ..default()
                    },
                    ..default()
                },
                Transform::from_xyz(at.x, ground + 1.0, at.y)
                    .with_rotation(Quat::from_rotation_y(0.7)),
            ))
            .id();
        let model = world
            .spawn((
                StalkerModel::new(owner),
                Transform::default(),
                ChildOf(owner),
            ))
            .id();
        let left = leg(world, model, 0.15);
        let right = leg(world, model, -0.15);
        let feet = [left.foot, right.foot];
        let thighs = [left.thigh, right.thigh];
        let animator = world
            .spawn((
                StalkerAnimator {
                    idle: Default::default(),
                    player: owner,
                    shown: Gait::Idle.into(),
                    phase: 0.0,
                    previous_position: None,
                },
                FootRig::new(model, None, [left, right]),
                AnimationGraphHandle::default(),
            ))
            .id();

        app.update();
        app.update();
        for foot in feet {
            let y = app
                .world()
                .get::<GlobalTransform>(foot)
                .unwrap()
                .translation()
                .y;
            assert!((y - (ground + 1.15)).abs() < 1e-3, "ankle at {y}");
        }

        let before: Vec<_> = feet
            .iter()
            .map(|&foot| {
                app.world()
                    .get::<GlobalTransform>(foot)
                    .unwrap()
                    .translation()
            })
            .collect();
        app.world_mut()
            .get_mut::<Transform>(platform)
            .unwrap()
            .translation
            .x += 0.1;
        app.world_mut()
            .get_mut::<Transform>(owner)
            .unwrap()
            .translation
            .x += 0.1;
        app.update();
        for (foot, before) in feet.into_iter().zip(before) {
            let after = app
                .world()
                .get::<GlobalTransform>(foot)
                .unwrap()
                .translation();
            assert!((after - before - Vec3::X * 0.1).length() < 1e-3);
        }

        let before = thighs.map(|thigh| app.world().get::<Transform>(thigh).unwrap().rotation);
        app.world_mut()
            .entity_mut(animator)
            .remove::<AnimationGraphHandle>();
        app.world_mut()
            .get_mut::<Transform>(owner)
            .unwrap()
            .translation
            .x += 0.1;
        app.update();
        for (thigh, rotation) in thighs.into_iter().zip(before) {
            assert_eq!(
                app.world().get::<Transform>(thigh).unwrap().rotation,
                rotation,
                "an unseen rig must not accumulate IK"
            );
        }
        app.world_mut()
            .entity_mut(animator)
            .insert(AnimationGraphHandle::default());

        let before = thighs.map(|thigh| app.world().get::<Transform>(thigh).unwrap().rotation);
        app.world_mut().resource_mut::<StalkerAnimations>().invalid = true;
        app.world_mut()
            .get_mut::<Transform>(owner)
            .unwrap()
            .translation
            .x += 0.1;
        app.update();
        for (thigh, rotation) in thighs.into_iter().zip(before) {
            assert_eq!(
                app.world().get::<Transform>(thigh).unwrap().rotation,
                rotation,
                "an invalid clip graph must not accumulate IK"
            );
        }
        app.world_mut().resource_mut::<StalkerAnimations>().invalid = false;

        for death in [false, true] {
            if death {
                app.world_mut()
                    .entity_mut(owner)
                    .remove::<ExclusiveAvatarPose>();
                app.world_mut().entity_mut(owner).insert(Dying {
                    motion: DeathMotion::Slump,
                    t0: 0.0,
                    at: Vec3::ZERO,
                    yaw: 0.0,
                });
            } else {
                app.world_mut()
                    .entity_mut(owner)
                    .insert(ExclusiveAvatarPose);
            }
            let before = thighs.map(|thigh| app.world().get::<Transform>(thigh).unwrap().rotation);
            app.world_mut()
                .get_mut::<Transform>(owner)
                .unwrap()
                .translation
                .x += 0.1;
            app.update();
            for (thigh, rotation) in thighs.into_iter().zip(before) {
                assert_eq!(
                    app.world().get::<Transform>(thigh).unwrap().rotation,
                    rotation
                );
            }
        }
    }
}
