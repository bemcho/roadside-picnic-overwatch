//! Player: the stalker, their camera, and movement controls.

pub(crate) mod actions;
mod animation;
mod camera;
#[cfg(test)]
mod camera_trace;
#[cfg(test)]
mod collision_trace;
pub(crate) mod controls;
mod death;
pub(crate) mod effort;
pub(crate) mod lamps;
#[cfg(test)]
mod motion_trace;
mod orders;
mod path;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) mod ragdoll;
#[cfg(all(feature = "experimental-ragdoll", not(target_arch = "wasm32")))]
pub(crate) mod ragdoll_experiment;
mod route;
pub(crate) mod vehicle;

#[cfg(test)]
pub(crate) use orders::{ON_FOOT_MAX_GRADE, TRAVERSAL_LIMITS};

use std::f32::consts::PI;

use bevy::app::AnimationSystems;
use bevy::camera::Exposure;
use bevy::camera::visibility::RenderLayers;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::InputSystems;
use bevy::light::AtmosphereEnvironmentMapLight;
use bevy::pbr::{AtmosphereSettings, ScreenSpaceTransmission};
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::TextureUsages;
use gt_anim::OverlaySystems;
use gt_collision::{RollRules, Surroundings, WalkIntent, WalkLimits, Walked, WalkerRules};
use gt_cutscene::CutsceneCamera;
use gt_npc::TrailMark;
use gt_settings::{Actions, SettingsSystems};

use crate::assets::STALKER_MODEL;
use crate::states::{AppState, CutScene, InGamePhase, InputCapture};
use crate::world::{
    Body, CAMERA_FAR, Collider, Crusher, PILLARS, Pillar, SPAWN, SPHERE_LAYER, Slung, StreamAnchor,
    TERRAIN_HALF_SIZE, Terrain, Unclimbable, Underfoot, Weight, camera_distance_fog, camera_fog,
};

use actions::{AvatarAction, PickupState, Posture};
pub(crate) use animation::{DeathClock, DeathMotion, DeathPoseSystems, Dying, Rig, death_rig};
pub(crate) use animation::{ExclusiveAvatarPose, Gait, gait_from_mark};
use animation::{
    StalkerModel, animate_stalker, attach_stalker_animator, limp_maimed, load_stalker_animations,
    pause_stalker_animation, plant_stalker_feet, pose_effort_spine, pose_pickup_hand,
    pose_stalker_body, prepare_stalker_animations, remember_stalker_pose, resume_stalker_animation,
    swing_coat, synchronize_stalker_transitions, tag_death_rig, write_dying_poses,
};
use camera::{
    Ears, LOOK_HEIGHT, add_camera, heading as camera_heading, reset_heading, stalker_controls,
    stalker_orbit, stalker_view,
};
pub(crate) use camera::{OrbitCamera, OrbitView, ViewRoam, recall};
use controls::GameAction;
pub(crate) use death::{DeathOutcome, Maimed, Unreported, begin_dying, dying, motion, outcome};
#[cfg(test)]
pub(crate) use death::{recover_the_dead, report_deaths, start_dying, tick_death_clock};
pub(crate) use orders::{MoveOrder, cast_to_ground};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use orders::{ScriptedOrders, scripted_orders};
use orders::{Turning, issue_move_order, prepare_order_markers, replan_order, sync_order_markers};
pub(crate) use vehicle::{DECK, Driving, Galosh, fly_galosh, interact_vehicle, spawn_galosh};
use vehicle::{
    Driver, Patrol, Vehicle, drive_patrol, drive_traffic, flash_beacons, pose_wheels,
    run_carrier_tracks, spawn_carrier, spawn_patrol, spawn_traffic, steer_carrier, sync_spotlight,
};
pub(crate) use vehicle::{drive_carrier, drive_vehicle};

pub struct PlayerPlugin;

/// Scales the 0.977-unit model (origin at its soles) to a 1.8 m stalker.
const MODEL_SCALE: f32 = 1.84;

/// Earth gravity, in m/s².
const GRAVITY: f32 = 9.81;

/// How far inside the terrain edge the stalker must stay.
const EDGE_MARGIN: f32 = 2.0;

/// The stalker's body for collision, standing and lying prone.
const STANDING: Body = Body {
    radius: 0.35,
    height: 1.8,
};
const PRONE: Body = Body {
    radius: 0.35,
    height: 0.5,
};
/// The standing body's radius and height, for the terrain dump's metadata
/// (`world::dump`): what MazeLab grows the solids by.
#[cfg(test)]
pub(crate) const STANDING_BODY: [f32; 2] = [STANDING.radius, STANDING.height];

/// The stalker's weight and footprint: what they trample, and the solids light
/// enough for them to walk through.
const STALKER: Crusher = Crusher {
    mass: 90.0,
    half_size: Vec2::splat(0.35),
};

/// How the stalker walks: `gt_collision`'s walker with the stalker's bodies and numbers.
/// `Player` may change the four speeds (`Player::walk_rules`).
///
/// The climb chases a pressed solid's top at 1.2 m/s; a soft leg
/// ([`Maimed`]) leaves half the walking pace; a full run is reached from rest
/// in 30 ms and stopped or reversed within one 120 Hz update.
pub(crate) const STALKER_WALK: WalkerRules = WalkerRules {
    pillars: PILLARS,
    standing: STANDING,
    crouching: actions::CROUCH,
    prone: PRONE,
    rolling: actions::ROLL_BODY,
    walk: 1.8,
    run: 4.5,
    crouch: actions::CROUCH_SPEED,
    crawl: 0.7,
    jump: 3.65,
    limp_pace: 0.5,
    climb: 1.2,
    acceleration: 150.0,
    braking: 600.0,
    turn_rate: 10.0,
    gravity: GRAVITY,
    snap_down: 0.5,
    wade_depth: 1.05,
    crawl_wade_depth: 0.28,
    landing_seconds: 0.2,
    roll: RollRules {
        speed: 7.5,
        clip_seconds: 0.8,
        tap_window: 0.1,
        full_hold_seconds: 2.0,
        steer_rate: 0.8,
    },
};

/// Wading through a bog's mud (`world::dressing`): half the walking pace,
/// and no running.
#[derive(Component, Clone, Copy, Debug, Default)]
pub(crate) struct Mired;

/// The solids that stop the stalker: unclimbable ones (`fence`) or the rest.
pub(crate) type Solids<'w, 's> = Query<
    'w,
    's,
    (
        &'static Collider,
        &'static GlobalTransform,
        Option<&'static Weight>,
        Has<Unclimbable>,
        Option<&'static Underfoot>,
    ),
>;

/// The posed pillars that stop the stalker, each marked if it is a fence.
type WalkPillars = Vec<(Pillar, bool)>;

/// What `move_player` reads besides its queries: the cut scene, the carried things and
/// the pillar buffer kept between frames.
type WalkExtras<'w, 's> = (
    Option<Res<'w, State<CutScene>>>,
    Option<Res<'w, crate::zone::inventory::Inventory>>,
    Local<'s, WalkPillars>,
);

/// The posed pillars that stop the stalker, in the query's order, each marked if it is a
/// fence: the walker's `Surroundings`. Solids lighter than the stalker are left out.
/// `pillars` is the caller's buffer, refilled each frame.
fn walk_pillars(colliders: &Solids, pillars: &mut WalkPillars) {
    pillars.clear();
    pillars.extend(
        colliders
            .iter()
            .filter(|&(_, _, weight, _, _)| STALKER.blocked_by(weight))
            .flat_map(|(collider, pose, _, fence, _)| {
                collider.posed(pose).map(move |pillar| (pillar, fence))
            }),
    );
}

/// Only solids that support the stalker also contribute their footstep tag.
pub(crate) fn supporting_solids<'a>(
    colliders: &'a Solids,
) -> impl Iterator<Item = (&'a Collider, &'a GlobalTransform, Option<&'a Underfoot>)> {
    colliders
        .iter()
        .filter(|&(_, _, weight, fence, _)| !fence && STALKER.blocked_by(weight))
        .map(|(collider, pose, _, _, tag)| (collider, pose, tag))
}

/// The stalker. Movement speeds are data, not magic numbers in systems.
#[derive(Component)]
#[require(Locomotion, MoveOrder, Mortal, StreamAnchor, Visibility)]
pub struct Player {
    pub walk_speed: f32,
    pub run_speed: f32,
    pub crawl_speed: f32,
    /// Take-off speed of a jump, in m/s.
    pub jump_speed: f32,
}

impl Default for Player {
    fn default() -> Self {
        Self {
            walk_speed: STALKER_WALK.walk,
            run_speed: STALKER_WALK.run,
            crawl_speed: STALKER_WALK.crawl,
            jump_speed: STALKER_WALK.jump,
        }
    }
}

impl Player {
    /// The walker's rules with this stalker's four speeds.
    pub(crate) fn walk_rules(&self) -> WalkerRules {
        WalkerRules {
            walk: self.walk_speed,
            run: self.run_speed,
            crawl: self.crawl_speed,
            jump: self.jump_speed,
            ..STALKER_WALK
        }
    }
}

/// The stalker's motion (`gt_collision`'s walker, its fields read through `Deref`) and
/// what Roadside adds: the pickup and the eased effort.
#[derive(Component, Default)]
pub struct Locomotion {
    pub(crate) motion: gt_collision::Walker,
    pub(crate) pickup: Option<PickupState>,
    /// Smoothed presentation only; capabilities apply immediately.
    pub(crate) effort: f32,
    mud_effort: f32,
}

impl std::ops::Deref for Locomotion {
    type Target = gt_collision::Walker;

    fn deref(&self) -> &Self::Target {
        &self.motion
    }
}

impl std::ops::DerefMut for Locomotion {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.motion
    }
}

impl Locomotion {
    /// An external impact owns this update; the next input update decides
    /// afresh, so collection cannot start another reach in the impact frame.
    pub(crate) fn interrupt_actions(&mut self) {
        self.roll = None;
        self.pickup = None;
        self.action = AvatarAction::Overridden;
    }

    pub(crate) fn cancel_pickup(&mut self) {
        self.pickup = None;
        if self.action == AvatarAction::Busy {
            self.action = AvatarAction::Free;
        }
    }

    /// Standing at rest: as the stalker is once winched up or set down.
    pub(crate) fn stand_still(&mut self) {
        *self = Self {
            motion: gt_collision::Walker {
                grounded: true,
                ..default()
            },
            ..default()
        };
    }
}

/// Who the Zone can kill: the stalker, Arthur on Chapter 4's walk, or one of
/// Chapter 1's crew. Who is judged at all is each body's `Mortal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Who {
    #[default]
    Stalker,
    Arthur,
    Kirill,
    Tender,
}

/// What killed a body. The game keeps it for the story, the remains and the
/// death splash; what the player is told of it is the splash's choice, and a
/// cobweb's part in a heart failure is never told.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Cause {
    /// Taken by the anomaly in row `index` of the Zone's placements.
    Anomaly {
        kind: crate::zone::AnomalyKind,
        index: u16,
    },
    /// A heart that stopped long after a silver cobweb's touch; `index` is
    /// that cobweb's row, for the game's own books only.
    HeartFailure {
        index: u16,
    },
    Mutant,
    Gun,
    #[default]
    Other,
}

/// A living body the Zone's anomalies and the Perimeter's guns judge.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Mortal(pub Who);

/// The gait of a mortal body that is not the stalker (Arthur), for the
/// anomalies and the guns; the stalker's is in [`Locomotion`].
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Stride(pub Gait);

/// Someone died in the Zone: the death splash runs, then a [`Respawn`] (or,
/// on Chapter 4's walk, the newest save loads).
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct Died {
    pub who: Who,
    /// What killed them.
    pub cause: Cause,
    /// Where the body was: its feet, or the galosh it rode.
    pub at: Vec3,
}

/// Sends the stalker back to base, as after dying in the Zone.
#[derive(Message)]
pub struct Respawn;

/// The stalker's own move, in `Update`: `gt_npc` steers the walkers before it,
/// so a trail point and the mark beside it come from the same frame.
#[derive(SystemSet, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct PlayerMotion;

/// Tags the camera that follows the stalker.
#[derive(Component)]
#[require(OrbitCamera, ViewRoam, CutsceneCamera)]
pub struct PlayerCamera;

/// Everything spawned by [`spawn_player`] and torn down by [`despawn_player`].
type PlayerEntities<'w, 's> =
    Query<'w, 's, Entity, Or<(With<Player>, With<PlayerCamera>, With<Ears>, With<Patrol>)>>;

impl Plugin for PlayerPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<Respawn>()
            .add_message::<Died>()
            .add_message::<DeathOutcome>()
            .init_resource::<DeathClock>()
            .init_resource::<lamps::HeadLampPress>()
            .add_plugins((route::RoutePlugin, controls::ControlsPlugin))
            .add_systems(Startup, load_stalker_animations)
            .add_systems(
                OnEnter(AppState::InGame),
                (
                    spawn_player,
                    prepare_order_markers,
                    spawn_patrol,
                    spawn_traffic,
                    spawn_carrier,
                ),
            )
            .add_systems(OnExit(AppState::InGame), despawn_player)
            .add_systems(
                Update,
                (
                    issue_move_order,
                    replan_order,
                    respawn_player,
                    interact_vehicle,
                    move_player.in_set(PlayerMotion),
                    drive_vehicle,
                    steer_carrier,
                    fly_galosh,
                    pose_wheels,
                    sync_spotlight,
                    lamps::light_night_lamps,
                    sync_order_markers,
                    prepare_stalker_animations,
                    animate_stalker.after(crate::zone::PickupSystems),
                    pose_stalker_body,
                    swing_coat,
                )
                    .chain()
                    .run_if(in_state(InGamePhase::Running)),
            )
            // The head lamp's toggle key, read where the game's other input
            // gates read it: in `PreUpdate` after `InputSystems` and after
            // `InputCapture` (the map note's key capture and the cut scene's
            // swallow), so the keys and the states are the ones those systems
            // left, before `StateTransition` runs. The capture only records
            // the press; `Update` takes the record before `interact_vehicle`
            // and acts on it only if the frame still allows it there, so a
            // scene, a pause or a death that the transition begins in the
            // same frame refuses the press; a frame that ends one already
            // refused it in `PreUpdate`.
            .add_systems(
                PreUpdate,
                lamps::capture_head_lamp_press
                    .after(InputSystems)
                    .after(InputCapture)
                    .after(SettingsSystems::Actions),
            )
            .add_systems(Update, lamps::toggle_head_lamp.before(interact_vehicle))
            .add_systems(
                Update,
                synchronize_stalker_transitions
                    .before(animate_stalker)
                    .run_if(in_state(AppState::InGame)),
            )
            .add_systems(
                Update,
                (
                    drive_patrol,
                    drive_traffic,
                    flash_beacons,
                    // Both of its tracks' drivers run first, so its wheels and links
                    // roll with the same tracks.
                    drive_carrier.after(steer_carrier),
                    run_carrier_tracks.after(drive_carrier),
                )
                    .run_if(in_state(InGamePhase::Running)),
            )
            // A death starts its body's motion, which hands on its outcome at
            // its beat; in any phase, since the Zone stops (`Dead`) the frame
            // after a death and a respawn comes as it runs again.
            .add_systems(PreUpdate, death::tick_death_clock.run_if(death::clock_runs))
            .add_systems(
                Update,
                (
                    death::start_dying,
                    death::report_deaths,
                    death::recover_the_dead,
                )
                    .chain()
                    .run_if(in_state(AppState::InGame)),
            )
            .add_systems(
                Update,
                death::cure_in_yard.run_if(in_state(InGamePhase::Running)),
            )
            .add_observer(death::freeze_dying_clips)
            .add_observer(death::thaw_dying_clips)
            // A dying body's pose goes over its clip and its own pitch, in
            // `Dead` for the stalker and while `Running` for anyone else.
            .add_observer(tag_death_rig)
            .add_plugins(gt_anim::OverlayPlugin)
            .configure_sets(
                PostUpdate,
                (
                    DeathPoseSystems
                        .after(AnimationSystems)
                        .before(TransformSystems::Propagate),
                    // The overlay holds and lays what `write_dying_poses` wrote.
                    (OverlaySystems::Capture, OverlaySystems::Lay)
                        .after(write_dying_poses)
                        .in_set(DeathPoseSystems)
                        .run_if(in_state(AppState::InGame)),
                ),
            )
            .add_systems(
                PostUpdate,
                (
                    limp_maimed,
                    pose_effort_spine,
                    plant_stalker_feet,
                    pose_pickup_hand,
                    write_dying_poses,
                )
                    .chain()
                    .in_set(DeathPoseSystems)
                    .run_if(in_state(AppState::InGame)),
            )
            .add_systems(
                PostUpdate,
                remember_stalker_pose
                    .after(DeathPoseSystems)
                    .before(TransformSystems::Propagate)
                    .run_if(in_state(AppState::InGame)),
            )
            .add_systems(OnEnter(InGamePhase::Paused), pause_stalker_animation)
            .add_systems(OnExit(InGamePhase::Paused), resume_stalker_animation)
            .add_systems(OnEnter(InGamePhase::Dead), pause_stalker_animation)
            .add_systems(OnExit(InGamePhase::Dead), resume_stalker_animation);
        add_camera(app);
    }
}

/// Camera yaw at the start of a run: behind the stalker, looking north out
/// of the hangar door into the Zone.
const SPAWN_YAW: f32 = PI;

/// Where the stalker stands at the start of a run and after respawning:
/// inside the base, facing out (model +Z) and away from the camera.
pub(crate) fn spawn_transform(terrain: &Terrain) -> Transform {
    let spawn = Vec3::new(SPAWN.0, terrain.mesh_height_at(Vec2::from(SPAWN)), SPAWN.1);
    Transform::from_translation(spawn)
}

fn spawn_player(mut commands: Commands, asset_server: Res<AssetServer>, terrain: Res<Terrain>) {
    // The stalker: the rigged UHD scan (`STALKER_MODEL`). Its origin is at
    // the soles of its feet.
    let start = spawn_transform(&terrain);
    let spawn = start.translation;
    let player = commands
        .spawn((
            Player::default(),
            Locomotion {
                motion: gt_collision::Walker {
                    grounded: true,
                    ..default()
                },
                ..default()
            },
            // Red's gait at each point of his trail (`mark_red_trail`).
            TrailMark::default(),
            STALKER,
            start,
            children![lamps::head_lamp()],
        ))
        .id();
    commands
        .spawn((
            StalkerModel::new(player),
            death_rig(Rig::Stalker),
            WorldAssetRoot(asset_server.load(GltfAssetLabel::Scene(0).from_asset(STALKER_MODEL))),
            Transform::from_scale(Vec3::splat(MODEL_SCALE)),
            ChildOf(player),
        ))
        .observe(attach_stalker_animator);

    // Camera orbiting behind the stalker. The sky and haze come from the
    // world's atmosphere, which needs HDR at sunlight exposure.
    let focus = spawn + Vec3::Y * LOOK_HEIGHT;
    let orbit = stalker_orbit(SPAWN_YAW, focus);
    commands
        .spawn((
            PlayerCamera,
            // The ground fog pass reads the depth buffer.
            Camera3d {
                depth_texture_usages: (TextureUsages::RENDER_ATTACHMENT
                    | TextureUsages::TEXTURE_BINDING)
                    .into(),
                ..default()
            },
            Projection::Perspective(PerspectiveProjection {
                far: CAMERA_FAR,
                ..default()
            }),
            camera_fog(),
            camera_distance_fog(),
            Transform::from_translation(Vec3::from_array(orbit.0.eye())).looking_at(focus, Vec3::Y),
            orbit,
            stalker_controls(),
            AtmosphereSettings::default(),
            AtmosphereEnvironmentMapLight::default(),
            Exposure { ev100: 13.0 },
            // The Golden Sphere is alone on its own layer, out of its probe's sight.
            RenderLayers::from_layers(&[0, SPHERE_LAYER]),
            Tonemapping::AcesFitted,
            Bloom::NATURAL,
            // The crawling shimmer bends the view behind it; without this the
            // transmissive air renders opaque black. Bevy copies the frame for it
            // only while a transmissive object is in view.
            ScreenSpaceTransmission::default(),
        ))
        .insert((
            stalker_view(),
            ViewRoam::default(),
            // The sky's light sets its exposure and haze (not indoors).
            gt_atmos::SkyCamera,
        ));
    commands.spawn((Ears, Transform::from_translation(focus)));
}

fn despawn_player(mut commands: Commands, player_entities: PlayerEntities) {
    for entity in &player_entities {
        commands.entity(entity).despawn();
    }
}

/// Puts the stalker back at the base, standing, with the camera behind.
pub(crate) fn respawn_player(
    mut commands: Commands,
    mut respawns: MessageReader<Respawn>,
    terrain: Res<Terrain>,
    mut players: Driver,
    mut vehicles: Query<&mut Vehicle>,
    mut cameras: Query<(&mut OrbitCamera, &mut ViewRoam, &mut OrbitView)>,
    mut orders: Query<&mut MoveOrder>,
) {
    if respawns.read().count() == 0 {
        return;
    }
    for mut order in &mut orders {
        order.cancel();
    }
    for (entity, mut transform, mut locomotion, mut visibility, driving) in &mut players {
        if let Some(driving) = driving {
            if let Ok(mut vehicle) = vehicles.get_mut(driving.0) {
                vehicle.park();
            }
            commands.entity(entity).remove::<Driving>();
            *visibility = Visibility::Inherited;
        }
        *transform = spawn_transform(&terrain);
        *locomotion = Locomotion {
            motion: gt_collision::Walker {
                grounded: true,
                ..default()
            },
            ..default()
        };
    }
    for (mut orbit, mut roam, mut view) in &mut cameras {
        reset_heading(&mut roam, &mut orbit.0, &mut view, SPAWN_YAW);
    }
}

/// The stalker on their own feet: not at a wheel or in the rescue helicopter's hands.
pub(crate) type Walker<'w, 's> = Query<
    'w,
    's,
    (
        &'static Player,
        &'static mut Locomotion,
        &'static mut Transform,
        &'static mut MoveOrder,
        Has<Maimed>,
        Has<Mired>,
        Option<&'static effort::CarryLoad>,
        Has<Dying>,
    ),
    (
        Without<Driving>,
        Without<Slung>,
        Without<animation::ExclusiveAvatarPose>,
    ),
>;

/// WASD movement relative to where the camera looks, Shift to run, Space to
/// jump, Left Alt to crouch, Ctrl to crawl; without WASD input the stalker follows its
/// point-and-click [`MoveOrder`]. On a soft leg ([`Maimed`]) they limp at
/// half their walking pace and can neither run nor jump; in a bog's mud
/// ([`Mired`]) they wade at half pace and cannot run. The stalker turns to face the direction of
/// travel, walks through solids lighter than them, climbs the others they press
/// against (all but the unclimbable ones), and stays on the terrain or the top
/// they stand on unless airborne.
pub(crate) fn move_player(
    time: Res<Time>,
    (keys, actions): (Res<ButtonInput<KeyCode>>, Res<Actions<GameAction>>),
    terrain: Res<Terrain>,
    colliders: Solids,
    cameras: Query<&OrbitCamera>,
    mut players: Walker,
    (scene, inventory, mut pillars): WalkExtras,
) {
    let Ok((player, mut locomotion, mut transform, mut order, maimed, mired, load, dying)) =
        players.single_mut()
    else {
        return;
    };
    let overridden = dying || scene.is_some_and(|scene| *scene.get() == CutScene::Playing);
    if overridden {
        order.cancel();
        locomotion.pickup = None;
        locomotion.hold(dying);
        return;
    }
    let before_posture = locomotion.posture;
    let before_gait = locomotion.gait;
    let before_grounded = locomotion.grounded;
    let before_action = locomotion.action;
    let before_phase = std::mem::discriminant(&locomotion.jump_pose);
    let heading = cameras
        .single()
        .map_or(Quat::IDENTITY, |orbit| camera_heading(&orbit.0));

    let mut input = Vec3::ZERO;
    if actions.pressed(GameAction::Forward) {
        input -= Vec3::Z;
    }
    if actions.pressed(GameAction::Back) {
        input += Vec3::Z;
    }
    if actions.pressed(GameAction::Left) {
        input -= Vec3::X;
    }
    if actions.pressed(GameAction::Right) {
        input += Vec3::X;
    }

    let ordered = if input == Vec3::ZERO {
        order.steer(transform.translation.xz())
    } else {
        order.cancel();
        None
    };
    let direction = ordered.map_or(heading * input.normalize_or_zero(), |toward| {
        Vec3::new(toward.x, 0.0, toward.y)
    });

    let context = effort::context_at(
        &terrain,
        transform.translation,
        supporting_solids(&colliders),
        mired,
        effort::carried_load(load, inventory.as_deref()),
    );
    let caps = effort::capabilities(context);
    let dt = time.delta_secs();
    let roll_key = actions::roll_pressed(&actions);
    let intent = WalkIntent {
        direction: direction.xz(),
        posture: actions::requested_posture(&keys),
        run: keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight])
            || ordered.is_some() && order.runs(),
        jump: actions.just_pressed(GameAction::Jump),
        roll: roll_key,
        roll_keys: actions::roll_keys(&actions),
        waypoint: ordered.and_then(|_| order.waypoints().next()),
    };
    let limits = WalkLimits {
        speed_scale: caps.speed_scale,
        jump_scale: caps.jump_scale,
        roll_scale: caps.roll_scale,
        can_run: caps.can_run,
        limping: maimed,
    };
    walk_pillars(&colliders, &mut pillars);
    let ground = |at: Vec2| ground_position(&terrain, Vec3::new(at.x, 0.0, at.y));
    let water_depth = |at: Vec2| terrain.water_depth_at(at.x, at.y);
    let around = Surroundings {
        ground: &ground,
        water_depth: &water_depth,
        pillars: &pillars,
    };
    let rules = player.walk_rules();
    match locomotion
        .motion
        .step(&rules, &mut transform, &intent, limits, &around, dt)
    {
        Walked::Rolled { started } => {
            if started {
                order.cancel();
            }
            locomotion.cancel_pickup();
            if load.is_some() {
                info!(
                    "Avatar roll: t={:.4} at={:?} roll={:?} scale={:.3} owner={:?}",
                    time.elapsed_secs(),
                    transform.translation,
                    locomotion
                        .roll
                        .map(|roll| (roll.pose, roll.direction, roll.clip_time())),
                    caps.roll_scale,
                    locomotion.action,
                );
            }
        }
        Walked::Stepped { at, moved, planned } => {
            order.track_progress(at, moved, planned, dt, Turning::InPlace);
            // A smooth visible/sounded effort change never delays the cap itself.
            let easing = response(8.0, dt);
            locomotion.effort += (1.0 - caps.speed_scale - locomotion.effort) * easing;
            locomotion.mud_effort += (effort::mud_effort(context) - locomotion.mud_effort) * easing;
            if !before_grounded
                || locomotion.posture != Posture::Standing
                || direction != Vec3::ZERO
                || actions.just_pressed(GameAction::Jump)
                || roll_key.is_some()
            {
                locomotion.cancel_pickup();
            }
            if locomotion.grounded && locomotion.pickup.is_some() {
                locomotion.action = AvatarAction::Busy;
            }
            // Use the established native load fixture for transition evidence. No
            // extra logging is active in ordinary play.
            if load.is_some()
                && (locomotion.posture != before_posture
                    || locomotion.gait != before_gait
                    || locomotion.grounded != before_grounded
                    || locomotion.action != before_action
                    || std::mem::discriminant(&locomotion.jump_pose) != before_phase
                    || actions.just_pressed(GameAction::Jump)
                    || keys.any_just_pressed([
                        KeyCode::AltLeft,
                        KeyCode::ControlLeft,
                        KeyCode::ControlRight,
                    ])
                    || keys.any_just_released([
                        KeyCode::AltLeft,
                        KeyCode::ControlLeft,
                        KeyCode::ControlRight,
                    ]))
            {
                info!(
                    "Avatar action: t={:.4} at={:?} posture={:?} gait={:?} owner={:?} jump={:?} grounded={} vy={:.3} alt={} ctrl={} space_edge={}",
                    time.elapsed_secs(),
                    transform.translation,
                    locomotion.posture,
                    locomotion.gait,
                    locomotion.action,
                    locomotion.jump_pose,
                    locomotion.grounded,
                    locomotion.vertical_speed,
                    keys.pressed(KeyCode::AltLeft),
                    keys.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]),
                    actions.just_pressed(GameAction::Jump),
                );
            }
        }
    }
}

fn response(rate: f32, dt: f32) -> f32 {
    -(-rate * dt).exp_m1()
}

fn freefall(y: f32, vy: f32, dt: f32) -> (f32, f32) {
    (y + (vy - 0.5 * GRAVITY * dt) * dt, vy - GRAVITY * dt)
}

/// Keeps a point on the terrain: inside its edges and on its surface.
fn ground_position(terrain: &Terrain, position: Vec3) -> Vec3 {
    let limit = TERRAIN_HALF_SIZE - EDGE_MARGIN;
    let x = position.x.clamp(-limit, limit);
    let z = position.z.clamp(-limit, limit);
    Vec3::new(x, terrain.mesh_height_at(Vec2::new(x, z)), z)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::player::actions::JumpPose;

    #[test]
    fn stalker_cannot_leave_the_terrain() {
        let terrain = Terrain::new();
        let frontier = ground_position(&terrain, Vec3::new(1200.0, 0.0, -1200.0));
        assert_eq!(frontier.xz(), Vec2::new(1200.0, -1200.0));
        let limit = TERRAIN_HALF_SIZE - EDGE_MARGIN;
        let outside = TERRAIN_HALF_SIZE + 20.0;
        let grounded = ground_position(&terrain, Vec3::new(outside, 0.0, -outside));
        assert_eq!((grounded.x, grounded.z), (limit, -limit));
    }

    #[test]
    fn walking_over_hills_keeps_stalker_and_camera_above_ground() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(Terrain::new())
            .add_plugins(controls::test_actions())
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<bevy::input::mouse::AccumulatedMouseMotion>()
            .init_resource::<bevy::input::mouse::AccumulatedMouseScroll>()
            .add_systems(Update, move_player);
        add_camera(&mut app);

        // Camera swung round so W walks toward +X, over the hills and down
        // into the quarry.
        app.world_mut().spawn((
            PlayerCamera,
            Transform::default(),
            camera::stalker_orbit(-std::f32::consts::FRAC_PI_2, Vec3::ZERO),
            camera::stalker_controls(),
            camera::stalker_view(),
        ));
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Locomotion {
                    motion: gt_collision::Walker {
                        grounded: true,
                        ..default()
                    },
                    ..default()
                },
                Transform::from_xyz(0.0, Terrain::new().height_at(0.0, 40.0), 40.0),
            ))
            .id();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);

        let terrain = Terrain::new();
        for _ in 0..400 {
            app.update();
            let feet = app
                .world()
                .get::<Transform>(player)
                .expect("player")
                .translation;
            assert!((feet.y - terrain.mesh_height_at(feet.xz())).abs() < 1e-4);
            let mut cameras = app
                .world_mut()
                .query_filtered::<&Transform, With<PlayerCamera>>();
            let eye = cameras.single(app.world()).expect("camera").translation;
            assert!(
                eye.y > terrain.height_at(eye.x, eye.z),
                "camera underground at {eye}"
            );
        }
        let feet = app
            .world()
            .get::<Transform>(player)
            .expect("player")
            .translation;
        assert!(feet.x > 60.0, "stalker should have run east, at {feet}");
        let locomotion = app.world().get::<Locomotion>(player).expect("locomotion");
        assert_eq!(locomotion.gait, Gait::Run);
    }

    #[test]
    fn a_soft_leg_halves_the_walk_and_neither_runs_nor_jumps() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(Terrain::new())
            .add_plugins(controls::test_actions())
            .add_systems(Update, move_player);
        app.world_mut().spawn((
            PlayerCamera,
            Transform::default(),
            camera::stalker_orbit(0.0, Vec3::ZERO),
        ));
        let start = ground_position(&Terrain::new(), Vec3::new(40.0, 0.0, -60.0));
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Maimed,
                Locomotion {
                    motion: gt_collision::Walker {
                        grounded: true,
                        ..default()
                    },
                    ..default()
                },
                Transform::from_translation(start),
            ))
            .id();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyW);
        keys.press(KeyCode::ShiftLeft);
        keys.press(KeyCode::Space);
        for _ in 0..40 {
            app.update();
            let locomotion = app.world().get::<Locomotion>(player).expect("player");
            assert!(locomotion.grounded, "no jump");
            assert_ne!(locomotion.gait, Gait::Run);
        }
        let locomotion = app.world().get::<Locomotion>(player).expect("player");
        let speed = locomotion.planar_velocity.length();
        let half = Player::default().walk_speed * 0.5;
        assert!((speed - half).abs() < 0.1, "limping at {speed}");
    }

    #[test]
    fn bog_mud_halves_the_walk_and_stops_the_run() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(Terrain::new())
            .add_plugins(controls::test_actions())
            .add_systems(Update, move_player);
        app.world_mut().spawn((
            PlayerCamera,
            Transform::default(),
            camera::stalker_orbit(0.0, Vec3::ZERO),
        ));
        let start = ground_position(&Terrain::new(), Vec3::new(40.0, 0.0, -60.0));
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Mired,
                Locomotion {
                    motion: gt_collision::Walker {
                        grounded: true,
                        ..default()
                    },
                    ..default()
                },
                Transform::from_translation(start),
            ))
            .id();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyW);
        keys.press(KeyCode::ShiftLeft);
        for _ in 0..40 {
            app.update();
            let locomotion = app.world().get::<Locomotion>(player).expect("player");
            assert_ne!(locomotion.gait, Gait::Run, "no running in the mud");
        }
        let locomotion = app.world().get::<Locomotion>(player).expect("player");
        let speed = locomotion.planar_velocity.length();
        let half = Player::default().walk_speed * 0.5;
        assert!((speed - half).abs() < 0.1, "wading at {speed}");
    }

    #[test]
    fn move_orders_walk_to_the_target_until_wasd_takes_over() {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        let terrain = Terrain::new();
        let start = ground_position(&terrain, Vec3::new(40.0, 0.0, -60.0));
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(Terrain::new())
            .add_plugins(controls::test_actions())
            .add_systems(Update, move_player);
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Locomotion {
                    motion: gt_collision::Walker {
                        grounded: true,
                        ..default()
                    },
                    ..default()
                },
                Transform::from_translation(start),
            ))
            .id();
        let target = start.xz() + Vec2::new(4.0, -3.0);
        app.world_mut()
            .get_mut::<MoveOrder>(player)
            .expect("order")
            .give(vec![target], start.xz(), false, orders::STALKER_ARRIVAL);
        for _ in 0..120 {
            app.update();
        }
        let at = app
            .world()
            .get::<Transform>(player)
            .expect("stalker")
            .translation;
        assert!(at.xz().distance(target) < 0.5, "stopped at {at}");
        let mut order = app.world_mut().get_mut::<MoveOrder>(player).expect("order");
        assert_eq!(order.steer(at.xz()), None, "arrival clears the order");

        order.give(
            vec![target + Vec2::new(30.0, 0.0)],
            at.xz(),
            false,
            orders::STALKER_ARRIVAL,
        );
        assert!(order.runs());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyS);
        app.update();
        let mut order = app.world_mut().get_mut::<MoveOrder>(player).expect("order");
        assert_eq!(order.steer(at.xz()), None, "WASD cancels the order");
    }

    /// An app that runs [`move_player`] at 20 Hz for a stalker at (0, 0)
    /// facing -Z, holding `keys`.
    fn moving_app(keys: &[KeyCode]) -> (App, Entity) {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(Terrain::new())
            .add_plugins(controls::test_actions())
            .add_systems(Update, move_player);
        app.world_mut()
            .spawn((Transform::default(), camera::stalker_orbit(0.0, Vec3::ZERO)));
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Locomotion {
                    motion: gt_collision::Walker {
                        grounded: true,
                        ..default()
                    },
                    ..default()
                },
                Transform::from_xyz(0.0, Terrain::new().height_at(0.0, 0.0), 0.0),
            ))
            .id();
        let mut input = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        for &key in keys {
            input.press(key);
        }
        (app, player)
    }

    fn feet(app: &App, player: Entity) -> Vec3 {
        app.world()
            .get::<Transform>(player)
            .expect("player")
            .translation
    }

    /// A 1.2 m solid, 0.8 m across, 5 m ahead of the stalker.
    fn solid_ahead(app: &mut App) -> f32 {
        use crate::world::Pillar;

        const ROCK: &[Pillar] = &[Pillar::centered(0.4, 1.2)];
        let ground = Terrain::new().height_at(0.0, -5.0);
        let rock = Transform::from_xyz(0.0, ground + 0.6, -5.0);
        app.world_mut()
            .spawn((Collider(ROCK), rock, GlobalTransform::from(rock)));
        ground
    }

    #[test]
    fn stalker_bumps_into_unclimbable_solids() {
        let (mut app, player) = moving_app(&[KeyCode::KeyW]);
        solid_ahead(&mut app);
        let mut walls = app.world_mut().query_filtered::<Entity, With<Collider>>();
        let wall = walls.single(app.world()).expect("one solid");
        app.world_mut().entity_mut(wall).insert(Unclimbable);
        for _ in 0..100 {
            app.update();
            let distance = feet(&app, player).xz().distance(Vec2::new(0.0, -5.0));
            assert!(distance >= 0.75 - 1e-4, "inside the wall, {distance} m off");
        }
        assert!(feet(&app, player).z > -5.0, "walked through the wall");
    }

    #[test]
    fn stalker_climbs_onto_a_rock_and_over_it() {
        let (mut app, player) = moving_app(&[KeyCode::KeyW]);
        let ground = solid_ahead(&mut app);
        let (mut climbed, mut highest) = (false, f32::MIN);
        for _ in 0..140 {
            app.update();
            let gait = app
                .world()
                .get::<Locomotion>(player)
                .expect("locomotion")
                .gait;
            climbed |= gait == Gait::Climb;
            highest = highest.max(feet(&app, player).y - ground);
        }
        assert!(climbed, "never climbed");
        assert!(highest > 1.15, "never stood on the rock, {highest} m up");
        assert!(feet(&app, player).z < -5.8, "stuck at the rock");
    }

    #[test]
    fn ctrl_crawls_slowly_and_cannot_jump() {
        let (mut app, player) = moving_app(&[KeyCode::ControlLeft, KeyCode::KeyW, KeyCode::Space]);
        for _ in 0..40 {
            app.update();
        }
        let locomotion = app.world().get::<Locomotion>(player).expect("locomotion");
        assert_eq!(locomotion.gait, Gait::Crawl);
        assert!(locomotion.grounded);
        let travelled = feet(&app, player).xz().length();
        let crawl_speed = Player::default().crawl_speed;
        assert!(
            travelled >= 1.30 && travelled <= crawl_speed * 39.0 * 0.05 + 1e-4,
            "{travelled} m"
        );
    }

    fn responsive_app() -> (App, Entity) {
        let terrain = Terrain::new();
        let start = ground_position(&terrain, Vec3::ZERO);
        assert_eq!(terrain.water_depth_at(start.x, start.z), 0.0);
        let mut app = App::new();
        app.init_resource::<Time>()
            .insert_resource(terrain)
            .add_plugins(controls::test_actions())
            .add_systems(Update, move_player);
        app.world_mut().spawn((
            PlayerCamera,
            Transform::default(),
            camera::stalker_orbit(0.0, Vec3::ZERO),
        ));
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Locomotion {
                    motion: gt_collision::Walker {
                        grounded: true,
                        ..default()
                    },
                    ..default()
                },
                Transform::from_translation(start),
            ))
            .id();
        (app, player)
    }

    #[test]
    fn avatar_roll_four_directions_preserve_start_facing() {
        use actions::RollDirection::*;
        for yaw in [0.0, PI / 2.0] {
            for (key, pose, local) in [
                (KeyCode::Digit2, Forward, Vec3::Z),
                (KeyCode::Digit3, Back, Vec3::NEG_Z),
                (KeyCode::KeyQ, Left, Vec3::X),
                (KeyCode::KeyE, Right, Vec3::NEG_X),
            ] {
                let (mut app, player) = responsive_app();
                let start = feet(&app, player);
                let facing = Quat::from_rotation_y(yaw);
                app.world_mut()
                    .get_mut::<Transform>(player)
                    .unwrap()
                    .rotation = facing;
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .press(key);
                advance_update(&mut app, Duration::from_millis(20));
                assert_eq!(
                    app.world()
                        .get::<Locomotion>(player)
                        .unwrap()
                        .roll
                        .unwrap()
                        .pose,
                    pose
                );
                app.world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .clear_just_pressed(key);
                for _ in 1..110 {
                    advance_update(&mut app, Duration::from_millis(20));
                }
                let moved = feet(&app, player).xz() - start.xz();
                let expected = (facing * local).xz();
                assert!(moved.distance(expected * 6.0) < 0.001, "{key:?}: {moved}");
                let after = app.world().get::<Transform>(player).unwrap().rotation * Vec3::Z;
                assert!(after.distance(facing * Vec3::Z) < 1e-5);
            }
        }
    }

    #[test]
    fn avatar_roll_hold_distance_and_cap_follow_only_the_starting_key() {
        for key in [
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::KeyQ,
            KeyCode::KeyE,
        ] {
            for (held_ms, metres) in [
                (0, 2.0),
                (60, 2.0),
                (100, 2.0),
                (1000, 3.89474),
                (2000, 6.0),
                (3000, 6.0),
            ] {
                let (mut app, player) = responsive_app();
                let start = feet(&app, player);
                let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                keys.press(key);
                if held_ms == 0 {
                    keys.release(key);
                }
                for index in 0..(held_ms / 20) {
                    advance_update(&mut app, Duration::from_millis(20));
                    if index == 0 {
                        assert!(feet(&app, player).xz().distance(start.xz()) > 0.14);
                        app.world_mut()
                            .resource_mut::<ButtonInput<KeyCode>>()
                            .clear();
                    }
                }
                let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                keys.release(key);
                if held_ms > 0 && held_ms < 2000 {
                    let other = if key == KeyCode::Digit2 {
                        KeyCode::KeyE
                    } else {
                        KeyCode::Digit2
                    };
                    keys.press(other);
                }
                for _ in 0..20 {
                    advance_update(&mut app, Duration::from_millis(20));
                    app.world_mut()
                        .resource_mut::<ButtonInput<KeyCode>>()
                        .clear();
                }
                let distance = feet(&app, player).xz().distance(start.xz());
                assert!(
                    (distance - metres).abs() < 0.001,
                    "{key:?} held {held_ms}ms: {distance}"
                );
                assert!(
                    app.world()
                        .get::<Locomotion>(player)
                        .unwrap()
                        .roll
                        .is_none()
                );
            }
        }
    }

    #[test]
    fn avatar_roll_rotated_free_camera_and_order_intent() {
        use actions::RollDirection;
        let (mut app, player) = responsive_app();
        let start = feet(&app, player);
        {
            let world = app.world_mut();
            let mut cameras = world.query::<(&mut OrbitCamera, &mut ViewRoam)>();
            let (mut camera, mut roam) = cameras.single_mut(world).unwrap();
            camera.0.yaw = PI / 2.0;
            roam.free_focus = Some(Vec2::new(5.0, 5.0));
        }
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyW);
        keys.press(KeyCode::Digit2);
        advance_update(&mut app, Duration::from_millis(100));
        let roll = app.world().get::<Locomotion>(player).unwrap().roll.unwrap();
        assert_eq!(roll.pose, RollDirection::Forward);
        assert!((feet(&app, player).xz() - start.xz()).distance(0.75 * Vec2::Y) < 1e-4);

        // The roll key overrides the route and cancels its waypoints.
        // Relative to an avatar now facing world +X, the forward roll travels +X.
        let (mut app, player) = responsive_app();
        let start = feet(&app, player);
        app.world_mut()
            .get_mut::<Transform>(player)
            .unwrap()
            .rotation = Quat::from_rotation_y(PI / 2.0);
        app.world_mut().get_mut::<MoveOrder>(player).unwrap().give(
            vec![start.xz() - 10.0 * Vec2::Y],
            start.xz(),
            false,
            0.1,
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit2);
        advance_update(&mut app, Duration::from_millis(100));
        let roll = app.world().get::<Locomotion>(player).unwrap().roll.unwrap();
        assert_eq!(roll.pose, RollDirection::Forward);
        assert!((feet(&app, player).xz() - start.xz()).distance(0.75 * Vec2::X) < 1e-4);
        assert!(
            !app.world()
                .get::<MoveOrder>(player)
                .unwrap()
                .has_waypoints()
        );
        let facing = app.world().get::<Transform>(player).unwrap().rotation * Vec3::Z;
        assert!(facing.distance(Vec3::X) < 1e-5);
    }

    #[test]
    fn avatar_roll_immediate_start() {
        let (mut app, player) = responsive_app();
        let start = feet(&app, player);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit2);
        advance_update(&mut app, Duration::from_millis(40));
        assert!(feet(&app, player).xz().distance(start.xz()) > 0.05);
        let gait = app.world().get::<Locomotion>(player).expect("player").gait;
        assert!(gait.is_moving() && !gait.is_prone());
    }

    #[test]
    fn avatar_roll_load_scale() {
        let distance = |load| {
            let (mut app, player) = responsive_app();
            let start = feet(&app, player);
            app.world_mut()
                .entity_mut(player)
                .insert(effort::CarryLoad(load));
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Digit2);
            advance_update(&mut app, Duration::from_millis(20));
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear_just_pressed(KeyCode::Digit2);
            for _ in 0..50 {
                advance_update(&mut app, Duration::from_millis(20));
            }
            start.xz().distance(feet(&app, player).xz())
        };
        let empty = distance(0.0);
        let full = distance(1.0);
        assert!(
            empty > 1.0 && full > 0.1 && full < empty * 0.5,
            "{empty}, {full}"
        );
    }

    #[test]
    fn avatar_roll_actual_inventory_scales_travel_then_releases() {
        use crate::zone::collect::{Collectible, Hoard};
        use crate::zone::inventory::{Inventory, SMALL_SLOTS};
        let (mut app, player) = responsive_app();
        let start = feet(&app, player);
        app.world_mut().init_resource::<Inventory>();
        let run = |app: &mut App| {
            app.world_mut()
                .get_mut::<Transform>(player)
                .expect("body")
                .translation = start;
            app.world_mut()
                .get_mut::<Locomotion>(player)
                .expect("motion")
                .stand_still();
            {
                let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
                keys.reset(KeyCode::Digit2);
                keys.press(KeyCode::Digit2);
            }
            advance_update(app, Duration::from_millis(20));
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear_just_pressed(KeyCode::Digit2);
            for _ in 0..50 {
                advance_update(app, Duration::from_millis(20));
            }
            start.xz().distance(feet(app, player).xz())
        };
        let empty = run(&mut app);
        for id in 0..SMALL_SLOTS {
            app.world_mut()
                .resource_mut::<Inventory>()
                .take(
                    Collectible {
                        hoard: Hoard::Stash,
                        id: id as u16,
                    },
                    false,
                )
                .expect("small slot");
        }
        let full = run(&mut app);
        app.world_mut().resource_mut::<Inventory>().drop_all();
        let released = run(&mut app);
        assert!(
            empty > 1.0 && full < empty * 0.5 && (empty - released).abs() < 1e-4,
            "empty={empty} full={full} released={released}"
        );
    }

    #[test]
    fn avatar_roll_obstacle_and_depth() {
        let (mut app, player) = responsive_app();
        let start = feet(&app, player);
        const WALL: &[crate::world::Pillar] = &[crate::world::Pillar {
            x: 0.0,
            z: 0.0,
            radius: 0.07,
            bottom: 0.0,
            top: 2.0,
        }];
        let wall = start + Vec3::Z * 1.3;
        app.world_mut().spawn((
            Collider(WALL),
            GlobalTransform::from_translation(wall),
            Unclimbable,
        ));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Digit2);
        advance_update(&mut app, Duration::from_millis(750));
        let at = feet(&app, player);
        assert!(
            at.z > start.z && at.z <= wall.z - WALL[0].radius - actions::ROLL_BODY.radius + 1e-4,
            "{at:?}"
        );
        assert!(
            app.world()
                .get::<Locomotion>(player)
                .expect("motion")
                .roll
                .is_none()
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear_just_pressed(KeyCode::Digit2);
        advance_update(&mut app, Duration::from_millis(20));
        assert_eq!(
            app.world()
                .get::<Locomotion>(player)
                .expect("motion")
                .posture,
            Posture::Standing
        );

        let (mut app, player) = responsive_app();
        let terrain = app.world().resource::<Terrain>();
        let start = ground_position(terrain, Vec3::new(-1700.0, 0.0, 760.0));
        assert!(
            terrain.water_depth_at(start.x - 0.08, start.z)
                > terrain.water_depth_at(start.x, start.z)
        );
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = start;
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyE);
        }
        advance_update(&mut app, Duration::from_millis(100));
        assert_eq!(feet(&app, player).xz(), start.xz());
        assert!(
            app.world()
                .get::<Locomotion>(player)
                .expect("motion")
                .roll
                .is_none()
        );
    }

    #[test]
    fn avatar_roll_no_unexpected_queue() {
        let (mut app, player) = responsive_app();
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::Space);
            keys.press(KeyCode::Digit2);
        }
        advance_update(&mut app, Duration::from_millis(20));
        let motion = app.world().get::<Locomotion>(player).expect("motion");
        assert!(!motion.grounded);
        assert!(motion.roll.is_none(), "jump has priority");
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::Space);
            keys.clear_just_pressed(KeyCode::Space);
            keys.release(KeyCode::Digit2);
            keys.press(KeyCode::Digit2);
        }
        advance_update(&mut app, Duration::from_millis(20));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear_just_pressed(KeyCode::Digit2);
        for _ in 0..60 {
            advance_update(&mut app, Duration::from_millis(20));
            assert!(
                app.world()
                    .get::<Locomotion>(player)
                    .expect("motion")
                    .roll
                    .is_none()
            );
        }
        assert!(
            app.world()
                .get::<Locomotion>(player)
                .expect("motion")
                .grounded
        );
    }

    #[test]
    fn avatar_actions_crouch_headroom() {
        let (mut app, player) = responsive_app();
        let before = feet(&app, player);
        // Roof low enough for the intended crouch, too low for standing.
        const ROOF: &[crate::world::Pillar] = &[crate::world::Pillar {
            x: 0.0,
            z: 0.0,
            radius: 0.8,
            bottom: 1.3,
            top: 1.6,
        }];
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::AltLeft);
        advance_update(&mut app, Duration::from_millis(16));
        let roof = Transform::from_translation(before);
        app.world_mut()
            .spawn((Collider(ROOF), GlobalTransform::from(roof)));
        // Releasing Alt while beneath the roof must retain the low stance and
        // must not eject the actor horizontally to make room for standing.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::AltLeft);
        advance_update(&mut app, Duration::from_millis(16));
        assert!(before.distance(feet(&app, player)) < 0.01);
        let motion = app.world().get::<Locomotion>(player).expect("motion");
        assert_eq!(motion.posture, Posture::Crouching);
        assert_eq!(motion.gait, Gait::CrouchIdle);
        assert!(!motion.gait.is_moving() && !motion.gait.is_prone());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Space);
        advance_update(&mut app, Duration::from_millis(16));
        assert!(
            app.world()
                .get::<Locomotion>(player)
                .expect("motion")
                .grounded
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset(KeyCode::Space);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        for _ in 0..125 {
            advance_update(&mut app, Duration::from_millis(16));
        }
        assert!(feet(&app, player).xz().distance(before.xz()) > 1.2);
        assert_eq!(
            app.world()
                .get::<Locomotion>(player)
                .expect("motion")
                .posture,
            Posture::Standing
        );
    }

    #[test]
    fn avatar_actions_prone_compatibility() {
        let (mut app, player) = responsive_app();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        for key in [
            KeyCode::AltLeft,
            KeyCode::ControlLeft,
            KeyCode::KeyW,
            KeyCode::Space,
            KeyCode::ShiftLeft,
        ] {
            keys.press(key);
        }
        advance_update(&mut app, Duration::from_millis(16));
        let motion = app.world().get::<Locomotion>(player).expect("motion");
        assert_eq!(motion.posture, Posture::Prone);
        assert_eq!(motion.gait, Gait::Crawl);
        assert_eq!(motion.action, AvatarAction::Free);
        assert!(motion.grounded);
        assert_eq!(STALKER_WALK.body(motion.posture).height, PRONE.height);
        assert!(planar_velocity(&app, player).length() <= Player::default().crawl_speed);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::ControlLeft);
        advance_update(&mut app, Duration::from_millis(16));
        let motion = app.world().get::<Locomotion>(player).expect("motion");
        assert_eq!(motion.posture, Posture::Crouching);
        assert_eq!(motion.gait, Gait::CrouchWalk);
        assert!(!motion.gait.is_prone());
        assert!(motion.gait.is_moving());
        assert!(STALKER_WALK.body(motion.posture).height > PRONE.height);
        assert!(planar_velocity(&app, player).length() <= actions::CROUCH_SPEED);
    }

    #[test]
    fn avatar_actions_same_frame_priority() {
        let (mut app, player) = responsive_app();
        let before = feet(&app, player);
        app.world_mut()
            .insert_resource(State::new(CutScene::Playing));
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::Space);
        keys.press(KeyCode::KeyW);
        advance_update(&mut app, Duration::from_millis(16));
        assert_eq!(feet(&app, player), before);
        let motion = app.world().get::<Locomotion>(player).expect("motion");
        assert_eq!(motion.action, AvatarAction::Overridden);
        assert_eq!(motion.jump_pose, JumpPose::Grounded);
        app.world_mut().insert_resource(State::new(CutScene::Off));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        advance_update(&mut app, Duration::from_millis(16));
        let motion = app.world().get::<Locomotion>(player).expect("motion");
        assert_eq!(motion.action, AvatarAction::Free);
        assert!(motion.grounded, "blocked input is not queued");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset(KeyCode::Space);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Space);
        advance_update(&mut app, Duration::from_millis(16));
        let motion = app.world().get::<Locomotion>(player).expect("motion");
        assert_eq!(motion.action, AvatarAction::Takeoff);
        assert_eq!(motion.jump_pose, JumpPose::Rising);
    }

    #[test]
    fn avatar_actions_death_owns_the_update_over_player_inputs() {
        let (mut app, player) = responsive_app();
        let before = feet(&app, player);
        let pose = *app.world().get::<Transform>(player).expect("pose");
        app.world_mut()
            .entity_mut(player)
            .insert(death::dying(DeathMotion::Slump, &pose, 0.0));
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        for key in [
            KeyCode::Space,
            KeyCode::AltLeft,
            KeyCode::ControlLeft,
            KeyCode::ShiftLeft,
            KeyCode::KeyW,
        ] {
            keys.press(key);
        }
        advance_update(&mut app, Duration::from_millis(16));
        assert_eq!(feet(&app, player), before);
        let motion = app.world().get::<Locomotion>(player).expect("motion");
        assert_eq!(motion.action, AvatarAction::Overridden);
        assert_eq!(motion.posture, Posture::Standing);
        assert_eq!(motion.jump_pose, JumpPose::Grounded);
        assert!(motion.grounded);
    }

    #[test]
    fn avatar_actions_takeoff_owns_update_before_climb() {
        let (mut app, player) = responsive_app();
        let before = feet(&app, player);
        const ROCK: &[crate::world::Pillar] = &[crate::world::Pillar {
            x: 0.0,
            z: -0.72,
            radius: 0.4,
            bottom: 0.0,
            top: 1.2,
        }];
        app.world_mut()
            .spawn((Collider(ROCK), GlobalTransform::from_translation(before)));
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyW);
        keys.press(KeyCode::Space);
        advance_update(&mut app, Duration::from_millis(16));
        let motion = app.world().get::<Locomotion>(player).expect("motion");
        assert!(feet(&app, player).y > before.y);
        assert_eq!(motion.action, AvatarAction::Takeoff);
        assert_eq!(motion.gait, Gait::Jump);
        assert!(!motion.grounded);
    }

    #[test]
    fn avatar_actions_crouch_rejects_uphill_step_into_ceiling() {
        let (mut app, player) = responsive_app();
        let before = feet(&app, player);
        const ROOF_AND_STEP: &[crate::world::Pillar] = &[
            crate::world::Pillar {
                x: 0.0,
                z: -1.0,
                radius: 0.4,
                bottom: 1.32,
                top: 1.45,
            },
            crate::world::Pillar {
                x: 0.0,
                z: -1.0,
                radius: 0.4,
                bottom: -0.1,
                top: 0.3,
            },
        ];
        app.world_mut().spawn((
            Collider(ROOF_AND_STEP),
            GlobalTransform::from_translation(before),
        ));
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::AltLeft);
        keys.press(KeyCode::KeyW);
        for _ in 0..80 {
            advance_update(&mut app, Duration::from_millis(16));
        }
        let after = feet(&app, player);
        assert!(
            after.z < before.z - 0.1 && after.z > before.z - 0.4,
            "{before:?} -> {after:?}"
        );
        let motion = app.world().get::<Locomotion>(player).expect("motion");
        assert_eq!(motion.posture, Posture::Crouching);
        assert!(motion.grounded);
        assert!(after.y < before.y + 0.15, "must never rise into the roof");
    }

    #[test]
    fn avatar_actions_jump_ceiling() {
        let (mut app, player) = responsive_app();
        let before = feet(&app, player);
        const ROOF: &[crate::world::Pillar] = &[crate::world::Pillar {
            x: 0.0,
            z: 0.0,
            radius: 0.8,
            bottom: 1.95,
            top: 2.2,
        }];
        app.world_mut()
            .spawn((Collider(ROOF), GlobalTransform::from_translation(before)));
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Space);
        advance_update(&mut app, Duration::from_millis(16));
        assert!(
            feet(&app, player).y > before.y,
            "valid input rises immediately"
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset(KeyCode::Space);
        for _ in 0..50 {
            advance_update(&mut app, Duration::from_millis(16));
            assert!(feet(&app, player).y + STANDING.height <= before.y + 1.9501);
            assert!(feet(&app, player).xz().distance(before.xz()) < 0.01);
        }
        assert!(
            app.world()
                .get::<Locomotion>(player)
                .expect("motion")
                .grounded
        );
    }

    #[test]
    fn avatar_actions_jump_and_land() {
        let (mut app, player) = responsive_app();
        let before = feet(&app, player);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Space);
        advance_update(&mut app, Duration::from_millis(16));
        assert!(feet(&app, player).y > before.y);
        assert!(
            !app.world()
                .get::<Locomotion>(player)
                .expect("motion")
                .grounded
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset(KeyCode::Space);
        for _ in 0..100 {
            advance_update(&mut app, Duration::from_millis(16));
            if app
                .world()
                .get::<Locomotion>(player)
                .expect("motion")
                .grounded
            {
                break;
            }
        }
        assert!(matches!(
            app.world()
                .get::<Locomotion>(player)
                .expect("motion")
                .jump_pose,
            JumpPose::Landing { .. }
        ));
        assert!(
            app.world()
                .get::<Locomotion>(player)
                .expect("motion")
                .grounded
        );
        let before = feet(&app, player);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        advance_update(&mut app, Duration::from_millis(16));
        assert!(feet(&app, player).xz().distance(before.xz()) > 0.01);
        assert!(
            app.world()
                .get::<Locomotion>(player)
                .expect("motion")
                .grounded
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Space);
        advance_update(&mut app, Duration::from_millis(16));
        let motion = app.world().get::<Locomotion>(player).expect("motion");
        assert_eq!(
            motion.action,
            AvatarAction::Takeoff,
            "new jump interrupts landing pose"
        );
        assert_eq!(motion.jump_pose, JumpPose::Rising);
    }

    #[test]
    fn avatar_effort_immediate_load_and_injury_caps() {
        let (mut app, player) = responsive_app();
        let at = Vec2::new(840.0, -108.0);
        let terrain = app.world().resource::<Terrain>();
        assert_ne!(terrain.footing_at(at), crate::world::Footing::Mud);
        let ground = terrain.mesh_height_at(at);
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = at.extend(ground).xzy();
        app.world_mut()
            .entity_mut(player)
            .insert(effort::CarryLoad(1.0));
        let dt = Duration::from_millis(20);
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyW);
        }
        let before = feet(&app, player);
        advance_update(&mut app, dt);
        let state = app.world().get::<Locomotion>(player).expect("player");
        assert_eq!(state.gait, Gait::Walk);
        assert!((state.planar_velocity.length() - 1.8 * 0.65).abs() < 1e-4);
        assert!(before.xz().distance(feet(&app, player).xz()) > 0.0);
        assert!(
            state.effort > 0.0 && state.effort < 0.35,
            "only presentation eases"
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);
        advance_update(&mut app, dt);
        let state = app.world().get::<Locomotion>(player).expect("player");
        assert_eq!(state.gait, Gait::Run);
        assert!((state.planar_velocity.length() - 4.5 * 0.65).abs() < 1e-4);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Space);
        advance_update(&mut app, dt);
        let state = app.world().get::<Locomotion>(player).expect("player");
        assert_eq!(state.gait, Gait::Jump);
        assert!(
            state.vertical_speed > 0.0
                && state.vertical_speed < Player::default().jump_speed * 0.46
        );

        // Injury wins, even after the fixture load is removed.
        app.world_mut()
            .entity_mut(player)
            .remove::<effort::CarryLoad>()
            .insert(Maimed);
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = at.extend(ground).xzy();
        app.world_mut()
            .get_mut::<Locomotion>(player)
            .expect("player")
            .stand_still();
        advance_update(&mut app, dt);
        let state = app.world().get::<Locomotion>(player).expect("player");
        assert!(state.grounded && state.gait == Gait::Walk);
        assert!((state.planar_velocity.length() - 0.9).abs() < 1e-4);
    }

    fn advance_update(app: &mut App, dt: Duration) {
        app.world_mut().resource_mut::<Time>().advance_by(dt);
        // Actions are read in `PreUpdate`.
        app.world_mut().run_schedule(PreUpdate);
        app.world_mut().run_schedule(Update);
    }

    fn responsive_step(app: &mut App, player: Entity, dt: Duration) {
        advance_update(app, dt);
        let at = feet(app, player);
        assert_eq!(
            app.world().resource::<Terrain>().water_depth_at(at.x, at.z),
            0.0,
            "response fixture must remain dry at {at}"
        );
    }

    fn planar_velocity(app: &App, player: Entity) -> Vec2 {
        app.world()
            .get::<Locomotion>(player)
            .expect("locomotion")
            .planar_velocity
    }

    #[derive(Debug)]
    struct ResponseTrial {
        fps: u32,
        first_motion: f32,
        first_speed: f32,
        ninety_percent: f32,
        run_distance: f32,
        release_speed: f32,
        stopped: f32,
        coast_distance: f32,
        first_reverse_step: f32,
        reversed: f32,
        reverse_distance: f32,
        maximum_speed: f32,
    }

    fn response_trial(fps: u32) -> ResponseTrial {
        let (mut app, player) = responsive_app();
        let dt = Duration::from_secs_f64(1.0 / f64::from(fps));
        let seconds = dt.as_secs_f32();
        let speed = Player::default().run_speed;
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyW);
            keys.press(KeyCode::ShiftLeft);
        }

        let start = feet(&app, player);
        let mut first_motion = None;
        let mut first_speed = 0.0;
        let mut ninety_percent = None;
        let mut maximum_speed: f32 = 0.0;
        for frame in 1..=fps / 2 {
            responsive_step(&mut app, player, dt);
            let travelled = start.z - feet(&app, player).z;
            let velocity = planar_velocity(&app, player).length();
            if frame == 1 {
                first_speed = travelled / seconds;
            }
            if travelled > 1e-6 && first_motion.is_none() {
                first_motion = Some(frame as f32 * seconds);
            }
            if velocity >= 0.9 * speed && ninety_percent.is_none() {
                ninety_percent = Some(frame as f32 * seconds);
            }
            maximum_speed = maximum_speed.max(velocity);
        }
        let run_distance = start.z - feet(&app, player).z;

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::KeyW);
        let release = feet(&app, player);
        let mut release_speed = 0.0;
        let mut stopped = None;
        for frame in 1..=fps / 2 {
            responsive_step(&mut app, player, dt);
            let velocity = planar_velocity(&app, player).length();
            if frame == 1 {
                release_speed = velocity;
            }
            if velocity <= 0.05 && stopped.is_none() {
                stopped = Some(frame as f32 * seconds);
            }
            maximum_speed = maximum_speed.max(velocity);
        }
        let coast_distance = release.z - feet(&app, player).z;

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        for _ in 0..fps / 2 {
            responsive_step(&mut app, player, dt);
        }
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::KeyW);
            keys.press(KeyCode::KeyS);
        }
        let reverse = feet(&app, player);
        let mut first_reverse_step = 0.0;
        let mut reversed = None;
        for frame in 1..=fps / 2 {
            let before = feet(&app, player);
            responsive_step(&mut app, player, dt);
            let step = feet(&app, player).z - before.z;
            if frame == 1 {
                first_reverse_step = step;
            }
            if step > 1e-6 && reversed.is_none() {
                reversed = Some(frame as f32 * seconds);
            }
            maximum_speed = maximum_speed.max(planar_velocity(&app, player).length());
        }
        ResponseTrial {
            fps,
            first_motion: first_motion.unwrap_or(f32::INFINITY),
            first_speed,
            ninety_percent: ninety_percent.unwrap_or(f32::INFINITY),
            run_distance,
            release_speed,
            stopped: stopped.unwrap_or(f32::INFINITY),
            coast_distance,
            first_reverse_step,
            reversed: reversed.unwrap_or(f32::INFINITY),
            reverse_distance: feet(&app, player).z - reverse.z,
            maximum_speed,
        }
    }

    #[test]
    fn responsive_intent_without_fixed_tick() {
        #[derive(Resource, Default)]
        struct FixedTicks(u32);

        let (mut app, player) = responsive_app();
        app.init_resource::<FixedTicks>()
            .add_systems(FixedUpdate, |mut ticks: ResMut<FixedTicks>| ticks.0 += 1);
        let dt = Duration::from_secs_f64(1.0 / 120.0);
        let start = feet(&app, player);
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyW);
            keys.press(KeyCode::ShiftLeft);
        }
        responsive_step(&mut app, player, dt);

        assert_eq!(app.world().resource::<FixedTicks>().0, 0);
        let accepted = start.z - feet(&app, player).z;
        let requested = Player::default().run_speed * dt.as_secs_f32();
        assert!(
            accepted >= requested * 0.25 && accepted <= requested + 1e-5,
            "first Update accepted {accepted:.5} m of {requested:.5} m"
        );
    }

    #[test]
    fn responsive_release_and_reverse() {
        let trial = response_trial(120);
        assert!(
            trial.release_speed <= 0.1 * Player::default().run_speed,
            "release left {:.3} m/s on its first Update",
            trial.release_speed
        );
        assert!(
            trial.first_reverse_step > 0.0,
            "reverse first moved {:.5} m along the new direction",
            trial.first_reverse_step
        );
    }

    #[test]
    fn responsive_frame_rate_matrix() {
        let trials = [30, 60, 120].map(response_trial);
        for trial in &trials {
            println!(
                "fps={} first={:.1}ms first_speed={:.3}m/s ninety={:.1}ms \
                 run={:.3}m release_speed={:.3}m/s stopped={:.1}ms coast={:.3}m \
                 reverse_first={:.5}m reversed={:.1}ms reverse={:.3}m max={:.3}m/s",
                trial.fps,
                trial.first_motion * 1000.0,
                trial.first_speed,
                trial.ninety_percent * 1000.0,
                trial.run_distance,
                trial.release_speed,
                trial.stopped * 1000.0,
                trial.coast_distance,
                trial.first_reverse_step,
                trial.reversed * 1000.0,
                trial.reverse_distance,
                trial.maximum_speed,
            );
        }
        for trial in &trials {
            let frame = 1.0 / trial.fps as f32;
            assert!(trial.first_motion <= frame + 1e-5, "{trial:?}");
            assert!(trial.ninety_percent <= 0.0401, "{trial:?}");
            assert!(trial.stopped <= frame + 1e-5, "{trial:?}");
            assert!(trial.reversed <= frame + 1e-5, "{trial:?}");
            assert!(
                trial.maximum_speed <= Player::default().run_speed + 1e-4,
                "{trial:?}"
            );
        }
        let spread = |values: [f32; 3]| {
            values.into_iter().fold(f32::NEG_INFINITY, f32::max)
                - values.into_iter().fold(f32::INFINITY, f32::min)
        };
        assert!(spread(trials.each_ref().map(|trial| trial.run_distance)) < 0.08);
        assert!(spread(trials.each_ref().map(|trial| trial.reverse_distance)) < 0.08);
    }

    #[test]
    fn responsive_mouse_order_starts_on_its_first_update() {
        let (mut app, player) = responsive_app();
        let dt = Duration::from_secs_f64(1.0 / 120.0);
        let start = feet(&app, player);
        app.world_mut()
            .get_mut::<MoveOrder>(player)
            .expect("order")
            .give(
                vec![start.xz() - Vec2::Y * 5.0],
                start.xz(),
                false,
                orders::STALKER_ARRIVAL,
            );
        responsive_step(&mut app, player, dt);
        let accepted = start.z - feet(&app, player).z;
        assert!(
            accepted >= Player::default().walk_speed * dt.as_secs_f32() * 0.25,
            "order moved {accepted:.5} m on its first Update"
        );
        let at = feet(&app, player).xz();
        assert!(
            app.world_mut()
                .get_mut::<MoveOrder>(player)
                .expect("order")
                .steer(at)
                .is_some()
        );
    }

    #[test]
    fn responsive_mouse_order_arrives_even_after_long_frames() {
        let (mut app, player) = responsive_app();
        let dt = Duration::from_millis(250);
        let start = feet(&app, player);
        let target = start.xz() - Vec2::Y * 9.77;
        app.world_mut()
            .get_mut::<MoveOrder>(player)
            .expect("order")
            .give(vec![target], start.xz(), false, orders::STALKER_ARRIVAL);
        for _ in 0..20 {
            responsive_step(&mut app, player, dt);
        }
        let at = feet(&app, player).xz();
        assert!(
            app.world_mut()
                .get_mut::<MoveOrder>(player)
                .expect("order")
                .steer(at)
                .is_none(),
            "order oscillated around {target} from {at}"
        );
        assert!(
            at.distance(target) < 0.4,
            "stopped at {at}, target {target}"
        );
    }

    #[test]
    fn responsive_entering_a_bog_cannot_keep_running() {
        let (mut app, player) = responsive_app();
        let dt = Duration::from_secs_f64(1.0 / 120.0);
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyW);
            keys.press(KeyCode::ShiftLeft);
        }
        for _ in 0..60 {
            responsive_step(&mut app, player, dt);
        }
        assert!(planar_velocity(&app, player).length() > 4.0);
        app.world_mut().entity_mut(player).insert(Mired);
        let before = feet(&app, player);
        responsive_step(&mut app, player, dt);
        let speed = Player::default().walk_speed * 0.5;
        let actual = planar_velocity(&app, player).length();
        assert!(actual <= speed + 1e-4, "mired but still moving at {actual}");
        assert!(before.xz().distance(feet(&app, player).xz()) <= speed * dt.as_secs_f32() + 1e-5);
        assert_ne!(
            app.world().get::<Locomotion>(player).expect("player").gait,
            Gait::Run
        );
    }

    #[test]
    fn responsive_entering_prone_enforces_crawl_pace() {
        let (mut app, player) = responsive_app();
        let dt = Duration::from_secs_f64(1.0 / 120.0);
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyW);
            keys.press(KeyCode::ShiftLeft);
        }
        for _ in 0..60 {
            responsive_step(&mut app, player, dt);
        }
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::ControlLeft);
            keys.press(KeyCode::Space);
        }
        let before = feet(&app, player);
        responsive_step(&mut app, player, dt);
        let locomotion = app.world().get::<Locomotion>(player).expect("player");
        let speed = Player::default().crawl_speed;
        assert!(locomotion.planar_velocity.length() <= speed + 1e-4);
        assert!(before.xz().distance(feet(&app, player).xz()) <= speed * dt.as_secs_f32() + 1e-5);
        assert_eq!(locomotion.gait, Gait::Crawl);
        assert!(locomotion.grounded);
    }

    #[test]
    fn responsive_collision_keeps_only_accepted_motion() {
        let (mut app, player) = responsive_app();
        let dt = Duration::from_secs_f64(1.0 / 30.0);
        let start = ground_position(
            app.world().resource::<Terrain>(),
            Vec3::new(0.0, 0.0, -4.20),
        );
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = start;
        solid_ahead(&mut app);
        let mut walls = app.world_mut().query_filtered::<Entity, With<Collider>>();
        let wall = walls.single(app.world()).expect("one solid");
        app.world_mut().entity_mut(wall).insert(Unclimbable);
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyW);
            keys.press(KeyCode::ShiftLeft);
        }
        for _ in 0..15 {
            let before = feet(&app, player);
            responsive_step(&mut app, player, dt);
            let after = feet(&app, player);
            let accepted = (after.xz() - before.xz()) / dt.as_secs_f32();
            assert!(after.xz().distance(Vec2::new(0.0, -5.0)) >= 0.75 - 1e-4);
            assert!((planar_velocity(&app, player) - accepted).length() < 1e-4);
        }
        assert!(planar_velocity(&app, player).length() < 1e-4);
        let before = feet(&app, player);
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::KeyW);
            keys.press(KeyCode::KeyS);
        }
        responsive_step(&mut app, player, dt);
        assert!(feet(&app, player).z > before.z);
    }

    #[test]
    fn responsive_long_frame_cannot_cross_a_thin_wall() {
        use crate::world::Pillar;

        const WALL: &[Pillar] = &[Pillar::centered(0.05, 2.0)];
        let (mut app, player) = responsive_app();
        let center = Vec2::new(0.0, -1.11875);
        let ground = app.world().resource::<Terrain>().mesh_height_at(center);
        let pose = Transform::from_xyz(center.x, ground + 1.0, center.y);
        app.world_mut().spawn((
            Collider(WALL),
            Unclimbable,
            pose,
            GlobalTransform::from(pose),
        ));
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyW);
            keys.press(KeyCode::ShiftLeft);
        }
        responsive_step(&mut app, player, Duration::from_millis(250));
        let at = feet(&app, player);
        assert!(
            at.z >= center.y + 0.4 - 1e-4,
            "crossed a thin wall during one long frame, ending at {at}"
        );
    }

    #[test]
    fn responsive_deep_water_blocks_inward_but_allows_escape() {
        let (mut app, player) = responsive_app();
        let dt = Duration::from_secs_f64(1.0 / 30.0);
        let terrain = app.world().resource::<Terrain>();
        let start = ground_position(terrain, Vec3::new(-1700.0, 0.0, 760.0));
        let depth = terrain.water_depth_at(start.x, start.z);
        let deeper = terrain.water_depth_at(start.x - 0.08, start.z);
        assert!(depth > 1.05 && deeper > depth, "depths {depth}, {deeper}");
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = start;
        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(KeyCode::KeyA);
            keys.press(KeyCode::ShiftLeft);
        }
        advance_update(&mut app, dt);
        assert_eq!(feet(&app, player).xz(), start.xz());
        assert_eq!(planar_velocity(&app, player), Vec2::ZERO);

        {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::KeyA);
            keys.press(KeyCode::KeyD);
        }
        advance_update(&mut app, dt);
        assert!(feet(&app, player).x > start.x);
        assert!(planar_velocity(&app, player).length() <= 4.5 * 0.54 + 1e-4);
    }

    #[test]
    fn respawn_returns_the_stalker_to_base() {
        let (mut app, player) = moving_app(&[]);
        app.add_message::<Respawn>()
            .add_systems(Update, respawn_player.before(move_player));
        app.world_mut()
            .get_mut::<Locomotion>(player)
            .expect("locomotion")
            .gait = Gait::Crawl;
        app.world_mut().write_message(Respawn);
        app.update();
        let at = feet(&app, player);
        let terrain = Terrain::new();
        assert_eq!(at, spawn_transform(&terrain).translation);
        let locomotion = app.world().get::<Locomotion>(player).expect("locomotion");
        assert_eq!((locomotion.gait, locomotion.grounded), (Gait::Idle, true));
    }
}
