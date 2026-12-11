//! Death poses on the rigs: each character's rig names the bone that plays
//! each [`BoneRole`], and a [`Dying`] body's pose is written as a `gt_anim`
//! [`RolePose`] each frame; the crate's overlay lays it over the pose the body
//! died in, after the clips and the body's own pitch have written theirs.
//! When `Dying` goes, the pose goes and the rig gets its old pose back.

use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;
use gt_anim::{OverlayRig, OverlayTree, RolePose};

use super::{ExclusiveAvatarPose, Gait};
use crate::player::{Driving, Locomotion, Player};
use crate::world::Slung;

use super::dying::{BoneRole, DeathClock, DeathMotion, Dying, DyingPose, pose};

pub(crate) use gt_anim::RoleBone;

/// The bone names of a human rig, by [`BoneRole`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rig {
    /// `tools/rig_stalker.py`'s own names: the stalker (Red), and the
    /// scientist and factory worker (Kirill and Tender).
    Stalker,
    /// The humanoid names (`HUMANOID_BONES` in `tools/rig_stalker.py`): the
    /// construction worker (Arthur).
    Humanoid,
}

/// `Rig::Stalker`'s bones, in `BoneRole::ALL` order.
const STALKER_BONES: [&str; BoneRole::COUNT] = [
    "hips",
    "spine",
    "chest",
    "head",
    "upper_arm.L",
    "forearm.L",
    "upper_arm.R",
    "forearm.R",
    "thigh.L",
    "shin.L",
    "foot.L",
    "thigh.R",
    "shin.R",
    "foot.R",
];

/// `Rig::Humanoid`'s bones, in `BoneRole::ALL` order. Its chest carries an
/// `UpperChest` above it, which the chest's turn carries along.
const HUMANOID_BONES: [&str; BoneRole::COUNT] = [
    "Hips",
    "Spine",
    "Chest",
    "Head",
    "Left_UpperArm",
    "Left_LowerArm",
    "Right_UpperArm",
    "Right_LowerArm",
    "Left_UpperLeg",
    "Left_LowerLeg",
    "Left_Foot",
    "Right_UpperLeg",
    "Right_LowerLeg",
    "Right_Foot",
];

impl Rig {
    /// The rigs of `assets::TOWNSFOLK`, in its order.
    pub const TOWNSFOLK: [Self; 3] = [Self::Stalker, Self::Stalker, Self::Humanoid];

    fn bones(self) -> &'static [&'static str; BoneRole::COUNT] {
        match self {
            Self::Stalker => &STALKER_BONES,
            Self::Humanoid => &HUMANOID_BONES,
        }
    }

    /// The names as `gt_anim` takes them: build them once per scene, not per frame.
    pub fn names(self) -> gt_anim::RoleNames {
        gt_anim::RoleNames::new(*self.bones())
    }

    /// The bone a role is on this rig (the game reads them through [`Rig::names`]).
    #[cfg(test)]
    pub fn bone(self, role: BoneRole) -> &'static str {
        self.bones()[role as usize]
    }

    #[cfg(test)]
    pub fn role(self, bone: &str) -> Option<BoneRole> {
        BoneRole::ALL
            .into_iter()
            .find(|&role| self.bone(role) == bone)
    }
}

/// The overlay's rig for a character model, wearing `rig`'s bone names.
pub fn death_rig(rig: Rig) -> OverlayRig {
    OverlayRig::new(rig.names())
}

/// The stalker's authored spine curve plus a restrained effort lean.
/// Remember the last raw/shown pair for paused or culled animation frames.
#[derive(Component, Default)]
pub(in crate::player) struct EffortSpine {
    previous: Option<(Quat, Quat)>,
}

impl EffortSpine {
    fn overlay(&mut self, current: Quat, effort: f32) -> Quat {
        let raw =
            self.previous.take().map_or(
                current,
                |(raw, shown)| {
                    if current == shown { raw } else { current }
                },
            );
        let angle = 12.0_f32.to_radians() * effort.clamp(0.0, 1.0);
        // This rig's upright spine has local +X across the shoulders.
        let shown = if angle > 0.0 {
            (raw * Quat::from_rotation_x(angle)).normalize()
        } else {
            raw
        };
        self.previous = Some((raw, shown));
        shown
    }
}

pub(in crate::player) type EffortOwners<'w, 's> = Query<
    'w,
    's,
    (
        &'static Locomotion,
        Has<Dying>,
        Has<Driving>,
        Has<Slung>,
        Has<ExclusiveAvatarPose>,
    ),
    With<Player>,
>;

/// Applied after the clip, before foot correction and death capture. On the
/// handoff frame the last shown lean is held for the authored death pose.
pub(in crate::player) fn pose_effort_spine(
    owners: EffortOwners,
    mut spines: Query<(&RoleBone, &mut EffortSpine, &mut Transform)>,
) {
    for (bone, mut layer, mut pose) in &mut spines {
        let Ok((locomotion, dying, driving, slung, exclusive)) = owners.get(bone.body()) else {
            continue;
        };
        if bone.is_held() || exclusive {
            // Do not write joints owned by an exclusive pose, including its
            // handoff to death; retain the old pair in case no clip rewrites.
            continue;
        }
        if dying {
            if let Some((raw, shown)) = layer.previous
                && raw != shown
            {
                pose.rotation = shown;
            }
            continue;
        }
        let grounded = locomotion.grounded
            && matches!(locomotion.gait, Gait::Idle | Gait::Walk | Gait::Run)
            && !matches!(
                super::visual_pose(locomotion),
                super::Pose::Land | super::Pose::Roll(_) | super::Pose::Pickup
            )
            && !driving
            && !slung;
        pose.rotation = layer.overlay(
            pose.rotation,
            if grounded { locomotion.effort } else { 0.0 },
        );
    }
}

/// Runs after the clips and the bodies' own pitch, before transforms
/// propagate; a system writing a character model's root goes before it.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeathPoseSystems;

/// Tags the role bones of a character's model once its glTF scene is in.
pub(crate) fn tag_death_rig(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    tree: OverlayTree,
) {
    gt_anim::tag_role_bones(&mut commands, ready.entity, &tree);
}

/// `pose` as the overlay lays it: turned about `frame`, the heading in the body's
/// space, a body that topples keeping its lie if it already lies.
pub(super) fn role_pose(pose: &DyingPose, motion: DeathMotion, frame: Quat) -> RolePose {
    RolePose {
        frame,
        offset: pose.offset,
        turn: pose.turn,
        scale: pose.scale,
        keeps_lie: motion.topples(),
        roles: BoneRole::ALL.map(|role| pose.bone(role)),
    }
}

/// Writes each dying body's pose for the overlay, and takes it off a body that
/// no longer dies, so the overlay gives its rig the old pose back.
pub(crate) fn write_dying_poses(
    clock: Res<DeathClock>,
    bodies: Query<(Entity, &Dying, &Transform)>,
    released: Query<Entity, (With<RolePose>, Without<Dying>)>,
    mut commands: Commands,
) {
    for (entity, dying, body) in &bodies {
        let frame = body.rotation.inverse() * Quat::from_rotation_y(dying.yaw);
        let now = pose(dying.motion, dying.age(clock.0));
        commands
            .entity(entity)
            .try_insert(role_pose(&now, dying.motion, frame));
    }
    for entity in &released {
        commands.entity(entity).try_remove::<RolePose>();
    }
}

/// How far a soft leg's shin wobbles, in radians, and how often, per second.
const LIMP: f32 = 0.2;
const LIMP_RATE: f32 = 1.3;

type LimpingOwners<'w, 's> = Query<
    'w,
    's,
    (),
    (
        With<crate::player::Maimed>,
        Without<Dying>,
        Without<ExclusiveAvatarPose>,
    ),
>;

/// Wobbles the left shin of a body with a soft leg (`Maimed`) over its
/// clip, which writes it afresh each frame. A dying body's pose wins.
pub(crate) fn limp_maimed(
    time: Res<Time>,
    limping: LimpingOwners,
    mut bones: Query<(&RoleBone, &mut Transform)>,
) {
    let wobble = LIMP * (time.elapsed_secs() * std::f32::consts::TAU * LIMP_RATE).sin();
    for (bone, mut transform) in &mut bones {
        if bone.role() == BoneRole::ShinL && limping.contains(bone.body()) {
            transform.rotation *= Quat::from_rotation_x(wobble);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::system::RunSystemOnce;

    use crate::player::Maimed;

    use super::*;

    /// Tags the role bones under `model`, as the scene-ready observer does.
    fn tag_rig(world: &mut World, model: Entity) {
        world
            .run_system_once(move |mut commands: Commands, tree: OverlayTree| {
                gt_anim::tag_role_bones(&mut commands, model, &tree);
            })
            .expect("tags the rig");
    }

    #[test]
    fn avatar_effort_spine_never_accumulates_when_clips_hold() {
        let raw = Quat::from_rotation_z(0.1);
        let mut layer = EffortSpine::default();
        let shown = layer.overlay(raw, 0.5);
        assert!(raw.angle_between(shown) > 0.09);
        for _ in 0..120 {
            assert_eq!(layer.overlay(shown, 0.5), shown);
        }
        // Fresh clip samples replace the base, and leaving effort restores it.
        let fresh = Quat::from_rotation_y(-0.2);
        let leaned = layer.overlay(fresh, 1.0);
        assert!(fresh.angle_between(leaned) <= 12.1_f32.to_radians());
        assert_eq!(layer.overlay(leaned, 0.0), fresh);
    }

    #[test]
    fn avatar_effort_spine_yields_to_actions_and_death() {
        let mut app = App::new();
        app.add_systems(Update, pose_effort_spine);
        let body = app
            .world_mut()
            .spawn((
                Player::default(),
                Locomotion {
                    motion: gt_collision::Walker {
                        grounded: true,
                        gait: Gait::Walk,
                        ..default()
                    },
                    effort: 1.0,
                    ..default()
                },
            ))
            .id();
        let model = app
            .world_mut()
            .spawn((death_rig(Rig::Stalker), ChildOf(body)))
            .id();
        let spine = app
            .world_mut()
            .spawn((
                Name::new("spine"),
                EffortSpine::default(),
                Transform::default(),
                ChildOf(model),
            ))
            .id();
        let npc = app
            .world_mut()
            .spawn((Name::new("spine"), Transform::default(), ChildOf(model)))
            .id();
        tag_rig(app.world_mut(), model);
        app.update();
        let leaned = app.world().get::<Transform>(spine).expect("spine").rotation;
        assert_ne!(leaned, Quat::IDENTITY);
        assert_eq!(
            app.world().get::<Transform>(npc).expect("NPC").rotation,
            Quat::IDENTITY
        );
        for gait in [Gait::Climb, Gait::Jump, Gait::Crawl, Gait::Prone] {
            app.world_mut()
                .get_mut::<Locomotion>(body)
                .expect("player")
                .gait = gait;
            app.update();
            assert_eq!(
                app.world().get::<Transform>(spine).expect("spine").rotation,
                Quat::IDENTITY
            );
        }
        app.world_mut()
            .get_mut::<Locomotion>(body)
            .expect("player")
            .gait = Gait::Walk;
        app.update();
        app.world_mut().entity_mut(body).insert(ExclusiveAvatarPose);
        let external = Quat::from_rotation_y(0.4);
        app.world_mut()
            .get_mut::<Transform>(spine)
            .expect("spine")
            .rotation = external;
        app.update();
        assert_eq!(
            app.world().get::<Transform>(spine).expect("spine").rotation,
            external
        );
        app.world_mut()
            .entity_mut(body)
            .remove::<ExclusiveAvatarPose>();
        app.world_mut()
            .get_mut::<Transform>(spine)
            .expect("spine")
            .rotation = Quat::IDENTITY;
        app.update();
        app.world_mut().entity_mut(body).insert(Dying {
            motion: DeathMotion::Bald,
            t0: 0.0,
            at: Vec3::ZERO,
            yaw: 0.0,
        });
        app.world_mut()
            .get_mut::<Transform>(spine)
            .expect("spine")
            .rotation = Quat::IDENTITY;
        app.update();
        assert_eq!(
            app.world().get::<Transform>(spine).expect("spine").rotation,
            leaned
        );
    }

    use crate::assets::{STALKER_MODEL, TOWNSFOLK};

    /// The node names in a GLB's JSON chunk.
    fn node_names(path: &str) -> String {
        let bytes = std::fs::read(format!("assets/{path}")).expect("the rig's GLB is checked in");
        assert_eq!(&bytes[..4], b"glTF", "{path} is a GLB, not an LFS pointer");
        let length = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]) as usize;
        String::from_utf8_lossy(&bytes[20..20 + length]).into_owned()
    }

    #[test]
    fn every_role_resolves_on_each_rig() {
        let rigs = [(STALKER_MODEL, Rig::Stalker)]
            .into_iter()
            .chain(TOWNSFOLK.into_iter().zip(Rig::TOWNSFOLK));
        for (path, rig) in rigs {
            let json = node_names(path);
            for role in BoneRole::ALL {
                let bone = rig.bone(role);
                assert!(
                    json.contains(&format!("\"name\":\"{bone}\"")),
                    "{path}: {bone}"
                );
                assert_eq!(rig.role(bone), Some(role));
            }
        }
    }

    #[test]
    fn a_dying_body_is_written_its_pose_and_loses_it_when_it_no_longer_dies() {
        let mut app = App::new();
        app.init_resource::<DeathClock>()
            .add_systems(Update, write_dying_poses);
        let at = Vec3::new(5.0, 1.0, -3.0);
        let turned = Quat::from_rotation_y(0.7);
        let body = app
            .world_mut()
            .spawn(Transform::from_translation(at).with_rotation(turned))
            .id();
        let living = app.world_mut().spawn(Transform::default()).id();
        let motion = DeathMotion::Lightning;
        app.world_mut().entity_mut(body).insert(Dying {
            motion,
            t0: 0.25,
            at,
            yaw: 0.4,
        });

        app.world_mut().resource_mut::<DeathClock>().0 = 0.75;
        app.update();
        let written = *app.world().get::<RolePose>(body).expect("a pose");
        let now = pose(motion, 0.5);
        assert_eq!(written.frame, turned.inverse() * Quat::from_rotation_y(0.4));
        assert_eq!((written.offset, written.turn), (now.offset, now.turn));
        assert!(written.keeps_lie, "lightning topples its body");
        for role in BoneRole::ALL {
            assert_eq!(written.role(role), now.bone(role), "{role:?}");
        }
        assert!(app.world().get::<RolePose>(living).is_none());

        // The pose follows the death clock.
        app.world_mut().resource_mut::<DeathClock>().0 = 1.0;
        app.update();
        let later = app.world().get::<RolePose>(body).expect("a pose");
        assert_eq!(later.offset, pose(motion, 0.75).offset);
        assert_ne!(later.offset, written.offset);

        app.world_mut().entity_mut(body).remove::<Dying>();
        app.update();
        assert!(app.world().get::<RolePose>(body).is_none());
    }

    #[test]
    fn a_soft_leg_wobbles_its_shin_and_no_other_bone() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        let body = world.spawn((Maimed, Transform::default())).id();
        let model = world
            .spawn((death_rig(Rig::Stalker), Transform::default(), ChildOf(body)))
            .id();
        let bone = |world: &mut World, name: &str| {
            world
                .spawn((
                    Name::new(name.to_owned()),
                    Transform::default(),
                    ChildOf(model),
                ))
                .id()
        };
        let shin = bone(&mut world, "shin.L");
        let other = bone(&mut world, "shin.R");
        tag_rig(&mut world, model);
        world
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(0.2));
        world.run_system_cached(limp_maimed).expect("runs");
        let turn = world.get::<Transform>(shin).expect("shin").rotation;
        let angle = turn.angle_between(Quat::IDENTITY);
        assert!(angle > 0.05 && angle <= LIMP + 1e-3, "{angle}");
        assert_eq!(
            world.get::<Transform>(other).expect("shin").rotation,
            Quat::IDENTITY
        );
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn the_stalkers_role_names_are_the_ragdoll_bodys() {
        let ragdoll = gt_ragdoll::RagdollBody::humanoid().bones;
        for role in BoneRole::ALL {
            let name = Rig::Stalker.bone(role);
            assert!(
                ragdoll.iter().any(|bone| bone == name),
                "{role:?}: {name} is not a bone of the ragdoll body"
            );
        }
    }

    #[test]
    fn the_role_tables_name_the_same_bones_as_the_crates_roles() {
        for rig in [Rig::Stalker, Rig::Humanoid] {
            let names = rig.names();
            for role in BoneRole::ALL {
                assert_eq!(names.name(role), rig.bone(role), "{rig:?} {role:?}");
                assert_eq!(names.role(rig.bone(role)), Some(role), "{rig:?} {role:?}");
                assert_eq!(rig.role(rig.bone(role)), Some(role), "{rig:?} {role:?}");
            }
        }
    }
}
