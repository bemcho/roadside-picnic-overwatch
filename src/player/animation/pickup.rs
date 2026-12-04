//! The authored pickup aims ahead; make a small, length-preserving correction
//! to the reaching arm when the real target is slightly off that pose.

use bevy::prelude::*;

use super::{
    StalkerAnimator,
    feet::{FootOwners, solve_leg},
};
use crate::player::actions::PICKUP_CONTACT;
use crate::states::InGamePhase;

#[derive(Component, Clone, Copy)]
pub(in crate::player) struct PickupArm {
    upper: Entity,
    lower: Entity,
    hand: Entity,
}

pub(super) fn bind_arm(
    model: Entity,
    children: &Query<&Children>,
    names: &Query<&Name>,
) -> Option<PickupArm> {
    let mut joints = [None; 3];
    for entity in children.iter_descendants(model) {
        let Ok(name) = names.get(entity) else {
            continue;
        };
        let index = match name.as_str() {
            "upper_arm.R" => 0,
            "forearm.R" => 1,
            "hand.R" => 2,
            _ => continue,
        };
        joints[index] = Some(entity);
    }
    Some(PickupArm {
        upper: joints[0]?,
        lower: joints[1]?,
        hand: joints[2]?,
    })
}

/// Solve a bounded wrist contact using the same two-link length constraint as
/// foot placement. Rotation only; neither the collider nor feet move.
pub(in crate::player) fn pose_pickup_hand(
    phase: Res<State<InGamePhase>>,
    owners: FootOwners,
    rigs: Query<(&StalkerAnimator, &PickupArm), With<AnimationGraphHandle>>,
    mut transforms: ParamSet<(TransformHelper, Query<&mut Transform>)>,
) {
    if *phase.get() != InGamePhase::Running {
        return;
    }
    for (animator, arm) in &rigs {
        let Ok((motion, dying, driving, slung, exclusive)) = owners.get(animator.player) else {
            continue;
        };
        let Some(pickup) = motion.pickup else {
            continue;
        };
        if dying || driving || slung || exclusive {
            continue;
        }
        let weight = (1.0 - (pickup.elapsed - PICKUP_CONTACT).abs() / 0.22).clamp(0.0, 1.0);
        if weight == 0.0 {
            continue;
        }
        let poses = {
            let helper = transforms.p0();
            (
                helper.compute_global_transform(animator.player),
                helper.compute_global_transform(arm.upper),
                helper.compute_global_transform(arm.lower),
                helper.compute_global_transform(arm.hand),
            )
        };
        let (Ok(root), Ok(upper), Ok(lower), Ok(hand)) = poses else {
            continue;
        };
        let (_, root_rotation, _) = root.to_scale_rotation_translation();
        let (_, upper_rotation, shoulder) = upper.to_scale_rotation_translation();
        let (_, lower_rotation, elbow) = lower.to_scale_rotation_translation();
        let wrist = hand.translation();
        // The collectible root is at its ground contact, so aim just above it.
        let target = wrist.lerp(pickup.at + Vec3::Y * 0.18, weight);
        let Some((upper_turn, lower_turn)) =
            solve_leg(shoulder, elbow, wrist, target, root.rotation * Vec3::NEG_X)
        else {
            continue;
        };
        let mut poses = transforms.p1();
        let Ok([mut upper, mut lower]) = poses.get_many_mut([arm.upper, arm.lower]) else {
            continue;
        };
        let upper_parent = upper_rotation * upper.rotation.inverse();
        let lower_parent = upper_turn * lower_rotation * lower.rotation.inverse();
        upper.rotation =
            (upper_parent.inverse() * upper_turn * upper_parent * upper.rotation).normalize();
        lower.rotation =
            (lower_parent.inverse() * lower_turn * lower_parent * lower.rotation).normalize();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avatar_pickup_hand_pose_schedule_has_disjoint_transform_access() {
        // The actual Bevy renderer schedule caught conflicting &Transform
        // owner reads and the mutable arm query. Initialize this exact system
        // headlessly so a future access conflict fails before GUI startup.
        let mut app = App::new();
        app.insert_resource(State::new(InGamePhase::Running))
            .add_systems(Update, pose_pickup_hand);
        app.update();
    }
}
