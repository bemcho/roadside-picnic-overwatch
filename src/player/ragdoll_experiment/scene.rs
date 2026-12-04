//! Separate player, vehicle crossing and lifecycle. The sandbox does not add
//! Player, Died, SavePlugin, or any of the Zone's gameplay resources.
use bevy::prelude::*;
use bevy::window::WindowCloseRequested;
use bevy::world_serialization::WorldInstanceReady;

use crate::assets::STALKER_MODEL;
use crate::player::vehicle::{HullModel, experiment_car_pose};
use crate::world::{BOGS, Collider, Footing, Pillar, Terrain};
use crate::zone::HullKind;

use super::{ground, impact, rig::Rig};

const CENTER: Vec2 = Vec2::new(840.0, -108.0);
const ROOF_STORAGE: Vec2 = Vec2::new(850.0, -100.0);
const LOW_ROOF: &[Pillar] = &[
    Pillar {
        x: 0.0,
        z: 0.0,
        radius: 0.95,
        bottom: 1.25,
        top: 1.40,
    },
    Pillar {
        x: 0.0,
        z: -1.0,
        radius: 0.10,
        bottom: 0.0,
        top: 1.25,
    },
    Pillar {
        x: 0.0,
        z: 1.0,
        radius: 0.10,
        bottom: 0.0,
        top: 1.25,
    },
];
const WALK: f32 = 2.0;
const RUN: f32 = 4.2;
const JUMP: f32 = 4.0;
const GRAVITY: f32 = 9.81;
const RECOVERY_SECONDS: f32 = 1.6;

#[derive(Component)]
struct LabActor;
#[derive(Component)]
struct LabCamera;
#[derive(Component)]
struct LabLabel;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Mode {
    #[default]
    Controlled,
    KnockedDown,
    Settling,
    GettingUp,
}

#[derive(Clone, Copy)]
struct Crossing {
    direction: Vec2,
    origin: Vec2,
    distance: f32,
    speed: f32,
    end: f32,
    retreat_at: Option<f32>,
}

struct Animator {
    entity: Entity,
    nodes: Vec<AnimationNodeIndex>,
    playing: usize,
    clips: Vec<Handle<AnimationClip>>,
}

#[derive(Resource, Default)]
pub(super) struct Lab {
    root: Option<Entity>,
    gltf: Handle<Gltf>,
    car: Option<Entity>,
    roof: Option<Entity>,
    block_recovery: bool,
    roof_installed: bool,
    rig: Option<Rig>,
    animator: Option<Animator>,
    mode: Mode,
    crossing: Option<Crossing>,
    car_hit: bool,
    velocity: Vec3,
    angular_velocity: Vec3,
    stride: f32,
    grounded: bool,
    last_body: Option<Vec3>,
    recovery_clock: f32,
    rest_clock: f32,
    recovery_start: Vec<(Entity, Transform)>,
    upright: Vec<(Entity, Transform)>,
    stand: Option<Vec3>,
    face_up: bool,
    fixture_center: Option<Vec2>,
    camera_focus: Option<Vec3>,
    pending_fall: Option<impact::Hit>,
    scene_ready: bool,
    paused: bool,
}

impl Lab {
    #[cfg(target_os = "linux")]
    pub(super) fn sample_phase(&self) -> &'static str {
        if self.paused {
            return "paused";
        }
        match self.mode {
            Mode::Controlled if self.velocity.length_squared() > 0.001 => "moving",
            Mode::Controlled => "idle",
            Mode::KnockedDown => "falling",
            Mode::Settling => "settling",
            Mode::GettingUp => "rising",
        }
    }
}

fn point(terrain: &Terrain, at: Vec2) -> Vec3 {
    Vec3::new(at.x, terrain.mesh_height_at(at), at.y)
}

pub(super) fn setup(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut lab: ResMut<Lab>,
) {
    let terrain = Terrain::new();
    lab.gltf = server.load(STALKER_MODEL);
    ground::setup_ground(&mut commands, &mut meshes, &mut materials, &terrain, CENTER);
    let actor = commands
        .spawn((
            Name::new("Experimental stalker root"),
            LabActor,
            ground::GroundAnchor,
            Transform::from_translation(point(&terrain, CENTER)),
            Visibility::default(),
        ))
        .with_children(|children| {
            children
                .spawn((
                    WorldAssetRoot(server.load(GltfAssetLabel::Scene(0).from_asset(STALKER_MODEL))),
                    // The same source and scale as the shipped stalker.
                    Transform::from_scale(Vec3::splat(1.84)),
                ))
                .observe(mark_ready);
        })
        .id();
    let hull = HullModel::of(HullKind::Car, &server);
    let car = commands
        .spawn((
            ground::MovingSolid,
            hull.collider,
            experiment_car_pose(CENTER + Vec2::new(-10.0, -10.0), Quat::IDENTITY, &terrain),
            Visibility::default(),
            WorldAssetRoot(hull.scene),
        ))
        .id();
    lab.roof = Some(spawn_roof(
        &mut commands,
        &mut meshes,
        &mut materials,
        &terrain,
    ));
    lab.root = Some(actor);
    lab.car = Some(car);
    lab.grounded = true;
    let aim = point(&terrain, CENTER) + Vec3::Y;
    commands.spawn((
        LabCamera,
        Camera3d::default(),
        Transform::from_translation(aim + Vec3::new(5.0, 4.4, -2.0)).looking_at(aim, Vec3::Y),
    ));
    commands.spawn((
        DirectionalLight {
            illuminance: 55_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_rotation(Quat::from_euler(EulerRot::XYZ, -0.8, -0.4, 0.0)),
    ));
    commands.insert_resource(GlobalAmbientLight {
        color: Color::WHITE,
        brightness: 800.0,
        ..default()
    });
    commands.spawn((
        LabLabel,
        Text::new("Loading experimental rig…"),
        TextFont {
            font_size: FontSize::Px(18.0),
            ..default()
        },
        TextColor(Color::WHITE),
        Node {
            position_type: PositionType::Absolute,
            top: Val::Px(16.0),
            left: Val::Px(16.0),
            ..default()
        },
    ));
    commands.insert_resource(terrain);
}

fn spawn_roof(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    terrain: &Terrain,
) -> Entity {
    let material = materials.add(StandardMaterial {
        base_color: Color::srgba(0.56, 0.29, 0.15, 0.35),
        alpha_mode: AlphaMode::Blend,
        ..default()
    });
    commands
        .spawn((
            Collider(LOW_ROOF),
            Transform::from_translation(point(terrain, ROOF_STORAGE)),
            Visibility::default(),
        ))
        .with_children(|parent| {
            for pillar in LOW_ROOF {
                parent.spawn((
                    Mesh3d(meshes.add(Cylinder::new(pillar.radius, pillar.top - pillar.bottom))),
                    MeshMaterial3d(material.clone()),
                    Transform::from_xyz(pillar.x, (pillar.bottom + pillar.top) * 0.5, pillar.z),
                ));
            }
        })
        .id()
}

fn mark_ready(_: On<WorldInstanceReady>, mut lab: ResMut<Lab>) {
    lab.scene_ready = true;
}

fn find_animator(world: &World, entity: Entity) -> Option<Entity> {
    if world.get::<AnimationPlayer>(entity).is_some() {
        return Some(entity);
    }
    world
        .get::<Children>(entity)?
        .iter()
        .find_map(|child| find_animator(world, child))
}

fn bind_actor(world: &mut World, lab: &mut Lab) {
    if !lab.scene_ready || lab.rig.is_some() {
        return;
    }
    let Some(root) = lab.root else { return };
    let Some(rig) = Rig::resolve(world, root) else {
        return;
    };
    let Some(entity) = find_animator(world, root) else {
        return;
    };
    let gltfs = world.resource::<Assets<Gltf>>();
    let Some(gltf) = gltfs.get(&lab.gltf) else {
        return;
    };
    let Some(handles) = ["Idle", "Walk", "Run", "Jump"]
        .iter()
        .map(|name| gltf.named_animations.get(*name).cloned())
        .collect::<Option<Vec<_>>>()
    else {
        return;
    };
    let (graph, nodes) = AnimationGraph::from_clips(handles.iter().cloned());
    let graph = world.resource_mut::<Assets<AnimationGraph>>().add(graph);
    world.entity_mut(entity).insert(AnimationGraphHandle(graph));
    if let Some(mut player) = world.get_mut::<AnimationPlayer>(entity) {
        player.play(nodes[0]).repeat();
    }
    lab.animator = Some(Animator {
        entity,
        nodes,
        playing: 0,
        clips: handles,
    });
    lab.rig = Some(rig);
    info!("Experimental rig ready; sandbox does not use player saves");
}

fn quit(world: &mut World) {
    world.resource_scope(|world, mut lab: Mut<Lab>| {
        if let Some(mut rig) = lab.rig.take() {
            rig.teardown(world);
        }
        lab.paused = true;
    });
    ground::teardown(world);
    world.write_message(AppExit::Success);
}

pub(super) fn close_window(world: &mut World) {
    if world
        .resource_mut::<Messages<WindowCloseRequested>>()
        .drain()
        .next()
        .is_some()
    {
        quit(world);
    }
}

pub(super) fn input(world: &mut World) {
    let keys = world.resource::<ButtonInput<KeyCode>>().clone();
    if keys.just_pressed(KeyCode::KeyQ) {
        quit(world);
        return;
    }
    world.resource_scope(|world, mut lab: Mut<Lab>| {
        bind_actor(world, &mut lab);
        if keys.just_pressed(KeyCode::Escape) {
            lab.paused = !lab.paused;
            let mut clock = world.resource_mut::<Time<Virtual>>();
            if lab.paused {
                clock.pause();
            } else {
                clock.unpause();
            }
            if lab.mode == Mode::Controlled
                && let Some(anim) = &lab.animator
                && let Some(mut player) = world.get_mut::<AnimationPlayer>(anim.entity)
            {
                if lab.paused {
                    player.pause_all();
                } else {
                    player.resume_all();
                }
            }
        }
        if keys.just_pressed(KeyCode::F8) {
            fatal_override(world, &mut lab);
            return;
        }
        if keys.just_pressed(KeyCode::KeyR) {
            reset(world, &mut lab);
            return;
        }
        if lab.paused || lab.rig.is_none() || lab.mode != Mode::Controlled {
            return;
        }
        let front = lab
            .root
            .and_then(|root| world.get::<Transform>(root))
            .map_or(Vec2::Y, |at| {
                (at.rotation * Vec3::Z).xz().normalize_or_zero()
            });
        let right = Vec2::new(front.y, -front.x);
        let (approach, offset) = if keys.just_pressed(KeyCode::F1) {
            (front, Vec2::ZERO)
        } else if keys.just_pressed(KeyCode::F2) {
            (-front, Vec2::ZERO)
        } else if keys.just_pressed(KeyCode::F3) {
            ((front + right).normalize_or_zero(), Vec2::ZERO)
        } else if keys.just_pressed(KeyCode::F4) {
            (front, right * 3.8)
        } else {
            (Vec2::ZERO, Vec2::ZERO)
        };
        if approach != Vec2::ZERO {
            begin_crossing(world, &mut lab, approach, offset);
        }
        // Test a real obstruction over a safely settled hard landing. The
        // fixture places a low ceiling only after the body has cleared its
        // envelope, instead of crushing it between a moving car and roof.
        if keys.just_pressed(KeyCode::F6) {
            reset(world, &mut lab);
            lab.block_recovery = true;
            drop_actor(world, &mut lab);
        }
        if keys.just_pressed(KeyCode::F7) {
            start_bog_drop(world, &mut lab);
        } else if keys.just_pressed(KeyCode::F5) {
            drop_actor(world, &mut lab);
        }
    });
}

/// Deterministically choose a moderate slope from the baked mire discs,
/// using the exact detail triangles rather than the analytic normal.
fn bog_fixture(terrain: &Terrain) -> Option<(Vec2, f32)> {
    BOGS.iter()
        .flat_map(|bog| {
            [Vec2::ZERO, Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y]
                .map(|offset| bog.at + offset * (bog.radius * 0.45))
        })
        .filter_map(|at| {
            if terrain.footing_at(at) != Footing::Mud || terrain.water_depth_at(at.x, at.y) > 0.20 {
                return None;
            }
            let grade = terrain.sampled_mesh_patch(at - 0.1, at + 0.1)?.grade_at(at);
            (0.05..=0.65).contains(&grade).then_some((at, grade))
        })
        .min_by(|a, b| (a.1 - 0.30).abs().total_cmp(&(b.1 - 0.30).abs()))
}

fn start_bog_drop(world: &mut World, lab: &mut Lab) {
    let Some((center, grade)) = bog_fixture(world.resource::<Terrain>()) else {
        warn!("Experimental F7: no suitable shallow mire slope found");
        return;
    };
    reset(world, lab);
    lab.fixture_center = Some(center);
    let start = point(world.resource::<Terrain>(), center);
    if let Some(mut pose) = lab.root.and_then(|root| world.get_mut::<Transform>(root)) {
        pose.translation = start;
    }
    pose_car(world, lab, center + Vec2::new(-10.0, -10.0), Vec2::Y);
    // Teleport is a fixture setup, not an impact. The next fixed update
    // gathers the rendered/physical terrain under its new anchor.
    lab.last_body = None;
    ground::reset_region(world);
    snap_camera(world, lab, start + Vec3::Y * 3.0);
    drop_actor(world, lab);
    info!("Experimental mud drop: center={center:?} grade={grade:.3}");
}

fn drop_actor(world: &mut World, lab: &mut Lab) {
    if let Some(mut at) = lab.root.and_then(|root| world.get_mut::<Transform>(root)) {
        at.translation.y += 5.0;
        lab.grounded = false;
        lab.velocity.y = 0.0;
    }
}

/// The isolated fatal override is intentionally just a fixture respawn.
fn fatal_override(world: &mut World, lab: &mut Lab) {
    reset(world, lab);
    info!("Experimental fatal override: transient simulation cleared");
}

fn begin_crossing(world: &mut World, lab: &mut Lab, approach: Vec2, offset: Vec2) {
    let Some(at) = lab.root.and_then(|root| world.get::<Transform>(root)) else {
        return;
    };
    let origin = at.translation.xz() + approach * 8.0 + offset;
    lab.crossing = Some(Crossing {
        direction: -approach,
        origin,
        distance: 0.0,
        speed: 8.0,
        end: 16.0,
        retreat_at: None,
    });
    lab.car_hit = false;
    lab.last_body = Some(at.translation);
    // Move to the starting pose without sweeping the reset teleport.
    if let Some(car) = lab.car {
        ground::forget_source(world, car);
    }
    pose_car(world, lab, origin, -approach);
}

fn reset(world: &mut World, lab: &mut Lab) {
    if let Some(rig) = &mut lab.rig {
        if matches!(lab.mode, Mode::KnockedDown | Mode::Settling) {
            report_motion(world, rig, "reset whilst down");
        }
        rig.teardown(world);
        for (entity, bind) in rig.bind_pose() {
            if let Some(mut local) = world.get_mut::<Transform>(entity) {
                *local = bind;
            }
        }
    }
    if let Some(root) = lab.root {
        let rest = point(world.resource::<Terrain>(), CENTER);
        if let Some(mut at) = world.get_mut::<Transform>(root) {
            *at = Transform::from_translation(rest);
        }
    }
    pose_car(world, lab, CENTER + Vec2::new(-10.0, -10.0), Vec2::Y);
    lab.mode = Mode::Controlled;
    lab.fixture_center = None;
    lab.block_recovery = false;
    lab.roof_installed = false;
    let roof_storage = point(world.resource::<Terrain>(), ROOF_STORAGE);
    if let Some(mut roof) = lab.roof.and_then(|id| world.get_mut::<Transform>(id)) {
        *roof = Transform::from_translation(roof_storage);
    }
    lab.crossing = None;
    lab.car_hit = false;
    lab.velocity = Vec3::ZERO;
    lab.angular_velocity = Vec3::ZERO;
    lab.stride = 0.0;
    lab.grounded = true;
    lab.last_body = None;
    lab.pending_fall = None;
    lab.recovery_clock = 0.0;
    lab.rest_clock = 0.0;
    lab.recovery_start.clear();
    lab.stand = None;
    let aim = point(world.resource::<Terrain>(), CENTER) + Vec3::Y;
    snap_camera(world, lab, aim);
    play(world, lab, 0);
    ground::reset_region(world);
    info!("Experimental fixture reset");
}

fn pose_car(world: &mut World, lab: &Lab, at: Vec2, direction: Vec2) {
    let pose = experiment_car_pose(
        at,
        Quat::from_rotation_y(direction.x.atan2(direction.y)),
        world.resource::<Terrain>(),
    );
    if let Some(mut transform) = lab.car.and_then(|car| world.get_mut::<Transform>(car)) {
        *transform = pose;
    }
}

fn play(world: &mut World, lab: &mut Lab, gait: usize) {
    let Some(anim) = &mut lab.animator else {
        return;
    };
    let duration = world
        .resource::<Assets<AnimationClip>>()
        .get(&anim.clips[gait])
        .map_or(0.0, AnimationClip::duration);
    if let Some(mut player) = world.get_mut::<AnimationPlayer>(anim.entity) {
        if anim.playing != gait || player.animation(anim.nodes[gait]).is_none() {
            player.stop_all();
            player.play(anim.nodes[gait]).repeat();
            anim.playing = gait;
        }
        if matches!(gait, 1 | 2)
            && let Some(active) = player.animation_mut(anim.nodes[gait])
        {
            active.set_seek_time(lab.stride * duration).set_speed(0.0);
        }
    }
}

pub(super) fn control(world: &mut World) {
    let dt = world.resource::<Time>().delta_secs();
    if dt <= 0.0 {
        return;
    }
    let keys = world.resource::<ButtonInput<KeyCode>>().clone();
    world.resource_scope(|world, mut lab: Mut<Lab>| {
        if lab.paused
            || lab.mode != Mode::Controlled
            || lab.rig.is_none()
            || lab.pending_fall.is_some()
        {
            return;
        }
        let Some(root) = lab.root else { return };
        let Some(mut pose) = world.get::<Transform>(root).copied() else {
            return;
        };
        let old = pose.translation;
        let direction = Vec2::new(
            (keys.pressed(KeyCode::KeyD) as u8 as f32) - (keys.pressed(KeyCode::KeyA) as u8 as f32),
            (keys.pressed(KeyCode::KeyW) as u8 as f32) - (keys.pressed(KeyCode::KeyS) as u8 as f32),
        )
        .normalize_or_zero();
        let run = keys.pressed(KeyCode::ShiftLeft);
        let mut cams = world.query_filtered::<&Transform, With<LabCamera>>();
        let direction = cams.iter(world).next().map_or(direction, |cam| {
            let forward = (cam.rotation * Vec3::NEG_Z).xz().normalize_or_zero();
            let right = (cam.rotation * Vec3::X).xz().normalize_or_zero();
            direction.x * right + direction.y * forward
        });
        let delta = direction * if run { RUN } else { WALK } * dt;
        let center = lab.fixture_center.unwrap_or(CENTER);
        let mut xz =
            (old.xz() + delta).clamp(center - Vec2::splat(12.0), center + Vec2::splat(12.0));
        let before = pose.rotation;
        if direction != Vec2::ZERO {
            let desired = Quat::from_rotation_y(direction.x.atan2(direction.y));
            let angle = before.angle_between(desired).abs();
            pose.rotation = before.slerp(desired, (10.0 * dt / angle.max(0.001)).min(1.0));
        }
        let change = pose.rotation * before.inverse();
        let change = if change.w < 0.0 { -change } else { change };
        lab.angular_velocity = change.to_scaled_axis() / dt;
        let terrain = world.resource::<Terrain>();
        let next_ground = point(terrain, xz);
        let floor = terrain.mesh_height_at(old.xz());
        if lab.grounded && (next_ground.y - floor).abs() > 0.45 {
            xz = old.xz();
        }
        // Reuse actual posed cylinders to block horizontal controlled travel.
        // The moving car's relative crossing is handled in FixedUpdate.
        let next = Vec3::new(xz.x, old.y.max(next_ground.y), xz.y);
        let mut solids = world.query::<(&Collider, &Transform)>();
        if solids.iter(world).any(|(collider, at)| {
            collider.posed(&GlobalTransform::from(*at)).any(|pillar| {
                (pillar.xz() - xz).length_squared() < (pillar.radius + 0.30).powi(2)
                    && pillar.bottom < next.y + 1.75
                    && pillar.top > next.y + 0.35
            })
        }) {
            xz = old.xz();
        }
        pose.translation.x = xz.x;
        pose.translation.z = xz.y;
        let ground_height = world.resource::<Terrain>().mesh_height_at(xz);
        let jumping = keys.just_pressed(KeyCode::Space) && lab.grounded;
        if jumping {
            lab.velocity.y = JUMP;
            lab.grounded = false;
        }
        if !lab.grounded {
            lab.velocity.y -= GRAVITY * dt;
            pose.translation.y += lab.velocity.y * dt;
            if pose.translation.y <= ground_height {
                if lab.velocity.y < -7.0 {
                    lab.pending_fall = Some(impact::Hit {
                        point: pose.translation.with_y(ground_height + 0.5),
                        velocity: Vec3::ZERO,
                        fraction: 0.0,
                    });
                    // Preserve measured incoming vertical momentum; the
                    // ground solver, not a second authored impulse, takes it.
                    pose.translation.y = ground_height + 0.02;
                } else {
                    pose.translation.y = ground_height;
                    lab.velocity.y = 0.0;
                }
                lab.grounded = true;
            }
        } else {
            pose.translation.y = ground_height;
        }
        let accepted = pose.translation - old;
        lab.velocity.x = accepted.x / dt;
        lab.velocity.z = accepted.z / dt;
        if let Some(mut at) = world.get_mut::<Transform>(root) {
            *at = pose;
        }
        let gait = if !lab.grounded {
            3
        } else if accepted.xz().length_squared() < 1e-8 {
            0
        } else if run {
            2
        } else {
            1
        };
        if matches!(gait, 1 | 2) {
            let cycle = if gait == 1 { 1.5 } else { 2.7 };
            lab.stride = (lab.stride + accepted.xz().length() / cycle).rem_euclid(1.0);
        }
        play(world, &mut lab, gait);
    });
}

/// Physics takes the pose on a fixed tick, not on an arbitrary render frame.
/// A pending hit is consumed exactly once.
pub(super) fn advance_fixture(world: &mut World) {
    let dt = world.resource::<Time<Fixed>>().delta_secs();
    world.resource_scope(|world, mut lab: Mut<Lab>| {
        if lab.paused {
            return;
        }
        let Some(root) = lab.root else { return };
        let Some(body) = world.get::<Transform>(root).map(|at| at.translation) else {
            return;
        };
        let old_body = lab.last_body.replace(body).unwrap_or(body);
        if let Some(mut crossing) = lab.crossing {
            let old = lab.car.and_then(|car| world.get::<Transform>(car)).copied();
            crossing.distance += crossing.speed * dt;
            // After a short carry, a non-blocking fixture reverses along the
            // same path to clear the body.
            if crossing
                .retreat_at
                .is_some_and(|at| crossing.distance >= at)
            {
                crossing.retreat_at = None;
                crossing.speed = -6.0;
                crossing.end = 0.0;
            }
            pose_car(
                world,
                &lab,
                crossing.origin + crossing.direction * crossing.distance,
                crossing.direction,
            );
            if let (Some(old), Some(car)) = (old, lab.car)
                && let (Some(new), Some(collider)) =
                    (world.get::<Transform>(car), world.get::<Collider>(car))
                && !lab.car_hit
                && lab.mode == Mode::Controlled
            {
                let hit = collider
                    .posed(&GlobalTransform::from(old))
                    .zip(collider.posed(&GlobalTransform::from(*new)))
                    .filter_map(|(p, q)| impact::sweep(old_body, body, lab.velocity, p, q, dt))
                    .min_by(|first, second| first.fraction.total_cmp(&second.fraction));
                if let Some(hit) = hit {
                    if lab.pending_fall.is_none() {
                        lab.pending_fall = Some(hit);
                    }
                    lab.car_hit = true;
                    crossing.retreat_at = Some(crossing.distance + 0.9);
                }
            }
            let driving = if crossing.speed >= 0.0 {
                crossing.distance < crossing.end
            } else {
                crossing.distance > crossing.end
            };
            lab.crossing = driving.then_some(crossing);
        }
        if lab.mode != Mode::Controlled {
            return;
        }
        let Some(hit) = lab.pending_fall.take() else {
            return;
        };
        let Some(mut rig) = lab.rig.take() else {
            return;
        };
        if let Some(anim) = &lab.animator
            && let Some(mut player) = world.get_mut::<AnimationPlayer>(anim.entity)
        {
            player.stop_all();
        }
        // The sweep changes pose owner before contact; the kinematic car
        // or terrain solver delivers the impulse at the true contact point.
        // Do not add a second scripted shove.
        rig.activate(
            world,
            lab.velocity,
            lab.angular_velocity,
            hit.point,
            Vec3::ZERO,
        );
        lab.rig = Some(rig);
        lab.mode = Mode::KnockedDown;
        lab.rest_clock = 0.0;
        info!(
            "Experimental knockdown: contact {:?}, velocity {:?}",
            hit.point, hit.velocity
        );
    });
}

fn report_motion(world: &World, rig: &Rig, context: &str) {
    let (linear, angular) = rig.speed(world);
    info!(
        "Experimental motion ({context}): gap={:.4} m floor_overlap_est={:.4} m angular_peak={:.2} rad/s current={linear:.3} m/s/{angular:.3} rad/s",
        rig.max_joint_gap, rig.max_floor_penetration, rig.raw_angular_peak
    );
}

/// Follow measured settling, rather than a timer starting at the impact.
pub(super) fn sample_physics(world: &mut World) {
    let dt = world.resource::<Time<Fixed>>().delta_secs();
    world.resource_scope(|world, mut lab: Mut<Lab>| {
        if lab.paused || !matches!(lab.mode, Mode::KnockedDown | Mode::Settling) {
            return;
        }
        let Some(mut rig) = lab.rig.take() else {
            return;
        };
        rig.sample(world);
        let terrain = world.resource::<Terrain>();
        rig.measure_floor(|at| terrain.mesh_height_at(at));
        let (linear, angular) = rig.speed(world);
        if linear < 0.15 && angular < 0.8 {
            lab.mode = Mode::Settling;
            lab.rest_clock += dt;
        } else {
            lab.mode = Mode::KnockedDown;
            // A small, brief contact correction does not erase every stable
            // sample. Significant motion still resets the settling clock.
            if linear < 0.25 && angular < 1.2 {
                lab.rest_clock = (lab.rest_clock - dt * 2.0).max(0.0);
            } else {
                lab.rest_clock = 0.0;
            }
        }
        lab.rig = Some(rig);
    });
}

fn brace_strength(world: &World, lab: &Lab) -> f32 {
    let (Some(crossing), Some(root), Some(car)) = (lab.crossing, lab.root, lab.car) else {
        return 0.0;
    };
    let (Some(body), Some(hull), Some(pose)) = (
        world.get::<Transform>(root),
        world.get::<Collider>(car),
        world.get::<Transform>(car),
    ) else {
        return 0.0;
    };
    if lab.car_hit || crossing.speed <= 0.0 {
        return 0.0;
    }
    hull.posed(&GlobalTransform::from(*pose))
        .map(|pillar| {
            impact::anticipation(
                body.translation,
                lab.velocity,
                pillar,
                crossing.direction * crossing.speed,
            )
        })
        .fold(0.0, f32::max)
}

pub(super) fn pose(world: &mut World) {
    let dt = world.resource::<Time>().delta_secs();
    let alpha = world.resource::<Time<Fixed>>().overstep_fraction();
    world.resource_scope(|world, mut lab: Mut<Lab>| {
        let Some(mut rig) = lab.rig.take() else {
            return;
        };
        if matches!(lab.mode, Mode::KnockedDown | Mode::Settling) {
            rig.write_pose(world, alpha);
            if lab.mode == Mode::Settling && lab.rest_clock > 0.6 && !lab.paused {
                try_recover(world, &mut lab, &mut rig);
            }
        } else if lab.mode == Mode::GettingUp && !lab.paused {
            advance_recovery(world, &mut lab, &mut rig, dt);
        } else if lab.mode == Mode::Controlled
            && lab.upright.is_empty()
            && lab.animator.as_ref().is_some_and(|a| {
                a.playing == 0
                    && world
                        .get::<AnimationPlayer>(a.entity)
                        .and_then(|player| player.animation(a.nodes[0]))
                        .is_some_and(|active| active.seek_time() > 0.03)
            })
        {
            // Snapshot an actual idle key, not the outstretched bind pose.
            lab.upright = current_pose(world, &rig);
        }
        if lab.mode == Mode::Controlled && !lab.paused {
            let strength = brace_strength(world, &lab);
            rig.brace_pose(world, strength);
        }
        lab.rig = Some(rig);
    });
}

fn current_pose(world: &World, rig: &Rig) -> Vec<(Entity, Transform)> {
    rig.bind_pose()
        .iter()
        .filter_map(|(id, _)| {
            world
                .get::<Transform>(*id)
                .copied()
                .map(|local| (*id, local))
        })
        .collect()
}

fn solid_poses(world: &mut World) -> Vec<(Collider, GlobalTransform)> {
    let mut solids = world.query::<(&Collider, &GlobalTransform, &Transform, Option<&ChildOf>)>();
    // Most laboratory sources are roots. Read their current local poses
    // rather than last frame's propagated transform.
    solids
        .iter(world)
        .map(|(collider, global, local, parent)| {
            (
                *collider,
                if parent.is_none() {
                    GlobalTransform::from(*local)
                } else {
                    *global
                },
            )
        })
        .collect()
}

/// The stock standing cylinder checks support/headroom; reserve an extra
/// radius during the rise for tucked arms and knees. Conservative on purpose:
/// if a source approaches while rising, reactivate the physical pose.
fn clear_recovery(world: &mut World, rest: Vec3) -> Option<Vec3> {
    let posed = solid_poses(world);
    let stand = ground::clear_standing(
        world.resource::<Terrain>(),
        rest,
        posed.iter().map(|(c, t)| (c, t)),
    )?;
    let blocked = posed.iter().any(|(collider, global)| {
        collider.posed(global).any(|pillar| {
            (pillar.xz() - stand.xz()).length_squared() < (pillar.radius + 0.85).powi(2)
                && pillar.top > stand.y + 0.02
                && pillar.bottom < stand.y + 1.85
        })
    });
    (!blocked).then_some(stand)
}

/// Stage an actual obstruction around a settled body, never intersect it.
/// The two narrow supports lie beside, rather than along, its long axis.
fn blocker_pose(
    terrain: &Terrain,
    rest: Vec3,
    basis: Quat,
    samples: &[(Vec3, f32)],
) -> Option<Transform> {
    let ground = point(terrain, rest.xz());
    let head = (basis * Vec3::Y).xz().normalize_or_zero();
    let side = Vec2::new(head.y, -head.x);
    let pose = Transform::from_translation(ground)
        .with_rotation(Quat::from_rotation_y(side.x.atan2(side.y)));
    Collider(LOW_ROOF)
        .posed(&GlobalTransform::from(pose))
        .all(|pillar| {
            samples.iter().all(|(center, radius)| {
                center.y + radius <= pillar.bottom
                    || center.y - radius >= pillar.top
                    || center.xz().distance_squared(pillar.xz()) >= (pillar.radius + radius).powi(2)
            })
        })
        .then_some(pose)
}

fn install_blocker(world: &mut World, lab: &mut Lab, rig: &Rig, rest: Vec3, basis: Quat) {
    let Some(roof) = lab.roof else { return };
    let Some(pose) = blocker_pose(
        world.resource::<Terrain>(),
        rest,
        basis,
        &rig.recovery_clearance(world),
    ) else {
        return;
    };
    if let Some(mut transform) = world.get_mut::<Transform>(roof) {
        *transform = pose;
        lab.roof_installed = true;
        report_motion(world, rig, "blocked recovery fixture");
        info!(
            "Experimental low ceiling placed at {:?}; body envelope clear",
            pose.translation
        );
    }
}

fn try_recover(world: &mut World, lab: &mut Lab, rig: &mut Rig) {
    let Some(hips) = rig.hips(world) else { return };
    let Some(basis) = rig.body_basis(world) else {
        return;
    };
    if lab.block_recovery && !lab.roof_installed {
        install_blocker(world, lab, rig, hips.translation, basis);
        if !lab.roof_installed {
            warn!(
                "Experimental low ceiling fixture could not fit clear of body; normal recovery allowed"
            );
            lab.block_recovery = false;
        }
    }
    let Some(stand) = clear_recovery(world, hips.translation) else {
        return;
    };
    let Some(root) = lab.root else { return };
    let front = basis * Vec3::Z;
    let face_up = front.y > 0.0;
    let head = (basis * Vec3::Y).xz().normalize_or_zero();
    // Face down: push up towards the head. Face up: sit toward the feet.
    let heading = if front.y.abs() > 0.5 {
        if face_up { -head } else { head }
    } else {
        front.xz()
    };
    let yaw = heading.x.atan2(heading.y);
    if let Some(mut transform) = world.get_mut::<Transform>(root) {
        *transform = Transform::from_translation(stand).with_rotation(Quat::from_rotation_y(yaw));
    }
    // Rebase root while preserving simulated global pose, then let only the
    // recovery blend own the bones. No return-to-impact teleport.
    rig.write_pose(world, 1.0);
    lab.recovery_start = current_pose(world, rig);
    report_motion(world, rig, "begin recovery");
    let angular_peak = rig.raw_angular_peak;
    rig.teardown(world);
    ground::reset_region(world);
    lab.mode = Mode::GettingUp;
    lab.recovery_clock = 0.0;
    lab.velocity = Vec3::ZERO;
    lab.angular_velocity = Vec3::ZERO;
    lab.grounded = true;
    lab.stand = Some(stand);
    lab.face_up = face_up;
    info!(
        "Experimental getting up at {:?} (rest {:?}, face_up={face_up}, angular peak={angular_peak:.2})",
        stand, hips.translation
    );
}

fn proposed_pose_clear(world: &mut World, rig: &Rig, stand: Vec3) -> bool {
    let terrain = world.resource::<Terrain>();
    if rig
        .recovery_points(world)
        .iter()
        .any(|point| point.y < terrain.mesh_height_at(point.xz()) - 0.05)
    {
        return false;
    }
    let samples = rig.recovery_clearance(world);
    solid_poses(world).iter().all(|(solid, pose)| {
        solid.posed(pose).all(|pillar| {
            if pillar.top <= stand.y + 0.02 {
                return true;
            }
            samples.iter().all(|(center, radius)| {
                center.y + radius <= pillar.bottom
                    || center.y - radius >= pillar.top
                    || center.xz().distance_squared(pillar.xz()) >= (pillar.radius + radius).powi(2)
            })
        })
    })
}

fn resume_physics(world: &mut World, lab: &mut Lab, rig: &mut Rig, at: Vec3) {
    // An obstacle or the slope invalidated a recovery sample. Start from the
    // last clear pose, not from the rejected pose or the original impact.
    let prior = (
        rig.max_joint_gap,
        rig.max_floor_penetration,
        rig.raw_angular_peak,
    );
    rig.activate(world, Vec3::ZERO, Vec3::ZERO, at, Vec3::ZERO);
    rig.max_joint_gap = prior.0;
    rig.max_floor_penetration = prior.1;
    rig.raw_angular_peak = prior.2;
    lab.recovery_start.clear();
    lab.stand = None;
    lab.mode = Mode::KnockedDown;
    lab.rest_clock = 0.0;
}

fn advance_recovery(world: &mut World, lab: &mut Lab, rig: &mut Rig, dt: f32) {
    let Some(stand) = lab.stand else { return };
    let still_clear = clear_recovery(world, stand + Vec3::Y * 0.5)
        .is_some_and(|current| (current - stand).length() < 0.08);
    if !still_clear {
        info!("Experimental recovery rejected: standing reserve at {stand:?} became blocked");
        resume_physics(world, lab, rig, stand);
        return;
    }
    lab.recovery_clock += dt;
    let duration = RECOVERY_SECONDS + if lab.face_up { 0.25 } else { 0.0 };
    let fraction = (lab.recovery_clock / duration).clamp(0.0, 1.0);
    let target = if lab.upright.is_empty() {
        rig.bind_pose()
    } else {
        lab.upright.clone()
    };
    let last = current_pose(world, rig);
    rig.recovery_pose(world, fraction, lab.face_up, &lab.recovery_start, &target);
    let terrain = world.resource::<Terrain>();
    let correction = rig
        .recovery_points(world)
        .iter()
        .map(|p| terrain.mesh_height_at(p.xz()) - p.y)
        .fold(f32::NEG_INFINITY, f32::max);
    if correction.abs() <= 0.18 {
        rig.align_recovery_support(world, fraction, correction);
    }
    if !proposed_pose_clear(world, rig, stand) {
        info!(
            "Experimental recovery rejected: pose sample fraction={fraction:.3} original support correction={correction:.3} m"
        );
        for (entity, before) in last {
            if let Some(mut local) = world.get_mut::<Transform>(entity) {
                *local = before;
            }
        }
        resume_physics(world, lab, rig, stand);
        return;
    }
    if fraction == 1.0 {
        lab.mode = Mode::Controlled;
        lab.recovery_start.clear();
        lab.stand = None;
        play(world, lab, 0);
        info!("Experimental recovery complete");
    }
}

fn snap_camera(world: &mut World, lab: &mut Lab, aim: Vec3) {
    // Fixture teleports are not traversed by the camera. Ordinary movement
    // and physics still follow a stable filtered focus.
    lab.camera_focus = Some(aim);
    let mut cameras = world.query_filtered::<&mut Transform, With<LabCamera>>();
    for mut camera in cameras.iter_mut(world) {
        *camera =
            Transform::from_translation(aim + Vec3::new(5.0, 4.4, -2.0)).looking_at(aim, Vec3::Y);
    }
}

pub(super) fn presentation(world: &mut World) {
    world.resource_scope(|world, mut lab: Mut<Lab>| {
        let at = if matches!(lab.mode, Mode::KnockedDown | Mode::Settling) {
            lab.rig.as_ref().and_then(|rig| rig.hips(world)).map(|hips| hips.translation)
        } else {
            lab.root.and_then(|root| world.get::<Transform>(root)).map(|at| at.translation + Vec3::Y)
        };
        let Some(desired) = at else { return };
        let dt = world.resource::<Time>().delta_secs();
        let previous = lab.camera_focus.unwrap_or(desired);
        let aim = previous.lerp(desired, 1.0 - (-5.0 * dt).exp());
        lab.camera_focus = Some(aim);
        let mut cameras = world.query_filtered::<&mut Transform, With<LabCamera>>();
        for mut camera in cameras.iter_mut(world) {
            let goal = aim + Vec3::new(5.0, 4.4, -2.0);
            camera.translation = camera.translation.lerp(goal, 1.0 - (-5.0 * dt).exp());
            camera.look_at(aim, Vec3::Y);
        }
        let mut labels = world.query_filtered::<&mut Text, With<LabLabel>>();
        for mut label in labels.iter_mut(world) {
            label.0 = format!(
                "EXPERIMENTAL RAGDOLL — no saves\n{:?} {}\nWASD / Shift / Space | F1 front, F2 rear, F3 oblique, F4 miss, F5 drop, F6 blocked rise, F7 muddy slope, F8 fatal reset | R reset | Esc pause | Q quit",
                lab.mode,
                if lab.paused { "(paused)" } else { "" }
            );
        }
    });
}

#[cfg(test)]
mod tests {
    use super::super::rig::tests::{proof_app, stalker_fixture};
    use super::*;
    use avian3d::prelude::RigidBody;

    #[test]
    fn avatar_proxy_f7_is_an_actual_shallow_mire_slope() {
        let terrain = Terrain::new();
        let (center, grade) = bog_fixture(&terrain).expect("baked mire with rendered slope");
        assert_eq!(terrain.footing_at(center), Footing::Mud);
        assert!((0.05..=0.65).contains(&grade));
        assert!(terrain.water_depth_at(center.x, center.y) <= 0.20);
        assert_eq!(bog_fixture(&terrain), Some((center, grade)));
        println!("F7 fixture: {center:?}, grade {grade:.3}");
    }

    #[test]
    fn avatar_recovery_blocker_admits_prone_body_but_rejects_standing() {
        let terrain = Terrain::new();
        let ground = point(&terrain, CENTER);
        let rest = ground + Vec3::Y * 0.25;
        let basis = Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        let prone = [(rest, 0.23), (rest + Vec3::Z * 0.7, 0.18)];
        let roof = blocker_pose(&terrain, rest, basis, &prone).expect("prone clearance");
        let collider = Collider(LOW_ROOF);
        let pose = GlobalTransform::from(roof);
        assert!(ground::clear_standing(&terrain, rest, []).is_some());
        assert!(ground::clear_standing(&terrain, rest, [(&collider, &pose)]).is_none());
        assert!(blocker_pose(&terrain, rest, basis, &[(ground + Vec3::Y * 1.3, 0.2)]).is_none());
    }

    #[test]
    fn avatar_lifecycle_pending_hit_is_consumed_once_and_fatal_override_tears_down() {
        let mut app = proof_app();
        let world = app.world_mut();
        let root = stalker_fixture(world);
        let rig = Rig::resolve(world, root).expect("real bind fixture");
        world.insert_resource(Terrain::new());
        world.init_resource::<ButtonInput<KeyCode>>();
        world.insert_resource(Lab {
            root: Some(root),
            rig: Some(rig),
            pending_fall: Some(impact::Hit {
                point: Vec3::Y,
                velocity: Vec3::Z,
                fraction: 0.0,
            }),
            fixture_center: Some(Vec2::ONE),
            ..default()
        });
        let body_count = |world: &mut World| world.query::<&RigidBody>().iter(world).count();
        let baseline = body_count(world);
        assert_eq!(world.resource::<Lab>().mode, Mode::Controlled);
        advance_fixture(world);
        assert_eq!(world.resource::<Lab>().mode, Mode::KnockedDown);
        assert_eq!(body_count(world), baseline + 12);
        for _ in 0..4 {
            advance_fixture(world);
        }
        assert_eq!(body_count(world), baseline + 12);
        // Pause freezes transition and physics clocks while down.
        let before = world
            .resource::<Lab>()
            .rig
            .as_ref()
            .unwrap()
            .hips(world)
            .unwrap();
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Escape);
        input(world);
        assert!(world.resource::<Time<Virtual>>().is_paused());
        for _ in 0..3 {
            app.update();
            sample_physics(app.world_mut());
        }
        let world = app.world_mut();
        let lab = world.resource::<Lab>();
        assert!(lab.paused);
        assert_eq!(lab.rest_clock, 0.0);
        assert_eq!(lab.rig.as_ref().unwrap().hips(world).unwrap(), before);
        // Fatal override is available while paused and restores baseline bodies.
        world.resource_mut::<ButtonInput<KeyCode>>().clear();
        world
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::F8);
        input(world);
        let lab = world.resource::<Lab>();
        assert_eq!(lab.mode, Mode::Controlled);
        assert!(lab.pending_fall.is_none() && lab.crossing.is_none());
        assert!(lab.fixture_center.is_none() && lab.stand.is_none());
        assert_eq!(body_count(world), baseline);
        assert_eq!(
            world.get::<Transform>(root).unwrap().translation.xz(),
            CENTER
        );
    }
}
