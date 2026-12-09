//! Death poses on the rigs: each character's rig names the bone that plays
//! each [`BoneRole`], and a [`Dying`] body's pose is laid over the pose it
//! died in, after the clips and the body's own pitch have written theirs.
//! When `Dying` goes, the rig gets that pose back and its clip takes over.

use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use super::{ExclusiveAvatarPose, Gait};
use crate::player::{Driving, Locomotion, Player};
use crate::world::Slung;

use super::dying::{BoneRole, DeathClock, DeathMotion, Dying, DyingPose, pose};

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

    pub fn bone(self, role: BoneRole) -> &'static str {
        self.bones()[role as usize]
    }

    pub fn role(self, bone: &str) -> Option<BoneRole> {
        BoneRole::ALL
            .into_iter()
            .find(|&role| self.bone(role) == bone)
    }
}

/// On a mortal character's model (the child of its body): the rig it wears,
/// and while it dies, the model's transform as it died.
#[derive(Component, Debug)]
pub struct DeathRig {
    rig: Rig,
    base: Option<Transform>,
}

impl DeathRig {
    pub fn new(rig: Rig) -> Self {
        Self { rig, base: None }
    }
}

/// A bone playing a [`BoneRole`] in a [`DeathRig`]'s model.
#[derive(Component, Debug)]
pub(crate) struct RoleBone {
    body: Entity,
    model: Entity,
    role: BoneRole,
    held: Option<Held>,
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
        let Ok((locomotion, dying, driving, slung, exclusive)) = owners.get(bone.body) else {
            continue;
        };
        if bone.held.is_some() || exclusive {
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

/// A role bone as the body died: its parent's turn in the model, and its own.
#[derive(Clone, Copy, Debug)]
struct Held {
    frame: Quat,
    base: Quat,
}

/// Runs after the clips and the bodies' own pitch, before transforms
/// propagate; a system writing a character model's root goes before it.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub struct DeathPoseSystems;

/// What tagging a model's role bones reads.
pub(super) type RigTree<'w, 's> = (
    Query<'w, 's, &'static DeathRig>,
    Query<'w, 's, &'static ChildOf>,
    Query<'w, 's, &'static Children>,
    Query<'w, 's, &'static Name>,
);

/// Tags the role bones of a [`DeathRig`] model once its glTF scene is in.
pub(crate) fn tag_death_rig(ready: On<WorldInstanceReady>, mut commands: Commands, tree: RigTree) {
    tag_role_bones(&mut commands, ready.entity, &tree);
}

pub(super) fn tag_role_bones(
    commands: &mut Commands,
    model: Entity,
    (rigs, parents, children, names): &RigTree,
) {
    let (Ok(rig), Ok(body)) = (rigs.get(model), parents.get(model)) else {
        return;
    };
    for entity in children.iter_descendants(model) {
        let Some(role) = names.get(entity).ok().and_then(|n| rig.rig.role(n)) else {
            continue;
        };
        commands.entity(entity).insert(RoleBone {
            body: body.parent(),
            model,
            role,
            held: None,
        });
    }
}

/// Holds the pose each newly dying body died in: its model's transform and
/// each role bone's turn, with the turn of its parent in the model.
pub(crate) fn capture_dying_rigs(
    dying: Query<(), With<Dying>>,
    mut rigs: Query<(&mut DeathRig, &Transform, &ChildOf)>,
    mut bones: Query<(Entity, &mut RoleBone)>,
    tree: Query<(&ChildOf, &Transform)>,
) {
    for (mut rig, transform, body) in &mut rigs {
        if rig.base.is_none() && dying.contains(body.parent()) {
            rig.base = Some(*transform);
        }
    }
    for (entity, mut bone) in &mut bones {
        if bone.held.is_some() || !dying.contains(bone.body) {
            continue;
        }
        let Ok((parent, transform)) = tree.get(entity) else {
            continue;
        };
        bone.held = Some(Held {
            frame: turn_in_model(&tree, parent.parent(), bone.model),
            base: transform.rotation,
        });
    }
}

/// `entity`'s turn in `model`'s space: its own and its ancestors' below it.
fn turn_in_model(tree: &Query<(&ChildOf, &Transform)>, mut entity: Entity, model: Entity) -> Quat {
    let mut turn = Quat::IDENTITY;
    while entity != model {
        let Ok((parent, transform)) = tree.get(entity) else {
            break;
        };
        turn = transform.rotation * turn;
        entity = parent.parent();
    }
    turn
}

/// Moves, turns and scales each dying body's model; gives a model whose body
/// no longer dies the transform it died with.
pub(crate) fn pose_dying_rigs(
    clock: Res<DeathClock>,
    bodies: Query<(&Dying, &Transform), Without<DeathRig>>,
    mut rigs: Query<(&mut DeathRig, &mut Transform, &ChildOf)>,
) {
    for (mut rig, mut transform, body) in &mut rigs {
        let Some(base) = rig.base else {
            continue;
        };
        match bodies.get(body.parent()) {
            Ok((dying, body)) => {
                let frame = body.rotation.inverse() * Quat::from_rotation_y(dying.yaw);
                let now = pose(dying.motion, dying.age(clock.0));
                *transform = posed_root(&base, &now, dying.motion, frame);
            }
            Err(_) => {
                *transform = base;
                rig.base = None;
            }
        }
    }
}

/// Turns each dying body's role bones; gives a bone whose body no longer
/// dies the turn it died with.
pub(crate) fn pose_dying_bones(
    clock: Res<DeathClock>,
    bodies: Query<&Dying>,
    mut bones: Query<(&mut RoleBone, &mut Transform)>,
) {
    for (mut bone, mut transform) in &mut bones {
        let Some(held) = bone.held else {
            continue;
        };
        match bodies.get(bone.body) {
            Ok(dying) => {
                let now = pose(dying.motion, dying.age(clock.0));
                transform.rotation = posed_bone(held.frame, held.base, now.bone(bone.role));
            }
            Err(_) => {
                transform.rotation = held.base;
                bone.held = None;
            }
        }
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
        if bone.role == BoneRole::ShinL && limping.contains(bone.body) {
            transform.rotation *= Quat::from_rotation_x(wobble);
        }
    }
}

/// The model's transform under its body: `pose` laid over `base`, the model
/// as it died (standing, or lying prone), turned about the axes of `frame`
/// (the heading in the body's space). A body already lying is not toppled
/// again: it keeps its place and lie, and only scales.
pub(super) fn posed_root(
    base: &Transform,
    pose: &DyingPose,
    motion: DeathMotion,
    frame: Quat,
) -> Transform {
    let scale = base.scale * pose.scale;
    let lying = base.rotation.angle_between(Quat::IDENTITY) > std::f32::consts::FRAC_PI_4;
    if lying && motion.topples() {
        return Transform { scale, ..*base };
    }
    Transform {
        translation: base.translation + frame * pose.offset,
        rotation: frame * pose.turn * frame.inverse() * base.rotation,
        scale,
    }
}

/// A bone's local turn: `turn`, in model axes, applied to the bone as it died
/// (`base`, under a parent turned `frame` in the model).
pub(super) fn posed_bone(frame: Quat, base: Quat, turn: Quat) -> Quat {
    frame.inverse() * turn * frame * base
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::system::RunSystemOnce;

    use crate::player::Maimed;

    use super::*;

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
        let model = app.world_mut().spawn_empty().id();
        let spine = app
            .world_mut()
            .spawn((
                RoleBone {
                    body,
                    model,
                    role: BoneRole::Spine,
                    held: None,
                },
                EffortSpine::default(),
                Transform::default(),
            ))
            .id();
        let npc = app
            .world_mut()
            .spawn((
                RoleBone {
                    body,
                    model,
                    role: BoneRole::Spine,
                    held: None,
                },
                Transform::default(),
            ))
            .id();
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

    /// The same turn: `angle_between` reads ~3e-4 rad for equal f32 turns.
    fn same(a: Quat, b: Quat) -> bool {
        a.dot(b).abs() > 1.0 - 1e-6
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
    fn a_role_turns_its_bone_in_model_space() {
        let frame = Quat::from_euler(EulerRot::YXZ, 0.7, -1.1, 0.4);
        let base = Quat::from_euler(EulerRot::YXZ, -0.3, 0.5, 1.2);
        let turn = Quat::from_rotation_x(0.9);
        let posed = posed_bone(frame, base, turn);
        assert!(same(frame * posed, turn * frame * base));
        assert!(same(posed_bone(frame, base, Quat::IDENTITY), base));
    }

    #[test]
    fn the_root_poses_on_top_of_the_lie() {
        let standing = Transform::from_scale(Vec3::splat(1.84));
        let bald = DeathMotion::Bald;
        let pressed = posed_root(&standing, &bald.final_pose(), bald, Quat::IDENTITY);
        assert!((pressed.scale.y - 1.84 * 0.04).abs() < 1e-4);

        // Any heading: the motion starts where the body stood.
        let frame = Quat::from_rotation_y(2.0);
        for motion in DeathMotion::ALL {
            let start = posed_root(&standing, &pose(motion, 0.0), motion, frame);
            assert!(start.translation.length() < 1e-4, "{motion:?}");
            assert!(same(start.rotation, Quat::IDENTITY));
        }
        // Thrown back along the heading, not the model's own back.
        let thrown = DeathMotion::Lightning;
        let landed = posed_root(&standing, &thrown.final_pose(), thrown, frame);
        let back = frame * Vec3::NEG_Z;
        assert!(landed.translation.xz().dot(back.xz()) > 1.0);

        // A body already lying does not fall again; it still sinks.
        let prone = Transform {
            translation: Vec3::new(0.0, 0.22, -0.85),
            rotation: Quat::from_rotation_x(1.4),
            scale: Vec3::splat(1.84),
        };
        let heat = DeathMotion::Heat;
        assert_eq!(posed_root(&prone, &heat.final_pose(), heat, frame), prone);
        let jelly = DeathMotion::Jelly;
        let sunk = posed_root(&prone, &jelly.final_pose(), jelly, frame);
        assert!(same(sunk.rotation, prone.rotation));
        assert!((sunk.translation.y - (0.22 - 1.2)).abs() < 1e-4);
    }

    struct Rigged {
        body: Entity,
        model: Entity,
        hips: Entity,
        thigh: Entity,
        hand: Entity,
    }

    fn rigged_app() -> (App, Rigged) {
        let mut app = App::new();
        app.init_resource::<DeathClock>().add_systems(
            Update,
            (capture_dying_rigs, pose_dying_rigs, pose_dying_bones).chain(),
        );
        let world = app.world_mut();
        let body = world.spawn(Transform::from_xyz(5.0, 1.0, -3.0)).id();
        let model = world
            .spawn((
                DeathRig::new(Rig::Stalker),
                Transform::from_scale(Vec3::splat(1.84)),
                ChildOf(body),
            ))
            .id();
        let hips = world
            .spawn((
                Name::new("hips"),
                Transform::from_rotation(Quat::from_rotation_y(0.3)),
                ChildOf(model),
            ))
            .id();
        let thigh = world
            .spawn((
                Name::new("thigh.L"),
                Transform::from_rotation(Quat::from_rotation_x(3.0)),
                ChildOf(hips),
            ))
            .id();
        let hand = world
            .spawn((
                Name::new("hand.L"),
                Transform::from_rotation(Quat::from_rotation_z(0.2)),
                ChildOf(hips),
            ))
            .id();
        world
            .run_system_once(move |mut commands: Commands, rigs: RigTree| {
                tag_role_bones(&mut commands, model, &rigs);
            })
            .expect("tags the rig");
        app.update();
        let rigged = Rigged {
            body,
            model,
            hips,
            thigh,
            hand,
        };
        (app, rigged)
    }

    fn step(app: &mut App, seconds: f32) {
        app.world_mut().resource_mut::<DeathClock>().0 += seconds;
        app.update();
    }

    fn transform(app: &App, entity: Entity) -> Transform {
        *app.world().get::<Transform>(entity).expect("spawned")
    }

    #[test]
    fn only_the_roles_are_tagged() {
        let (app, rig) = rigged_app();
        assert!(app.world().get::<RoleBone>(rig.hips).is_some());
        assert!(app.world().get::<RoleBone>(rig.thigh).is_some());
        assert!(app.world().get::<RoleBone>(rig.hand).is_none());
    }

    #[test]
    fn the_living_keep_their_pose() {
        let (mut app, rig) = rigged_app();
        let before = [rig.model, rig.hips, rig.thigh, rig.hand].map(|e| transform(&app, e));
        step(&mut app, 0.5);
        let after = [rig.model, rig.hips, rig.thigh, rig.hand].map(|e| transform(&app, e));
        assert_eq!(before, after);
    }

    #[test]
    fn a_death_poses_the_rig_and_a_respawn_restores_it() {
        let (mut app, rig) = rigged_app();
        let before = [rig.model, rig.hips, rig.thigh, rig.hand].map(|e| transform(&app, e));
        app.world_mut().entity_mut(rig.body).insert(Dying {
            motion: DeathMotion::Grinder,
            t0: 0.0,
            at: Vec3::new(5.0, 1.0, -3.0),
            yaw: 0.0,
        });
        step(&mut app, 1.0);
        let model = transform(&app, rig.model);
        assert!(
            (model.translation.y - 1.5).abs() < 1e-4,
            "lifted: {model:?}"
        );
        assert_ne!(transform(&app, rig.hips).rotation, before[1].rotation);
        assert_eq!(transform(&app, rig.hand), before[3], "an unrelated bone");
        step(&mut app, 2.0);

        // The clip writes a new frame; the death pose stays on top of the
        // pose the body died in.
        let pressed = [rig.hips, rig.thigh].map(|e| transform(&app, e));
        app.world_mut()
            .get_mut::<Transform>(rig.hips)
            .expect("spawned")
            .rotation = Quat::IDENTITY;
        step(&mut app, 0.1);
        assert_eq!([rig.hips, rig.thigh].map(|e| transform(&app, e)), pressed);

        app.world_mut().entity_mut(rig.body).remove::<Dying>();
        step(&mut app, 0.1);
        let after = [rig.model, rig.hips, rig.thigh, rig.hand].map(|e| transform(&app, e));
        assert_eq!(before, after);
    }

    #[test]
    fn a_soft_leg_wobbles_its_shin_and_no_other_bone() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        let body = world.spawn((Maimed, Transform::default())).id();
        let model = world
            .spawn((
                DeathRig::new(Rig::Stalker),
                Transform::default(),
                ChildOf(body),
            ))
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
        world
            .run_system_once(move |mut commands: Commands, rigs: RigTree| {
                tag_role_bones(&mut commands, model, &rigs);
            })
            .expect("tags the rig");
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
