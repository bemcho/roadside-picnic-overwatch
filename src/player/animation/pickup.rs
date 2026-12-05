//! Position the rendered right arm for item pickup and standing hand gestures.

use bevy::prelude::*;

use super::{
    StalkerAnimator,
    feet::{FootOwners, solve_leg, solve_two_link},
    idle::Gesture,
};
use crate::player::actions::PICKUP_CONTACT;
use crate::states::InGamePhase;

#[derive(Component, Clone, Copy)]
pub(in crate::player) struct PickupArm {
    upper: Entity,
    lower: Entity,
    hand: Entity,
    head: Option<Entity>,
}

pub(super) fn bind_arm(
    model: Entity,
    children: &Query<&Children>,
    names: &Query<&Name>,
) -> Option<PickupArm> {
    let mut joints = [None; 4];
    for entity in children.iter_descendants(model) {
        let Ok(name) = names.get(entity) else {
            continue;
        };
        let index = match name.as_str() {
            "upper_arm.R" => 0,
            "forearm.R" => 1,
            "hand.R" => 2,
            "head" => 3,
            _ => continue,
        };
        joints[index] = Some(entity);
    }
    Some(PickupArm {
        upper: joints[0]?,
        lower: joints[1]?,
        hand: joints[2]?,
        head: joints[3],
    })
}

// Head-local metres in the soldier asset, before the model's uniform scale.
// The wrist stops in front of the face so the hand lies outside the mesh.
fn face_target(gesture: Gesture, progress: f32) -> Vec3 {
    match gesture {
        Gesture::Nose => Vec3::new(-0.027, 0.051, 0.090),
        Gesture::Scratch => {
            let stroke = (progress * std::f32::consts::TAU * 4.0).sin();
            Vec3::new(-0.073, 0.122 + 0.011 * stroke, 0.026)
        }
        Gesture::Squat => unreachable!("only hand gestures have a face target"),
    }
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
        if dying || driving || slung || exclusive {
            continue;
        }
        let (contact, weight, hand_gesture) = if let Some(pickup) = motion.pickup {
            let weight = (1.0 - (pickup.elapsed - PICKUP_CONTACT).abs() / 0.22).clamp(0.0, 1.0);
            (pickup.at + Vec3::Y * 0.18, weight, false)
        } else if let Some((gesture, weight, progress)) = animator.idle.hand_target()
            && let Some(head) = arm.head
            && let Ok(head) = transforms.p0().compute_global_transform(head)
        {
            (
                head.transform_point(face_target(gesture, progress)),
                weight,
                true,
            )
        } else {
            continue;
        };
        if weight <= 0.0 {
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
        let target = wrist.lerp(contact, weight);
        let bend = root_rotation * Vec3::NEG_X;
        let rotation = if hand_gesture {
            solve_two_link(shoulder, elbow, wrist, target, bend)
        } else {
            solve_leg(shoulder, elbow, wrist, target, bend)
        };
        let Some((upper_turn, lower_turn)) = rotation else {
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
