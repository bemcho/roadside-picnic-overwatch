//! Sparse wildlife using shared skinned meshes, with lethal Zone encounters.

mod bodies;
mod downed;
mod feral_dog;
mod looks;
mod machines;
mod movement;
mod mutants;
#[cfg(not(target_arch = "wasm32"))]
mod placed;
mod rig;
mod sound;
mod swarm;
mod victims;
mod wary;

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::ecs::{schedule::ScheduleConfigs, system::ScheduleSystem};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::pbr::gltf::standard_material_from_gltf_material;
use bevy::prelude::*;

use crate::assets::{self, PreloadedAssets};

use movement::{Flight, Wildlife, dry_ground};
use rig::{Rig, wing_mesh};

use super::places::{Describe, Place};
use super::sites::LANDMARKS;
use super::terrain::{BASE, HALF_SIZE, Terrain};
use super::{WorldRoot, detail_range};

const SKY_FLOCK_MULTIPLIER: usize = 5;

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(super) use {bodies::Lies, feral_dog::FallenDogGround, mutants::MutantSlot};

pub(super) use downed::{Downed, fell_downed};
pub(super) use feral_dog::{
    animate_dogs, ground_fallen_dogs, pose_dogs, preload_dog, prepare_dog, wring_dogs,
};
pub(super) use looks::ColloidMaterial;
use machines::Waves;
pub(super) use machines::{launch_machines, march_machines, reset_waves};
pub(super) use movement::move_wildlife;
pub(super) use mutants::move_mutants;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use placed::placing;
pub(super) use rig::pose_wildlife;
pub(crate) use sound::{CreatureSound, Cue};
pub(crate) use swarm::{FLY_DAYLIGHT, Swarm};
pub(super) use swarm::{buzz_swarms, dress_swarms};
use victims::take_machines;
pub(super) use victims::take_mutants;

/// Judge the moved pose before marking an ordinary stop Downed: otherwise
/// judgement's Without<Downed> could miss a machine the anomaly just took.
fn machine_steps() -> ScheduleConfigs<ScheduleSystem> {
    (
        march_machines.before(take_machines),
        take_machines,
        machines::power_down_machines.after(take_machines),
    )
        .into_configs()
}

/// The mutants' steps, the anomalies taking mutants and machines, the
/// bodies kept in step with the remains log, then the falls.
pub(super) fn mutant_steps() -> ScheduleConfigs<ScheduleSystem> {
    (
        move_mutants,
        take_mutants.after(move_wildlife),
        machine_steps(),
        bodies::keep_mutants,
        bodies::keep_wrecks,
        bodies::keep_flies,
        fell_downed,
        looks::dress_bodies,
    )
        .chain()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Frostwolf,
    Hexadeer,
    Skyglider,
    Chameleon,
    Hawk,
    Heron,
    Owl,
    Raven,
    Sparrow,
    Bovine,
    Chimera,
    Fleshdeer,
    Mutt,
    Mechastag,
    Clawdrone,
    Discdrone,
}

impl Kind {
    pub(crate) const ALL: [Self; 16] = [
        Self::Frostwolf,
        Self::Hexadeer,
        Self::Skyglider,
        Self::Chameleon,
        Self::Hawk,
        Self::Heron,
        Self::Owl,
        Self::Raven,
        Self::Sparrow,
        Self::Bovine,
        Self::Chimera,
        Self::Fleshdeer,
        Self::Mutt,
        Self::Mechastag,
        Self::Clawdrone,
        Self::Discdrone,
    ];

    pub(crate) fn is_bird(self) -> bool {
        matches!(
            self,
            Self::Skyglider | Self::Hawk | Self::Heron | Self::Owl | Self::Raven | Self::Sparrow
        )
    }

    /// The ordinary walking animals (not perching birds or stationary chameleons).
    fn is_ground_walker(self) -> bool {
        matches!(self, Self::Frostwolf | Self::Hexadeer)
    }

    /// The Zone's machines, marching on the Perimeter (`machines.rs`).
    pub(crate) fn is_machine(self) -> bool {
        machines::MODELS.contains(&self)
    }

    /// Its word in the save (`zone/remains.rs`).
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Frostwolf => "frostwolf",
            Self::Hexadeer => "hexadeer",
            Self::Skyglider => "skyglider",
            Self::Chameleon => "chameleon",
            Self::Hawk => "hawk",
            Self::Heron => "heron",
            Self::Owl => "owl",
            Self::Raven => "raven",
            Self::Sparrow => "sparrow",
            Self::Bovine => "bovine",
            Self::Chimera => "chimera",
            Self::Fleshdeer => "fleshdeer",
            Self::Mutt => "mutt",
            Self::Mechastag => "mechastag",
            Self::Clawdrone => "clawdrone",
            Self::Discdrone => "discdrone",
        }
    }

    pub(crate) fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.word() == word)
    }

    fn model(self) -> (&'static str, f32, f32) {
        match self {
            Self::Frostwolf => (assets::FROSTWOLF, 2.1, -FRAC_PI_2),
            Self::Hexadeer => (assets::HEXADEER, 1.65, -FRAC_PI_2),
            Self::Skyglider => (assets::SKYGLIDER, 1.75, PI),
            Self::Chameleon => (assets::VENOM_CHAMELEON, 0.95, -FRAC_PI_2),
            Self::Hawk => (assets::HAWK, 1.23, FRAC_PI_2),
            Self::Heron => (assets::HERON, 1.02, -FRAC_PI_2),
            Self::Owl => (assets::OWL, 0.55, FRAC_PI_2),
            Self::Raven => (assets::RAVEN, 0.88, 0.0),
            Self::Sparrow => (assets::SPARROW, 0.38, FRAC_PI_2),
            Self::Bovine => (assets::BOVINE, 3.25, FRAC_PI_2),
            Self::Chimera => (assets::CHIMERA, 3.10, 0.96),
            Self::Fleshdeer => (assets::FLESHDEER, 2.45, -0.34),
            Self::Mutt => (assets::FERAL_DOG, 1.0, -FRAC_PI_2),
            // Prepared facing +Z with their tallest side 1 (antlers, sensor head, disc).
            Self::Mechastag => (assets::MECHASTAG, 2.3, 0.0),
            Self::Clawdrone => (assets::CLAWDRONE, 2.0, 0.0),
            Self::Discdrone => (assets::DISCDRONE, 2.6, 0.0),
        }
    }
}

pub(super) fn preload_wildlife(server: Res<AssetServer>, mut preloaded: ResMut<PreloadedAssets>) {
    for kind in Kind::ALL {
        if kind == Kind::Mutt {
            continue;
        }
        let (path, ..) = kind.model();
        let (mesh, paint) = assets::load_single_primitive(&server, path);
        // The whole file too: its dependencies take in an external texture (the machines'
        // shared one), which the material's own do not, so the Zone opens with it drawn.
        let file = server.load::<bevy::gltf::Gltf>(path);
        preloaded
            .0
            .extend([mesh.untyped(), paint.untyped(), file.untyped()]);
    }
}

#[derive(Clone, Copy)]
struct Route {
    center: Vec2,
    radius: Vec2,
    phase: f32,
    speed: f32,
}

impl Route {
    fn sample(self, time: f32) -> (Vec2, Vec2) {
        let (sin, cos) = (self.phase + time * self.speed).sin_cos();
        (
            self.center + self.radius * Vec2::new(cos, sin),
            self.radius * Vec2::new(-sin, cos),
        )
    }

    fn circuit(self) -> impl Iterator<Item = Vec2> {
        (0..24).map(move |i| self.sample(i as f32 * TAU / (24.0 * self.speed)).0)
    }
}

/// The creatures' rigged models, kept for the machines that set out later.
#[derive(Resource)]
pub(in crate::world) struct WildlifeModels {
    bodies: [Option<(Rig, Handle<StandardMaterial>)>; Kind::ALL.len()],
    dog: feral_dog::DogLook,
    wings: [Handle<Mesh>; 2],
    feathers: [Handle<StandardMaterial>; 2],
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SiteFauna {
    Mutant,
    Ground,
    Bird,
}

/// The creatures living at a site: Harmont's, outside the Zone, only see birds.
pub(super) fn site_fauna(index: usize) -> SiteFauna {
    if !LANDMARKS[index].in_zone() {
        return SiteFauna::Bird;
    }
    match index % 3 {
        0 => SiteFauna::Mutant,
        1 => SiteFauna::Ground,
        _ => SiteFauna::Bird,
    }
}

type RigAssets<'w> = (
    ResMut<'w, Assets<Mesh>>,
    ResMut<'w, Assets<StandardMaterial>>,
    ResMut<'w, Assets<SkinnedMeshInverseBindposes>>,
);

pub(super) fn spawn_wildlife(
    mut commands: Commands,
    server: Res<AssetServer>,
    terrain: Res<Terrain>,
    paints: Res<Assets<bevy::gltf::GltfMaterial>>,
    (mut meshes, mut materials, mut binds): RigAssets,
    dog: Res<feral_dog::DogLook>,
) {
    let models = WildlifeModels {
        bodies: Kind::ALL.map(|kind| {
            if kind == Kind::Mutt {
                return None;
            }
            let (mesh, paint) = assets::load_single_primitive(&server, kind.model().0);
            let paint = paints
                .get(&paint)
                .expect("wildlife materials are preloaded before the Zone opens");
            let mesh = meshes.get(&mesh).expect("preloaded wildlife mesh").clone();
            let mut paint = standard_material_from_gltf_material(paint);
            if kind.is_bird() {
                paint.fog_enabled = false;
            }
            Some((
                Rig::build(kind, mesh, &mut meshes, &mut binds),
                materials.add(paint),
            ))
        }),
        dog: dog.clone(),
        wings: [-1.0, 1.0].map(|side| meshes.add(wing_mesh(side))),
        feathers: [Color::srgb(0.12, 0.13, 0.16), Color::srgb(0.33, 0.24, 0.16)].map(|color| {
            materials.add(StandardMaterial {
                base_color: color,
                fog_enabled: false,
                perceptual_roughness: 0.94,
                cull_mode: None,
                double_sided: true,
                ..default()
            })
        }),
    };
    commands
        .spawn((WorldRoot, Transform::IDENTITY, Visibility::default()))
        .with_children(|wildlife| {
            // Reserve distinct save slots without renumbering any existing mutant.
            for (slot, (kind, route)) in (1000_u16..).zip(ground_routes(&terrain)) {
                let mut creature = spawn_creature(wildlife, &models, &terrain, kind, route, None);
                if zone_walker(kind, route) {
                    creature.insert(mutants::MutantSlot(slot));
                }
            }
            let (kind, route) = yard_mecha();
            spawn_creature(wildlife, &models, &terrain, kind, route, None);
            for (slot, (kind, route)) in (2000_u16..).zip(perimeter_herd(&terrain)) {
                let mut creature =
                    spawn_seen(wildlife, &models, &terrain, (kind, route, None), HERD_VIEW);
                if zone_walker(kind, route) {
                    creature.insert(mutants::MutantSlot(slot));
                }
            }
            for (kind, route, flight) in flight_routes(&terrain) {
                spawn_creature(wildlife, &models, &terrain, kind, route, Some(flight));
            }
            let (routes, pack) = mutants::spawn_routes(&terrain);
            let pack = pack.map(|route| {
                (
                    route.center,
                    wildlife.spawn(mutants::PackPatrol::new(route)).id(),
                )
            });
            for (slot, (kind, route)) in (0_u16..).zip(routes) {
                let mut creature = spawn_creature(wildlife, &models, &terrain, kind, route, None);
                creature.insert((mutants::Mutant::new(kind, route), mutants::MutantSlot(slot)));
                if let Some((center, pack)) = pack
                    && kind == Kind::Mutt
                    && route.center == center
                {
                    creature.insert(mutants::PackMember(pack));
                }
            }
            wildlife.spawn((
                machines::MachineYard,
                Transform::IDENTITY,
                Visibility::default(),
            ));
        });
    commands.insert_resource(models);
    commands.insert_resource(Waves::default());
}

fn zone_walker(kind: Kind, route: Route) -> bool {
    kind.is_ground_walker()
        && route.center.abs().max_element() < HALF_SIZE
        && super::cordon::in_zone(route.center)
}

fn ground_routes(terrain: &Terrain) -> Vec<(Kind, Route)> {
    let base = Vec2::from(BASE);
    let mut routes = [
        (Kind::Frostwolf, base + Vec2::new(-32.0, 29.0)),
        (Kind::Hexadeer, base + Vec2::new(-29.0, 35.0)),
        (Kind::Frostwolf, Vec2::new(-237.0, -89.0)),
        (Kind::Frostwolf, Vec2::new(270.0, 165.0)),
        (Kind::Hexadeer, Vec2::new(254.0, 160.0)),
        (Kind::Hexadeer, Vec2::new(-386.0, 453.0)),
        (Kind::Chameleon, Vec2::new(-54.0, 115.0)),
        (Kind::Chameleon, Vec2::new(175.0, 401.0)),
        (Kind::Heron, Vec2::new(-73.0, 63.0)),
        (Kind::Heron, Vec2::new(15.0, 142.0)),
        (Kind::Owl, Vec2::new(-162.0, 54.0)),
        (Kind::Owl, Vec2::new(179.0, -257.0)),
        (Kind::Hexadeer, Vec2::new(1120.0, -470.0)),
        (Kind::Frostwolf, Vec2::new(-1180.0, -770.0)),
        (Kind::Hexadeer, Vec2::new(-1310.0, 950.0)),
        (Kind::Chameleon, Vec2::new(935.0, 420.0)),
        (Kind::Hexadeer, Vec2::new(710.0, 1440.0)),
        (Kind::Frostwolf, Vec2::new(1370.0, 480.0)),
        (Kind::Hexadeer, Vec2::new(HALF_SIZE + 47.0, 60.0)),
        (Kind::Frostwolf, Vec2::new(-HALF_SIZE - 54.0, -550.0)),
        (Kind::Hexadeer, Vec2::new(440.0, HALF_SIZE + 52.0)),
        (Kind::Heron, Vec2::new(-250.0, -HALF_SIZE - 44.0)),
    ]
    .into_iter()
    .enumerate()
    .filter_map(|(i, (kind, center))| {
        let outside = center.abs().max_element() > HALF_SIZE;
        for offset in std::iter::once(Vec2::ZERO).chain(
            (0..16).map(|j| Vec2::from_angle(j as f32 * TAU / 8.0) * (8.0 + (j / 8) as f32 * 8.0)),
        ) {
            let (radius, speed) = match kind {
                Kind::Frostwolf => (Vec2::new(6.6, 4.1), 0.18),
                Kind::Hexadeer => (Vec2::new(5.2, 4.0), 0.15),
                Kind::Chameleon => (Vec2::new(1.7, 1.4), 0.18),
                Kind::Heron => (Vec2::new(3.0, 2.3), 0.14),
                Kind::Owl => (Vec2::new(0.8, 0.58), 0.30),
                _ => (Vec2::splat(0.16), 0.17),
            };
            let route = Route {
                center: center + offset,
                radius,
                phase: i as f32 * 1.63,
                speed,
            };
            if route.circuit().all(|at| {
                let distance = at.abs().max_element();
                let within_range = if outside {
                    (HALF_SIZE + 12.0..HALF_SIZE + 95.0).contains(&distance)
                } else {
                    distance < HALF_SIZE - 4.0
                };
                within_range && dry_ground(terrain, at) && terrain.road_mask(at.x, at.y) < 0.025
            }) {
                return Some((kind, route));
            }
        }
        None
    })
    .collect::<Vec<_>>();

    const SITE_SPECIES: [Kind; 4] = [Kind::Frostwolf, Kind::Hexadeer, Kind::Chameleon, Kind::Owl];
    for (index, site) in LANDMARKS.iter().enumerate() {
        if site_fauna(index) != SiteFauna::Ground {
            continue;
        }
        let kind = SITE_SPECIES[(index / 3) % SITE_SPECIES.len()];
        if let Some(route) = site_ground_route(terrain, kind, site.center, index, &routes) {
            routes.push((kind, route));
        }
    }
    routes
}

/// A mechastag the Institute keeps in the hangar yard, pacing a loop between the
/// helipad and the row of parked machines: clear of both, of the hangar and of the
/// driveway, and far out of the Perimeter guns' sight. It is no `Machine`: it never marches.
fn yard_mecha() -> (Kind, Route) {
    let route = Route {
        center: Vec2::from(BASE) + Vec2::new(40.0, -12.0),
        radius: Vec2::new(10.0, 5.0),
        phase: 0.0,
        speed: 0.11,
    };
    (Kind::Mechastag, route)
}

/// How far from the camera the herd by the Perimeter shows: its guns pick them out from the wall.
const HERD_VIEW: f32 = 450.0;
/// The herd grazes around points this far into the Zone from the Perimeter, two animals every
/// `HERD_SPACING` meters along the guarded stretch. `site_ground_route` keeps each 55 to 130 m
/// from its point, so every route stays 100 to 400 m from the wall.
const HERD_DEPTH: f32 = 250.0;
const HERD_SPACING: f32 = 150.0;

/// Ground animals in the Zone along the stretch of the Perimeter its guns watch, in their sight.
fn perimeter_herd(terrain: &Terrain) -> Vec<(Kind, Route)> {
    const SPECIES: [Kind; 4] = [
        Kind::Hexadeer,
        Kind::Frostwolf,
        Kind::Hexadeer,
        Kind::Chameleon,
    ];
    let (south, north) = super::turrets::guarded_span();
    let slots = ((north - south) / HERD_SPACING).ceil() as usize;
    let mut herd = Vec::new();
    for i in 0..slots * 2 {
        let z = south + HERD_SPACING * ((i / 2) as f32 + 0.5);
        let anchor = Vec2::new(super::cordon::PERIMETER_X - HERD_DEPTH, z);
        let kind = SPECIES[i % SPECIES.len()];
        if let Some(route) = site_ground_route(terrain, kind, anchor, 0x4E5D + i, &herd) {
            herd.push((kind, route));
        }
    }
    herd
}

fn site_ground_route(
    terrain: &Terrain,
    kind: Kind,
    site: Vec2,
    seed: usize,
    placed: &[(Kind, Route)],
) -> Option<Route> {
    let (radius, speed) = match kind {
        Kind::Frostwolf => (Vec2::new(6.6, 4.1), 0.18),
        Kind::Hexadeer => (Vec2::new(5.2, 4.0), 0.15),
        Kind::Chameleon => (Vec2::new(1.7, 1.4), 0.18),
        Kind::Owl => (Vec2::new(0.8, 0.58), 0.30),
        _ => unreachable!("site ground route species are fixed"),
    };
    (0..72).find_map(|attempt| {
        let roll = |channel| {
            super::terrain::lattice_hash(seed as i32, attempt, 0x51A7_E001 + channel as u32)
        };
        let offset = Vec2::from_angle(roll(0) * TAU) * (55.0 + roll(1) * 75.0);
        let route = Route {
            center: site + offset,
            radius,
            phase: roll(2) * TAU,
            speed,
        };
        (placed
            .iter()
            .all(|(_, other)| route.center.distance(other.center) > 42.0)
            && route.circuit().all(|at| {
                dry_ground(terrain, at)
                    && terrain.road_mask(at.x, at.y) < 0.025
                    && !super::sites::clear_footprint(at, 8.0)
            }))
        .then_some(route)
    })
}

fn flight_routes(terrain: &Terrain) -> Vec<(Kind, Route, Flight)> {
    let base_routes = base_flight_routes(terrain);
    base_routes
        .into_iter()
        .flat_map(|(kind, route, flight)| {
            let base_top = route
                .circuit()
                .map(|at| terrain.mesh_height_at(at))
                .fold(f32::NEG_INFINITY, f32::max);
            let clearance = flight.cruise - base_top;
            (0..SKY_FLOCK_MULTIPLIER).map(move |member| {
                let spread = member as f32;
                let follower = Route {
                    radius: if flight.lands {
                        route.radius
                    } else {
                        route.radius + Vec2::new(1.5 * spread, 1.1 * spread)
                    },
                    phase: route.phase + spread * TAU / SKY_FLOCK_MULTIPLIER as f32,
                    ..route
                };
                let top = follower
                    .circuit()
                    .map(|at| terrain.mesh_height_at(at))
                    .fold(f32::NEG_INFINITY, f32::max);
                (
                    kind,
                    follower,
                    Flight {
                        cruise: top + clearance + 2.3 * spread,
                        ..flight
                    },
                )
            })
        })
        .collect()
}

fn base_flight_routes(terrain: &Terrain) -> Vec<(Kind, Route, Flight)> {
    let base = Vec2::from(BASE);
    let lanes: [(Vec2, Vec2, f32, f32, &[Kind]); 8] = [
        (
            base + Vec2::new(4.0, 48.0),
            Vec2::new(19.0, 11.0),
            12.0,
            0.35,
            &[Kind::Raven],
        ),
        (
            Vec2::new(-31.0, 174.0),
            Vec2::new(56.0, 39.0),
            48.0,
            0.18,
            &[Kind::Hawk, Kind::Raven, Kind::Hawk],
        ),
        (
            Vec2::new(276.0, -90.0),
            Vec2::new(63.0, 48.0),
            52.0,
            0.17,
            &[Kind::Skyglider, Kind::Skyglider, Kind::Hawk],
        ),
        (
            Vec2::new(-305.0, 405.0),
            Vec2::new(45.0, 29.0),
            20.0,
            0.34,
            &[Kind::Sparrow, Kind::Sparrow, Kind::Sparrow],
        ),
        (
            Vec2::new(-250.0, -HALF_SIZE - 135.0),
            Vec2::new(56.0, 26.0),
            27.0,
            0.18,
            &[Kind::Hawk, Kind::Raven],
        ),
        (
            Vec2::new(-HALF_SIZE - 155.0, 333.0),
            Vec2::new(39.0, 68.0),
            38.0,
            0.17,
            &[Kind::Skyglider, Kind::Hawk],
        ),
        (
            Vec2::new(HALF_SIZE + 130.0, 75.0),
            Vec2::new(31.0, 66.0),
            47.0,
            0.19,
            &[Kind::Hawk, Kind::Raven],
        ),
        (
            Vec2::new(465.0, HALF_SIZE + 120.0),
            Vec2::new(60.0, 45.0),
            44.0,
            0.19,
            &[Kind::Skyglider, Kind::Hawk],
        ),
    ];
    let mut routes = Vec::new();
    for (lane, (center, radius, clearance, speed, birds)) in lanes.into_iter().enumerate() {
        for (i, &kind) in birds.iter().enumerate() {
            let mut route = Route {
                center,
                radius: radius + Vec2::splat(3.0 * i as f32),
                phase: -0.9 + 0.12 * i as f32,
                speed,
            };
            let mut lands = false;
            if lane == 0 {
                let perches = [
                    Vec2::new(21.0, 46.0),
                    Vec2::new(-24.0, 49.0),
                    Vec2::new(16.0, 60.0),
                ];
                if let Some(landing) = perches
                    .into_iter()
                    .map(|offset| Route {
                        center: base + offset,
                        radius: Vec2::new(9.0, 7.0),
                        speed: 0.42,
                        ..route
                    })
                    .find(|route| {
                        route.circuit().all(|at| {
                            dry_ground(terrain, at) && terrain.road_mask(at.x, at.y) < 0.025
                        })
                    })
                {
                    route = landing;
                    lands = true;
                }
            }
            let top = route
                .circuit()
                .map(|at| terrain.mesh_height_at(at))
                .fold(f32::NEG_INFINITY, f32::max);
            routes.push((
                kind,
                route,
                Flight {
                    cruise: top + clearance + 2.4 * i as f32,
                    lands,
                },
            ));
        }
    }
    const SITE_BIRDS: [Kind; 3] = [Kind::Hawk, Kind::Raven, Kind::Skyglider];
    for (index, site) in LANDMARKS.iter().enumerate() {
        if site_fauna(index) != SiteFauna::Bird {
            continue;
        }
        let kind = SITE_BIRDS[(index / 3) % SITE_BIRDS.len()];
        let route = Route {
            center: site.center,
            radius: Vec2::new(24.0 + (index % 3) as f32 * 4.0, 31.0),
            phase: index as f32 * 0.91,
            speed: 0.17 + (index % 2) as f32 * 0.02,
        };
        let top = route
            .circuit()
            .map(|at| terrain.mesh_height_at(at))
            .fold(f32::NEG_INFINITY, f32::max);
        routes.push((
            kind,
            route,
            Flight {
                cruise: top + 33.0 + (index % 4) as f32 * 3.0,
                lands: false,
            },
        ));
    }
    routes
}

fn spawn_creature<'a>(
    parent: &'a mut ChildSpawnerCommands,
    models: &WildlifeModels,
    terrain: &Terrain,
    kind: Kind,
    route: Route,
    flight: Option<Flight>,
) -> EntityCommands<'a> {
    let distance = if flight.is_some() {
        470.0
    } else if mutants::is_mutant(kind) {
        mutants::VIEW_DISTANCE
    } else {
        100.0
    };
    spawn_seen(parent, models, terrain, (kind, route, flight), distance)
}

/// A creature on its route, shown within `distance` meters of the camera.
fn spawn_seen<'a>(
    parent: &'a mut ChildSpawnerCommands,
    models: &WildlifeModels,
    terrain: &Terrain,
    (kind, route, flight): (Kind, Route, Option<Flight>),
    distance: f32,
) -> EntityCommands<'a> {
    let motion = Wildlife::new(kind, route, flight);
    let pose = motion.initial_pose(terrain);
    let mut entity = parent.spawn((pose, Visibility::default(), Name::new(kind.model().0)));
    if kind == Kind::Mutt {
        feral_dog::spawn_dog(&mut entity, &models.dog, distance);
    } else {
        let (model, paint) = models.bodies[kind as usize]
            .as_ref()
            .expect("procedural wildlife has a rig");
        let mut articulation = model.spawn(&mut entity, &motion, paint, distance);
        if flight.is_some() && matches!(kind, Kind::Raven | Kind::Sparrow) {
            let feathers = &models.feathers[usize::from(kind == Kind::Sparrow)];
            articulation.spawn_feathers(&mut entity, &models.wings, feathers);
        }
        entity.insert(articulation);
    }
    let size = kind.model().1;
    // The dog's authored scale is not its targeting hull: its head rises
    // above a metre when it strikes, and its body leans out on steep slopes.
    let (radius, height) = if kind == Kind::Mutt {
        (0.90, 1.15)
    } else {
        (size * 0.45, size * 0.6)
    };
    entity.insert((
        motion,
        Describe {
            place: Place::Creature(kind),
            radius,
            height,
        },
    ));
    entity
}

#[cfg(test)]
pub(in crate::world) mod tests {
    use super::*;

    #[test]
    fn mutt_patrols_use_the_original_skinned_dog_and_its_in_place_walk() {
        use bevy::gltf::gltf::{Gltf, Semantic, animation::util::ReadOutputs};

        assert_eq!(
            Kind::ALL.iter().filter(|&&kind| kind == Kind::Mutt).count(),
            1
        );
        let terrain = Terrain::new();
        let routes: Vec<_> = mutants::routes(&terrain)
            .into_iter()
            .filter(|(kind, _)| *kind == Kind::Mutt)
            .collect();
        assert_eq!(
            routes.len(),
            12,
            "the existing Mutt routes must not be duplicated"
        );
        let near_gate = routes
            .iter()
            .min_by(|a, b| {
                a.1.center
                    .distance_squared(super::super::cordon::PERIMETER_GATE)
                    .total_cmp(
                        &b.1.center
                            .distance_squared(super::super::cordon::PERIMETER_GATE),
                    )
            })
            .unwrap()
            .1;
        println!(
            "{} generated Mutt routes; nearest gate center {:?}, first position {:?}",
            routes.len(),
            near_gate.center,
            near_gate.sample(0.0).0
        );
        for (_, route) in &routes {
            println!(
                "generated Mutt route {:?}, first position {:?}",
                route.center,
                route.sample(0.0).0
            );
        }
        let pair = routes
            .iter()
            .enumerate()
            .flat_map(|(i, (_, a))| {
                routes[i + 1..]
                    .iter()
                    .map(move |(_, b)| (a.center.distance(b.center), a.center, b.center))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .unwrap();
        println!("closest generated Mutt routes: {pair:?}");

        let (path, scale, yaw) = Kind::Mutt.model();
        assert_eq!(path, "models/mutants/medium/feral_dog.glb");
        assert_eq!(scale, 1.0);
        assert!((Quat::from_rotation_y(yaw) * Vec3::X).distance(Vec3::Z) < 0.0001);
        let bytes = std::fs::read(std::path::Path::new("assets").join(path)).unwrap();
        let gltf = Gltf::from_slice_without_validation(&bytes).expect("a dog GLB");
        let primitive = gltf.meshes().next().unwrap().primitives().next().unwrap();
        assert!(primitive.get(&Semantic::Joints(0)).is_some());
        assert!(primitive.get(&Semantic::Weights(0)).is_some());
        assert!(primitive.bounding_box().min[1].abs() < 0.001);
        let skin = gltf.skins().next().expect("the dog's own skeleton");
        let names: Vec<_> = skin.joints().filter_map(|joint| joint.name()).collect();
        assert_eq!(names.len(), 21);
        for foot in [
            "tripo::0_Left_Limb_2",
            "tripo::0_Right_Limb_2",
            "tripo::1_Left_Limb_3",
            "tripo::1_Right_Limb_3",
        ] {
            assert!(names.contains(&foot), "missing {foot}");
        }
        assert_eq!(gltf.animations().len(), 1);
        let clip = gltf.animations().next().unwrap();
        assert_eq!(clip.name(), Some("preset:quadruped:walk"));
        let mut duration = 0.0_f32;
        let mut root_motion = None;
        for channel in clip.channels() {
            let reader = channel.reader(|_| gltf.blob.as_deref());
            duration = duration.max(reader.read_inputs().unwrap().last().unwrap());
            if channel.target().node().name() == Some("tripo::Root")
                && let Some(ReadOutputs::Translations(translations)) = reader.read_outputs()
            {
                root_motion = Some(translations.collect::<Vec<_>>());
            }
        }
        assert!((duration - 2.6).abs() < 0.0001, "{duration}");
        let root_motion = root_motion.expect("root translations");
        let first = Vec3::from_array(root_motion[0]);
        assert!(
            root_motion.iter().all(|&point| {
                let delta = Vec3::from_array(point) - first;
                delta.x.abs() < 0.001 && delta.z.abs() < 0.02
            }),
            "the clip must stay in place"
        );
    }

    #[test]
    fn mutt_step_cadence_uses_the_measured_stride_at_walk_and_sprint() {
        let terrain = Terrain::new();
        let route = Route {
            center: Vec2::new(-400.0, 300.0),
            radius: Vec2::ZERO,
            phase: 0.0,
            speed: 0.0,
        };
        // The source has three 0.8667 s gait cycles in 2.6 s. The four
        // planted-paw tracks average about 0.72 m/s at native clip speed.
        for distance in [0.125_f32, 0.53] {
            let mut dog = Wildlife::new(Kind::Mutt, route, None);
            let mut pose = dog.initial_pose(&terrain).with_scale(Vec3::ONE);
            let destination = pose.translation.xz() + Vec2::X * distance;
            dog.apply_travel(&mut pose, &terrain, destination, Vec2::X, 0.1);
            assert!(
                (dog.gait - distance / 0.624).abs() < 0.002,
                "distance {distance}: gait {}",
                dog.gait
            );
        }
    }

    pub(in crate::world) fn spawn_test_mutt() -> (World, Entity) {
        use bevy::ecs::system::RunSystemOnce;

        let mut meshes = Assets::<Mesh>::default();
        let mut binds = Assets::<SkinnedMeshInverseBindposes>::default();
        let models = WildlifeModels {
            bodies: Kind::ALL.map(|kind| {
                (kind != Kind::Mutt).then(|| {
                    (
                        Rig::build(kind, Mesh::from(Cuboid::default()), &mut meshes, &mut binds),
                        Handle::default(),
                    )
                })
            }),
            dog: feral_dog::DogLook {
                scene: Handle::default(),
                graph: Handle::default(),
                walk: AnimationNodeIndex::new(1),
            },
            wings: default(),
            feathers: default(),
        };
        let mut world = World::new();
        world.insert_resource(models);
        world.insert_resource(Terrain::new());
        let dog = world
            .run_system_once(
                |mut commands: Commands, models: Res<WildlifeModels>, terrain: Res<Terrain>| {
                    let route = Route {
                        center: Vec2::new(-400.0, 300.0),
                        radius: Vec2::ZERO,
                        phase: 0.0,
                        speed: 0.0,
                    };
                    let mut dog = Entity::PLACEHOLDER;
                    commands.spawn_empty().with_children(|creatures| {
                        dog = spawn_seen(
                            creatures,
                            &models,
                            &terrain,
                            (Kind::Mutt, route, None),
                            mutants::VIEW_DISTANCE,
                        )
                        .id();
                    });
                    dog
                },
            )
            .unwrap();
        (world, dog)
    }

    #[test]
    fn mutt_uses_its_scene_without_rebinding_the_original_skin() {
        use bevy::world_serialization::WorldAssetRoot;

        let (world, dog) = spawn_test_mutt();
        assert!(
            world.get::<rig::Articulation>(dog).is_none(),
            "the procedural binder must not overwrite the dog's skin"
        );
        assert!(
            world
                .get::<Children>(dog)
                .unwrap()
                .iter()
                .any(|child| world.get::<WorldAssetRoot>(child).is_some()),
            "the dog must spawn its own glTF scene"
        );
    }

    #[test]
    fn real_zone_walking_creatures_have_a_stable_two_thirds_sensing_split() {
        let terrain = Terrain::new();
        let seeds = || {
            let (routes, anchor) = mutants::spawn_routes(&terrain);
            let creatures = routes
                .into_iter()
                .chain(
                    ground_routes(&terrain)
                        .into_iter()
                        .chain(perimeter_herd(&terrain))
                        .filter(|&(kind, route)| zone_walker(kind, route)),
                )
                .map(|(kind, route)| {
                    (
                        kind,
                        route.center,
                        route.phase,
                        Wildlife::new(kind, route, None).senses_anomalies,
                        route.radius,
                        route.speed,
                    )
                })
                .collect::<Vec<_>>();
            (creatures, anchor)
        };
        let (creatures, anchor) = seeds();
        assert_eq!(creatures, seeds().0);
        let sensing = creatures.iter().filter(|creature| creature.3).count();
        println!("Zone creatures: {sensing}/{} sense", creatures.len());
        let fraction = sensing as f32 / creatures.len() as f32;
        assert!((0.55..=0.78).contains(&fraction), "{fraction}");

        // The production Mutt pack near (0, -240), not a fabricated seed.
        let anchor = anchor.expect("production Mutt pack anchor");
        assert!(anchor.center.distance(Vec2::new(5.83, -243.45)) < 1.0);
        let mut pack: Vec<_> = creatures
            .iter()
            .filter(|creature| creature.0 == Kind::Mutt && creature.1 == anchor.center)
            .map(|creature| (creature.2, creature.3))
            .collect();
        pack.sort_by(|a, b| a.0.total_cmp(&b.0));
        assert_eq!(pack.len(), 3);
        for ((phase, sensing), (expected_phase, expected_sensing)) in
            pack.into_iter()
                .zip([(1.09, false), (3.19, true), (5.28, true)])
        {
            assert!((phase - expected_phase).abs() < 0.05, "{phase}");
            assert_eq!(sensing, expected_sensing, "pack Mutt phase {phase}");
        }
        let anomalies = crate::zone::placements(&terrain);
        for (kind, center, phase, senses, radius, speed) in creatures {
            let route = Route {
                center,
                phase,
                radius,
                speed,
            };
            let mut closest = None;
            for at in route.circuit() {
                for (index, anomaly) in anomalies.iter().enumerate() {
                    if crate::zone::senses::mutt_sense(
                        anomaly.kind,
                        crate::zone::senses::Stir::Armed,
                    )
                    .is_none()
                    {
                        continue;
                    }
                    let edge = anomaly.footprint().edge(at - anomaly.at.xz());
                    if closest.is_none_or(|(best, _, _)| edge < best) {
                        closest = Some((edge, index, at));
                    }
                }
            }
            if let Some((edge, index, at)) = closest {
                let anomaly = &anomalies[index];
                println!(
                    "  {kind:?} home {center:?} phase {phase:.4}: senses={senses}; nearest sensed-kind #{index} {:?} at {:?}; route point {at:?}, {edge:.1} m from edge",
                    anomaly.kind,
                    anomaly.at.xz()
                );
            }
        }
    }

    #[test]
    fn wildlife_includes_hangar_patrols_and_distant_flocks() {
        let terrain = Terrain::new();
        let base = Vec2::from(BASE);
        let ground = ground_routes(&terrain);
        for kind in [Kind::Frostwolf, Kind::Hexadeer] {
            assert!(
                ground.iter().any(|(s, route)| {
                    *s == kind && route.circuit().all(|at| at.distance(base) < 60.0)
                }),
                "no {kind:?} patrol near the hangar"
            );
        }

        for kind in [Kind::Chameleon, Kind::Heron, Kind::Owl] {
            assert!(
                ground.iter().any(|(s, _)| *s == kind),
                "no {kind:?} in the Zone"
            );
        }
        assert!(ground.len() <= 34, "avoid crowding the Zone");

        let base_flights = base_flight_routes(&terrain);
        let flights = flight_routes(&terrain);
        assert_eq!(flights.len(), base_flights.len() * SKY_FLOCK_MULTIPLIER);
        assert!(flights.iter().any(|(kind, route, _)| {
            *kind == Kind::Raven && route.circuit().all(|at| at.distance(base) < 75.0)
        }));
        for kind in [Kind::Hawk, Kind::Skyglider, Kind::Sparrow] {
            assert!(flights.iter().any(|(s, route, _)| {
                *s == kind && route.circuit().all(|at| at.distance(base) > 160.0)
            }));
        }
        assert!(flights.iter().any(|(kind, route, flight)| {
            *kind == Kind::Raven
                && flight.lands
                && route.circuit().all(|at| dry_ground(&terrain, at))
        }));
        for (_, route, flight) in flights {
            assert!(
                route
                    .circuit()
                    .all(|at| flight.cruise - terrain.mesh_height_at(at) >= 11.9)
            );
        }
    }

    #[test]
    fn the_yard_mechastag_paces_clear_of_the_pad_vehicles_and_driveway() {
        use crate::world::cordon::inside_yard;
        use crate::world::rescue::{PAD, on_pad};
        let terrain = Terrain::new();
        let (kind, route) = yard_mecha();
        assert_eq!(kind, Kind::Mechastag);
        let others = ground_routes(&terrain);
        let base = Vec2::from(BASE);
        for at in route.circuit() {
            assert!(inside_yard(at - Vec2::splat(4.0)) && inside_yard(at + Vec2::splat(4.0)));
            assert!(!on_pad(at) && (at - PAD).abs().max_element() > 16.0, "{at}");
            // The parked row stands 34 m south of the hangar, the gate in its north wall.
            assert!(at.y > base.y - 26.0 && at.y < base.y, "{at}");
            assert!(dry_ground(&terrain, at) && terrain.road_mask(at.x, at.y) < 0.025);
            assert!(
                others
                    .iter()
                    .all(|(_, other)| other.center.distance(at) > 20.0)
            );
        }
    }

    #[test]
    fn a_herd_grazes_in_sight_of_the_perimeter_guns() {
        let terrain = Terrain::new();
        let herd = perimeter_herd(&terrain);
        let (south, north) = super::super::turrets::guarded_span();
        let slots = ((north - south) / HERD_SPACING).ceil() as usize;
        assert!(
            herd.len() + 2 >= slots * 2 && herd.len() <= slots * 2,
            "{} of {} herd animals placed",
            herd.len(),
            slots * 2
        );
        let wall = super::super::cordon::PERIMETER_X;
        for (kind, route) in &herd {
            assert!(!kind.is_bird() && !mutants::is_mutant(*kind));
            assert!(route.circuit().all(|at| {
                (wall - 400.0..wall - 100.0).contains(&at.x)
                    && (south - 140.0..north + 140.0).contains(&at.y)
                    && dry_ground(&terrain, at)
                    && terrain.road_mask(at.x, at.y) < 0.025
            }));
        }
        // Spread along the whole guarded stretch, not bunched at one end.
        for z in [south + 100.0, (south + north) * 0.5, north - 100.0] {
            assert!(
                herd.iter()
                    .any(|(_, route)| (route.center.y - z).abs() < HERD_SPACING),
                "no herd near z {z}"
            );
        }
    }

    #[test]
    fn every_border_has_ground_wildlife_and_flying_birds_beyond_it() {
        let terrain = Terrain::new();
        let ground = ground_routes(&terrain);
        let flights = flight_routes(&terrain);
        for direction in [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y] {
            let outside = |at: Vec2| at.dot(direction) > HALF_SIZE;
            assert!(
                ground.iter().any(|(_, route)| route.circuit().all(outside)),
                "no border animal at {direction}"
            );
            assert!(
                flights
                    .iter()
                    .any(|(_, route, _)| route.circuit().all(outside)),
                "no border birds at {direction}"
            );
        }
    }

    #[test]
    fn every_site_and_landmark_has_nearby_wildlife() {
        let terrain = Terrain::new();
        let ground = ground_routes(&terrain);
        let mutants = mutants::routes(&terrain);
        let flights = flight_routes(&terrain);
        for (index, site) in LANDMARKS.iter().enumerate() {
            let nearby = match site_fauna(index) {
                SiteFauna::Mutant => mutants
                    .iter()
                    .any(|(_, route)| route.center.distance(site.center) < 140.0),
                SiteFauna::Ground => ground
                    .iter()
                    .any(|(_, route)| route.center.distance(site.center) < 140.0),
                SiteFauna::Bird => flights
                    .iter()
                    .any(|(_, route, _)| route.center.distance(site.center) < 1.0),
            };
            assert!(
                nearby,
                "site {index} at {:?} has no local wildlife",
                site.center
            );
        }
    }
}
