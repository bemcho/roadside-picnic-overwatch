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
    displayed_hand_pose: Option<[Quat; 2]>,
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
        displayed_hand_pose: None,
    })
}

// Head-local metres in the soldier asset, before the model's uniform scale.
// The wrist stops in front of the face so the hand lies outside the mesh.
fn face_target(gesture: Gesture, progress: f32) -> Vec3 {
    match gesture {
        Gesture::Nose => Vec3::new(-0.015, 0.045, 0.130),
        Gesture::Scratch => {
            let stroke = (progress * std::f32::consts::TAU * 4.0).sin();
            Vec3::new(-0.080, 0.110 + 0.011 * stroke, 0.027)
        }
        Gesture::Squat => unreachable!("only hand gestures have a face target"),
    }
}

/// Solve a bounded wrist contact using the same two-link length constraint as
/// foot placement. Rotation only; neither the collider nor feet move.
pub(in crate::player) fn pose_pickup_hand(
    phase: Res<State<InGamePhase>>,
    owners: FootOwners,
    mut rigs: Query<(&StalkerAnimator, &mut PickupArm), With<AnimationGraphHandle>>,
    mut transforms: ParamSet<(TransformHelper, Query<&mut Transform>)>,
) {
    for (animator, mut arm) in &mut rigs {
        let Ok((motion, dying, driving, slung, exclusive)) = owners.get(animator.player) else {
            continue;
        };
        if dying || driving || slung || exclusive {
            arm.displayed_hand_pose = None;
            continue;
        }
        // Paused players still evaluate clip curves and overwrite the IK.
        if *phase.get() != InGamePhase::Running {
            if let Some([upper_pose, lower_pose]) = arm.displayed_hand_pose
                && let Ok([mut upper, mut lower]) =
                    transforms.p1().get_many_mut([arm.upper, arm.lower])
            {
                upper.rotation = upper_pose;
                lower.rotation = lower_pose;
            }
            continue;
        }
        arm.displayed_hand_pose = None;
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
        let bend = root_rotation * Vec3::NEG_X;
        let rotation = if hand_gesture {
            // Blend the solved joint rotations. Moving the wrist target through
            // the chest can switch elbow planes halfway through the reach.
            solve_two_link(shoulder, elbow, wrist, contact, bend)
        } else {
            solve_leg(shoulder, elbow, wrist, wrist.lerp(contact, weight), bend)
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
        let upper_goal =
            (upper_parent.inverse() * upper_turn * upper_parent * upper.rotation).normalize();
        let lower_goal =
            (lower_parent.inverse() * lower_turn * lower_parent * lower.rotation).normalize();
        let joint_weight = if hand_gesture { weight } else { 1.0 };
        upper.rotation = upper.rotation.slerp(upper_goal, joint_weight);
        lower.rotation = lower.rotation.slerp(lower_goal, joint_weight);
        arm.displayed_hand_pose = Some([upper.rotation, lower.rotation]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_hand_reaches_the_face_and_holds_its_displayed_pose_on_pause() {
        let mut app = App::new();
        app.insert_resource(State::new(InGamePhase::Running))
            .add_systems(Update, pose_pickup_hand);
        let world = app.world_mut();
        let owner = world
            .spawn((crate::player::Locomotion::default(), Transform::default()))
            .id();
        let joint = |world: &mut World, parent, x, y, z| {
            world
                .spawn((ChildOf(parent), Transform::from_xyz(x, y, z)))
                .id()
        };
        let head = joint(world, owner, 0.0, 0.84, 0.0);
        let upper = joint(world, owner, -0.10, 0.78, 0.0);
        let lower = joint(world, upper, -0.02, -0.145, 0.0);
        let hand = joint(world, lower, 0.01, -0.154, 0.02);
        let mut idle = super::super::idle::IdleVariation::default();
        idle.advance(true, 8.0);
        idle.advance(true, 1.0);
        world.spawn((
            StalkerAnimator {
                player: owner,
                idle,
                shown: super::super::Gait::Idle.into(),
                phase: 0.0,
                previous_position: None,
            },
            AnimationGraphHandle::default(),
            PickupArm {
                upper,
                lower,
                hand,
                head: Some(head),
                displayed_hand_pose: None,
            },
        ));
        app.update();
        let arm = |app: &App, joint| *app.world().get::<Transform>(joint).unwrap();
        let wrist = arm(&app, upper)
            .mul_transform(arm(&app, lower))
            .transform_point(arm(&app, hand).translation);
        assert!(
            wrist.distance(arm(&app, head).transform_point(face_target(Gesture::Nose, 0.5)))
                < 0.001
        );
        let posed = [arm(&app, upper).rotation, arm(&app, lower).rotation];
        app.insert_resource(State::new(InGamePhase::Paused));
        for bone in [upper, lower] {
            app.world_mut().get_mut::<Transform>(bone).unwrap().rotation = Quat::IDENTITY;
        }
        app.update();
        assert_eq!(
            posed,
            [arm(&app, upper).rotation, arm(&app, lower).rotation]
        );
    }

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
