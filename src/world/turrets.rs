//! The Perimeter guns: twelve automatic guns on top of the Perimeter wall,
//! alternating a rotary gatling and a naval mount, spread evenly from 50 map
//! tiles south of the hangar to 50 past the Institute.
//!
//! Each sweeps the Zone with a green laser (`scan.rs`). Whatever the beam
//! touches that has no business there, a ground creature or a stalker who came
//! in through the crawl hole, the gun locks onto: it turns after it, spins up
//! and fires tracer bursts until it brings it down (`fire.rs`). Nobody on
//! Institute business (`InstitutePass`) is ever a target. The beam is the
//! only eye the gun has, so it can be avoided: near the wall it passes
//! overhead, and further out a crawling stalker slips under it.
//!
//! The models (`GATLING_TURRET`, `NAVAL_TURRET` and their light `_FAR` tiers)
//! have a static `Base` and a `Head` that yaws about its local +Y, holding the
//! `Barrels`, which spin about their local +Z, and an empty `Muzzle` at their
//! tips. The barrels point +Z at rest; the models stand about a unit tall.

mod beam;
mod fire;
mod scan;

use std::f32::consts::FRAC_PI_2;

use bevy::camera::visibility::VisibilityRange;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use crate::assets;
use crate::states::{AppState, InGamePhase};

use super::collision::{Collider, Pillar, Unclimbable};
use super::cordon::{OnWall, PERIMETER_GATE, PERIMETER_GATE_HALF, PERIMETER_X, perimeter_top};
use super::map::METERS_PER_PIXEL;
use super::places::{Describe, Place};
use super::sites::{self, Kind as SiteKind};
use super::terrain::{BASE, Terrain};
use super::{WorldRoot, range_scene_meshes};

pub(crate) use fire::GunSound;
pub(crate) use scan::Trespasser;

/// How far the guarded stretch reaches past the hangar and past the Institute: 50 map tiles.
pub(super) const REACH_PAST: f32 = 50.0 * METERS_PER_PIXEL;
const GUNS: usize = 12;
/// How far from the middle of the Institute gate a gun stands at least: past
/// the opening's half width and the wall's end cap.
const GATE_CLEAR: f32 = PERIMETER_GATE_HALF + 6.0;
/// Meters per model unit: a gun about 3.5 m long, big enough to read from the
/// tactical camera on the 2.2 m-thick wall top.
const SCALE: f32 = 3.5;
/// The heading (`atan2(x, z)`) that faces the Zone, -X.
const ZONE_HEADING: f32 = -FRAC_PI_2;
/// The full-quality model shows within `NEAR` meters of the camera, the light one beyond, up to `FAR`.
const NEAR: f32 = 150.0;
const FAR: f32 = 700.0;
const FADE: f32 = 10.0;
const PILLARS: &[Pillar] = &[Pillar {
    x: 0.0,
    z: 0.0,
    radius: 1.1,
    bottom: 0.0,
    top: 2.4,
}];
/// The muzzle from the foot of the yaw axis, facing +Z, in meters, until the model gives its own.
const MUZZLE: Vec3 = Vec3::new(0.0, 0.62 * SCALE, 0.55 * SCALE);
/// The beam's radius, and how high the ground spot floats to stay clear of the terrain.
const BEAM_RADIUS: f32 = 0.035;
const SPOT_RADIUS: f32 = 0.28;
const SPOT_LIFT: f32 = 0.06;
/// Emissive in physical units, tuned for the daytime exposure (EV 13, about
/// 1e-4): the beam reads near 0.6 and its spot near 2 in daylight (as bright to the
/// eye as the red they replaced, green weighing three times red in luminance), both
/// blooming brighter at night (EV 9). Tracers and the muzzle flash are brighter still.
const BEAM_GLOW: f32 = 5_800.0;
const SPOT_GLOW: f32 = 19_000.0;
/// A military laser's 532 nm green, and how much of the scene behind the beam and
/// its spot shows through them.
const LASER: LinearRgba = LinearRgba::rgb(0.08, 1.0, 0.03);
const LASER_SHOW_THROUGH: f32 = 0.3;
const TRACER_GLOW: f32 = 60_000.0;
const FLASH_GLOW: f32 = 150_000.0;
/// Tracers in flight at once, across all the guns.
const TRACERS: usize = 64;

pub(super) struct TurretPlugin;

impl Plugin for TurretPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<GunSound>()
            .add_plugins(MaterialPlugin::<beam::LaserMaterial>::default())
            .add_systems(OnEnter(AppState::InGame), spawn_turrets)
            .add_systems(
                Update,
                (
                    scan::mark_trespassers,
                    scan::aim_turrets,
                    fire::fire_turrets,
                    fire::fly_tracers,
                    (draw_beams, pose_turret_parts),
                )
                    .chain()
                    .run_if(in_state(InGamePhase::Running)),
            );
    }
}

/// The two guns on the wall.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Gun {
    /// A rotary gun: quick to turn, firing fast streams.
    Gatling,
    /// A heavier naval mount: slower to turn and fire.
    Naval,
}

impl Gun {
    /// The full-quality model and the light one shown far away.
    fn models(self) -> [&'static str; 2] {
        match self {
            Gun::Gatling => [assets::GATLING_TURRET, assets::GATLING_TURRET_FAR],
            Gun::Naval => [assets::NAVAL_TURRET, assets::NAVAL_TURRET_FAR],
        }
    }
}

/// Where a gun stands along the Perimeter and which it is.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Station {
    z: f32,
    gun: Gun,
}

/// The stretch of the Perimeter the guns watch, south to north (z): from
/// `REACH_PAST` south of the hangar to as far past the Institute.
pub(super) fn guarded_span() -> (f32, f32) {
    let institute = sites::outlines()
        .find(|&(_, _, _, place)| place == Place::Site(SiteKind::Institute))
        .map(|(center, ..)| center)
        .expect("the Institute is one of the map's landmarks");
    (BASE.1 - REACH_PAST, institute.y + REACH_PAST)
}

/// The guns, evenly spaced along the guarded stretch and alternating, except
/// that one falling in the Institute gate's opening steps clear of it.
fn stations() -> [Station; GUNS] {
    let (south, north) = guarded_span();
    std::array::from_fn(|i| {
        let even = south + (north - south) * i as f32 / (GUNS - 1) as f32;
        let from_gate = even - PERIMETER_GATE.y;
        let z = if from_gate.abs() < GATE_CLEAR {
            PERIMETER_GATE.y + GATE_CLEAR.copysign(from_gate)
        } else {
            even
        };
        let gun = if i % 2 == 0 { Gun::Gatling } else { Gun::Naval };
        Station { z, gun }
    })
}

/// A gun as it is spawned: which it is, the foot of its yaw axis on the wall
/// top and the phase its scan starts from.
pub(super) struct Post {
    pub(super) gun: Gun,
    pub(super) base: Vec3,
    pub(super) phase: f32,
}

/// Every gun's post, from south to north.
pub(super) fn posts(terrain: &Terrain) -> impl Iterator<Item = Post> + '_ {
    stations().into_iter().enumerate().map(|(i, station)| Post {
        gun: station.gun,
        base: Vec3::new(PERIMETER_X, perimeter_top(terrain, station.z), station.z),
        phase: i as f32 * 2.39,
    })
}

#[cfg(test)]
impl Post {
    /// Where the gun's muzzle is as it is spawned, read from the `Turret` itself.
    pub(super) fn muzzle_at_spawn(&self) -> Vec3 {
        let none = Entity::PLACEHOLDER;
        let effects = Effects {
            beam: none,
            spot: none,
            flash: none,
        };
        Turret::new(self.gun, self.base, self.phase, effects).muzzle_at()
    }

    /// The beam's nearest and farthest reach along the ground, in meters.
    pub(super) const REACH: (f32, f32) = scan::REACH;
}

/// The gun's effects: its laser beam, the spot where it meets the ground and the muzzle flash.
#[derive(Clone, Copy)]
struct Effects {
    beam: Entity,
    spot: Entity,
    flash: Entity,
}

/// A gun on the Perimeter wall, its root standing on the wall top under its yaw axis.
#[derive(Component)]
#[require(Unclimbable)]
pub(super) struct Turret {
    gun: Gun,
    /// The foot of the yaw axis on the wall top.
    base: Vec3,
    /// The muzzle from `base` while the head faces +Z, in meters.
    muzzle: Vec3,
    /// Where the head points (`atan2(x, z)`), and where it pointed last frame.
    yaw: f32,
    swept: f32,
    /// Where the beam ends: on the ground, or at the locked target's feet.
    end: Vec3,
    scan: scan::Sweep,
    lock: Option<fire::Lock>,
    /// How fast the barrels turn, from 0 to 1 (firing speed), and how far they have turned.
    spin: f32,
    turn: f32,
    /// Rounds fired, seeding each tracer's spread.
    rounds: u32,
    /// Bodies the beam passed over in the fog without seeing them, until it leaves them,
    /// and the rolls made for such bodies so far.
    unseen: Vec<Entity>,
    glances: u32,
    /// Whether the muzzle flashes this frame.
    flash: bool,
    effects: Effects,
}

impl Turret {
    fn new(gun: Gun, base: Vec3, phase: f32, effects: Effects) -> Self {
        let scan = scan::Sweep::new(phase);
        Self {
            gun,
            base,
            muzzle: MUZZLE,
            yaw: scan.heading(),
            swept: scan.heading(),
            end: base,
            scan,
            lock: None,
            spin: 0.0,
            turn: 0.0,
            rounds: 0,
            unseen: Vec::new(),
            glances: 0,
            flash: false,
            effects,
        }
    }

    /// Where the muzzle is now, as the head points.
    fn muzzle_at(&self) -> Vec3 {
        self.base + Quat::from_rotation_y(self.yaw) * self.muzzle
    }

    /// Which way the head points, flat.
    fn facing(&self) -> Vec2 {
        Vec2::new(self.yaw.sin(), self.yaw.cos())
    }
}

/// A model node that moves with its gun: the yawing head or the spinning barrels.
#[derive(Component)]
struct TurretPart {
    turret: Entity,
    rest: Transform,
    barrels: bool,
}

/// A tracer round in flight, idle in the pool while `life` is spent.
#[derive(Component, Default)]
struct Tracer {
    velocity: Vec3,
    life: f32,
}

/// The muzzle flash's flickering glow and light.
#[derive(Component)]
struct MuzzleFlash;

/// Shared meshes and glowing materials of the guns' effects.
struct Looks {
    beam: (Handle<Mesh>, Handle<beam::LaserMaterial>),
    spot: (Handle<Mesh>, Handle<StandardMaterial>),
    flash: (Handle<Mesh>, Handle<StandardMaterial>),
    tracer: (Handle<Mesh>, Handle<StandardMaterial>),
}

impl Looks {
    fn new(
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<StandardMaterial>,
        lasers: &mut Assets<beam::LaserMaterial>,
    ) -> Self {
        let fire = LinearRgba::rgb(1.0, 0.55, 0.16);
        let laser = |glow: f32| beam::LaserMaterial {
            base: glowing(LASER * glow, AlphaMode::Blend),
            extension: beam::LaserBeam::new(BEAM_RADIUS),
        };
        Self {
            beam: (
                meshes.add(Cylinder::new(BEAM_RADIUS, 1.0)),
                lasers.add(laser(BEAM_GLOW)),
            ),
            spot: (
                meshes.add(Circle::new(SPOT_RADIUS)),
                materials.add(glowing(LASER * SPOT_GLOW, AlphaMode::Blend)),
            ),
            flash: (
                meshes.add(Sphere::new(0.3)),
                materials.add(glowing(fire * FLASH_GLOW, AlphaMode::Add)),
            ),
            tracer: (
                meshes.add(Cuboid::new(0.07, 0.07, 2.6)),
                materials.add(glowing(fire * TRACER_GLOW, AlphaMode::Add)),
            ),
        }
    }
}

/// An unlit glow: fire adds its light to the scene, the laser covers what is behind it
/// but for a share showing through.
fn glowing(color: LinearRgba, alpha_mode: AlphaMode) -> StandardMaterial {
    let opacity = match alpha_mode {
        AlphaMode::Blend => 1.0 - LASER_SHOW_THROUGH,
        _ => 1.0,
    };
    StandardMaterial {
        base_color: Color::linear_rgba(0.0, 0.0, 0.0, opacity),
        emissive: color,
        perceptual_roughness: 1.0,
        reflectance: 0.0,
        alpha_mode,
        fog_enabled: false,
        ..default()
    }
}

fn spawn_turrets(
    mut commands: Commands,
    server: Res<AssetServer>,
    terrain: Res<Terrain>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut lasers: ResMut<Assets<beam::LaserMaterial>>,
) {
    let looks = Looks::new(&mut meshes, &mut materials, &mut lasers);
    let near = VisibilityRange {
        end_margin: NEAR..NEAR + FADE,
        use_aabb: true,
        ..default()
    };
    let far = VisibilityRange {
        start_margin: NEAR..NEAR + FADE,
        end_margin: FAR..FAR + FADE,
        use_aabb: true,
    };
    for Post { gun, base, phase } in posts(&terrain) {
        let effects = spawn_effects(&mut commands, &looks, &far, base);
        let root = commands
            .spawn((
                WorldRoot,
                Name::new("Perimeter gun"),
                Turret::new(gun, base, phase, effects),
                Collider(PILLARS),
                Describe {
                    place: Place::Turret,
                    radius: 1.3,
                    height: 2.4,
                },
                Transform::from_translation(base)
                    .with_rotation(Quat::from_rotation_y(ZONE_HEADING)),
                Visibility::default(),
                OnWall::at(base.xz()),
            ))
            .id();
        for (path, range) in gun.models().into_iter().zip([&near, &far]) {
            commands
                .spawn((
                    ChildOf(root),
                    WorldAssetRoot(assets::load_vehicle_scene(&server, path)),
                    Transform::from_scale(Vec3::splat(SCALE)),
                    Visibility::default(),
                    range.clone(),
                ))
                .observe(range_scene_meshes)
                .observe(attach_turret_parts);
        }
    }
    for _ in 0..TRACERS {
        commands.spawn((
            WorldRoot,
            Tracer::default(),
            Mesh3d(looks.tracer.0.clone()),
            MeshMaterial3d(looks.tracer.1.clone()),
            Transform::default(),
            Visibility::Hidden,
            NotShadowCaster,
            NotShadowReceiver,
        ));
    }
}

/// The beam, its ground spot and the muzzle flash of one gun, posed in world space each frame
/// by `draw_beams`. They hang from a holder at the origin that shows them only with the
/// gun's wall, as the gun itself (`OnWall`).
fn spawn_effects(
    commands: &mut Commands,
    looks: &Looks,
    range: &VisibilityRange,
    base: Vec3,
) -> Effects {
    let holder = commands
        .spawn((
            WorldRoot,
            Name::new("Perimeter gun effects"),
            Transform::IDENTITY,
            Visibility::default(),
            OnWall::at(base.xz()),
        ))
        .id();
    let mut glow = |mesh: &Handle<Mesh>| {
        commands
            .spawn((
                ChildOf(holder),
                Mesh3d(mesh.clone()),
                Transform::default(),
                Visibility::default(),
                range.clone(),
                NotShadowCaster,
                NotShadowReceiver,
            ))
            .id()
    };
    let effects = Effects {
        beam: glow(&looks.beam.0),
        spot: glow(&looks.spot.0),
        flash: glow(&looks.flash.0),
    };
    commands
        .entity(effects.beam)
        .insert(MeshMaterial3d(looks.beam.1.clone()));
    commands
        .entity(effects.spot)
        .insert(MeshMaterial3d(looks.spot.1.clone()));
    commands.entity(effects.flash).insert((
        MeshMaterial3d(looks.flash.1.clone()),
        MuzzleFlash,
        Visibility::Hidden,
        PointLight {
            color: Color::srgb(1.0, 0.7, 0.4),
            intensity: 0.0,
            range: 14.0,
            shadow_maps_enabled: false,
            ..default()
        },
    ));
    effects
}

/// Finds the moving nodes of a gun's model once it is in the world, and where its muzzle is.
fn attach_turret_parts(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    nodes: Query<(&Name, &Transform)>,
    poses: Query<&Transform>,
    mut turrets: Query<&mut Turret>,
) {
    let Ok(turret) = parents.get(ready.entity).map(ChildOf::parent) else {
        return;
    };
    for entity in children.iter_descendants(ready.entity) {
        let Ok((name, rest)) = nodes.get(entity) else {
            continue;
        };
        match name.as_str() {
            "Head" | "Barrels" => {
                commands.entity(entity).insert(TurretPart {
                    turret,
                    rest: *rest,
                    barrels: name.as_str() == "Barrels",
                });
            }
            "Muzzle" => {
                // Up the hierarchy to the gun's root: the scene's scale included, its heading not.
                let mut at = Vec3::ZERO;
                let mut node = entity;
                while node != turret {
                    let (Ok(pose), Ok(parent)) = (poses.get(node), parents.get(node)) else {
                        break;
                    };
                    at = pose.transform_point(at);
                    node = parent.parent();
                }
                if let Ok(mut gun) = turrets.get_mut(turret) {
                    gun.muzzle = at;
                }
            }
            _ => {}
        }
    }
}

/// Turns the heads to where their guns point and spins the barrels, on both model tiers.
fn pose_turret_parts(turrets: Query<&Turret>, mut parts: Query<(&TurretPart, &mut Transform)>) {
    for (part, mut pose) in &mut parts {
        let Ok(turret) = turrets.get(part.turret) else {
            continue;
        };
        let turn = if part.barrels {
            Quat::from_rotation_z(turret.turn)
        } else {
            Quat::from_rotation_y(turret.yaw - ZONE_HEADING)
        };
        pose.rotation = part.rest.rotation * turn;
    }
}

/// Stretches each beam from its muzzle to where it ends, lays the spot there and flickers the flash.
fn draw_beams(
    turrets: Query<&Turret>,
    mut effects: Query<(&mut Transform, &mut Visibility, Option<&mut PointLight>), Without<Turret>>,
) {
    for turret in &turrets {
        let muzzle = turret.muzzle_at();
        let span = turret.end - muzzle;
        if let Ok((mut pose, ..)) = effects.get_mut(turret.effects.beam) {
            *pose = Transform::from_translation(muzzle + span * 0.5)
                .with_rotation(Quat::from_rotation_arc(
                    Vec3::Y,
                    span.normalize_or(Vec3::NEG_Y),
                ))
                .with_scale(Vec3::new(1.0, span.length(), 1.0));
        }
        if let Ok((mut pose, ..)) = effects.get_mut(turret.effects.spot) {
            *pose = Transform::from_translation(turret.end + Vec3::Y * SPOT_LIFT)
                .with_rotation(Quat::from_rotation_x(-FRAC_PI_2));
        }
        if let Ok((mut pose, mut visibility, Some(mut light))) =
            effects.get_mut(turret.effects.flash)
        {
            let flicker = fire::flicker(turret.turn);
            *visibility = if turret.flash {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
            light.intensity = if turret.flash { 4.0e6 * flicker } else { 0.0 };
            let ahead = turret.facing().extend(0.0).xzy() * 0.3;
            *pose =
                Transform::from_translation(muzzle + ahead).with_scale(Vec3::splat(0.5 + flicker));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::map::map;

    #[test]
    fn twelve_guns_alternate_along_the_wall_from_past_the_hangar_to_past_the_institute() {
        let guns = stations();
        assert_eq!(guns.len(), 12);
        // The Institute where the Harmont map draws it.
        let institute = map(349.5, 170.5);
        assert!(
            (institute.y - 510.0).abs() < 1.0,
            "Institute at {institute}"
        );
        let (south, north) = guarded_span();
        assert!((south - (BASE.1 - 120.0)).abs() < 0.01);
        assert!((north - (institute.y + 120.0)).abs() < 0.01);
        assert_eq!(guns[0].z, south);
        assert_eq!(guns[GUNS - 1].z, north);
        let spacing = (north - south) / (GUNS - 1) as f32;
        assert!((75.0..82.0).contains(&spacing), "{spacing} m apart");
        for (i, pair) in guns.windows(2).enumerate() {
            assert_ne!(pair[0].gun, pair[1].gun, "guns {i} and {} match", i + 1);
            assert!(pair[1].z - pair[0].z > 40.0, "guns {i} too close");
        }
        let moved: Vec<_> = guns
            .iter()
            .enumerate()
            .filter(|(i, gun)| (gun.z - (south + spacing * *i as f32)).abs() > 0.01)
            .collect();
        assert!(moved.len() <= 1, "only a gun in the gate steps aside");
        for gun in guns {
            assert!(
                (gun.z - PERIMETER_GATE.y).abs() >= GATE_CLEAR,
                "a gun stands in the gate at {}",
                gun.z
            );
        }
    }

    #[test]
    fn guns_stand_on_top_of_the_perimeter_wall() {
        let terrain = Terrain::new();
        for station in stations() {
            let at = Vec2::new(PERIMETER_X, station.z);
            let above = perimeter_top(&terrain, station.z) - terrain.mesh_height_at(at);
            assert!((8.5..9.6).contains(&above), "wall top {above} m up at {at}");
        }
    }

    #[test]
    fn a_gun_finds_a_deer_in_its_beam_shoots_it_and_brings_it_down() {
        use std::time::Duration;

        use crate::player::{Died, Respawn};
        use crate::world::CreatureKind;
        use crate::world::wildlife::Downed;
        use crate::world::{Weather, WorldClock};

        const STEP: Duration = Duration::from_millis(50);
        let terrain = Terrain::new();
        let mut app = App::new();
        // A clear noon: no fog to hide the deer.
        let noon = WorldClock::at(12.0);
        app.insert_resource(Time::<()>::default())
            .insert_resource(noon)
            .insert_resource(Weather {
                fog: 0.0,
                ..gt_atmos::Atmos::default().weather(&noon)
            })
            .insert_resource(terrain.clone())
            .add_message::<Died>()
            .add_message::<Respawn>()
            .add_message::<GunSound>()
            .add_systems(
                Update,
                (
                    scan::mark_trespassers,
                    scan::aim_turrets,
                    fire::fire_turrets,
                    fire::fly_tracers,
                    (draw_beams, pose_turret_parts),
                )
                    .chain(),
            );
        let world = app.world_mut();
        let mut effect = || {
            world
                .spawn((Transform::default(), Visibility::default()))
                .id()
        };
        let effects = Effects {
            beam: effect(),
            spot: effect(),
            flash: effect(),
        };
        world
            .entity_mut(effects.flash)
            .insert((Visibility::Hidden, PointLight::default()));
        let tracer = world
            .spawn((Tracer::default(), Transform::default(), Visibility::Hidden))
            .id();
        let z = stations()[0].z;
        let base = Vec3::new(PERIMETER_X, perimeter_top(&terrain, z), z);
        let gun = Turret::new(Gun::Gatling, base, 0.0, effects);
        // Where the beam will meet the ground after the first step.
        let mut probe = Turret::new(Gun::Gatling, base, 0.0, effects);
        probe.sweep(&terrain, STEP.as_secs_f32());
        world.spawn(gun);
        let deer = world
            .spawn((
                Transform::from_translation(probe.end),
                Describe {
                    place: Place::Creature(CreatureKind::Hexadeer),
                    radius: 0.74,
                    height: 0.99,
                },
            ))
            .id();
        let (mut bursts, mut traced) = (0, false);
        for _ in 0..100 {
            app.world_mut().resource_mut::<Time>().advance_by(STEP);
            app.update();
            let world = app.world_mut();
            bursts += world.resource_mut::<Messages<GunSound>>().drain().count();
            traced |= world.get::<Visibility>(tracer) == Some(&Visibility::Inherited);
            if world.get::<Downed>(deer).is_some() {
                break;
            }
        }
        assert!(
            app.world().get::<Downed>(deer).is_some(),
            "the deer was not shot"
        );
        assert!(bursts >= 1 && traced, "{bursts} bursts, tracers {traced}");
        assert!(app.world().resource::<Messages<Died>>().is_empty());
    }
}
