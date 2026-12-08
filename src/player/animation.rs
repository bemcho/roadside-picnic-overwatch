//! Skeletal animation of the stalker: walk, run, crouch, crawl and jump phases
//! baked into the rigged model (see `tools/rig_stalker.py`), cross-faded by
//! gait. Crawling also pitches the whole body face-down onto the ground. A rig
//! built with coat bones (`--coat`) keeps them out of the clips: the skirt
//! swings with the stalker's motion and the wind. The soldier rig has none.

mod death_rig;
mod dying;
pub(super) mod feet;
mod idle;
mod pickup;

use std::f32::consts::TAU;
use std::time::Duration;

use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use crate::assets::{PreloadedAssets, STALKER_MODEL};
use crate::states::InGamePhase;
use crate::world::Wind;

use super::actions::RollDirection;
use death_rig::EffortSpine;
pub(super) use death_rig::pose_effort_spine;
pub(crate) use death_rig::{
    DeathPoseSystems, DeathRig, Rig, capture_dying_rigs, limp_maimed, pose_dying_bones,
    pose_dying_rigs, tag_death_rig,
};
pub(crate) use dying::{DeathClock, DeathMotion, Dying};
pub(super) use feet::{plant_stalker_feet, remember_stalker_pose};
pub(super) use pickup::pose_pickup_hand;

/// How the stalker is moving; selects the animation clip.
///
/// The discriminants are the marks a trail point carries (`TrailMark`), so they
/// are part of the save-free wire between Red and his follower: keep them when
/// adding a gait.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gait {
    #[default]
    Idle = 0,
    Walk = 1,
    Run = 2,
    CrouchIdle = 3,
    CrouchWalk = 4,
    Jump = 5,
    /// Crawling along the ground.
    Crawl = 6,
    /// Lying still, ready to crawl.
    Prone = 7,
    /// Scrambling up a solid: the crawl clip, upright.
    Climb = 8,
}

impl Gait {
    /// The gait a trail point's mark names: `gait as u32` where Red's gait is
    /// written, and `Walk` for a mark that names none.
    pub(crate) fn from_mark(mark: u32) -> Gait {
        match mark {
            0 => Self::Idle,
            1 => Self::Walk,
            2 => Self::Run,
            3 => Self::CrouchIdle,
            4 => Self::CrouchWalk,
            5 => Self::Jump,
            6 => Self::Crawl,
            7 => Self::Prone,
            8 => Self::Climb,
            _ => Self::Walk,
        }
    }

    pub(crate) fn is_prone(self) -> bool {
        matches!(self, Self::Crawl | Self::Prone)
    }

    /// Under way: anything but standing or lying still. What a crawling
    /// shimmer takes.
    pub(crate) fn is_moving(self) -> bool {
        !matches!(self, Self::Idle | Self::CrouchIdle | Self::Prone)
    }

    /// The clip showing this gait; lying still holds the crawl pose, and
    /// climbing plays the crawl standing up.
    fn clip(self) -> Self {
        match self {
            Self::Prone | Self::Climb => Self::Crawl,
            gait => gait,
        }
    }
}

/// Presentation-only poses: airborne phases never change the gameplay gait.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pose {
    Gait(Gait),
    Fall,
    Land,
    Roll(RollDirection),
    Pickup,
    WarmupSquat,
}

impl From<Gait> for Pose {
    fn from(gait: Gait) -> Self {
        Self::Gait(gait)
    }
}

impl Pose {
    fn clip(self) -> Self {
        match self {
            Self::Gait(gait) => Self::Gait(gait.clip()),
            Self::WarmupSquat => Self::Gait(Gait::CrouchIdle),
            pose => pose,
        }
    }
}

fn visual_pose(locomotion: &super::Locomotion) -> Pose {
    use super::actions::{JumpPose, Posture};
    if let Some(roll) = locomotion.roll {
        return Pose::Roll(roll.pose);
    }
    if locomotion.pickup.is_some() {
        return Pose::Pickup;
    }
    if locomotion.gait == Gait::Jump {
        match locomotion.posture {
            Posture::Crouching => return Pose::Gait(Gait::CrouchIdle),
            Posture::Prone => return Pose::Gait(Gait::Prone),
            Posture::Standing => {}
        }
    }
    match (locomotion.gait, locomotion.jump_pose) {
        (Gait::Jump, JumpPose::Falling) => Pose::Fall,
        (Gait::Idle | Gait::Walk | Gait::Run, JumpPose::Landing { .. }) => Pose::Land,
        (gait, _) => Pose::Gait(gait),
    }
}

/// The graph's clip order; source clips are resolved by name, not glTF index.
const CLIPS: [Pose; 14] = [
    Pose::Gait(Gait::Crawl),
    Pose::Gait(Gait::Idle),
    Pose::Gait(Gait::Jump),
    Pose::Gait(Gait::Run),
    Pose::Gait(Gait::Walk),
    Pose::Gait(Gait::CrouchIdle),
    Pose::Gait(Gait::CrouchWalk),
    Pose::Fall,
    Pose::Land,
    Pose::Roll(RollDirection::Forward),
    Pose::Roll(RollDirection::Back),
    Pose::Roll(RollDirection::Left),
    Pose::Roll(RollDirection::Right),
    Pose::Pickup,
];

fn required_clip_names() -> &'static [&'static str] {
    &[
        "Crawl",
        "Idle",
        "Jump",
        "Run",
        "Walk",
        "CrouchIdle",
        "CrouchWalk",
        "JumpFall",
        "JumpLand",
        "Roll",
        "RollBack",
        "RollLeft",
        "RollRight",
        "Pickup",
    ]
}

fn resolve_named_clips(file: &Gltf) -> Result<[Handle<AnimationClip>; CLIPS.len()], String> {
    let clips = required_clip_names()
        .iter()
        .map(|&name| {
            file.named_animations
                .get(name)
                .cloned()
                .ok_or_else(|| format!("{STALKER_MODEL} is missing the required clip {name:?}"))
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(clips.try_into().expect("one handle per required pose"))
}

fn advance_stride_phase(phase: f32, gait: Gait, displacement: Vec2, forward: Vec2) -> f32 {
    // The player-only clips in rig_stalker.py cover these ground distances.
    let cycle = match gait {
        Gait::Walk => 1.5,
        Gait::Run => 2.7,
        Gait::CrouchWalk => 0.9,
        Gait::Crawl => 0.7 * (40.0 / 30.0),
        _ => return phase,
    };
    let distance = displacement.length();
    if !distance.is_finite() {
        return phase;
    }
    let direction = if displacement.dot(forward) < 0.0 {
        -1.0
    } else {
        1.0
    };
    (phase + direction * distance / cycle).rem_euclid(1.0)
}

/// Forward pitch of the body when prone, short of flat so the crawl pose's
/// knees and elbows don't dig into the ground.
const PRONE_PITCH: f32 = 82.0_f32.to_radians();

/// How the prone body sits relative to the player's origin, in meters: raised
/// off the ground by its chest depth and pulled back so the hips, not the
/// feet, sit over the origin.
const PRONE_LIFT: f32 = 0.22;
const PRONE_PULL_BACK: f32 = 0.85;

/// How quickly the body drops prone or gets up, per second.
const PITCH_RATE: f32 = 7.0;

/// Cross-fade time between clips.
const BLEND: Duration = Duration::from_millis(180);

/// Coat swing, in radians, per m/s of air against the stalker.
const COAT_DRAG: f32 = 0.06;
/// The coat swings at most this far from hanging straight, in radians.
const COAT_LIMIT: f32 = 0.6;
/// How quickly the coat follows the air, per second.
const COAT_RATE: f32 = 6.0;

/// The stalker's animation graph and the node playing each [`Gait`].
#[derive(Resource)]
pub(super) struct StalkerAnimations {
    file: Handle<Gltf>,
    graph: Option<Handle<AnimationGraph>>,
    nodes: Vec<(Pose, AnimationNodeIndex, Handle<AnimationClip>)>,
    invalid: bool,
}

impl StalkerAnimations {
    fn track(&self, gait: impl Into<Pose>) -> Option<(AnimationNodeIndex, &Handle<AnimationClip>)> {
        let gait = gait.into();
        self.nodes
            .iter()
            .find_map(|(g, node, clip)| (*g == gait).then_some((*node, clip)))
    }

    fn node(&self, gait: impl Into<Pose>) -> Option<AnimationNodeIndex> {
        self.track(gait).map(|(node, _)| node)
    }
}

/// An action or physical simulation temporarily owns the player's pose.
#[derive(Component)]
pub(crate) struct ExclusiveAvatarPose;

/// Points from the player's model child to the gait driving it.
#[derive(Component)]
pub(super) struct StalkerModel {
    player: Entity,
    /// Current forward pitch of the body, in radians.
    pitch: f32,
}

impl StalkerModel {
    pub fn new(player: Entity) -> Self {
        Self { player, pitch: 0.0 }
    }
}

/// One link of a trench-coat chain. Its bone points down to the hem: turning
/// about local +X swings the hem back, about local +Z to the stalker's right.
#[derive(Component)]
pub(super) struct CoatBone {
    player: Entity,
    rest: Quat,
    /// How much of the swing this link takes; the lower link adds to the upper.
    reach: f32,
    phase: f32,
    /// Current swing: back (+x) or forward, right (+y) or left.
    swing: Vec2,
}

/// The animation player inside the stalker's model, and the gait it shows.
#[derive(Component)]
pub(super) struct StalkerAnimator {
    idle: idle::IdleVariation,
    player: Entity,
    shown: Pose,
    phase: f32,
    previous_position: Option<Vec2>,
}

#[derive(Component)]
pub(super) struct PendingStalkerAnimator {
    player: Entity,
    previous_position: Option<Vec2>,
}

#[derive(Component)]
pub(super) struct HeldStalkerTransitions(AnimationTransitions);

pub(super) type StalkerTransitions<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static StalkerAnimator,
        Has<AnimationGraphHandle>,
        Option<&'static AnimationTransitions>,
        Option<&'static HeldStalkerTransitions>,
    ),
>;

type HeldPoseOwners<'w, 's> = Query<'w, 's, (), Or<(With<Dying>, With<ExclusiveAvatarPose>)>>;

/// Bevy advances transitions even when a player is paused or has no graph.
pub(super) fn synchronize_stalker_transitions(
    mut commands: Commands,
    phase: Res<State<InGamePhase>>,
    animations: Res<StalkerAnimations>,
    held_pose: HeldPoseOwners,
    animators: StalkerTransitions,
) {
    for (entity, animator, graph, transitions, held) in &animators {
        let suspend = *phase.get() != InGamePhase::Running
            || held_pose.contains(animator.player)
            || !graph
            || animations.invalid;
        if suspend {
            if let Some(transitions) = transitions {
                let mut entity = commands.entity(entity);
                if held.is_none() {
                    entity.insert(HeldStalkerTransitions(transitions.clone()));
                }
                entity.remove::<AnimationTransitions>();
            }
        } else if let Some(held) = held {
            commands
                .entity(entity)
                .remove::<HeldStalkerTransitions>()
                .insert(held.0.clone());
        }
    }
}

pub(super) fn load_stalker_animations(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    mut preloaded: ResMut<PreloadedAssets>,
) {
    let file: Handle<Gltf> = asset_server.load(STALKER_MODEL);
    preloaded.0.push(file.clone().untyped());
    commands.insert_resource(StalkerAnimations {
        file,
        graph: None,
        nodes: Vec::new(),
        invalid: false,
    });
}

/// Finds the model's animation player and coat once its glTF scene has spawned.
#[allow(
    clippy::too_many_arguments,
    reason = "One observer wires up the whole rig"
)]
pub(super) fn attach_stalker_animator(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    models: Query<&StalkerModel>,
    children: Query<&Children>,
    names: Query<&Name>,
    transforms: Query<&Transform>,
    transform_helper: TransformHelper,
    players: Query<(), With<AnimationPlayer>>,
) {
    let Ok(model) = models.get(ready.entity) else {
        return;
    };
    for entity in children.iter_descendants(ready.entity) {
        let (Ok(name), Ok(rest)) = (names.get(entity), transforms.get(entity)) else {
            continue;
        };
        // The shared NPC rigs never get the stalker's effort overlay.
        if name.as_str() == "spine" {
            commands.entity(entity).insert(EffortSpine::default());
        }
        if let Some(link) = name.as_str().strip_prefix("Coat") {
            commands.entity(entity).insert(CoatBone {
                player: model.player,
                rest: rest.rotation,
                reach: if link.ends_with(".2") { 0.6 } else { 1.0 },
                phase: link.len() as f32 * 1.3,
                swing: Vec2::ZERO,
            });
        }
    }
    let feet = feet::bind_feet(ready.entity, &children, &names, &transform_helper);
    let arm = pickup::bind_arm(ready.entity, &children, &names);
    if feet.is_none() {
        warn!("The stalker's leg bones could not be bound for foot placement");
    }
    for entity in children.iter_descendants(ready.entity) {
        if players.contains(entity) {
            let mut animator = commands.entity(entity);
            animator.insert(PendingStalkerAnimator {
                player: model.player,
                previous_position: transforms
                    .get(model.player)
                    .ok()
                    .map(|transform| transform.translation.xz()),
            });
            if let Some(feet) = &feet {
                animator.insert(feet.clone());
            }
            if let Some(arm) = arm {
                animator.insert(arm);
            }
            #[cfg(not(target_arch = "wasm32"))]
            {
                let (player, model_entity) = (model.player, ready.entity);
                commands.queue(move |world: &mut World| {
                    super::ragdoll::bind_playable_rig(world, player, model_entity, entity);
                });
            }
        }
    }
}

/// Builds the graph from the loaded names and refreshes it after a glTF reload.
pub(super) fn prepare_stalker_animations(
    mut commands: Commands,
    mut animations: ResMut<StalkerAnimations>,
    files: Res<Assets<Gltf>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut pending: Query<(Entity, &PendingStalkerAnimator, &mut AnimationPlayer)>,
) {
    if animations.graph.is_none() && pending.is_empty() && !animations.invalid {
        return;
    }
    let files_changed = files.is_changed();
    if animations.invalid && !files_changed {
        return;
    }
    if animations.graph.is_none() || files_changed {
        let Some(file) = files.get(&animations.file) else {
            return;
        };
        let clips = match resolve_named_clips(file) {
            Ok(clips) => clips,
            Err(message) => {
                if !animations.invalid {
                    error!("{message}");
                    if let Some(graph) = &animations.graph {
                        graphs
                            .insert(graph.id(), AnimationGraph::new())
                            .expect("the stalker graph is held by StalkerAnimations");
                    }
                }
                animations.invalid = true;
                return;
            }
        };
        let changed = animations.graph.is_none()
            || animations.invalid
            || animations
                .nodes
                .iter()
                .map(|(_, _, clip)| clip.id())
                .ne(clips.iter().map(Handle::id));
        if changed {
            let (graph, nodes) = AnimationGraph::from_clips(clips.iter().cloned());
            if let Some(existing) = &animations.graph {
                graphs
                    .insert(existing.id(), graph)
                    .expect("the stalker graph is held by StalkerAnimations");
            } else {
                animations.graph = Some(graphs.add(graph));
            }
            animations.nodes = CLIPS
                .into_iter()
                .zip(nodes)
                .zip(clips)
                .map(|((gait, node), clip)| (gait, node, clip))
                .collect();
            animations.invalid = false;
        }
    }
    let Some(graph) = animations.graph.clone() else {
        return;
    };
    for (entity, pending, mut player) in &mut pending {
        let mut transitions = AnimationTransitions::new();
        if let Some(idle) = animations.node(Gait::Idle) {
            transitions.play(&mut player, idle, Duration::ZERO).repeat();
        }
        commands
            .entity(entity)
            .remove::<PendingStalkerAnimator>()
            .insert((
                AnimationGraphHandle(graph.clone()),
                transitions,
                StalkerAnimator {
                    idle: Default::default(),
                    player: pending.player,
                    shown: Gait::Idle.into(),
                    phase: 0.0,
                    previous_position: pending.previous_position,
                },
            ));
    }
}

pub(super) type AnimationOwners<'w, 's> = Query<
    'w,
    's,
    (
        &'static super::Locomotion,
        &'static super::Player,
        &'static Transform,
        Has<Dying>,
        Has<super::Driving>,
        Has<crate::world::Slung>,
        Has<ExclusiveAvatarPose>,
        Option<&'static super::MoveOrder>,
    ),
>;

/// Cross-fades by gait and advances locomotion only by accepted ground travel.
pub(super) fn animate_stalker(
    time: Res<Time>,
    animations: Res<StalkerAnimations>,
    clips: Res<Assets<AnimationClip>>,
    owners: AnimationOwners,
    keys: Option<Res<ButtonInput<KeyCode>>>,
    scene: Option<Res<State<crate::states::CutScene>>>,
    mut animators: Query<(
        &mut StalkerAnimator,
        &mut AnimationPlayer,
        Option<&mut AnimationTransitions>,
        Has<AnimationGraphHandle>,
    )>,
) {
    let wants_movement = keys.as_ref().is_some_and(|keys| {
        keys.any_pressed([KeyCode::KeyW, KeyCode::KeyA, KeyCode::KeyS, KeyCode::KeyD])
            || RollDirection::pressed(keys).is_some()
    });
    let in_scene = scene
        .as_ref()
        .is_some_and(|scene| *scene.get() != crate::states::CutScene::Off);
    for (mut animator, mut animation_player, transitions, graph) in &mut animators {
        let Ok((locomotion, player, transform, dying, driving, slung, exclusive, order)) =
            owners.get(animator.player)
        else {
            continue;
        };
        let at = transform.translation.xz();
        let displacement = animator
            .previous_position
            .replace(at)
            .map_or(Vec2::ZERO, |previous| at - previous);
        let base_pose = visual_pose(locomotion);
        let quiet = graph
            && transitions.is_some()
            && !animations.invalid
            && !dying
            && !driving
            && !slung
            && !exclusive
            && !in_scene
            && !wants_movement
            && !order.is_some_and(super::MoveOrder::has_waypoints)
            && locomotion.grounded
            && locomotion.action == super::actions::AvatarAction::Free
            && base_pose == Pose::Gait(Gait::Idle);
        animator.idle.advance(quiet, time.delta_secs());
        if dying || driving || slung || exclusive {
            continue;
        }
        let dt = time.delta_secs();
        let fastest = player
            .run_speed
            .max(player.walk_speed)
            .max(player.crawl_speed);
        let max_step = (fastest * dt * 2.0 + 0.2).min(2.0);
        let accepted = if dt > 0.0 && displacement.length() <= max_step {
            displacement
        } else {
            Vec2::ZERO
        };
        let gait = locomotion.gait;
        let suspended = !graph || transitions.is_none() || animations.invalid;
        if !suspended
            && animator.shown == Pose::Gait(Gait::Climb)
            && gait != Gait::Climb
            && let Some((node, clip)) = animations.track(Gait::Crawl)
            && let (Some(active), Some(clip)) = (animation_player.animation(node), clips.get(clip))
            && clip.duration() > 0.0
        {
            animator.phase = (active.seek_time() / clip.duration()).rem_euclid(1.0);
        }
        let forward = (transform.rotation * Vec3::Z).xz().normalize_or_zero();
        animator.phase = advance_stride_phase(
            animator.phase,
            gait,
            accepted / super::effort::stride_scale(locomotion.effort),
            forward,
        );
        if suspended {
            continue;
        }
        let Some(mut transitions) = transitions else {
            continue;
        };
        let cancel_squat = std::mem::take(&mut animator.idle.cancel_squat);
        let pose = if animator.idle.squat_lowered() {
            Pose::WarmupSquat
        } else {
            base_pose
        };
        if pose != animator.shown || cancel_squat {
            let Some(node) = animations.node(pose.clip()) else {
                continue;
            };
            let clip = if pose.clip() == animator.shown.clip() && !cancel_squat {
                animation_player.animation_mut(node)
            } else {
                // On entering crouch the short collider is already active.
                // Do not carry the standing silhouette through an obstruction.
                let entering_crouch =
                    matches!(pose, Pose::Gait(Gait::CrouchIdle | Gait::CrouchWalk))
                        && !matches!(
                            animator.shown,
                            Pose::Gait(Gait::CrouchIdle | Gait::CrouchWalk)
                        );
                let exclusive_pose = matches!(pose, Pose::Roll(_) | Pose::Pickup)
                    || matches!(animator.shown, Pose::Roll(_) | Pose::Pickup);
                if entering_crouch || exclusive_pose || cancel_squat {
                    animation_player.stop_all();
                    *transitions = AnimationTransitions::new();
                }
                let blend = if entering_crouch || exclusive_pose || cancel_squat {
                    Duration::ZERO
                } else if pose == Pose::WarmupSquat || animator.shown == Pose::WarmupSquat {
                    idle::SQUAT_BLEND
                } else if matches!(pose, Pose::Fall | Pose::Land | Pose::Gait(Gait::Jump)) {
                    Duration::from_millis(60)
                } else {
                    BLEND
                };
                Some(transitions.play(&mut animation_player, node, blend))
            };
            if let Some(clip) = clip {
                if !matches!(
                    pose,
                    Pose::Gait(Gait::Jump) | Pose::Fall | Pose::Land | Pose::Roll(_) | Pose::Pickup
                ) {
                    clip.repeat();
                }
                clip.set_speed(match pose {
                    Pose::Gait(Gait::Idle | Gait::CrouchIdle | Gait::Jump | Gait::Climb)
                    | Pose::Fall => 1.0,
                    _ => 0.0,
                });
            }
            animator.shown = pose;
        }
        // Landing follows the controller's actual grounded clock, including
        // after culling. It never controls displacement or consumes input.
        if pose == Pose::Land
            && let super::actions::JumpPose::Landing { age } = locomotion.jump_pose
            && let Some((node, clip)) = animations.track(Pose::Land)
            && let (Some(active), Some(clip)) =
                (animation_player.animation_mut(node), clips.get(clip))
        {
            active.set_seek_time(age.clamp(0.0, clip.duration()));
        }
        // Authoritative clocks also restore the exact pose after culling.
        let action_age = match pose {
            Pose::Roll(_) => locomotion.roll.map(|roll| roll.clip_time()),
            Pose::Pickup => locomotion.pickup.map(|pickup| pickup.elapsed),
            _ => None,
        };
        if let Some(age) = action_age
            && let Some((node, clip)) = animations.track(pose)
            && let (Some(active), Some(clip)) =
                (animation_player.animation_mut(node), clips.get(clip))
        {
            active.set_seek_time(age.clamp(0.0, clip.duration()));
        }
        // Keep fading locomotion clips in the same distance phase.
        for gait in [Gait::Walk, Gait::Run, Gait::CrouchWalk] {
            if let Some((node, clip)) = animations.track(gait)
                && let Some(active) = animation_player.animation_mut(node)
            {
                active.set_speed(0.0);
                if let Some(clip) = clips.get(clip) {
                    active.set_seek_time(animator.phase * clip.duration());
                }
            }
        }
        if let Some((node, clip)) = animations.track(Gait::Crawl)
            && let Some(active) = animation_player.animation_mut(node)
        {
            if gait == Gait::Climb {
                active.set_speed(1.0);
            } else {
                active.set_speed(0.0);
                if matches!(gait, Gait::Crawl | Gait::Prone)
                    && let Some(clip) = clips.get(clip)
                {
                    active.set_seek_time(animator.phase * clip.duration());
                }
            }
        }
    }
}

/// Tips the body face-down while crawling and stands it back up otherwise.
pub(super) fn pose_stalker_body(
    time: Res<Time>,
    gaits: Query<&super::Locomotion, Without<ExclusiveAvatarPose>>,
    mut models: Query<(&mut StalkerModel, &mut Transform)>,
) {
    for (mut model, mut transform) in &mut models {
        let Ok(locomotion) = gaits.get(model.player) else {
            continue;
        };
        let target = if matches!(
            visual_pose(locomotion),
            Pose::Gait(Gait::Crawl | Gait::Prone)
        ) {
            PRONE_PITCH
        } else {
            0.0
        };
        let blend = 1.0 - (-PITCH_RATE * time.delta_secs()).exp();
        if matches!(
            visual_pose(locomotion),
            Pose::Gait(Gait::CrouchIdle | Gait::CrouchWalk) | Pose::Roll(_) | Pose::Pickup
        ) {
            model.pitch = 0.0;
        } else {
            model.pitch += (target - model.pitch) * blend;
        }
        let down = model.pitch / PRONE_PITCH;
        // Pitching about +X tips the head toward +Z, where the model faces.
        transform.rotation = Quat::from_rotation_x(model.pitch);
        transform.translation = Vec3::new(0.0, PRONE_LIFT * down, -PRONE_PULL_BACK * down);
    }
}

/// Swings the coat's skirt back against the air the stalker moves through,
/// sideways in a crosswind, with a flap in each stride and a flutter in gusts.
pub(super) fn swing_coat(
    time: Res<Time>,
    wind: Res<Wind>,
    stalkers: Query<(&Transform, &super::Locomotion), Without<ExclusiveAvatarPose>>,
    mut bones: Query<(&mut CoatBone, &mut Transform), Without<super::Locomotion>>,
) {
    let blend = 1.0 - (-COAT_RATE * time.delta_secs()).exp();
    for (mut bone, mut pose) in &mut bones {
        let Ok((body, locomotion)) = stalkers.get(bone.player) else {
            continue;
        };
        let target = if matches!(
            visual_pose(locomotion),
            Pose::Gait(Gait::Crawl | Gait::Prone)
        ) {
            Vec2::ZERO
        } else {
            let air = wind.velocity - locomotion.planar_velocity;
            // The model faces +Z, with its right hand toward -X.
            let forward = (body.rotation * Vec3::Z).xz();
            let right = (body.rotation * Vec3::NEG_X).xz();
            let speed = locomotion.planar_velocity.length();
            let stride = 0.03 * speed.min(6.0) * (wind.seconds * TAU * 1.6 + bone.phase).sin();
            let flutter = 0.08 * wind.gust * (wind.seconds * 7.0 + bone.phase).sin();
            Vec2::new(-air.dot(forward), air.dot(right)) * COAT_DRAG + Vec2::new(stride, flutter)
        };
        let swing = bone.swing;
        bone.swing = swing.lerp(target.clamp_length_max(COAT_LIMIT), blend);
        let swing = bone.swing * bone.reach;
        pose.rotation = bone.rest * Quat::from_rotation_x(swing.x) * Quat::from_rotation_z(swing.y);
    }
}

pub(super) fn pause_stalker_animation(
    mut players: Query<&mut AnimationPlayer, With<StalkerAnimator>>,
) {
    for mut player in &mut players {
        player.pause_all();
    }
}

pub(super) fn resume_stalker_animation(
    held_pose: HeldPoseOwners,
    mut players: Query<(&StalkerAnimator, &mut AnimationPlayer)>,
) {
    for (animator, mut player) in &mut players {
        if !held_pose.contains(animator.player) {
            player.resume_all();
        }
    }
}

/// Capture one actual raw idle sample before foot/effort overlays. The same
/// idle clock is used when handing the final recovery pose back to animation.
#[cfg(not(target_arch = "wasm32"))]
pub(super) fn evaluated_idle_time(world: &World, entity: Entity) -> Option<f32> {
    let animator = world.get::<StalkerAnimator>(entity)?;
    if animator.shown != Pose::Gait(Gait::Idle)
        || world.get::<AnimationGraphHandle>(entity).is_none()
    {
        return None;
    }
    let animations = world.get_resource::<StalkerAnimations>()?;
    let node = animations.node(Gait::Idle)?;
    let player = world.get::<AnimationPlayer>(entity)?;
    let active = player.animation(node)?;
    (active.seek_time() > 0.03 && active.weight() >= 0.999).then_some(active.seek_time())
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn stop_for_physical_pose(world: &mut World, entity: Entity) {
    if let Some(mut animator) = world.get_mut::<AnimationPlayer>(entity) {
        animator.stop_all();
    }
    world
        .entity_mut(entity)
        .remove::<(AnimationTransitions, HeldStalkerTransitions)>();
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn resume_from_physical_pose(world: &mut World, entity: Entity, time: f32) {
    let idle = world
        .get_resource::<StalkerAnimations>()
        .and_then(|animations| animations.node(Gait::Idle));
    let Some(idle) = idle else { return };
    if let Some(mut player) = world.get_mut::<AnimationPlayer>(entity) {
        let mut transitions = AnimationTransitions::new();
        player.stop_all();
        transitions
            .play(&mut player, idle, Duration::ZERO)
            .repeat()
            .set_seek_time(time);
        if let Some(mut animator) = world.get_mut::<StalkerAnimator>(entity) {
            animator.shown = Gait::Idle.into();
            animator.previous_position = None;
        }
        world.entity_mut(entity).insert(transitions);
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub(super) fn clear_model_pitch(world: &mut World, entity: Entity) {
    if let Some(mut model) = world.get_mut::<StalkerModel>(entity) {
        model.pitch = 0.0;
    }
    if let Some(mut transform) = world.get_mut::<Transform>(entity) {
        transform.rotation = Quat::IDENTITY;
        transform.translation = Vec3::ZERO;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clip_file() -> (Gltf, [Handle<AnimationClip>; CLIPS.len()]) {
        let mut clips = Assets::<AnimationClip>::default();
        let wanted = std::array::from_fn(|_| clips.add(AnimationClip::default()));
        let extra = clips.add(AnimationClip::default());
        let mut file = Gltf {
            scenes: vec![],
            named_scenes: default(),
            meshes: vec![],
            named_meshes: default(),
            materials: vec![],
            named_materials: default(),
            nodes: vec![],
            named_nodes: default(),
            skins: vec![],
            named_skins: default(),
            default_scene: None,
            animations: vec![
                extra,
                wanted[3].clone(),
                wanted[2].clone(),
                wanted[4].clone(),
                wanted[0].clone(),
                wanted[1].clone(),
            ],
            named_animations: default(),
            source: None,
        };
        for (&name, clip) in required_clip_names().iter().zip(wanted.iter()) {
            file.named_animations.insert(name.into(), clip.clone());
        }
        (file, wanted)
    }

    #[test]
    fn avatar_actions_visual_phases_follow_controller_without_changing_gait() {
        use super::super::actions::{JumpPose, Posture};
        let mut locomotion = super::super::Locomotion {
            gait: Gait::Jump,
            jump_pose: JumpPose::Rising,
            ..default()
        };
        assert_eq!(visual_pose(&locomotion), Pose::Gait(Gait::Jump));
        locomotion.jump_pose = JumpPose::Falling;
        assert_eq!(visual_pose(&locomotion), Pose::Fall);
        locomotion.posture = Posture::Crouching;
        assert_eq!(visual_pose(&locomotion), Pose::Gait(Gait::CrouchIdle));
        locomotion.posture = Posture::Prone;
        assert_eq!(visual_pose(&locomotion), Pose::Gait(Gait::Prone));
        locomotion.posture = Posture::Standing;
        locomotion.gait = Gait::Run;
        locomotion.jump_pose = JumpPose::Landing { age: 0.03 };
        assert_eq!(visual_pose(&locomotion), Pose::Land);
        assert_eq!(locomotion.gait, Gait::Run);
        locomotion.gait = Gait::CrouchIdle;
        assert_eq!(visual_pose(&locomotion), Pose::Gait(Gait::CrouchIdle));
        assert!(!locomotion.gait.is_moving());
        assert!(!locomotion.gait.is_prone());
        let phase = advance_stride_phase(0.1, Gait::CrouchWalk, Vec2::Y * 0.18, Vec2::Y);
        assert!((phase - 0.3).abs() < 1e-5);
    }

    #[test]
    fn avatar_roll_four_poses_map_to_the_four_authored_names() {
        for (direction, name) in [
            (RollDirection::Forward, "Roll"),
            (RollDirection::Back, "RollBack"),
            (RollDirection::Left, "RollLeft"),
            (RollDirection::Right, "RollRight"),
        ] {
            let motion = super::super::Locomotion {
                roll: Some(direction.start(Vec2::Y)),
                ..default()
            };
            let pose = visual_pose(&motion);
            assert_eq!(pose, Pose::Roll(direction));
            let index = CLIPS.iter().position(|&clip| clip == pose).unwrap();
            assert_eq!(required_clip_names()[index], name);
        }
    }

    #[test]
    fn avatar_clips_resolve_by_name_after_insertion() {
        let (file, wanted) = clip_file();
        let resolved = resolve_named_clips(&file).expect("all required clips are present");
        assert_eq!(resolved, wanted);
    }

    #[test]
    fn avatar_clips_missing_name() {
        let (mut file, _) = clip_file();
        file.named_animations.remove("Run");
        let result = resolve_named_clips(&file);
        assert!(
            result.is_err(),
            "a missing Run must not select another clip"
        );
        assert!(result.unwrap_err().contains("Run"));
    }

    #[test]
    fn avatar_clips_attach_when_the_gltf_arrives() {
        use bevy::animation::graph::AnimationNodeType;

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<Assets<Gltf>>()
            .init_resource::<Assets<AnimationGraph>>()
            .add_systems(Update, prepare_stalker_animations);
        let file = app.world().resource::<Assets<Gltf>>().reserve_handle();
        app.insert_resource(StalkerAnimations {
            file: file.clone(),
            graph: None,
            nodes: vec![],
            invalid: false,
        });
        let owner = app.world_mut().spawn_empty().id();
        let entity = app
            .world_mut()
            .spawn((
                AnimationPlayer::default(),
                PendingStalkerAnimator {
                    player: owner,
                    previous_position: None,
                },
            ))
            .id();

        app.update();
        assert!(app.world().get::<PendingStalkerAnimator>(entity).is_some());
        assert!(app.world().get::<AnimationGraphHandle>(entity).is_none());

        let (gltf, wanted) = clip_file();
        app.world_mut()
            .resource_mut::<Assets<Gltf>>()
            .insert(file.id(), gltf)
            .expect("reserved asset handle");
        app.update();

        let world = app.world();
        assert!(world.get::<PendingStalkerAnimator>(entity).is_none());
        let graph_handle = &world.get::<AnimationGraphHandle>(entity).unwrap().0;
        let graph = world
            .resource::<Assets<AnimationGraph>>()
            .get(graph_handle)
            .unwrap();
        let animations = world.resource::<StalkerAnimations>();
        for (gait, expected) in CLIPS.into_iter().zip(wanted) {
            let node = animations.node(gait).expect("gait node");
            let AnimationNodeType::Clip(actual) = &graph[node].node_type else {
                panic!("{gait:?} is not a clip");
            };
            assert_eq!(actual.id(), expected.id(), "{gait:?}");
        }
    }

    #[test]
    fn avatar_clips_refresh_names_when_the_gltf_is_reloaded() {
        use bevy::animation::graph::AnimationNodeType;

        let (gltf, wanted) = clip_file();
        let mut files = Assets::<Gltf>::default();
        let file = files.add(gltf);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(files)
            .init_resource::<Assets<AnimationGraph>>()
            .insert_resource(StalkerAnimations {
                file: file.clone(),
                graph: None,
                nodes: vec![],
                invalid: false,
            })
            .add_systems(Update, prepare_stalker_animations);
        app.world_mut().spawn((
            AnimationPlayer::default(),
            PendingStalkerAnimator {
                player: Entity::PLACEHOLDER,
                previous_position: None,
            },
        ));
        app.update();
        let run_node = app
            .world()
            .resource::<StalkerAnimations>()
            .node(Gait::Run)
            .expect("run node");

        {
            let mut files = app.world_mut().resource_mut::<Assets<Gltf>>();
            let mut gltf = files.get_mut(&file).expect("loaded glTF");
            gltf.named_animations
                .insert("Run".into(), wanted[0].clone());
            gltf.named_animations
                .insert("Crawl".into(), wanted[3].clone());
        }
        app.update();

        {
            let world = app.world();
            let animations = world.resource::<StalkerAnimations>();
            assert_eq!(animations.node(Gait::Run), Some(run_node));
            let graph = world
                .resource::<Assets<AnimationGraph>>()
                .get(animations.graph.as_ref().unwrap())
                .unwrap();
            let AnimationNodeType::Clip(run) = &graph[run_node].node_type else {
                panic!("Run is not a clip");
            };
            assert_eq!(run.id(), wanted[0].id(), "the graph retained the old index");
        }

        app.world_mut()
            .resource_mut::<Assets<Gltf>>()
            .get_mut(&file)
            .unwrap()
            .named_animations
            .remove("Run");
        app.update();
        {
            let world = app.world();
            let animations = world.resource::<StalkerAnimations>();
            assert!(
                animations.invalid,
                "missing clips must invalidate the graph"
            );
            let graph = world
                .resource::<Assets<AnimationGraph>>()
                .get(animations.graph.as_ref().unwrap())
                .unwrap();
            assert_eq!(graph.graph.node_count(), 1, "no stale clips may play");
        }

        app.world_mut()
            .resource_mut::<Assets<Gltf>>()
            .get_mut(&file)
            .unwrap()
            .named_animations
            .insert("Run".into(), wanted[0].clone());
        app.update();
        let animations = app.world().resource::<StalkerAnimations>();
        assert!(!animations.invalid, "a repaired glTF can animate again");
        let graph = app
            .world()
            .resource::<Assets<AnimationGraph>>()
            .get(animations.graph.as_ref().unwrap())
            .unwrap();
        let AnimationNodeType::Clip(run) = &graph[run_node].node_type else {
            panic!("Run did not recover");
        };
        assert_eq!(run.id(), wanted[0].id());
    }

    #[test]
    fn avatar_clips_recover_if_missing_clip_is_repaired_before_actor_returns() {
        let (mut gltf, wanted) = clip_file();
        gltf.named_animations.remove("Run");
        let mut files = Assets::<Gltf>::default();
        let file = files.add(gltf);
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(files)
            .init_resource::<Assets<AnimationGraph>>()
            .insert_resource(StalkerAnimations {
                file: file.clone(),
                graph: None,
                nodes: vec![],
                invalid: false,
            })
            .add_systems(Update, prepare_stalker_animations);
        let pending = app
            .world_mut()
            .spawn((
                AnimationPlayer::default(),
                PendingStalkerAnimator {
                    player: Entity::PLACEHOLDER,
                    previous_position: None,
                },
            ))
            .id();
        app.update();
        assert!(app.world().resource::<StalkerAnimations>().invalid);

        app.world_mut().despawn(pending);
        app.world_mut()
            .resource_mut::<Assets<Gltf>>()
            .get_mut(&file)
            .unwrap()
            .named_animations
            .insert("Run".into(), wanted[3].clone());
        app.update();
        let replacement = app
            .world_mut()
            .spawn((
                AnimationPlayer::default(),
                PendingStalkerAnimator {
                    player: Entity::PLACEHOLDER,
                    previous_position: None,
                },
            ))
            .id();
        app.update();
        assert!(
            app.world().get::<StalkerAnimator>(replacement).is_some(),
            "a repaired glTF must not leave the returning actor unanimated"
        );
    }

    #[test]
    fn avatar_clips_cadence_follows_accepted_distance_and_reversal() {
        let start = 0.1;
        let forward = Vec2::Y;
        let walk = advance_stride_phase(start, Gait::Walk, Vec2::Y * 0.3, forward);
        assert!((walk - 0.3).abs() < 1e-5, "{walk}");
        assert_eq!(
            advance_stride_phase(walk, Gait::Walk, Vec2::ZERO, forward),
            walk
        );
        let reverse = advance_stride_phase(walk, Gait::Walk, Vec2::NEG_Y * 0.15, forward);
        assert!((reverse - 0.2).abs() < 1e-5, "{reverse}");
        let running = advance_stride_phase(start, Gait::Run, Vec2::Y * 0.27, forward);
        assert!((running - 0.2).abs() < 1e-5, "{running}");
        for fps in [30, 60, 120] {
            let mut phase = start;
            for _ in 0..fps {
                phase =
                    advance_stride_phase(phase, Gait::Walk, Vec2::Y * (0.9 / fps as f32), forward);
            }
            assert!((phase - 0.7).abs() < 2e-5, "{fps} FPS: {phase}");
        }
    }

    #[test]
    fn avatar_clips_animator_uses_displacement_not_requested_velocity() {
        use bevy::time::TimeUpdateStrategy;

        let mut clips = Assets::<AnimationClip>::default();
        let handles: [Handle<AnimationClip>; CLIPS.len()] = std::array::from_fn(|_| {
            let mut clip = AnimationClip::default();
            clip.set_duration(1.0);
            clips.add(clip)
        });
        let (graph, nodes) = AnimationGraph::from_clips(handles.iter().cloned());
        let walk = nodes[4];
        let mut graphs = Assets::<AnimationGraph>::default();
        let graph = graphs.add(graph);
        let animations = StalkerAnimations {
            file: Handle::default(),
            graph: Some(graph.clone()),
            nodes: CLIPS
                .into_iter()
                .zip(nodes)
                .zip(handles)
                .map(|((gait, node), clip)| (gait, node, clip))
                .collect(),
            invalid: false,
        };
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )))
            .insert_resource(clips)
            .insert_resource(animations)
            .add_systems(Update, animate_stalker);
        let owner = app
            .world_mut()
            .spawn((
                super::super::Player::default(),
                super::super::Locomotion {
                    gait: Gait::Walk,
                    grounded: true,
                    planar_velocity: Vec2::Y * 4.0,
                    ..default()
                },
                Transform::default(),
            ))
            .id();
        let mut player = AnimationPlayer::default();
        let mut transitions = AnimationTransitions::new();
        transitions.play(&mut player, walk, Duration::ZERO).repeat();
        let animator = app
            .world_mut()
            .spawn((
                player,
                transitions,
                AnimationGraphHandle(graph),
                StalkerAnimator {
                    idle: Default::default(),
                    player: owner,
                    shown: Gait::Walk.into(),
                    phase: 0.0,
                    previous_position: None,
                },
            ))
            .id();
        app.update();
        app.world_mut()
            .get_mut::<Transform>(owner)
            .unwrap()
            .translation
            .z = 0.3;
        app.update();
        let seek = |app: &App| {
            app.world()
                .get::<AnimationPlayer>(animator)
                .unwrap()
                .animation(walk)
                .unwrap()
                .seek_time()
        };
        assert!(
            (seek(&app) - 0.2).abs() < 1e-5,
            "advanced by accepted travel"
        );
        app.update();
        assert!(
            (seek(&app) - 0.2).abs() < 1e-5,
            "a blocked foot does not cycle"
        );
        app.world_mut()
            .get_mut::<Transform>(owner)
            .unwrap()
            .translation
            .z = 0.15;
        app.update();
        assert!(
            (seek(&app) - 0.1).abs() < 1e-5,
            "backing up reverses the cycle"
        );
    }

    #[test]
    fn avatar_clips_follow_the_controllers_accepted_step_in_the_same_update() {
        let mut clips = Assets::<AnimationClip>::default();
        let handles: [Handle<AnimationClip>; CLIPS.len()] = std::array::from_fn(|_| {
            let mut clip = AnimationClip::default();
            clip.set_duration(1.0);
            clips.add(clip)
        });
        let (graph, nodes) = AnimationGraph::from_clips(handles.iter().cloned());
        let (idle, walk) = (nodes[1], nodes[4]);
        let mut graphs = Assets::<AnimationGraph>::default();
        let graph = graphs.add(graph);
        let animations = StalkerAnimations {
            file: Handle::default(),
            graph: Some(graph.clone()),
            nodes: CLIPS
                .into_iter()
                .zip(nodes)
                .zip(handles)
                .map(|((gait, node), clip)| (gait, node, clip))
                .collect(),
            invalid: false,
        };
        let terrain = crate::world::Terrain::new();
        let start = super::super::ground_position(&terrain, Vec3::ZERO);
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<ButtonInput<KeyCode>>()
            .insert_resource(State::new(InGamePhase::Running))
            .insert_resource(terrain)
            .insert_resource(clips)
            .insert_resource(animations)
            .add_systems(
                Update,
                (
                    super::super::move_player,
                    synchronize_stalker_transitions,
                    animate_stalker,
                )
                    .chain(),
            );
        app.world_mut().spawn(super::super::camera::stalker_orbit(
            std::f32::consts::PI,
            Vec3::ZERO,
        ));
        let owner = app
            .world_mut()
            .spawn((
                super::super::Player::default(),
                super::super::Locomotion {
                    grounded: true,
                    ..default()
                },
                Transform::from_translation(start),
            ))
            .id();
        let mut player = AnimationPlayer::default();
        let mut transitions = AnimationTransitions::new();
        transitions.play(&mut player, idle, Duration::ZERO).repeat();
        let animator = app
            .world_mut()
            .spawn((
                player,
                transitions,
                AnimationGraphHandle(graph),
                StalkerAnimator {
                    idle: Default::default(),
                    player: owner,
                    shown: Gait::Idle.into(),
                    phase: 0.0,
                    previous_position: Some(start.xz()),
                },
            ))
            .id();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(1.0 / 60.0));
        app.world_mut().run_schedule(Update);

        let distance = start.xz().distance(
            app.world()
                .get::<Transform>(owner)
                .unwrap()
                .translation
                .xz(),
        );
        assert!(distance > 0.0, "the controller moved immediately");
        let phase = app
            .world()
            .get::<AnimationPlayer>(animator)
            .unwrap()
            .animation(walk)
            .expect("walking started")
            .seek_time();
        assert!((phase - distance / 1.5).abs() < 1e-5, "{phase}, {distance}");
    }

    #[test]
    fn avatar_clips_shared_npc_rigs_keep_their_existing_clip_indices() {
        use crate::assets::{GUARDS, TOWNSFOLK};
        use bevy::gltf::gltf::Gltf as GltfDocument;

        for path in GUARDS.into_iter().chain(TOWNSFOLK) {
            let bytes = std::fs::read(std::path::Path::new("assets").join(path))
                .expect("shared rig is present");
            let gltf = GltfDocument::from_slice_without_validation(&bytes).expect("a GLB");
            let names: Vec<_> = gltf
                .animations()
                .map(|animation| animation.name())
                .collect();
            assert_eq!(
                names,
                [
                    Some("Crawl"),
                    Some("Idle"),
                    Some("Jump"),
                    Some("Run"),
                    Some("Walk")
                ],
                "{path}"
            );
        }
    }
}
