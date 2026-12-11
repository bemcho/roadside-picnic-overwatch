//! Driving, collision, and wheel posing for the armored vehicle, and getting
//! in and out of it or the Institute's carrier (`Seat`).

mod carrier;
mod carrier_track;
#[cfg(test)]
mod drive_trace;
#[cfg(test)]
mod dump;
mod galosh;
mod patrol;
#[cfg(test)]
mod seat_trace;
mod track_loop;
mod traffic;

pub(super) use carrier::{CARRIER_ROUTING, run_carrier_tracks, spawn_carrier, steer_carrier};
pub(crate) use carrier::{Carrier, drive_carrier};
pub(super) use galosh::HOVER_ROUTING;
pub(crate) use galosh::fly_galosh;
pub(crate) use galosh::{DECK, Galosh, spawn_galosh};
pub(super) use patrol::{Patrol, drive_patrol, spawn_patrol};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use traffic::stage_crossing;
pub(super) use traffic::{Traffic, drive_traffic, flash_beacons, spawn_traffic};

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::world_serialization::{WorldAsset, WorldInstanceReady};
use gt_drive::{AutopilotRules, Build, Chassis, DriveRules, Ground, Leg, Wheeled};

use crate::assets;
use crate::states::Expedition;
use crate::world::{
    Collider, Crusher, Describe, Footing, InstitutePass, PILLARS, Pillar, Place, Recoverable,
    STEP_HEIGHT, Slung, TERRAIN_HALF_SIZE, Terrain, Underfoot, Weight, posed_pillars,
};
use crate::zone::{HullKind, Wrecked};

use super::{
    Locomotion, Player, STALKER, STANDING,
    camera::OrbitCamera,
    orders::{MoveOrder, Turning},
};

pub(super) use gt_drive::DriveInput;

const MODEL_SCALE: f32 = 5.2;
const WHEEL_RADIUS: f32 = 0.1008 * MODEL_SCALE;
const WHEELBASE: f32 = 2.8;
const HALF_EXTENTS: Vec2 = Vec2::new(0.283 * MODEL_SCALE, 0.5 * MODEL_SCALE);
const HULL_HEIGHT: f32 = 0.47 * MODEL_SCALE;
const GROUND_CLEARANCE: f32 = 0.035;
const ENTRY_REACH: f32 = 1.65;
/// How far below the hull's origin, or above its roof, the stalker may stand
/// and still reach in, in metres.
const ENTRY_DROP: f32 = 1.2;
const ROOF_REACH: f32 = 0.6;
/// How far beside a seat the stalker is put when saved while driving.
const STEP_OUT: f32 = 2.0;
pub(super) const FORD_DEPTH: f32 = CAR_BUILD.rules.ford_depth;
pub(super) const MAX_GRIP_GRADE: f32 = CAR_BUILD.rules.max_grip_grade;
const FORWARD: Vec3 = Vec3::Z;
/// The armored car's feel (`gt_drive`'s stock numbers) and measure: the model's
/// tyre centres on the ground plane under each hub (front right and left, rear
/// right and left, in model coordinates), its wheel travel and the probes that
/// keep the chassis clear of a crest between the axles (x, z in model units).
pub(super) const CAR_BUILD: Build = Build {
    rules: DriveRules::STOCK,
    chassis: Chassis {
        scale: MODEL_SCALE,
        wheel_radius: WHEEL_RADIUS,
        wheelbase: WHEELBASE,
        half_extents: [HALF_EXTENTS.x, HALF_EXTENTS.y],
        height: HULL_HEIGHT,
        clearance: GROUND_CLEARANCE,
        tires: [
            [-0.2131, 0.0, 0.3223],
            [0.2119, 0.0, 0.3247],
            [-0.2129, 0.0, -0.2761],
            [0.2134, 0.0, -0.2759],
        ],
        wheel_travel: 0.32,
        crest_probes: [
            [0.0, 0.0],
            [-0.95, 0.0],
            [0.95, 0.0],
            [0.0, 2.35],
            [0.0, -2.35],
        ],
    },
};
#[allow(clippy::approx_constant, reason = "Measured model coordinates")]
const COLLISION: &[Pillar] = include!("../world/pillars/armored_vehicle.rs");
/// Its hull lying on its roof (a whirl's wreck), the root raised to where
/// the wheels were: two rows of pillars, in model units, reach down from the
/// root through the hull's height to below the ground.
const OVERTURNED_CAR: &[Pillar] = &[
    overturned_pillar(-0.14, -0.36),
    overturned_pillar(-0.14, -0.12),
    overturned_pillar(-0.14, 0.12),
    overturned_pillar(-0.14, 0.36),
    overturned_pillar(0.14, -0.36),
    overturned_pillar(0.14, -0.12),
    overturned_pillar(0.14, 0.12),
    overturned_pillar(0.14, 0.36),
];

const fn overturned_pillar(x: f32, z: f32) -> Pillar {
    Pillar {
        x,
        z,
        radius: 0.14,
        bottom: -HULL_HEIGHT / MODEL_SCALE - 0.1,
        top: 0.0,
    }
}
/// An armored car's weight and footprint: it runs through and knocks down
/// whatever weighs less, and flattens the plants under it.
pub(super) const CAR: Crusher = Crusher {
    mass: 12_000.0,
    half_size: HALF_EXTENTS,
};

/// Every collider, with what it weighs.
pub(crate) type Solids<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Collider,
        &'static GlobalTransform,
        Option<&'static Weight>,
    ),
>;

/// The armored car's wheeled body (`gt_drive`'s, its fields read through
/// `Deref`) and the seat that comes with it.
#[derive(Component, Default, Deref, DerefMut)]
#[require(Seat = Seat::CAR)]
pub(crate) struct Vehicle(pub(crate) Wheeled);

#[derive(Component)]
pub(crate) struct Driving(pub(crate) Entity);

/// A confirmed physical-avatar contact holds the autonomous hull still
/// until its vicinity is clear. The native adapter alone inserts it.
#[derive(Component)]
pub(crate) struct ImpactYield {
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) remaining: f32,
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) reported_unsafe_retreat: bool,
}

/// Something the stalker can climb into and drive: its footprint, which
/// they reach for its door and step out beside, and whether it stands still
/// for them to get in.
#[derive(Component, Clone, Copy)]
pub(crate) struct Seat {
    half_extents: Vec2,
    /// The hull's height over its origin.
    height: f32,
    pub(crate) open: bool,
}

impl Seat {
    pub(crate) const CAR: Self = Self::new(HALF_EXTENTS, HULL_HEIGHT);

    pub(crate) const fn new(half_extents: Vec2, height: f32) -> Self {
        Self {
            half_extents,
            height,
            open: true,
        }
    }

    /// The hull's half size: its footprint's half extents and half its height.
    pub(crate) fn half_hull(&self) -> Vec3 {
        Vec3::new(self.half_extents.x, self.height / 2.0, self.half_extents.y)
    }

    /// How far `point` is from the footprint posed at `at`: infinitely far
    /// when it lies well below the hull or above its roof. Standing on the roof
    /// counts as beside it, so a car the stalker bailed out of onto its roof is
    /// still a shelter to climb back into.
    pub(crate) fn distance(&self, at: &Transform, point: Vec3) -> f32 {
        let offset = at.rotation.inverse() * (point - at.translation);
        if offset.y <= -ENTRY_DROP || offset.y >= self.height + ROOF_REACH {
            return f32::INFINITY;
        }
        (offset.xz().abs() - self.half_extents)
            .max(Vec2::ZERO)
            .length()
    }

    pub(crate) fn can_enter(&self, locomotion: &Locomotion, at: &Transform, point: Vec3) -> bool {
        self.open && locomotion.grounded && self.distance(at, point) <= ENTRY_REACH
    }

    /// A spot a stride out from its left side, on the ground plane.
    pub(crate) fn beside(&self, at: &Transform) -> Vec3 {
        at.translation + at.rotation * Vec3::X * (self.half_extents.x + STEP_OUT)
    }
}

pub(super) type Driver<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Transform,
        &'static mut Locomotion,
        &'static mut Visibility,
        Option<&'static Driving>,
    ),
    With<Player>,
>;

#[derive(Component)]
pub(super) struct Wheel {
    vehicle: Entity,
    slot: usize,
    rest: Vec3,
}

#[derive(Component)]
pub(super) struct VehicleSpotlight;

pub(crate) fn parked_vehicle(floor: Vec3) -> Transform {
    Transform::from_translation(floor + Vec3::new(8.5, GROUND_CLEARANCE, 8.5))
        .with_rotation(Quat::from_rotation_y(-0.59))
}

impl Vehicle {
    pub(crate) fn engine_load(&self) -> f32 {
        self.0.engine_load(&CAR_BUILD.rules)
    }

    pub(crate) fn park(&mut self) {
        self.0.park();
    }

    /// Rolling under power, as an anomaly that takes what moves sees it.
    pub(crate) fn under_way(&self) -> bool {
        self.0.under_way(UNDER_WAY)
    }
}

/// The terrain as the car's motor reads it: the rendered surface, the water's
/// depth, the road mask and the map's half width.
fn with_car_ground<R>(terrain: &Terrain, run: impl FnOnce(&Ground) -> R) -> R {
    run(&Ground {
        height: &|p| terrain.mesh_height_at(p),
        water_depth: &|at| terrain.water_depth_at(at.x, at.y),
        road: &|at| terrain.road_mask(at.x, at.y),
        half_size: TERRAIN_HALF_SIZE,
    })
}

/// Slower than this (m/s), a vehicle stands.
pub(crate) const UNDER_WAY: f32 = 0.3;

/// The sandbox's deterministic straight crossing uses the stock tire fit.
#[cfg(all(feature = "experimental-ragdoll", not(target_arch = "wasm32")))]
pub(super) fn experiment_car_pose(at: Vec2, heading: Quat, terrain: &Terrain) -> Transform {
    let fit = gt_drive::sample(&CAR_BUILD.chassis, at, heading, |point| {
        terrain.mesh_height_at(point)
    });
    Transform::from_xyz(at.x, fit.height, at.y)
        .with_rotation(fit.rotation)
        .with_scale(Vec3::splat(MODEL_SCALE))
}

/// What a wreck of a hull is built from: the vehicle's own scene, the scale
/// of its root (which also scales its colliders), the model's pose under the
/// root, and its collider upright and lying on its roof.
pub(crate) struct HullModel {
    pub scene: Handle<WorldAsset>,
    pub scale: f32,
    pub model: Transform,
    pub collider: Collider,
    pub overturned: Collider,
}

impl HullModel {
    pub(crate) fn of(hull: HullKind, server: &AssetServer) -> Self {
        match hull {
            HullKind::Car => Self {
                scene: assets::load_vehicle_scene(server, assets::BASE_VEHICLE),
                scale: MODEL_SCALE,
                model: Transform::IDENTITY,
                collider: Collider(COLLISION),
                overturned: Collider(OVERTURNED_CAR),
            },
            HullKind::Carrier => carrier::model(server),
            HullKind::Galosh => galosh::model(server),
        }
    }
}

/// Where someone getting out of a hull posed at `at` in a hurry steps
/// down: the first door spot clear of other solids and passing `clear`.
pub(crate) fn clear_exit(
    (at, seat, terrain): (&Transform, &Seat, &Terrain),
    colliders: &Solids,
    vehicle: Entity,
    clear: impl Fn(Vec3) -> bool,
) -> Option<Vec3> {
    let free = |point: Vec3| {
        clear(point)
            && PILLARS.push_out(
                point.xz(),
                point.y,
                STANDING,
                posed_pillars(other_colliders(colliders, vehicle, STALKER)),
            ) == point.xz()
    };
    exit_position(at, seat.half_extents, terrain, None, free)
}

pub(crate) fn spawn_vehicle(
    commands: &mut Commands,
    assets: &AssetServer,
    transform: Transform,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> Entity {
    let mut vehicle = commands.spawn((
        Vehicle::default(),
        Collider(COLLISION),
        Underfoot(Footing::Metal),
        CAR,
        // The stalkers' car runs on Institute papers: the gate's boom lifts for it.
        InstitutePass,
        // Stuck in the Zone, the rescue helicopter fetches it home.
        Recoverable,
        Describe {
            place: Place::Vehicle,
            radius: 2.4,
            height: 2.6,
        },
        transform.with_scale(Vec3::splat(MODEL_SCALE)),
        WorldAssetRoot(assets::load_vehicle_scene(assets, assets::BASE_VEHICLE)),
    ));
    vehicle.observe(attach_wheels);
    mount_spotlights(&mut vehicle, meshes, materials, &car_lamps());
    vehicle.id()
}

/// A vehicle lamp: where it sits in model coordinates (local +Z is the nose)
/// and where it looks, its housing's radius in model units, and its light.
pub(super) struct Lamp {
    pub(super) mount: Transform,
    pub(super) size: f32,
    pub(super) light: SpotLight,
}

/// The lamps' cold white.
pub(super) const LAMP_COLOR: Color = Color::srgb(0.91, 0.96, 1.0);

/// The car's two lamps: a dipped beam at the grille that lights the ground
/// just ahead, and a searchlight on the cab roof that throws a longer, wider
/// spot down the road.
fn car_lamps() -> [Lamp; 2] {
    [
        Lamp {
            mount: Transform::from_xyz(0.0, 0.255, 0.473)
                .looking_to(FORWARD - Vec3::Y * 0.19, Vec3::Y),
            size: 0.034,
            light: SpotLight {
                color: LAMP_COLOR,
                intensity: 2.2e7,
                range: 32.0,
                radius: 0.16,
                inner_angle: 0.19,
                outer_angle: 0.37,
                shadow_maps_enabled: true,
                ..default()
            },
        },
        Lamp {
            mount: Transform::from_xyz(0.07, 0.436, 0.115)
                .looking_to(FORWARD - Vec3::Y * 0.035, Vec3::Y),
            size: 0.045,
            light: SpotLight {
                color: LAMP_COLOR,
                intensity: 6.0e7,
                range: 120.0,
                radius: 0.22,
                inner_angle: 0.2,
                outer_angle: 0.46,
                shadow_maps_enabled: true,
                ..default()
            },
        },
    ]
}

/// Mounts `lamps` on a vehicle: a housing and a glowing lens each, and the
/// light, which shines only while it drives (`sync_spotlight`).
pub(super) fn mount_spotlights(
    vehicle: &mut EntityCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    lamps: &[Lamp],
) {
    let housing = materials.add(StandardMaterial {
        base_color: Color::srgb(0.18, 0.19, 0.20),
        metallic: 0.55,
        perceptual_roughness: 0.56,
        ..default()
    });
    let lens = materials.add(StandardMaterial {
        emissive: LinearRgba::rgb(0.85, 0.93, 1.0) * 24_000.0,
        ..default()
    });
    vehicle.with_children(|body| {
        for &Lamp { mount, size, light } in lamps {
            body.spawn((
                Mesh3d(meshes.add(Cylinder::new(size, size * 1.3))),
                MeshMaterial3d(housing.clone()),
                mount.with_rotation(mount.rotation * Quat::from_rotation_x(FRAC_PI_2)),
            ));
            body.spawn((
                VehicleSpotlight,
                light,
                Visibility::Hidden,
                Transform::from_translation(mount.transform_point(Vec3::NEG_Z * size * 0.88))
                    .with_rotation(mount.rotation),
            ))
            .with_child((
                Mesh3d(meshes.add(Circle::new(size * 0.82))),
                MeshMaterial3d(lens.clone()),
                Transform::from_xyz(0.0, 0.0, 0.007).with_rotation(Quat::from_rotation_y(PI)),
                NotShadowCaster,
            ));
        }
    });
}

/// Lights a vehicle's lamps while the stalker drives it, and the carrier's
/// while it is out on an expedition.
pub(super) fn sync_spotlight(
    driver: Query<&Driving, With<Player>>,
    carriers: Query<&Carrier>,
    mut spotlights: Query<(&ChildOf, &mut Visibility), With<VehicleSpotlight>>,
) {
    let occupied = driver.single().ok().map(|driver| driver.0);
    for (vehicle, mut visibility) in &mut spotlights {
        let vehicle = vehicle.parent();
        let lit = Some(vehicle) == occupied
            || carriers
                .get(vehicle)
                .is_ok_and(|carrier| carrier.on_expedition());
        let next = if lit {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        visibility.set_if_neq(next);
    }
}

fn attach_wheels(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    wheels: Query<(&Name, &Transform)>,
) {
    for entity in children.iter_descendants(ready.entity) {
        let Ok((name, transform)) = wheels.get(entity) else {
            continue;
        };
        let Some(slot) = wheel_slot(name) else {
            continue;
        };
        commands.entity(entity).insert(Wheel {
            vehicle: ready.entity,
            slot,
            rest: transform.translation,
        });
    }
}

/// Gets the stalker into the nearest open seat they can reach, or out of the
/// one they drive, on F.
/// The stalker cannot board while held by the helicopter or a physical pose.
type BoardingBlocked<'w, 's> = Query<
    'w,
    's,
    (),
    (
        With<Player>,
        Or<(
            With<Slung>,
            With<super::ExclusiveAvatarPose>,
            With<super::Dying>,
        )>,
    ),
>;

pub(crate) fn interact_vehicle(
    mut commands: Commands,
    (keys, expedition): (Res<ButtonInput<KeyCode>>, Option<Res<State<Expedition>>>),
    terrain: Res<Terrain>,
    (colliders, slung): (Solids, BoardingBlocked),
    mut seats: Query<(Entity, &Seat, &Transform, Option<&mut Vehicle>), Without<Player>>,
    mut players: Driver,
    mut cameras: Query<&mut OrbitCamera>,
) {
    // Not on the rescue helicopter's cable or aboard it, nor on Chapter 4's
    // walk, which is made on foot.
    let walking = expedition.is_some_and(|state| *state.get() == Expedition::UnderWay);
    if !keys.just_pressed(KeyCode::KeyF) || !slung.is_empty() || walking {
        return;
    }
    let Ok((player, mut feet, mut locomotion, mut visibility, driving)) = players.single_mut()
    else {
        return;
    };
    if let Some(driving) = driving {
        let Ok((entity, seat, at, mut vehicle)) = seats.get_mut(driving.0) else {
            return;
        };
        let roof = colliders
            .get(entity)
            .ok()
            .and_then(|(_, collider, _, _)| roof_spot(at, collider));
        // Out of the car once it is on its wheels; out of anything else (the
        // galosh) only while it stands open.
        if seat.open
            && vehicle.as_ref().is_none_or(|vehicle| vehicle.grounded)
            && let Some(exit) = exit_position(at, seat.half_extents, &terrain, roof, |point| {
                PILLARS.push_out(
                    point.xz(),
                    point.y,
                    STANDING,
                    posed_pillars(other_colliders(&colliders, entity, STALKER)),
                ) == point.xz()
            })
        {
            if let Some(vehicle) = vehicle.as_mut() {
                vehicle.park();
            }
            feet.translation = exit;
            *locomotion = grounded_idle();
            *visibility = Visibility::Inherited;
            commands.entity(player).remove::<Driving>();
            if let Ok(mut orbit) = cameras.single_mut() {
                orbit.0.cancel_turn();
            }
        }
    } else if let Some((entity, _, at, _)) = seats
        .iter()
        .filter(|(_, seat, at, _)| seat.can_enter(&locomotion, at, feet.translation))
        .min_by(|(_, a_seat, a, _), (_, b_seat, b, _)| {
            a_seat
                .distance(a, feet.translation)
                .total_cmp(&b_seat.distance(b, feet.translation))
        })
    {
        *locomotion = grounded_idle();
        *visibility = Visibility::Hidden;
        commands.entity(player).insert(Driving(entity));
        if let Ok(mut orbit) = cameras.single_mut() {
            let forward = at.rotation * FORWARD;
            orbit.0.turn_to((-forward.x).atan2(-forward.z));
        }
    }
}

pub(crate) fn grounded_idle() -> Locomotion {
    Locomotion {
        motion: gt_collision::Walker {
            grounded: true,
            ..default()
        },
        ..default()
    }
}

/// Where the stalker steps out: the first door spot (left, right, back, front)
/// within an easy step of the hull's height; on a bank too steep for any, the
/// `roof`, where they can climb back in from; with the roof blocked too, the
/// clear door spot nearest the hull's height, so a stuck car never traps its
/// driver.
fn exit_position(
    at: &Transform,
    half_extents: Vec2,
    terrain: &Terrain,
    roof: Option<Vec3>,
    clear: impl Fn(Vec3) -> bool,
) -> Option<Vec3> {
    let rise = |exit: &&Vec3| (exit.y - at.translation.y).abs();
    let spots: Vec<Vec3> = door_spots(at, half_extents, terrain, &clear).collect();
    spots
        .iter()
        .find(|exit| rise(exit) <= EASY_STEP)
        .copied()
        .or_else(|| roof.filter(|&roof| clear(roof)))
        .or_else(|| {
            spots
                .iter()
                .min_by(|a, b| rise(a).total_cmp(&rise(b)))
                .copied()
        })
}

/// Where a stalker stands on the roof of a hull posed at `at`: over the middle
/// of its footprint, on the highest of its `collider`'s pillars there, as
/// `support_height` holds them up once they stand on it.
fn roof_spot(at: &Transform, collider: &Collider) -> Option<Vec3> {
    let middle = at.translation.xz();
    let pose = GlobalTransform::from(*at);
    PILLARS
        .support_height(
            middle,
            f32::INFINITY,
            STANDING.radius,
            collider.posed(&pose),
        )
        .map(|top| Vec3::new(middle.x, top, middle.y))
}

/// How far up or down from the hull a door spot may be and still be stepped
/// onto, in metres.
const EASY_STEP: f32 = 1.2;

/// The spots beside each door, in order, that lie on the map, out of deep
/// water and clear of solids, at any height.
fn door_spots<'a>(
    at: &'a Transform,
    half_extents: Vec2,
    terrain: &'a Terrain,
    clear: impl Fn(Vec3) -> bool + 'a,
) -> impl Iterator<Item = Vec3> + 'a {
    let (side, end) = (half_extents.x, half_extents.y);
    let heading = gt_drive::heading(at.rotation);
    [
        Vec3::X * side,
        Vec3::NEG_X * side,
        -FORWARD * end,
        FORWARD * end,
    ]
    .into_iter()
    .filter_map(move |edge| {
        let sample = |reach: f32| {
            let mut point = at.translation + heading * (edge + edge.normalize() * reach);
            point.y = terrain.mesh_height_at(point.xz());
            point
        };
        let exit = sample(0.9);
        (exit.xz().abs().max_element() < TERRAIN_HALF_SIZE - super::EDGE_MARGIN
            && terrain.water_depth_at(exit.x, exit.z) <= 0.75
            && clear(sample(STANDING.radius))
            && clear(exit))
        .then_some(exit)
    })
}

/// The keys that drive whatever the stalker sits in.
const DRIVE_KEYS: [KeyCode; 5] = [
    KeyCode::KeyW,
    KeyCode::KeyS,
    KeyCode::KeyA,
    KeyCode::KeyD,
    KeyCode::Space,
];

/// What the held keys ask of the vehicle the stalker drives.
fn key_input(keys: &ButtonInput<KeyCode>) -> DriveInput {
    DriveInput {
        throttle: axis(keys, KeyCode::KeyW, KeyCode::KeyS),
        steering: axis(keys, KeyCode::KeyA, KeyCode::KeyD),
        brake: keys.pressed(KeyCode::Space),
    }
}

/// The vehicles that drive themselves: not one on the rescue helicopter's
/// cable, which hangs where the helicopter takes it.
type Driven<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static mut Vehicle, &'static mut Transform),
    // A wreck goes nowhere, even with its crew still aboard.
    (Without<Player>, Without<Slung>, Without<Wrecked>),
>;

pub(crate) fn drive_vehicle(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    terrain: Res<Terrain>,
    colliders: Solids,
    mut vehicles: Driven,
    mut players: Query<(&Driving, &mut Transform, &mut MoveOrder), With<Player>>,
    mut cameras: Query<&mut OrbitCamera>,
) {
    let mut driver = players.single_mut().ok();
    let dt = time.delta_secs();
    let manual = keys.any_pressed(DRIVE_KEYS);
    for (entity, mut vehicle, mut at) in &mut vehicles {
        let mut order = driver
            .as_mut()
            .filter(|(driving, ..)| driving.0 == entity)
            .map(|(_, _, order)| order);
        let occupied = order.is_some();
        if manual && let Some(order) = order.as_mut() {
            order.cancel();
        }
        let autopilot = order
            .as_mut()
            .and_then(|order| autopilot(order, &at, vehicle.speed, CAR_BEND_SPEED));
        let input = autopilot.unwrap_or(if occupied {
            key_input(&keys)
        } else {
            DriveInput {
                throttle: 0.0,
                steering: 0.0,
                brake: true,
            }
        });
        let from = at.translation.xz();
        let turned = with_car_ground(&terrain, |ground| {
            vehicle.advance(&CAR_BUILD, ground, &mut at, input, dt, |next| {
                blocked(next, other_colliders(&colliders, entity, CAR))
            })
        });
        if let Some(order) = order.as_mut() {
            order.track_progress(
                at.translation.xz(),
                at.translation.xz().distance(from),
                AUTOPILOT_MIN_SPEED * dt,
                dt,
                Turning::Reversing,
            );
        }
        if occupied && let Some((_, player, _)) = &mut driver {
            player.translation = at.translation;
            // Point-and-click driving keeps the view steady instead of swinging behind the hull.
            if autopilot.is_none()
                && let Ok(mut orbit) = cameras.single_mut()
            {
                orbit.0.add_turn(turned);
            }
        }
    }
}

/// Slower progress than this counts as blocked for a point-and-click order.
const AUTOPILOT_MIN_SPEED: f32 = 3.0;
/// The car's speed through a bend: at 8 m/s it turns an 8.7 m circle (the
/// crater road's bends are 9.5-15 m), at its 24 m/s top speed 24 m.
const CAR_BEND_SPEED: f32 = 8.0;

/// Steers toward the next waypoint of a point-and-click order, easing off for
/// sharp turns, slowing to `bend_speed` for the route's bends and braking in
/// time to stop at the target. After a stall it first backs away, swinging
/// the nose toward the new leg. The order is asked for its direction first:
/// arriving clears it.
fn autopilot(
    order: &mut MoveOrder,
    at: &Transform,
    speed: f32,
    bend_speed: f32,
) -> Option<DriveInput> {
    let position = at.translation.xz();
    let toward = order.steer(position)?;
    Some(gt_drive::autopilot(
        &AutopilotRules::STOCK,
        at,
        speed,
        bend_speed,
        Leg {
            toward,
            backing_off: order.backing_off(),
            remaining: order.remaining(position),
            path: order.waypoint_slice(),
        },
    ))
}

fn axis(keys: &ButtonInput<KeyCode>, positive: KeyCode, negative: KeyCode) -> f32 {
    f32::from(keys.pressed(positive)) - f32::from(keys.pressed(negative))
}

/// The solids that stop `body`, leaving out the vehicle itself.
fn other_colliders<'a>(
    colliders: &'a Solids,
    vehicle: Entity,
    body: Crusher,
) -> impl Iterator<Item = (&'a Collider, &'a GlobalTransform)> {
    colliders
        .iter()
        .filter(move |&(entity, _, _, weight)| entity != vehicle && body.blocked_by(weight))
        .map(|(_, collider, transform, _)| (collider, transform))
}

/// Whether the armored car posed at `at` would stand in one of `colliders`.
pub(crate) fn blocked<'a>(
    at: &Transform,
    colliders: impl Iterator<Item = (&'a Collider, &'a GlobalTransform)>,
) -> bool {
    hull_blocked(at, HALF_EXTENTS, (STEP_HEIGHT, HULL_HEIGHT), colliders)
}

/// Whether a hull of `half_extents` posed at `at` would stand in one of
/// `colliders`: it rides over what is lower than `step` above its underside
/// and passes under what is higher than its `height`.
fn hull_blocked<'a>(
    at: &Transform,
    half_extents: Vec2,
    (step, height): (f32, f32),
    colliders: impl Iterator<Item = (&'a Collider, &'a GlobalTransform)>,
) -> bool {
    let heading = gt_drive::heading(at.rotation);
    let world_to_vehicle = heading.inverse();
    let up = at.rotation * Vec3::Y;
    colliders.into_iter().any(|(collider, transform)| {
        let (scale, _, _) = transform.to_scale_rotation_translation();
        collider.0.iter().any(|pillar| {
            let center = transform.transform_point(Vec3::new(pillar.x, 0.0, pillar.z));
            let local = (world_to_vehicle * (center - at.translation)).xz();
            if (local.abs() - half_extents)
                .max(Vec2::ZERO)
                .length_squared()
                >= (pillar.radius * scale.x).powi(2)
            {
                return false;
            }
            let p = local.clamp(-half_extents, half_extents);
            let offset = heading * Vec3::new(p.x, 0.0, p.y);
            let base = at.translation.y - up.dot(offset) / up.y;
            let top = center.y + pillar.top * scale.y;
            let bottom = center.y + pillar.bottom * scale.y;
            top > base + step && bottom < base + height
        })
    })
}

/// The suspension slot of a wheel pivot in the car's model, front wheels first.
fn wheel_slot(name: &Name) -> Option<usize> {
    match name.as_str() {
        "WheelFrontRight" => Some(0),
        "WheelFrontLeft" => Some(1),
        "WheelRearRight" => Some(2),
        "WheelRearLeft" => Some(3),
        _ => None,
    }
}

pub(super) fn pose_wheels(vehicles: Query<&Vehicle>, mut wheels: Query<(&Wheel, &mut Transform)>) {
    for (wheel, mut transform) in &mut wheels {
        let Ok(vehicle) = vehicles.get(wheel.vehicle) else {
            continue;
        };
        let gear = (vehicle.steer, vehicle.roll, vehicle.suspension);
        gt_drive::pose_wheel(&mut transform, wheel.slot, wheel.rest, gear);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::world::{BASE, SWAMP};

    #[test]
    fn enters_drives_and_exits_with_one_press_each() {
        let flat = Vec2::new(BASE.0, BASE.1);
        let terrain = Terrain::new();
        let floor = terrain.height_at(flat.x, flat.y);
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(terrain)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(
                Update,
                (interact_vehicle, drive_vehicle, pose_wheels, sync_spotlight).chain(),
            );
        let original = Transform::from_xyz(flat.x, floor + GROUND_CLEARANCE, flat.y);
        let vehicle = app.world_mut().spawn((Vehicle::default(), original)).id();
        let spotlight = app
            .world_mut()
            .spawn((VehicleSpotlight, Visibility::Hidden, ChildOf(vehicle)))
            .id();
        let wheel = app
            .world_mut()
            .spawn((
                Transform::default(),
                Wheel {
                    vehicle,
                    slot: 0,
                    rest: Vec3::ZERO,
                },
            ))
            .id();
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                grounded_idle(),
                Transform::from_xyz(flat.x + 10.0, floor, flat.y),
                Visibility::Inherited,
            ))
            .id();

        press(&mut app, KeyCode::KeyF);
        app.update();
        assert!(app.world().get::<Driving>(player).is_none());
        assert_eq!(
            app.world().get::<Visibility>(spotlight),
            Some(&Visibility::Hidden)
        );
        release(&mut app, KeyCode::KeyF);
        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation
            .x = flat.x + HALF_EXTENTS.x + 0.5;

        app.world_mut()
            .entity_mut(player)
            .insert(crate::player::ExclusiveAvatarPose);
        press(&mut app, KeyCode::KeyF);
        app.update();
        assert!(app.world().get::<Driving>(player).is_none());
        app.world_mut()
            .entity_mut(player)
            .remove::<crate::player::ExclusiveAvatarPose>();
        release(&mut app, KeyCode::KeyF);

        press(&mut app, KeyCode::KeyF);
        app.update();
        assert_eq!(
            app.world().get::<Driving>(player).map(|d| d.0),
            Some(vehicle)
        );
        assert_eq!(
            app.world().get::<Visibility>(player),
            Some(&Visibility::Hidden)
        );
        assert_eq!(
            app.world().get::<Visibility>(spotlight),
            Some(&Visibility::Inherited)
        );
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear_just_pressed(KeyCode::KeyF);
        press(&mut app, KeyCode::KeyW);
        press(&mut app, KeyCode::KeyA);
        for _ in 0..15 {
            app.update();
        }
        let driven = *app.world().get::<Transform>(vehicle).expect("vehicle");
        assert!(driven.translation.z > original.translation.z + 1.0);
        assert!(driven.translation.x > original.translation.x);
        assert_ne!(
            app.world().get::<Transform>(wheel).expect("wheel").rotation,
            Quat::IDENTITY
        );
        assert_eq!(
            app.world()
                .get::<Transform>(player)
                .expect("player")
                .translation,
            driven.translation
        );
        release(&mut app, KeyCode::KeyW);
        release(&mut app, KeyCode::KeyA);
        release(&mut app, KeyCode::KeyF);
        press(&mut app, KeyCode::KeyF);
        app.update();
        assert!(app.world().get::<Driving>(player).is_none());
        assert_eq!(
            app.world().get::<Visibility>(player),
            Some(&Visibility::Inherited)
        );
        assert_eq!(
            app.world().get::<Visibility>(spotlight),
            Some(&Visibility::Hidden)
        );
        let feet = app
            .world()
            .get::<Transform>(player)
            .expect("player")
            .translation;
        assert!(Seat::CAR.distance(&driven, feet) >= STANDING.radius);
        assert_eq!(app.world().get::<Transform>(vehicle), Some(&driven));
    }

    #[test]
    fn an_unsupported_vehicle_falls_on_earth_even_when_unoccupied() {
        let mut app = App::new();
        let terrain = Terrain::new();
        let ground = terrain.height_at(BASE.0, BASE.1);
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(terrain)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, drive_vehicle);
        let car = app
            .world_mut()
            .spawn((
                Vehicle::default(),
                Transform::from_xyz(BASE.0, ground + 8.0, BASE.1),
            ))
            .id();
        app.update();
        for _ in 0..10 {
            app.update();
        }
        let height = app
            .world()
            .get::<Transform>(car)
            .expect("falling car")
            .translation
            .y
            - ground;
        assert!(
            (height - (8.0 - 0.5 * 9.81 * 0.5_f32.powi(2))).abs() < 0.015,
            "car is {height} m above ground"
        );
        for _ in 0..30 {
            app.update();
        }
        let at = app
            .world()
            .get::<Transform>(car)
            .expect("landed car")
            .translation;
        assert!((at.y - ground - GROUND_CLEARANCE).abs() < 0.005);
    }

    #[test]
    fn throttle_and_brakes_cannot_hold_the_car_on_a_mountain_wall() {
        let terrain = Terrain::new();
        // The north face of the mountain south of the pass.
        let from = Vec2::new(-800.0, -290.0);
        let yaw = Quat::from_rotation_y(PI);
        let support = gt_drive::sample(&CAR_BUILD.chassis, from, yaw, |at| {
            terrain.mesh_height_at(at)
        });
        assert!(support.up().z > MAX_GRIP_GRADE * support.up().y);
        for brake in [false, true] {
            let mut at =
                Transform::from_xyz(from.x, support.height, from.y).with_rotation(support.rotation);
            let mut vehicle = Vehicle::default();
            let input = DriveInput {
                throttle: 1.0,
                steering: 0.0,
                brake,
            };
            with_car_ground(&terrain, |ground| {
                for _ in 0..50 {
                    vehicle.step(&CAR_BUILD, ground, &mut at, input, 0.02, |_| false);
                }
            });
            assert!(
                at.translation.z > from.y + 0.7,
                "car clung to the wall at {at:?}"
            );
            assert!(at.translation.y < support.height - 0.7);
        }
    }

    #[test]
    fn point_and_click_drives_around_to_the_target_and_stops_there() {
        use crate::player::orders::VEHICLE_ARRIVAL;

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(Terrain::new())
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, drive_vehicle);
        let terrain = Terrain::new();
        let (x, z) = (40.0, -40.0);
        let vehicle = app
            .world_mut()
            .spawn((
                Vehicle::default(),
                Transform::from_xyz(x, terrain.height_at(x, z), z),
            ))
            .id();
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::default(), Driving(vehicle)))
            .id();
        // The hull faces +Z; the target lies off to its right, behind a turn.
        let target = Vec2::new(x + 30.0, z + 20.0);
        app.world_mut()
            .get_mut::<MoveOrder>(player)
            .expect("order")
            .give(vec![target], Vec2::new(x, z), false, VEHICLE_ARRIVAL);
        for _ in 0..400 {
            app.update();
        }
        let at = app
            .world()
            .get::<Transform>(vehicle)
            .expect("car")
            .translation;
        assert!(
            at.xz().distance(target) < VEHICLE_ARRIVAL + 2.0,
            "car stopped at {at}, target {target}"
        );
        assert!(
            app.world()
                .get::<Vehicle>(vehicle)
                .expect("car")
                .speed
                .abs()
                < 1.0
        );
        let mut order = app.world_mut().get_mut::<MoveOrder>(player).expect("order");
        assert_eq!(order.steer(at.xz()), None, "arrival clears the order");
    }

    #[test]
    fn a_boxed_in_car_backs_and_fills_its_way_out() {
        use crate::player::orders::{VEHICLE_ARRIVAL, replan_order};
        use crate::world::{Collider, Pillar};

        static BOULDER: [Pillar; 1] = [Pillar {
            x: 0.0,
            z: 0.0,
            radius: 2.5,
            bottom: -2.0,
            top: 3.0,
        }];
        const fn post(x: f32) -> Pillar {
            Pillar {
                x,
                z: 0.0,
                radius: 0.6,
                bottom: -2.0,
                top: 3.0,
            }
        }
        static WALL: [Pillar; 13] = [
            post(-6.0),
            post(-5.0),
            post(-4.0),
            post(-3.0),
            post(-2.0),
            post(-1.0),
            post(0.0),
            post(1.0),
            post(2.0),
            post(3.0),
            post(4.0),
            post(5.0),
            post(6.0),
        ];

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(Terrain::new())
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, (replan_order, drive_vehicle).chain());
        let terrain = Terrain::new();
        let (x, z) = (40.0, -40.0);
        let vehicle = app
            .world_mut()
            .spawn((
                Vehicle::default(),
                Transform::from_xyz(x, terrain.height_at(x, z), z),
            ))
            .id();
        // A boulder 0.3 m off the nose and a wall about a meter behind the tail.
        let half_length = HALF_EXTENTS.y;
        for (collider, dz) in [
            (&BOULDER[..], half_length + 0.3 + 2.5),
            (&WALL[..], -(half_length + 1.0 + 0.6)),
        ] {
            let place = Transform::from_xyz(x, terrain.height_at(x, z + dz), z + dz);
            app.world_mut()
                .spawn((Collider(collider), place, GlobalTransform::from(place)));
        }
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::default(), Driving(vehicle)))
            .id();
        // Planned straight through the boulder, as if it had not streamed in.
        let target = Vec2::new(x, z + 25.0);
        app.world_mut()
            .get_mut::<MoveOrder>(player)
            .expect("order")
            .give(vec![target], Vec2::new(x, z), false, VEHICLE_ARRIVAL);
        for _ in 0..2400 {
            app.update();
        }
        let at = app
            .world()
            .get::<Transform>(vehicle)
            .expect("car")
            .translation;
        assert!(
            at.xz().distance(target) < VEHICLE_ARRIVAL + 2.0,
            "car stopped at {at}, target {target}"
        );
    }

    #[test]
    fn a_car_finds_its_way_through_three_unplanned_boulders() {
        use crate::player::orders::{VEHICLE_ARRIVAL, replan_order};
        use crate::world::{Collider, Pillar};

        static BOULDER: [Pillar; 1] = [Pillar {
            x: 0.0,
            z: 0.0,
            radius: 2.5,
            bottom: -2.0,
            top: 3.0,
        }];

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(Terrain::new())
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, (replan_order, drive_vehicle).chain());
        let terrain = Terrain::new();
        let (x, z) = (40.0, -40.0);
        let vehicle = app
            .world_mut()
            .spawn((
                Vehicle::default(),
                Transform::from_xyz(x, terrain.height_at(x, z), z),
            ))
            .id();
        // Staggered across the way: dead ahead, then off either side of it.
        for (dx, dz) in [(0.0, 10.0), (-5.0, 20.0), (5.0, 30.0)] {
            let (bx, bz) = (x + dx, z + dz);
            let boulder = Transform::from_xyz(bx, terrain.height_at(bx, bz), bz);
            app.world_mut()
                .spawn((Collider(&BOULDER), boulder, GlobalTransform::from(boulder)));
        }
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::default(), Driving(vehicle)))
            .id();
        // Planned straight through them, as for a leg whose scenery had not
        // streamed in yet. The hull faces +Z, at the first boulder.
        let target = Vec2::new(x, z + 45.0);
        app.world_mut()
            .get_mut::<MoveOrder>(player)
            .expect("order")
            .give(vec![target], Vec2::new(x, z), false, VEHICLE_ARRIVAL);
        for _ in 0..1200 {
            app.update();
        }
        let at = app
            .world()
            .get::<Transform>(vehicle)
            .expect("car")
            .translation;
        assert!(
            at.xz().distance(target) < VEHICLE_ARRIVAL + 2.0,
            "car stopped at {at}, target {target}"
        );
    }

    #[test]
    fn a_car_blocked_by_an_unplanned_wall_backs_off_and_drives_around_it() {
        use crate::player::orders::{VEHICLE_ARRIVAL, replan_order};
        use crate::world::{Collider, Pillar};

        const fn post(x: f32) -> Pillar {
            Pillar {
                x,
                z: 0.0,
                radius: 0.6,
                bottom: -2.0,
                top: 3.0,
            }
        }
        // Twelve meters of wall across the car's way, posts a meter apart.
        static WALL: [Pillar; 13] = [
            post(-6.0),
            post(-5.0),
            post(-4.0),
            post(-3.0),
            post(-2.0),
            post(-1.0),
            post(0.0),
            post(1.0),
            post(2.0),
            post(3.0),
            post(4.0),
            post(5.0),
            post(6.0),
        ];

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(Terrain::new())
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, (replan_order, drive_vehicle).chain());
        let terrain = Terrain::new();
        let (x, z) = (40.0, -40.0);
        let vehicle = app
            .world_mut()
            .spawn((
                Vehicle::default(),
                Transform::from_xyz(x, terrain.height_at(x, z), z),
            ))
            .id();
        let wall = Transform::from_xyz(x, terrain.height_at(x, z + 9.0), z + 9.0);
        app.world_mut()
            .spawn((Collider(&WALL), wall, GlobalTransform::from(wall)));
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::default(), Driving(vehicle)))
            .id();
        // Planned straight through the wall, as for a leg whose scenery had
        // not streamed in yet. The hull faces +Z, at the wall.
        let target = Vec2::new(x, z + 25.0);
        app.world_mut()
            .get_mut::<MoveOrder>(player)
            .expect("order")
            .give(vec![target], Vec2::new(x, z), false, VEHICLE_ARRIVAL);
        for _ in 0..1200 {
            app.update();
        }
        let at = app
            .world()
            .get::<Transform>(vehicle)
            .expect("car")
            .translation;
        assert!(
            at.xz().distance(target) < VEHICLE_ARRIVAL + 2.0,
            "car stopped at {at}, target {target}"
        );
    }

    /// The deepest pool of the marsh, and dry land due south of it.
    fn deep_pool_and_its_south_shore(terrain: &Terrain) -> (Vec2, Vec2) {
        let depth = |at: Vec2| terrain.water_depth_at(at.x, at.y);
        let pool = (-30..=30)
            .flat_map(|i| (-30..=30).map(move |j| SWAMP + Vec2::new(i as f32, j as f32) * 6.0))
            .max_by(|a, b| depth(*a).total_cmp(&depth(*b)))
            .expect("the marsh has pools");
        let shore = (1..)
            .map(|step| pool - Vec2::Y * step as f32 * 2.0)
            .find(|&at| (0..8).all(|k| depth(at - Vec2::Y * k as f32 * 2.0) <= 0.0))
            .expect("dry land south of the pool");
        (pool, shore - Vec2::Y * 12.0)
    }

    #[test]
    fn drives_into_the_marsh_but_stops_at_a_deep_pool() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                50,
            )))
            .insert_resource(Terrain::new())
            .init_resource::<ButtonInput<KeyCode>>()
            .add_systems(Update, drive_vehicle);
        let terrain = Terrain::new();
        let start = |x: f32, z: f32| Transform::from_xyz(x, terrain.height_at(x, z), z);
        let (pool, shore) = deep_pool_and_its_south_shore(&terrain);
        assert!(terrain.water_depth_at(pool.x, pool.y) > FORD_DEPTH + 0.3);
        let vehicle = app
            .world_mut()
            .spawn((Vehicle::default(), start(shore.x, shore.y)))
            .id();
        app.world_mut()
            .spawn((Player::default(), Transform::default(), Driving(vehicle)));
        press(&mut app, KeyCode::KeyW);
        for _ in 0..500 {
            app.update();
        }
        let at = app
            .world()
            .get::<Transform>(vehicle)
            .expect("at the bank")
            .translation;
        assert!(at.z > shore.y + 5.0, "car never set off: {at}");
        assert!(at.z < pool.y, "car drove into the deep pool: {at}");
        assert!(terrain.water_depth_at(at.x, at.z) <= FORD_DEPTH);
        assert_eq!(
            app.world()
                .get::<Vehicle>(vehicle)
                .expect("parked at the bank")
                .speed,
            0.0
        );
    }

    #[test]
    fn vehicle_stops_at_obstacles_but_clears_their_high_and_low_edges() {
        const SHAPE: &[Pillar] = &[Pillar {
            top: 1.0,
            ..Pillar::centered(0.35, 0.0)
        }];
        let obstacle = Collider(SHAPE);
        let at = Transform::default().with_rotation(Quat::from_rotation_y(0.5));
        let forward = at.rotation * FORWARD;
        let placed = |y, z| GlobalTransform::from_translation(forward * z + Vec3::Y * y);
        assert!(blocked(
            &at,
            [(&obstacle, &placed(0.0, HALF_EXTENTS.y + 0.2))].into_iter()
        ));
        for (height, distance) in [(-0.7, 0.0), (HULL_HEIGHT + 0.1, 0.0), (0.0, 3.2)] {
            assert!(!blocked(
                &at,
                [(&obstacle, &placed(height, distance))].into_iter()
            ));
        }
    }

    #[test]
    fn a_blocked_driver_side_exits_on_the_other_side() {
        let terrain = Terrain::new();
        let y = terrain.height_at(BASE.0, BASE.1);
        let at = Transform::from_xyz(BASE.0, y, BASE.1);
        let exit = exit_position(&at, HALF_EXTENTS, &terrain, None, |point| {
            point.x < at.translation.x
        });
        assert!(exit.is_some_and(|point| point.x < at.translation.x - HALF_EXTENTS.x));
        assert!(exit_position(&at, HALF_EXTENTS, &terrain, None, |_| false).is_none());
    }

    #[test]
    fn a_car_stuck_on_a_steep_bank_still_lets_the_stalker_out() {
        // A player's save (2026-11-28): the car wedged on a crater bank whose
        // four exit spots lie 1.8 to 9.5 m above or below it.
        let terrain = Terrain::new();
        let at = Transform::from_xyz(-1183.8304, -51.47224, 78.002075)
            .with_rotation(Quat::from_rotation_y(-3.0035748));
        let exit = exit_position(&at, HALF_EXTENTS, &terrain, None, |_| true)
            .expect("the stalker gets out somewhere");
        assert!(exit.xz().distance(at.translation.xz()) <= 8.0, "{exit:?}");
        assert_eq!(exit.y, terrain.mesh_height_at(exit.xz()));
        assert!(
            exit_position(&at, HALF_EXTENTS, &terrain, None, |_| false).is_none(),
            "never into a solid"
        );
    }

    #[test]
    fn a_stalker_bailing_out_on_a_steep_bank_can_climb_back_in() {
        // The save from a_car_stuck_on_a_steep_bank_still_lets_the_stalker_out:
        // every door spot is out of reach of the hull, so the roof is the way out.
        let terrain = Terrain::new();
        let at = Transform::from_xyz(-1183.8304, -51.47224, 78.002075)
            .with_rotation(Quat::from_rotation_y(-3.0035748))
            .with_scale(Vec3::splat(MODEL_SCALE));
        let roof = roof_spot(&at, &Collider(COLLISION));
        let exit = exit_position(&at, HALF_EXTENTS, &terrain, roof, |_| true)
            .expect("the stalker gets out");
        assert!(
            exit.y > at.translation.y + EASY_STEP,
            "onto the roof: {exit:?}"
        );
        assert!(Seat::CAR.can_enter(&grounded_idle(), &at, exit));
    }

    #[test]
    fn a_stalker_on_the_roof_can_get_in() {
        let at = Transform::from_xyz(3.0, 1.0, -2.0).with_rotation(Quat::from_rotation_y(0.7));
        let roof = at.translation + Vec3::Y * HULL_HEIGHT;
        assert!(Seat::CAR.distance(&at, roof) <= ENTRY_REACH);
        assert_eq!(
            Seat::CAR.distance(&at, roof + Vec3::Y * 1.0),
            f32::INFINITY,
            "not from a ledge well above the roof"
        );
    }

    fn press(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
    }

    fn release(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(key);
    }
}
