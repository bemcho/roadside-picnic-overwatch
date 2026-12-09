//! Physical pose ownership of the normal native avatar. An impact is
//! handed over after the final evaluated animation pose, and the solver owns
//! it until a supported, obstruction-checked recovery can finish.
use avian3d::prelude::PhysicsSystems;
use bevy::{
    app::AnimationSystems, ecs::message::MessageCursor, prelude::*, transform::TransformSystems,
};

use crate::{
    player::{
        DeathPoseSystems, Driving, Dying, Locomotion, Maimed, MoveOrder, Player, Respawn,
        animation::{self, ExclusiveAvatarPose},
    },
    states::{AppState, CutScene, InGamePhase},
    world::{Collider, Slung, Terrain},
};

use super::{placement, rig::Rig};

/// World-space contact and requested whole-avatar change in velocity (m/s).
/// The articulated rig converts this to a bounded point impulse.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct Knockdown {
    pub target: Entity,
    pub point: Vec3,
    pub impulse: Vec3,
}

/// A controlled player has no RecoveryPhase. All three phases have exclusive
/// ownership of the avatar bones and suppress ordinary movement.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum RecoveryPhase {
    KnockedDown,
    Settling,
    GettingUp,
}

#[derive(Resource, Default)]
pub(super) struct PlayableRecovery {
    avatar: Option<Avatar>,
    pending: Vec<Knockdown>,
    reset: bool,
    respawns: MessageCursor<Respawn>,
}

struct Avatar {
    player: Entity,
    model: Entity,
    animator: Entity,
    rig: Rig,
    idle: Option<IdlePose>,
    previous: Option<Transform>,
    active: Option<ActiveRecovery>,
    death_handoff: bool,
}

type BonePose = Vec<(Entity, Transform)>;

struct IdlePose {
    bones: BonePose,
    time: f32,
}

struct ActiveRecovery {
    phase: RecoveryPhase,
    rest: RestWindow,
    rise: Option<Rise>,
    blocked: bool,
    diagnostic_elapsed: f32,
}

// Require sustained, supported pose stability. Instantaneous velocity is
// still a hard safety guard; low-amplitude contact jitter is judged by the
// actual segment envelopes over the whole dwell, not its angular derivative.
#[derive(Default)]
struct RestWindow {
    elapsed: f32,
    anchor: Vec<(Vec3, Quat)>,
}

impl RestWindow {
    fn admits(supported: bool, linear: f32, angular: f32, core: f32, limbs: f32) -> bool {
        supported && linear < 0.50 && angular < 4.0 && core < 0.035 && limbs < 0.055
    }

    fn observe(&mut self, rig: &Rig, world: &World, dt: f32) -> bool {
        if self.anchor.is_empty() {
            self.anchor = rig.rest_pose();
        }
        let (linear, angular) = rig.speed(world);
        let (core, limbs) = rig.rest_pose_change(&self.anchor);
        if Self::admits(rig.supported(world), linear, angular, core, limbs) {
            self.elapsed += dt;
            true
        } else {
            self.elapsed = 0.0;
            self.anchor.clear();
            false
        }
    }
}

struct Rise {
    start: BonePose,
    stand: Vec3,
    face_up: bool,
    elapsed: f32,
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<PlayableRecovery>()
        .add_message::<Knockdown>()
        .add_systems(
            PostUpdate,
            (receive_requests, clean_interrupted, capture_idle)
                .chain()
                .after(AnimationSystems)
                .before(DeathPoseSystems)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            PostUpdate,
            update_recovery
                .after(DeathPoseSystems)
                .before(animation::remember_stalker_pose)
                .before(TransformSystems::Propagate)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            FixedPostUpdate,
            cancel_before_physics.before(PhysicsSystems::First),
        )
        .add_systems(
            FixedPostUpdate,
            sample_physics
                .after(PhysicsSystems::Last)
                .run_if(in_state(InGamePhase::Running)),
        )
        .add_systems(OnExit(AppState::InGame), discard_rig);
}

/// Called by the scene-ready observer while the bones still hold their bind
/// pose. Anatomical joint axes must not be calibrated from a running clip.
pub(crate) fn bind_playable_rig(
    world: &mut World,
    player: Entity,
    model: Entity,
    animator: Entity,
) {
    if !world.contains_resource::<PlayableRecovery>() {
        return;
    }
    let Some(rig) = Rig::resolve(world, player) else {
        warn!("Avatar A9: missing named bones; physical handoff unavailable");
        return;
    };
    world.resource_scope(|world, mut state: Mut<PlayableRecovery>| {
        if let Some(mut old) = state.avatar.take() {
            old.rig.teardown(world);
        }
        state.avatar = Some(Avatar {
            player,
            model,
            animator,
            rig,
            idle: None,
            previous: None,
            active: None,
            death_handoff: false,
        });
    });
}

pub(crate) fn playable_recovery_ready(world: &World, player: Entity) -> bool {
    world
        .get_resource::<PlayableRecovery>()
        .and_then(|state| state.avatar.as_ref())
        .is_some_and(|avatar| {
            avatar.player == player
                && avatar.idle.is_some()
                && avatar.active.is_none()
                && !avatar.death_handoff
        })
}

pub(crate) fn physical_recovery_clearance(
    world: &World,
    player: Entity,
) -> Option<Vec<(Vec3, f32)>> {
    let avatar = world.get_resource::<PlayableRecovery>()?.avatar.as_ref()?;
    (avatar.player == player && avatar.active.is_some())
        .then(|| avatar.rig.recovery_clearance(world))
}

pub(super) fn receive_requests(
    mut impacts: MessageReader<Knockdown>,
    respawns: Res<Messages<Respawn>>,
    mut state: ResMut<PlayableRecovery>,
) {
    state.pending.clear();
    state.pending.extend(impacts.read().copied());
    let reset = state.respawns.read(&respawns).count() > 0;
    state.reset |= reset;
    if state.reset {
        state.pending.clear();
    }
}

/// A load resumes in StateTransition and emits Respawn before fixed ticks.
/// Clear the previous physical bodies before that first resumed tick, with
/// the same message cursor used by the render-frame cleanup (zero ticks).
fn cancel_before_physics(world: &mut World) {
    world.resource_scope(|world, mut state: Mut<PlayableRecovery>| {
        let reset = state
            .respawns
            .read(world.resource::<Messages<Respawn>>())
            .count()
            > 0;
        if !reset {
            return;
        }
        state.reset = true;
        state.pending.clear();
        if let Some(avatar) = state.avatar.as_mut() {
            reset_avatar(world, avatar);
        }
    });
}

fn reset_avatar(world: &mut World, avatar: &mut Avatar) {
    avatar.previous = None;
    if avatar.active.is_some() || avatar.death_handoff {
        finish_pose(world, avatar, false);
    }
}

fn capture_idle(world: &mut World) {
    world.resource_scope(|world, mut state: Mut<PlayableRecovery>| {
        let Some(avatar) = state.avatar.as_mut() else {
            return;
        };
        if avatar.active.is_some() || avatar.idle.is_some() {
            return;
        }
        if world.get::<Dying>(avatar.player).is_some() {
            return;
        }
        let Some(time) = animation::evaluated_idle_time(world, avatar.animator) else {
            return;
        };
        if let Some(bones) = avatar.rig.current_pose(world) {
            avatar.idle = Some(IdlePose { bones, time });
            info!("Avatar A9: evaluated idle ready");
        }
    });
}

fn running(world: &World) -> bool {
    *world.resource::<State<InGamePhase>>().get() == InGamePhase::Running
}

// Fatal/respawn overrides are already part of the normal game. Never allow
// an old staged pose to overwrite their newly chosen root or death pose.
fn clean_interrupted(world: &mut World) {
    world.resource_scope(|world, mut state: Mut<PlayableRecovery>| {
        let reset = std::mem::take(&mut state.reset);
        let Some(avatar) = state.avatar.as_mut() else {
            return;
        };
        if reset {
            reset_avatar(world, avatar);
            return;
        }
        if avatar.active.is_none() {
            return;
        }
        if world.get::<Dying>(avatar.player).is_some() {
            // DeathPoseSystems may now capture the final physical silhouette.
            // Retain the exclusive marker through authored death so that
            // neither the idle model pitch nor an old effort/feet sample can
            // overwrite that pose before the death owner captures it.
            avatar.rig.teardown(world);
            avatar.active = None;
            avatar.death_handoff = true;
            world.entity_mut(avatar.player).remove::<RecoveryPhase>();
            return;
        }
        if world.get::<Driving>(avatar.player).is_some()
            || world.get::<Slung>(avatar.player).is_some()
            || world.get::<Player>(avatar.player).is_none()
            || *world.resource::<State<CutScene>>().get() == CutScene::Playing
            || avatar.rig.current_pose(world).is_none()
        {
            finish_pose(world, avatar, false);
        }
    });
}

fn discard_rig(world: &mut World) {
    if let Some(mut avatar) = world.resource_mut::<PlayableRecovery>().avatar.take() {
        avatar.rig.teardown(world);
    }
}

/// Use actual accepted displacement (including rolls and slopes), not
/// requested velocity before collision. Avoid converting a teleport into
/// a physical launch, and use the airborne controller's vertical velocity.
fn accepted_velocity(
    before: Option<Transform>,
    now: Transform,
    motion: &Locomotion,
    dt: f32,
) -> (Vec3, Vec3) {
    let delta = before.map_or(Vec3::ZERO, |prior| now.translation - prior.translation);
    let accepted =
        dt > 0.0 && delta.xz().length() <= 6.0 * dt + 0.05 && delta.y.abs() <= 20.0 * dt + 0.10;
    let horizontal = if accepted {
        (delta.xz() / dt).clamp_length_max(6.0)
    } else {
        Vec2::ZERO
    };
    let angular = if accepted {
        before.map_or(Vec3::ZERO, |prior| {
            let relative = now.rotation * prior.rotation.inverse() * Vec3::Z;
            Vec3::Y * (relative.x.atan2(relative.z) / dt).clamp(-12.0, 12.0)
        })
    } else {
        Vec3::ZERO
    };
    (
        Vec3::new(
            horizontal.x,
            if motion.grounded {
                0.0
            } else {
                motion.vertical_speed
            },
            horizontal.y,
        ),
        angular,
    )
}

fn enter_knockdown(
    world: &mut World,
    avatar: &mut Avatar,
    impact: Knockdown,
    velocity: Vec3,
    angular: Vec3,
) {
    if !impact.point.is_finite()
        || !impact.impulse.is_finite()
        || avatar.idle.is_none()
        || world.get::<Dying>(avatar.player).is_some()
        || world.get::<Driving>(avatar.player).is_some()
        || world.get::<Slung>(avatar.player).is_some()
        || world.get::<Maimed>(avatar.player).is_some()
        || *world.resource::<State<CutScene>>().get() != CutScene::Off
        || avatar.rig.current_pose(world).is_none()
    {
        return;
    }
    // This system runs after evaluated clip, effort, feet and pickup IK.
    // Start at that skin's pose; the animator's graph no longer has clips.
    avatar
        .rig
        .activate(world, velocity, angular, impact.point, impact.impulse);
    avatar.rig.set_collision_regions(world);
    animation::stop_for_physical_pose(world, avatar.animator);
    world
        .entity_mut(avatar.player)
        .insert((ExclusiveAvatarPose, RecoveryPhase::KnockedDown));
    if let Some(mut order) = world.get_mut::<MoveOrder>(avatar.player) {
        order.cancel();
    }
    if let Some(mut motion) = world.get_mut::<Locomotion>(avatar.player) {
        *motion = Locomotion::default();
        motion.interrupt_actions();
    }
    avatar.active = Some(ActiveRecovery {
        phase: RecoveryPhase::KnockedDown,
        rest: RestWindow::default(),
        rise: None,
        blocked: false,
        diagnostic_elapsed: 0.0,
    });
    super::impact::confirm_vehicle_impact(world, impact);
    info!(
        "Avatar A9: knockdown, point={:?}, inherited_velocity={velocity:?}, impulse={:?}",
        impact.point, impact.impulse
    );
}

fn change_phase(world: &mut World, avatar: &Avatar, phase: RecoveryPhase) {
    world.entity_mut(avatar.player).insert(phase);
}

fn sample_physics(world: &mut World) {
    let dt = world.resource::<Time<Fixed>>().delta_secs();
    world.resource_scope(|world, mut state: Mut<PlayableRecovery>| {
        let Some(avatar) = state.avatar.as_mut() else {
            return;
        };
        let Some(active) = avatar.active.as_mut() else {
            return;
        };
        if active.phase == RecoveryPhase::GettingUp {
            return;
        }
        avatar.rig.sample(world);
        let terrain = world.resource::<Terrain>();
        avatar
            .rig
            .measure_floor(|point| terrain.mesh_height_at(point));
        let settling = active.rest.observe(&avatar.rig, world, dt) && active.rest.elapsed >= 0.15;
        active.diagnostic_elapsed += dt;
        if active.diagnostic_elapsed >= 1.0 {
            active.diagnostic_elapsed = 0.0;
            let (core, limbs) = avatar.rig.rest_pose_change(&active.rest.anchor);
            info!(
                "Avatar A9: rest sample progress={:.3} supported={} core={core:.4} limbs={limbs:.4} segments={:?}",
                active.rest.elapsed, avatar.rig.supported(world), avatar.rig.rest_diagnostics(world)
            );
        }
        let phase = if settling {
            RecoveryPhase::Settling
        } else {
            RecoveryPhase::KnockedDown
        };
        if phase != active.phase {
            active.phase = phase;
            change_phase(world, avatar, phase);
        }
    });
}

fn update_recovery(world: &mut World) {
    let running = running(world);
    let dt = world.resource::<Time>().delta_secs();
    let alpha = world.resource::<Time<Fixed>>().overstep_fraction();
    world.resource_scope(|world, mut state: Mut<PlayableRecovery>| {
        let requests = std::mem::take(&mut state.pending);
        let Some(avatar) = state.avatar.as_mut() else {
            return;
        };
        if avatar.death_handoff && world.get::<Dying>(avatar.player).is_none() {
            // After the death pose systems relinquish their held pose, restart
            // the idle clip at the newly respawned/restored gameplay root.
            finish_pose(world, avatar, false);
        }
        if !running || avatar.death_handoff {
            return;
        }
        if let Some(mut active) = avatar.active.take() {
            if let Some(rise) = active.rise.take() {
                advance_rise(world, avatar, &mut active, rise, dt);
            } else {
                follow_physical_root(world, avatar, alpha);
                if active.phase == RecoveryPhase::Settling && active.rest.elapsed >= 0.6 {
                    try_recover(world, avatar, &mut active);
                }
                avatar.active = Some(active);
            }
            return;
        }
        let (Some(root), Some(motion)) = (
            world.get::<Transform>(avatar.player).copied(),
            world.get::<Locomotion>(avatar.player),
        ) else {
            return;
        };
        let (velocity, angular) =
            accepted_velocity(avatar.previous.replace(root), root, motion, dt);
        if let Some(impact) = requests
            .into_iter()
            .find(|impact| impact.target == avatar.player)
        {
            enter_knockdown(world, avatar, impact, velocity, angular);
        }
    });
}

// Keep the camera/gameplay focus on a yaw-only root tracking the displaced
// pelvis. Reconstruct every simulated bone's world pose on this root.
fn follow_physical_root(world: &mut World, avatar: &Avatar, alpha: f32) {
    if let Some(hips) = avatar.rig.hips(world) {
        let at = hips.translation;
        let ground = world.resource::<Terrain>().mesh_height_at(at.xz());
        if let Some(mut root) = world.get_mut::<Transform>(avatar.player) {
            root.translation = at.with_y((at.y - 0.85).max(ground));
        }
    }
    avatar.rig.write_pose(world, alpha);
}

fn clear_stand(
    terrain: &Terrain,
    rest: Vec3,
    solids: &[(Collider, GlobalTransform)],
) -> Option<Vec3> {
    placement::clear_recovery(
        terrain,
        rest,
        solids.iter().map(|(solid, pose)| (solid, pose)),
    )
}

fn try_recover(world: &mut World, avatar: &mut Avatar, active: &mut ActiveRecovery) {
    let (Some(hips), Some(basis)) = (avatar.rig.hips(world), avatar.rig.body_basis(world)) else {
        return;
    };
    let solids = super::collision::nearby_game_solids(world, hips.translation.xz());
    let Some(stand) = clear_stand(world.resource::<Terrain>(), hips.translation, &solids) else {
        if !active.blocked {
            info!("Avatar A9: recovery blocked at {:?}", hips.translation);
            active.blocked = true;
        }
        let samples = avatar.rig.recovery_clearance(world);
        super::clearance::try_retreat(world, hips.translation, &samples);
        return;
    };
    let front = basis * Vec3::Z;
    let face_up = front.y > 0.0;
    let head = (basis * Vec3::Y).xz().normalize_or_zero();
    let heading = if front.y.abs() > 0.5 {
        if face_up { -head } else { head }
    } else {
        front.xz()
    };
    let yaw = heading.x.atan2(heading.y);
    if let Some(mut root) = world.get_mut::<Transform>(avatar.player) {
        root.translation = stand;
        root.rotation = Quat::from_rotation_y(yaw);
    }
    animation::clear_model_pitch(world, avatar.model);
    // Rebase onto a clear supported standing target without changing the
    // displayed world-space skin. No original impact position is retained.
    avatar.rig.write_pose(world, 1.0);
    let Some(start) = avatar.rig.current_pose(world) else {
        return;
    };
    report_motion(world, &avatar.rig, "settled");
    avatar.rig.teardown(world);
    active.phase = RecoveryPhase::GettingUp;
    active.rise = Some(Rise {
        start,
        stand,
        face_up,
        elapsed: 0.0,
    });
    change_phase(world, avatar, RecoveryPhase::GettingUp);
    info!(
        "Avatar A9: getting up, stand={stand:?}, rest={:?}, face_up={face_up}",
        hips.translation
    );
}

fn advance_rise(
    world: &mut World,
    avatar: &mut Avatar,
    active: &mut ActiveRecovery,
    mut rise: Rise,
    dt: f32,
) {
    // Check intermediate pose samples even when the display misses a frame.
    let mut remaining = dt.min(0.25);
    let duration = if rise.face_up { 1.85 } else { 1.60 };
    let solids = super::collision::nearby_game_solids(world, rise.stand.xz());
    let still_clear = clear_stand(
        world.resource::<Terrain>(),
        rise.stand + Vec3::Y * 0.5,
        &solids,
    )
    .is_some_and(|stand| stand.distance(rise.stand) < 0.08);
    while remaining > 0.0 {
        let step = remaining.min(1.0 / 120.0);
        remaining -= step;
        rise.elapsed = (rise.elapsed + step).min(duration);
        let Some(last) = avatar.rig.current_pose(world) else {
            finish_pose(world, avatar, true);
            return;
        };
        if !still_clear || !sample_rise(world, avatar, &rise, rise.elapsed / duration, &solids) {
            restore_pose(world, &last);
            // Resume from the last clear displayed pose, never from a
            // rejected sample or the original impact coordinates.
            avatar
                .rig
                .activate(world, Vec3::ZERO, Vec3::ZERO, rise.stand, Vec3::ZERO);
            avatar.rig.set_collision_regions(world);
            active.phase = RecoveryPhase::KnockedDown;
            active.rest = RestWindow::default();
            change_phase(world, avatar, RecoveryPhase::KnockedDown);
            info!("Avatar A9: recovery sample blocked; returning to physical rest");
            avatar.active = Some(ActiveRecovery {
                rise: None,
                rest: std::mem::take(&mut active.rest),
                ..*active
            });
            return;
        }
        if rise.elapsed >= duration {
            finish_pose(world, avatar, true);
            info!("Avatar A9: recovered at {:?}", rise.stand);
            return;
        }
    }
    avatar.active = Some(ActiveRecovery {
        rise: Some(rise),
        rest: std::mem::take(&mut active.rest),
        ..*active
    });
}

fn sample_rise(
    world: &mut World,
    avatar: &Avatar,
    rise: &Rise,
    fraction: f32,
    solids: &[(Collider, GlobalTransform)],
) -> bool {
    let Some(idle) = &avatar.idle else {
        return false;
    };
    avatar
        .rig
        .recovery_pose(world, fraction, rise.face_up, &rise.start, &idle.bones);
    let terrain = world.resource::<Terrain>();
    let correction = avatar
        .rig
        .recovery_points(world)
        .iter()
        .map(|point| terrain.mesh_height_at(point.xz()) - point.y)
        .fold(f32::NEG_INFINITY, f32::max);
    if correction.abs() <= 0.18 {
        avatar
            .rig
            .align_recovery_support(world, fraction, correction);
    }
    let points = avatar.rig.recovery_points(world);
    let samples = avatar.rig.recovery_clearance(world);
    placement::proposed_pose_clear(
        world.resource::<Terrain>(),
        rise.stand,
        &points,
        &samples,
        solids.iter().map(|(solid, pose)| (solid, pose)),
    )
}

fn restore_pose(world: &mut World, pose: &[(Entity, Transform)]) {
    for &(entity, before) in pose {
        if let Some(mut local) = world.get_mut::<Transform>(entity) {
            *local = before;
        }
    }
}

fn finish_pose(world: &mut World, avatar: &mut Avatar, recovered: bool) {
    avatar.rig.teardown(world);
    avatar.active = None;
    avatar.death_handoff = false;
    avatar.previous = None;
    if world.get::<Player>(avatar.player).is_none() {
        return;
    }
    animation::clear_model_pitch(world, avatar.model);
    if let Some(idle) = &avatar.idle {
        restore_pose(world, &idle.bones);
        animation::resume_from_physical_pose(world, avatar.animator, idle.time);
    }
    if world.get::<Dying>(avatar.player).is_some()
        && let Some(mut player) = world.get_mut::<AnimationPlayer>(avatar.animator)
    {
        player.pause_all();
    }
    world
        .entity_mut(avatar.player)
        .remove::<(ExclusiveAvatarPose, RecoveryPhase)>();
    if recovered && let Some(mut motion) = world.get_mut::<Locomotion>(avatar.player) {
        motion.stand_still();
    }
}

fn report_motion(world: &World, rig: &Rig, context: &str) {
    let (linear, angular) = rig.speed(world);
    info!(
        "Avatar A9 ({context}): gap={:.4}m floor_overlap_est={:.4}m angular_peak={:.2}rad/s current={linear:.3}m/s/{angular:.3}rad/s",
        rig.max_joint_gap, rig.max_floor_penetration, rig.raw_angular_peak
    );
}

#[cfg(test)]
#[path = "trace.rs"]
mod trace;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avatar_recovery_rest_window_distinguishes_chatter_from_motion() {
        // Instantaneous derivative from a tiny distal joint oscillation
        // exceeds the old 0.8 rad/s gate. The actual stable envelope admits it.
        assert!(RestWindow::admits(true, 0.18, 1.5, 0.012, 0.02));
        // The same slow reading cannot conceal cumulative sliding or rolling.
        assert!(!RestWindow::admits(true, 0.09, 0.4, 0.06, 0.02));
        assert!(!RestWindow::admits(true, 0.09, 0.4, 0.01, 0.07));
        assert!(!RestWindow::admits(false, 0.01, 0.1, 0.0, 0.0));
        assert!(!RestWindow::admits(true, 0.6, 0.1, 0.0, 0.0));
        assert!(!RestWindow::admits(true, 0.1, 5.0, 0.0, 0.0));
    }

    #[test]
    fn avatar_recovery_rear_slope_solver_probe() {
        use crate::player::ragdoll::rig::tests::{proof_app, stalker_fixture};
        use avian3d::prelude::{Collider, Gravity, RigidBody};
        let mut app = proof_app();
        let world = app.world_mut();
        world.insert_resource(Gravity(Vec3::NEG_Y * 9.81));
        // Reproduce the measured playable rear start grade and heading. The
        // real evaluated animation pose is only available in the game trace.
        let origin = Vec3::new(993.6039, 1.8717015, -161.02177);
        let slope = Quat::from_rotation_z(0.10062_f32.atan());
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(40.0, 0.2, 40.0),
            Transform::from_translation(origin + slope * Vec3::NEG_Y * 0.1).with_rotation(slope),
        ));
        let root = stalker_fixture(world);
        *world.get_mut::<Transform>(root).expect("root") =
            Transform::from_translation(origin).with_rotation(Quat::from_rotation_y(0.20826));
        let mut rig = Rig::resolve(world, root).expect("rig");
        let hit = origin + Vec3::new(-0.04964, 0.95, -0.23482);
        rig.activate(
            world,
            Vec3::ZERO,
            Vec3::ZERO,
            hit,
            Vec3::new(0.78567, 0.0, 3.71789),
        );
        let mut rest = RestWindow::default();
        let mut completed = false;
        for tick in 0..1440 {
            app.update();
            let world = app.world_mut();
            rig.sample(world);
            rest.observe(&rig, world, 1.0 / 120.0);
            completed |= rest.elapsed >= 0.6;
            if tick % 120 == 119 {
                println!(
                    "rear slope t={} hips={:?} segment speeds={:?}",
                    (tick + 1) / 120,
                    rig.hips(world),
                    rig.rest_diagnostics(world)
                );
            }
        }
        assert!(completed, "rear slope must reach stable supported rest");
    }

    #[test]
    fn avatar_recovery_preserves_accepted_velocity() {
        let mut motion = Locomotion::default();
        motion.vertical_speed = -3.0;
        let before = Transform::from_translation(Vec3::ZERO);
        let now = Transform::from_translation(Vec3::new(0.03, -0.1, -0.04));
        let (velocity, angular) = accepted_velocity(Some(before), now, &motion, 0.02);
        assert_eq!(angular, Vec3::ZERO);
        assert!(velocity.distance(Vec3::new(1.5, -3.0, -2.0)) < 1e-5);
        let turning = now.with_rotation(Quat::from_rotation_y(0.12));
        let (_, angular) = accepted_velocity(Some(before), turning, &motion, 0.02);
        assert!(angular.distance(Vec3::Y * 6.0) < 1e-5);
        let shifted = Transform::from_translation(Vec3::new(100.0, 2.0, 100.0));
        assert_eq!(
            accepted_velocity(Some(before), shifted, &motion, 0.02).0,
            Vec3::new(0.0, -3.0, 0.0)
        );
    }

    #[test]
    fn avatar_recovery_preserves_current_pose_and_single_pose_owner() {
        use crate::player::ragdoll::{
            collision::RagdollCollisionRegion,
            rig::tests::{proof_app, stalker_fixture},
        };
        let mut app = proof_app();
        let world = app.world_mut();
        world.insert_resource(State::new(CutScene::Off));
        let player = stalker_fixture(world);
        world.entity_mut(player).insert(Player::default());
        let model = world.get::<Children>(player).expect("model hierarchy")[0];
        let mut animation = AnimationPlayer::default();
        animation.play(AnimationNodeIndex::new(1)).repeat();
        let animator = world.spawn(animation).id();
        let rig = Rig::resolve(world, player).expect("actual rig fixture");
        let idle = rig.bind_pose();
        let arm = idle[6].0;
        world
            .get_mut::<Transform>(arm)
            .expect("animated arm")
            .rotation *= Quat::from_rotation_x(0.3);
        let before = rig.recovery_points(world);
        let mut avatar = Avatar {
            player,
            model,
            animator,
            rig,
            idle: Some(IdlePose {
                bones: idle,
                time: 0.05,
            }),
            previous: None,
            active: None,
            death_handoff: false,
        };
        enter_knockdown(
            world,
            &mut avatar,
            Knockdown {
                target: player,
                point: Vec3::Y,
                impulse: Vec3::ZERO,
            },
            Vec3::Z * 2.0,
            Vec3::Y,
        );
        assert_eq!(
            world.get::<RecoveryPhase>(player),
            Some(&RecoveryPhase::KnockedDown)
        );
        assert!(world.get::<ExclusiveAvatarPose>(player).is_some());
        assert_eq!(
            world
                .get::<AnimationPlayer>(animator)
                .expect("animator")
                .playing_animations()
                .count(),
            0
        );
        assert_eq!(
            world
                .query_filtered::<Entity, With<RagdollCollisionRegion>>()
                .iter(world)
                .count(),
            12
        );
        assert!(
            !world
                .get::<Locomotion>(player)
                .expect("locomotion")
                .grounded
        );

        // The skin has already been evaluated at the hit. Rebasing an upright
        // gameplay root to the displaced location must reconstruct every skin
        // contact point from the same first physical pose, without a snap.
        let mut root = world.get_mut::<Transform>(player).expect("player root");
        root.translation += Vec3::new(0.5, -0.3, 0.1);
        root.rotation = Quat::from_rotation_y(0.5);
        avatar.rig.write_pose(world, 1.0);
        for (before, after) in before.iter().zip(avatar.rig.recovery_points(world)) {
            assert!(before.distance(after) < 0.002, "{before:?} -> {after:?}");
        }
        avatar.rig.teardown(world);
        assert_eq!(
            world
                .query_filtered::<Entity, With<RagdollCollisionRegion>>()
                .iter(world)
                .count(),
            0
        );
    }

    fn active_lifecycle_fixture() -> (App, Entity) {
        // The joint-removal hooks require the actual Avian JointGraph.
        // Reuse the solver test app rather than constructing a mock world.
        let mut app = super::super::rig::tests::proof_app();
        let world = app.world_mut();
        world.insert_resource(State::new(CutScene::Off));
        world.init_resource::<Messages<Respawn>>();
        world.init_resource::<PlayableRecovery>();
        let player = activate_lifecycle_fixture(world);
        (app, player)
    }

    fn activate_lifecycle_fixture(world: &mut World) -> Entity {
        use crate::player::ragdoll::rig::tests::stalker_fixture;
        let player = stalker_fixture(world);
        world.entity_mut(player).insert(Player::default());
        if let Some(terrain) = world.get_resource::<Terrain>() {
            let at = Vec2::new(840.0, -108.0);
            let y = terrain.mesh_height_at(at);
            world
                .get_mut::<Transform>(player)
                .expect("root")
                .translation = Vec3::new(at.x, y + 0.8, at.y);
        }
        let model = world.get::<Children>(player).expect("model")[0];
        let animator = world.spawn(AnimationPlayer::default()).id();
        let rig = Rig::resolve(world, player).expect("rig");
        let idle = rig.bind_pose();
        let mut avatar = Avatar {
            player,
            model,
            animator,
            rig,
            idle: Some(IdlePose {
                bones: idle,
                time: 0.05,
            }),
            previous: Some(Transform::IDENTITY),
            active: None,
            death_handoff: false,
        };
        enter_knockdown(
            world,
            &mut avatar,
            Knockdown {
                target: player,
                point: Vec3::Y,
                impulse: Vec3::ZERO,
            },
            Vec3::ZERO,
            Vec3::ZERO,
        );
        world.resource_mut::<PlayableRecovery>().avatar = Some(avatar);
        player
    }

    fn physical_parts(world: &mut World) -> usize {
        world
            .query_filtered::<Entity, With<super::super::collision::RagdollCollisionRegion>>()
            .iter(world)
            .count()
    }

    fn physical_joints(world: &mut World) -> usize {
        use avian3d::prelude::{RevoluteJoint, SphericalJoint};
        world
            .query_filtered::<Entity, Or<(With<RevoluteJoint>, With<SphericalJoint>)>>()
            .iter(world)
            .count()
    }

    #[test]
    fn avatar_lifecycle_load_and_respawn_clear_before_fixed_ticks() {
        let (mut app, player) = active_lifecycle_fixture();
        let world = app.world_mut();
        assert_eq!(physical_parts(world), 12);
        assert_eq!(physical_joints(world), 11);
        world.write_message(Respawn);
        cancel_before_physics(world);
        assert_eq!(physical_parts(world), 0);
        assert_eq!(physical_joints(world), 0);
        assert!(world.get::<ExclusiveAvatarPose>(player).is_none());
        assert!(world.get::<RecoveryPhase>(player).is_none());
        assert!(world.resource::<PlayableRecovery>().reset);
        // Multiple physics ticks cannot consume the same message twice.
        cancel_before_physics(world);
        clean_interrupted(world);
        cancel_before_physics(world);
        assert!(!world.resource::<PlayableRecovery>().reset);
        assert!(
            world
                .resource::<PlayableRecovery>()
                .avatar
                .as_ref()
                .expect("avatar")
                .previous
                .is_none()
        );
    }

    #[test]
    fn avatar_lifecycle_load_and_respawn_zero_fixed_ticks() {
        use bevy::ecs::system::RunSystemOnce;
        let (mut app, player) = active_lifecycle_fixture();
        let world = app.world_mut();
        world.init_resource::<Messages<Knockdown>>();
        world.write_message(Respawn);
        world.write_message(Knockdown {
            target: player,
            point: Vec3::Y,
            impulse: Vec3::X,
        });
        world.run_system_once(receive_requests).expect("receive");
        clean_interrupted(world);
        assert_eq!(physical_parts(world), 0);
        assert_eq!(physical_joints(world), 0);
        assert!(world.get::<RecoveryPhase>(player).is_none());
        assert!(world.resource::<PlayableRecovery>().pending.is_empty());
        cancel_before_physics(world);
        assert!(!world.resource::<PlayableRecovery>().reset);
    }

    #[test]
    fn avatar_lifecycle_death_override_retains_authored_owner() {
        let (mut app, player) = active_lifecycle_fixture();
        let world = app.world_mut();
        let root = *world.get::<Transform>(player).expect("root");
        world.entity_mut(player).insert(crate::player::death::dying(
            crate::player::DeathMotion::Heat,
            &root,
            0.0,
        ));
        clean_interrupted(world);
        assert_eq!(physical_parts(world), 0);
        assert_eq!(physical_joints(world), 0);
        assert!(world.get::<Dying>(player).is_some());
        assert!(world.get::<RecoveryPhase>(player).is_none());
        assert!(world.get::<ExclusiveAvatarPose>(player).is_some());
        assert!(
            world
                .resource::<PlayableRecovery>()
                .avatar
                .as_ref()
                .expect("avatar")
                .death_handoff
        );
        world.entity_mut(player).remove::<Dying>();
        world.write_message(Respawn);
        cancel_before_physics(world);
        assert!(world.get::<ExclusiveAvatarPose>(player).is_none());
    }

    #[test]
    fn avatar_lifecycle_pause_and_unseen_graph_with_real_fixed_schedule_and_load() {
        use crate::player::ragdoll::collision::RagdollCollisionRegion;
        use avian3d::prelude::Position;
        use bevy::{
            animation::AnimatedBy, camera::visibility::ViewVisibility, mesh::skinning::SkinnedMesh,
            state::app::StatesPlugin, time::TimeUpdateStrategy,
        };
        use std::time::Duration;

        #[derive(Resource, Default)]
        struct ResumeProbe(Vec<usize>);
        fn load_style_respawn(mut messages: MessageWriter<Respawn>) {
            messages.write(Respawn);
        }
        fn probe(parts: Query<(), With<RagdollCollisionRegion>>, mut log: ResMut<ResumeProbe>) {
            log.0.push(parts.iter().count());
        }
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, StatesPlugin))
            .insert_resource(crate::launch::LaunchOptions::default())
            .insert_resource(Terrain::new())
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
            .init_state::<AppState>()
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .add_message::<Respawn>()
            .add_plugins((
                crate::player::ragdoll::RagdollCollisionPlugin,
                crate::player::ragdoll::RagdollRecoveryPlugin,
            ))
            .init_resource::<crate::render::SeenRigs>()
            .init_resource::<ResumeProbe>()
            .add_systems(
                Update,
                (
                    crate::render::note_seen_rigs,
                    crate::render::freeze_unseen_rigs,
                )
                    .chain(),
            )
            .add_systems(OnEnter(InGamePhase::Running), load_style_respawn)
            .add_systems(
                FixedPostUpdate,
                probe
                    .after(cancel_before_physics)
                    .before(PhysicsSystems::First),
            );
        app.finish();
        app.cleanup();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::InGame);
        app.update();

        let player = activate_lifecycle_fixture(app.world_mut());
        let animator = app
            .world()
            .resource::<PlayableRecovery>()
            .avatar
            .as_ref()
            .expect("active avatar")
            .animator;
        app.world_mut()
            .entity_mut(animator)
            .insert(AnimationGraphHandle::default());
        let bone = app.world_mut().spawn(AnimatedBy(animator)).id();
        app.world_mut().spawn((
            SkinnedMesh {
                inverse_bindposes: Handle::default(),
                joints: vec![bone],
            },
            ViewVisibility::HIDDEN,
        ));
        let body = app
            .world_mut()
            .query_filtered::<Entity, With<RagdollCollisionRegion>>()
            .iter(app.world())
            .next()
            .expect("physical segment");
        let before = app
            .world()
            .get::<Position>(body)
            .expect("physical position")
            .0;
        app.update();
        assert!(app.world().get::<AnimationGraphHandle>(animator).is_none());
        *app.world_mut().resource_mut::<TimeUpdateStrategy>() =
            TimeUpdateStrategy::ManualDuration(Duration::from_millis(34));
        app.update(); // four fixed updates while graph is unseen
        let after = app
            .world()
            .get::<Position>(body)
            .expect("physical position")
            .0;
        assert!(after.distance(before) > 0.001);
        assert!(app.world().get::<RecoveryPhase>(player).is_some());

        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Paused);
        app.update();
        let paused = app
            .world()
            .get::<Position>(body)
            .expect("paused position")
            .0;
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            app.world()
                .get::<Position>(body)
                .expect("paused position")
                .0,
            paused
        );

        app.world_mut().resource_mut::<ResumeProbe>().0.clear();
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Running);
        app.update(); // respawn emitted in the transition, before physics
        let ticks = &app.world().resource::<ResumeProbe>().0;
        assert!(
            ticks.len() >= 2,
            "expected multiple resumed ticks: {ticks:?}"
        );
        assert!(
            ticks.iter().all(|count| *count == 0),
            "old parts reached solver: {ticks:?}"
        );
        assert_eq!(physical_parts(app.world_mut()), 0);
        assert_eq!(physical_joints(app.world_mut()), 0);
        assert!(app.world().get::<ExclusiveAvatarPose>(player).is_none());
    }
}
