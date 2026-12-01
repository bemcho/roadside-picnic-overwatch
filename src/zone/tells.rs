//! What gives each anomaly away, built in code under its entity: the glossy
//! starfish of a bald, a grinder's black candles, the jelly's heaving skin
//! and its cold blue flames at night, drifting fluff, cobweb threads that show only to
//! someone standing a while in the dim, a ghost's dust devil, a shadow that
//! falls toward the sun, lilac sparks and the bolt, ash-grey ground, and the
//! shimmer's refracting tremor. Found anomalies that kill get a ring of
//! red-and-white stakes.

use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::anomalies::{
    Anomaly, AnomalyKind, Cycle, Found, Link, STRIKE_FLASH, STRIKE_WARNING, Sends, phase,
};
use super::garage;
use crate::player::{Player, Respawn};
use crate::world::{Sun, Terrain, Wind, WorldClock, lattice_hash};

/// Blue flames over the jelly, shown only at night.
#[derive(Component)]
pub(super) struct Flame(f32);

/// The jelly's skin, heaving slowly; its phase.
#[derive(Component)]
pub(super) struct JellySkin(f32);

/// A bubble swelling in the jelly until it bursts; its phase.
#[derive(Component)]
pub(crate) struct Bubble(f32);

impl Bubble {
    #[cfg(test)]
    pub(crate) fn new(phase: f32) -> Self {
        Self(phase)
    }

    /// Whether it burst between elapsed seconds `before` and `now`, as
    /// `heave_jelly` draws it: at nine tenths of its swell.
    pub(crate) fn bursts(&self, before: f32, now: f32) -> bool {
        let age = |t: f32| (t / BUBBLE_SECONDS + self.0 - 0.9).floor();
        age(before) != age(now)
    }
}

/// The jelly heaves once in this many seconds; a bubble swells and bursts in
/// `BUBBLE_SECONDS`.
const BREATH_SECONDS: f32 = 4.5;
const BUBBLE_SECONDS: f32 = 3.7;
/// The skin's rise over the pit's middle.
const JELLY_DOME: f32 = 0.09;

/// A tuft of burning fluff: its drift phase and height, and its patch's
/// radius.
#[derive(Component)]
pub(super) struct Tuft(Vec3, f32);

#[derive(Component)]
pub(super) struct Thread;

/// A thread a body has walked through: torn, and gone until the stalker
/// wakes from a death (`mend_cobwebs`).
#[derive(Component)]
pub(crate) struct Torn;

/// A body that tears the cobweb's threads it walks through, unaware.
#[derive(Component)]
pub(crate) struct Brushes;

#[derive(Component)]
pub(super) struct DustDevil;

/// The anomalous shadow, laid toward the sun.
#[derive(Component)]
pub(super) struct SunwardShadow;

#[derive(Component)]
pub(super) struct Spark(Vec3);

#[derive(Component)]
pub(super) struct Bolt;

/// Where a shimmer drifts: back and forth through `home`, `across` times
/// `DRIFT_REACH` either side, until `until` (it stops there).
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Drift {
    home: Vec2,
    across: Vec2,
    /// When it passed `home` heading along `across`, in elapsed seconds.
    since: f32,
    until: f32,
}

impl Drift {
    /// Back and forth along `across`, for good.
    fn swinging(home: Vec2, across: Vec2) -> Self {
        Self {
            home,
            across,
            since: 0.0,
            until: f32::INFINITY,
        }
    }

    /// Still at `home` until sent.
    pub(crate) fn resting(home: Vec2) -> Self {
        Self {
            home,
            across: Vec2::ZERO,
            since: 0.0,
            until: f32::INFINITY,
        }
    }

    /// Once from `from` across `through` to as far beyond, where it stops:
    /// a quarter swing to reach `through`, another to stop.
    pub(crate) fn crossing(from: Vec2, through: Vec2, now: f32) -> Self {
        let quarter = DRIFT_PERIOD / 4.0;
        Self {
            home: through,
            across: (through - from) / DRIFT_REACH,
            since: now + quarter,
            until: now + 2.0 * quarter,
        }
    }

    /// Where it is at elapsed second `t`.
    pub(crate) fn at(&self, t: f32) -> Vec2 {
        let t = t.min(self.until);
        let swing = ((t - self.since) / DRIFT_PERIOD * TAU).sin() * DRIFT_REACH;
        self.home + self.across * swing
    }

    /// Whether it is drifting at elapsed second `t`: swinging, or crossing
    /// once sent, not resting nor stopped beyond the line.
    pub(crate) fn moving(&self, t: f32) -> bool {
        self.across != Vec2::ZERO && t < self.until
    }

    /// When it is first `distance` past `home` on its way, in elapsed seconds.
    pub(crate) fn past(&self, distance: f32) -> f32 {
        let reach = self.across.length() * DRIFT_REACH;
        self.since + (distance / reach).clamp(0.0, 1.0).asin() / TAU * DRIFT_PERIOD
    }
}

const TUFTS: usize = 18;
const SPARKS: usize = 7;
/// How far the shimmer drifts either side of home, and in what time.
const DRIFT_REACH: f32 = 45.0;
const DRIFT_PERIOD: f32 = 150.0;
/// The open-ground shimmer's line: parallel to the marked road beside it.
const SHIMMER_ALONG: Vec2 = Vec2::new(0.939, 0.344);
/// Seconds in a cobweb's dim before its threads show.
const COBWEB_REVEAL: f32 = 1.5;
const COBWEB_SIGHT: f32 = 6.0;

type Looks<'a> = (&'a mut Assets<Mesh>, &'a mut Assets<StandardMaterial>);

fn matte(color: Color, roughness: f32) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        perceptual_roughness: roughness,
        ..default()
    }
}

fn glow(color: Color, emissive: LinearRgba) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        emissive,
        unlit: true,
        alpha_mode: AlphaMode::Add,
        ..default()
    }
}

/// A flat many-armed star `radius` across, lying on the ground: a bald's patch.
fn star_patch(radius: f32, arms: usize) -> Mesh {
    let mut positions = vec![[0.0, 0.0, 0.0]];
    let points = arms * 2;
    for i in 0..=points {
        let angle = i as f32 / points as f32 * TAU;
        let reach = if i % 2 == 0 { radius } else { radius * 0.45 };
        positions.push([angle.cos() * reach, 0.0, angle.sin() * reach]);
    }
    let indices = (1..=points as u32)
        .flat_map(|i| [0, i + 1, i])
        .collect::<Vec<_>>();
    let count = positions.len();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0, 1.0, 0.0]; count])
    .with_inserted_indices(Indices::U32(indices))
}

/// The jelly's skin, `radius` across: a low dome, lumpy so that it does not
/// mirror the sky, meeting the ground at its edge. `seed` varies the lumps.
fn jelly_skin(radius: f32, seed: f32) -> Mesh {
    const RINGS: u32 = 10;
    const SEGMENTS: u32 = 36;
    let height = |r: f32, angle: f32| {
        let lumps = (angle * 3.0 + seed).sin() * (r * 8.0 + seed * 0.7).sin()
            + 0.5 * (angle * 7.0 - seed).cos() * (r * 13.0).sin();
        JELLY_DOME * (1.0 - r * r) + 0.02 * lumps * r * (1.0 - r)
    };
    let mut positions = vec![[0.0, height(0.0, 0.0), 0.0]];
    for ring in 1..=RINGS {
        let r = ring as f32 / RINGS as f32;
        for segment in 0..SEGMENTS {
            let angle = segment as f32 * TAU / SEGMENTS as f32;
            let (sin, cos) = angle.sin_cos();
            positions.push([cos * r * radius, height(r, angle), sin * r * radius]);
        }
    }
    let at = |ring: u32, segment: u32| 1 + (ring - 1) * SEGMENTS + segment % SEGMENTS;
    let mut indices: Vec<u32> = (0..SEGMENTS)
        .flat_map(|j| [0, at(1, j + 1), at(1, j)])
        .collect();
    for ring in 1..RINGS {
        for j in 0..SEGMENTS {
            let (a, b) = (ring, ring + 1);
            indices.extend([at(a, j), at(b, j + 1), at(b, j)]);
            indices.extend([at(a, j), at(a, j + 1), at(b, j + 1)]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_indices(Indices::U32(indices))
    .with_computed_smooth_normals()
}

fn flat(radius: f32) -> Mesh {
    Circle::new(radius)
        .mesh()
        .build()
        .rotated_by(Quat::from_rotation_x(-FRAC_PI_2))
}

/// Dresses each new anomaly in its tell.
/// A new anomaly: where it stands, whether a shimmer waits to be sent, and
/// a bolt's linked partner.
type Undressed = (
    Entity,
    &'static Anomaly,
    &'static Transform,
    Has<Sends>,
    Option<&'static Link>,
);

pub(super) fn dress_anomalies(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut bolt_look: Local<Option<BoltLook>>,
    anomalies: Query<Undressed, Added<Anomaly>>,
) {
    for (entity, anomaly, pose, sent_later, link) in &anomalies {
        let looks = (meshes.as_mut(), materials.as_mut());
        let seed = anomaly.index as i32;
        let mut parent = commands.entity(entity);
        match anomaly.kind {
            AnomalyKind::MosquitoBald => bald(&mut parent, looks, anomaly.radius),
            AnomalyKind::MeatGrinder => grinder(&mut parent, looks, seed),
            AnomalyKind::WitchsJelly => jelly(&mut parent, looks, seed, anomaly.radius),
            AnomalyKind::BurningFluff => fluff(&mut parent, looks, seed, anomaly.radius),
            AnomalyKind::SilverCobweb => cobweb(&mut parent, looks, pose.translation),
            AnomalyKind::MerryGhost => ghost(&mut parent, looks),
            AnomalyKind::Shadow => shadow(&mut parent, looks),
            AnomalyKind::Lightning => {
                let across = link.map(|link| link.0 - pose.translation.xz());
                let look = bolt_look.get_or_insert_with(|| BoltLook::new(looks));
                lightning(&mut parent, look, seed, across);
            }
            AnomalyKind::HeatPatch => heat(&mut parent, looks, anomaly.radius),
            AnomalyKind::CrawlingShimmer => {
                shimmer(&mut parent, looks);
                // Along the marked road, well off it, until Chapter 1
                // sends it across; one Chapter 4's walk sends waits still.
                let home = pose.translation.xz();
                parent.insert(if sent_later {
                    Drift::resting(home)
                } else {
                    Drift::swinging(home, SHIMMER_ALONG)
                });
            }
        }
    }
}

fn bald(parent: &mut EntityCommands, (meshes, materials): Looks, radius: f32) {
    // Mirror-smooth packed clay: dark, glossy, catching the sky.
    let gloss = materials.add(StandardMaterial {
        base_color: Color::srgb(0.17, 0.15, 0.13),
        perceptual_roughness: 0.06,
        reflectance: 0.7,
        ..default()
    });
    parent.with_child((
        Mesh3d(meshes.add(star_patch(radius, 7))),
        MeshMaterial3d(gloss),
        Transform::from_xyz(0.0, 0.04, 0.0),
        NotShadowCaster,
    ));
}

fn grinder(parent: &mut EntityCommands, (meshes, materials): Looks, seed: i32) {
    let tar = materials.add(StandardMaterial {
        base_color: Color::srgb(0.02, 0.02, 0.02),
        perceptual_roughness: 0.15,
        ..default()
    });
    let candle = meshes.add(Cylinder::new(0.07, 0.9));
    let blob = meshes.add(Sphere::new(0.3));
    for i in 0..6 {
        let angle = i as f32 * 1.9 + seed as f32;
        let reach = 0.6 + lattice_hash(i, seed, 41) * 1.6;
        let at = Vec3::new(angle.cos() * reach, 0.0, angle.sin() * reach);
        let lean = Quat::from_rotation_z(0.3 * lattice_hash(i, seed, 42) - 0.15)
            * Quat::from_rotation_y(angle);
        parent.with_child((
            Mesh3d(candle.clone()),
            MeshMaterial3d(tar.clone()),
            Transform::from_translation(at + Vec3::Y * 0.4)
                .with_rotation(lean)
                .with_scale(Vec3::new(1.0, 0.6 + lattice_hash(i, seed, 43), 0.7)),
        ));
        parent.with_child((
            Mesh3d(blob.clone()),
            MeshMaterial3d(tar.clone()),
            Transform::from_translation(at.rotate_y(0.8) * 0.8)
                .with_scale(Vec3::new(1.3, 0.12, 0.9)),
        ));
    }
}

/// By day a dark, lumpy colloid that heaves and bubbles; by night, cold blue
/// tongues over it.
fn jelly(parent: &mut EntityCommands, (meshes, materials): Looks, seed: i32, radius: f32) {
    let seed = seed as f32 * 1.3;
    // Oily, blue-green-black and wet: the lumps break up the sky in it, so
    // it shows as a heaving skin rather than a mirror.
    let colloid = materials.add(StandardMaterial {
        base_color: Color::srgb(0.05, 0.075, 0.08),
        perceptual_roughness: 0.16,
        reflectance: 0.35,
        clearcoat: 0.5,
        clearcoat_perceptual_roughness: 0.25,
        ..default()
    });
    parent.with_child((
        JellySkin(seed),
        Mesh3d(meshes.add(jelly_skin(radius, seed))),
        MeshMaterial3d(colloid.clone()),
        Transform::from_xyz(0.0, 0.03, 0.0),
        NotShadowCaster,
    ));
    let bubble = meshes.add(Sphere::new(0.12).mesh().uv(12, 8));
    for i in 0..3 {
        let angle = seed + i as f32 * 2.3;
        let reach = radius * (0.3 + 0.2 * i as f32);
        parent.with_child((
            Bubble(i as f32 * 0.37 + seed * 0.1),
            Mesh3d(bubble.clone()),
            MeshMaterial3d(colloid.clone()),
            Transform::from_xyz(angle.cos() * reach, 0.03, angle.sin() * reach),
            NotShadowCaster,
        ));
    }
    // Spirit-blue tongues that light nothing: emissive only, no light.
    let flame = materials.add(glow(
        Color::srgb(0.3, 0.5, 1.0),
        LinearRgba::rgb(0.6, 1.4, 6.0),
    ));
    let tongue = meshes.add(Cone::new(0.12, 0.55));
    for i in 0..5 {
        let angle = i as f32 * TAU / 5.0;
        parent.with_child((
            Flame(i as f32 * 1.7),
            Mesh3d(tongue.clone()),
            MeshMaterial3d(flame.clone()),
            Transform::from_xyz(angle.cos() * 0.8, 0.3, angle.sin() * 0.8),
            Visibility::Hidden,
            NotShadowCaster,
        ));
    }
}

fn fluff(parent: &mut EntityCommands, (meshes, materials): Looks, seed: i32, radius: f32) {
    let white = materials.add(StandardMaterial {
        base_color: Color::srgb(0.95, 0.95, 0.92),
        emissive: LinearRgba::rgb(0.3, 0.3, 0.3),
        perceptual_roughness: 1.0,
        ..default()
    });
    let tuft = meshes.add(Sphere::new(0.06));
    for i in 0..TUFTS as i32 {
        let start = Vec3::new(
            lattice_hash(i, seed, 51),
            lattice_hash(i, seed, 52),
            lattice_hash(i, seed, 53),
        );
        parent.with_child((
            Tuft(start, radius),
            Mesh3d(tuft.clone()),
            MeshMaterial3d(white.clone()),
            Transform::default(),
            NotShadowCaster,
        ));
    }
}

fn cobweb(parent: &mut EntityCommands, (meshes, materials): Looks, at: Vec3) {
    let silver = materials.add(StandardMaterial {
        base_color: Color::srgb(0.85, 0.87, 0.9),
        emissive: LinearRgba::rgb(0.25, 0.26, 0.3),
        metallic: 1.0,
        perceptual_roughness: 0.2,
        ..default()
    });
    let strand = meshes.add(Cylinder::new(0.006, 1.0));
    for (low, high) in garage::cobweb_threads() {
        let (low, high) = (low - at, high - at);
        let middle = (low + high) / 2.0;
        let along = (high - low).normalize_or(Vec3::Y);
        parent.with_child((
            Thread,
            Mesh3d(strand.clone()),
            MeshMaterial3d(silver.clone()),
            Transform::from_translation(middle)
                .with_rotation(Quat::from_rotation_arc(Vec3::Y, along))
                .with_scale(Vec3::new(1.0, low.distance(high), 1.0)),
            Visibility::Hidden,
            NotShadowCaster,
        ));
    }
}

fn ghost(parent: &mut EntityCommands, (meshes, materials): Looks) {
    let wood = materials.add(matte(Color::srgb(0.36, 0.3, 0.22), 0.9));
    let plank = meshes.add(Cuboid::new(2.2, 0.05, 0.22));
    for i in 0..6 {
        parent.with_child((
            Mesh3d(plank.clone()),
            MeshMaterial3d(wood.clone()),
            Transform::from_xyz(0.1 * i as f32, 0.04 + 0.05 * i as f32, 0.0)
                .with_rotation(Quat::from_rotation_y(i as f32 * 0.7)),
        ));
    }
    let dust = materials.add(StandardMaterial {
        base_color: Color::srgba(0.55, 0.48, 0.38, 0.28),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 1.0,
        double_sided: true,
        cull_mode: None,
        ..default()
    });
    parent.with_child((
        DustDevil,
        Mesh3d(meshes.add(ConicalFrustum {
            radius_top: 1.6,
            radius_bottom: 0.25,
            height: 4.0,
        })),
        MeshMaterial3d(dust),
        Transform::from_xyz(0.0, 2.1, 0.0),
        NotShadowCaster,
    ));
}

fn shadow(parent: &mut EntityCommands, (meshes, materials): Looks) {
    let rubber = materials.add(matte(Color::srgb(0.03, 0.03, 0.03), 0.8));
    parent.with_child((
        Mesh3d(meshes.add(Torus::new(0.22, 0.45))),
        MeshMaterial3d(rubber),
        // On its tread, upright; it casts no ordinary shadow.
        Transform::from_xyz(0.0, 0.45, 0.0).with_rotation(Quat::from_rotation_x(FRAC_PI_2)),
        NotShadowCaster,
    ));
    let dark = materials.add(StandardMaterial {
        base_color: Color::srgba(0.0, 0.0, 0.0, 0.55),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });
    parent.with_child((
        SunwardShadow,
        Mesh3d(meshes.add(flat(0.5))),
        MeshMaterial3d(dark),
        Transform::from_xyz(0.0, 0.02, 0.0).with_scale(Vec3::new(0.9, 1.0, 2.6)),
        NotShadowCaster,
    ));
}

/// Every lightning's meshes and materials, made once: the sparks, the bolt
/// into the ground and a linked pair's arc, a metre long and scaled to the
/// gap, so both poles of every pair share it.
pub(super) struct BoltLook {
    spark: Handle<Mesh>,
    lilac: Handle<StandardMaterial>,
    strike: Handle<Mesh>,
    arc: Handle<Mesh>,
    bolt: Handle<StandardMaterial>,
}

impl BoltLook {
    fn new((meshes, materials): Looks) -> Self {
        Self {
            spark: meshes.add(Sphere::new(0.05)),
            lilac: materials.add(glow(
                Color::srgb(0.8, 0.6, 1.0),
                LinearRgba::rgb(4.0, 2.4, 8.0),
            )),
            strike: meshes.add(Cuboid::new(0.12, 30.0, 0.12)),
            arc: meshes.add(Cuboid::new(0.1, 0.1, 1.0)),
            bolt: materials.add(glow(
                Color::srgb(0.75, 1.0, 0.8),
                LinearRgba::rgb(30.0, 60.0, 40.0),
            )),
        }
    }
}

/// Sparks, a bolt into the ground and, for a linked pair, one arcing
/// `across` to the partner a body's height up.
fn lightning(parent: &mut EntityCommands, look: &BoltLook, seed: i32, across: Option<Vec2>) {
    for i in 0..SPARKS as i32 {
        let at = Vec3::new(
            lattice_hash(i, seed, 61) - 0.5,
            lattice_hash(i, seed, 62),
            lattice_hash(i, seed, 63) - 0.5,
        ) * Vec3::new(5.0, 2.0, 5.0);
        parent.with_child((
            Spark(at),
            Mesh3d(look.spark.clone()),
            MeshMaterial3d(look.lilac.clone()),
            Transform::from_translation(at),
            Visibility::Hidden,
            NotShadowCaster,
        ));
    }
    if let Some(across) = across {
        parent.with_child((
            Bolt,
            Mesh3d(look.arc.clone()),
            MeshMaterial3d(look.bolt.clone()),
            Transform::from_translation((across * 0.5).extend(1.2).xzy())
                .with_rotation(Quat::from_rotation_y(across.x.atan2(across.y)))
                .with_scale(Vec3::new(1.0, 1.0, across.length())),
            Visibility::Hidden,
            NotShadowCaster,
        ));
    }
    parent.with_child((
        Bolt,
        Mesh3d(look.strike.clone()),
        MeshMaterial3d(look.bolt.clone()),
        Transform::from_xyz(0.0, 15.0, 0.0),
        Visibility::Hidden,
        NotShadowCaster,
    ));
}

fn heat(parent: &mut EntityCommands, (meshes, materials): Looks, radius: f32) {
    let ash = materials.add(matte(Color::srgb(0.46, 0.45, 0.43), 1.0));
    parent.with_child((
        Mesh3d(meshes.add(flat(radius))),
        MeshMaterial3d(ash),
        Transform::from_xyz(0.0, 0.05, 0.0),
        NotShadowCaster,
    ));
}

fn shimmer(parent: &mut EntityCommands, (meshes, materials): Looks) {
    // A refracting lump of air: the view behind it bends.
    let air = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        specular_transmission: 1.0,
        thickness: 1.5,
        ior: 1.06,
        perceptual_roughness: 0.12,
        reflectance: 0.05,
        ..default()
    });
    parent.with_child((
        DustDevil,
        Mesh3d(meshes.add(Sphere::new(2.4).mesh().uv(32, 18))),
        MeshMaterial3d(air),
        Transform::from_xyz(0.0, 2.0, 0.0),
        NotShadowCaster,
    ));
}

/// One of the stakes ringing a found anomaly.
#[derive(Component)]
pub(super) struct Stake;

/// Pulls the stakes of an anomaly that is no longer found: a loaded save
/// had not found it.
pub(super) fn pull_stakes(
    mut commands: Commands,
    mut unfound: RemovedComponents<Found>,
    stakes: Query<(Entity, &ChildOf), With<Stake>>,
) {
    let unfound: Vec<Entity> = unfound.read().collect();
    if unfound.is_empty() {
        return;
    }
    for (stake, parent) in &stakes {
        if unfound.contains(&parent.parent()) {
            commands.entity(stake).despawn();
        }
    }
}

/// Rings a found anomaly that kills where it lies with red-and-white stakes.
pub(super) fn stake_found(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    found: Query<(Entity, &Anomaly), Added<Found>>,
) {
    for (entity, anomaly) in &found {
        if !anomaly.kind.kept_out() || anomaly.kind.obvious() {
            continue;
        }
        let paint = [
            materials.add(matte(Color::srgb(0.8, 0.08, 0.05), 0.6)),
            materials.add(matte(Color::srgb(0.9, 0.9, 0.88), 0.6)),
        ];
        let stake = meshes.add(Cylinder::new(0.03, 1.1));
        let radius = anomaly.radius + 0.4;
        let count = (radius * 2.0).ceil().max(8.0) as usize;
        for i in 0..count {
            let angle = i as f32 / count as f32 * TAU;
            commands.entity(entity).with_child((
                Stake,
                Mesh3d(stake.clone()),
                MeshMaterial3d(paint[i % 2].clone()),
                Transform::from_xyz(angle.cos() * radius, 0.5, angle.sin() * radius),
            ));
        }
    }
}

/// Lights the jelly's flames after dark, flickering.
pub(super) fn flicker_flames(
    time: Res<Time>,
    clock: Res<WorldClock>,
    mut flames: Query<(&Flame, &mut Visibility, &mut Transform)>,
) {
    let hour = clock.hour();
    let night = !(5.5..20.5).contains(&hour);
    let t = time.elapsed_secs();
    for (flame, mut shown, mut pose) in &mut flames {
        shown.set_if_neq(if night {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
        let lick = 0.7 + 0.3 * (t * 7.0 + flame.0).sin() * (t * 3.1 + flame.0).cos();
        pose.scale = Vec3::new(1.0, lick, 1.0);
    }
}

/// Heaves the jelly's skin and swells its bubbles until they burst.
pub(super) fn heave_jelly(
    time: Res<Time>,
    mut skins: Query<(&JellySkin, &mut Transform), Without<Bubble>>,
    mut bubbles: Query<(&Bubble, &mut Transform), Without<JellySkin>>,
) {
    let t = time.elapsed_secs();
    for (skin, mut pose) in &mut skins {
        let breath = (t * TAU / BREATH_SECONDS + skin.0).sin();
        pose.scale = Vec3::new(1.0 + 0.01 * breath, 1.0 + 0.4 * breath, 1.0 + 0.01 * breath);
    }
    for (bubble, mut pose) in &mut bubbles {
        let age = (t / BUBBLE_SECONDS + bubble.0).fract();
        // Swells slowly out of the skin, then bursts.
        let swell = if age < 0.9 { age / 0.9 } else { 0.0 };
        pose.scale = Vec3::new(swell, swell * 0.7, swell);
        pose.translation.y = 0.03 + JELLY_DOME * 0.6 * swell;
    }
}

/// Drifts the fluff downwind, round and round its patch.
pub(super) fn drift_fluff(
    time: Res<Time>,
    wind: Res<Wind>,
    mut tufts: Query<(&Tuft, &mut Transform)>,
) {
    let t = time.elapsed_secs();
    let blown = wind.velocity * t;
    for (tuft, mut pose) in &mut tufts {
        let radius = tuft.1;
        // Each tuft crosses the patch downwind and comes round again.
        let start = (tuft.0.xz() - 0.5) * 2.0 * radius;
        let across =
            (start + blown * (0.5 + tuft.0.y)).rem_euclid(Vec2::splat(2.0 * radius)) - radius;
        let height = 0.4 + tuft.0.y * 2.2 + 0.3 * (t * 0.7 + tuft.0.x * TAU).sin();
        pose.translation = Vec3::new(across.x, height, across.y);
    }
}

/// Shows a cobweb's threads to a stalker who has stood near it a moment.
pub(super) fn reveal_cobwebs(
    time: Res<Time>,
    stalkers: Query<&Transform, With<Player>>,
    anomalies: Query<(&Anomaly, &GlobalTransform, &Children)>,
    mut threads: Query<&mut Visibility, (With<Thread>, Without<Torn>)>,
    mut near: Local<f32>,
) {
    let Ok(stalker) = stalkers.single() else {
        return;
    };
    for (anomaly, at, children) in &anomalies {
        if anomaly.kind != AnomalyKind::SilverCobweb {
            continue;
        }
        let close = stalker.translation.distance(at.translation()) < COBWEB_SIGHT;
        *near = if close {
            *near + time.delta_secs()
        } else {
            0.0
        };
        let shown = if *near >= COBWEB_REVEAL {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        for child in children {
            if let Ok(mut thread) = threads.get_mut(*child) {
                thread.set_if_neq(shown);
            }
        }
    }
}

/// How near a thread passes a body to be torn (a shoulder's width), and how
/// tall the body is.
const BRUSH_REACH: f32 = 0.45;
const BRUSH_HEIGHT: f32 = 1.9;

/// Whether a thread from `low` to `high` passes through a body standing at `feet`.
fn brushed(low: Vec3, high: Vec3, feet: Vec3) -> bool {
    (0..=8).any(|step| {
        let point = low.lerp(high, step as f32 / 8.0);
        let rise = point.y - feet.y;
        point.xz().distance(feet.xz()) < BRUSH_REACH && (0.0..BRUSH_HEIGHT).contains(&rise)
    })
}

/// The cobweb's threads not yet torn.
type WholeThreads<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static GlobalTransform, &'static mut Visibility),
    (With<Thread>, Without<Torn>),
>;

/// Tears the threads a body walks through, with a dry crackle
/// (`audio/anomalies.rs`).
pub(super) fn tear_threads(
    mut commands: Commands,
    bodies: Query<&GlobalTransform, With<Brushes>>,
    mut threads: WholeThreads,
) {
    for body in &bodies {
        let feet = body.translation();
        for (thread, pose, mut shown) in &mut threads {
            let (low, high) = (
                pose.transform_point(Vec3::NEG_Y * 0.5),
                pose.transform_point(Vec3::Y * 0.5),
            );
            if brushed(low, high, feet) {
                shown.set_if_neq(Visibility::Hidden);
                commands.entity(thread).insert(Torn);
            }
        }
    }
}

/// A stalker who wakes from a death finds the cobweb whole again.
pub(super) fn mend_cobwebs(
    mut commands: Commands,
    mut respawns: MessageReader<Respawn>,
    torn: Query<Entity, With<Torn>>,
) {
    if respawns.read().count() == 0 {
        return;
    }
    for thread in &torn {
        commands.entity(thread).remove::<Torn>();
    }
}

/// Spins a ghost's dust devil while it plays and hides it when it is spent;
/// the shimmer's tremor wobbles.
pub(super) fn whirl_dust(
    time: Res<Time>,
    anomalies: Query<(&Cycle, &Children)>,
    mut devils: Query<(&mut Transform, &mut Visibility), With<DustDevil>>,
) {
    let t = time.elapsed_secs();
    for (cycle, children) in &anomalies {
        let calm = phase(cycle, t).calm;
        for child in children {
            let Ok((mut pose, mut shown)) = devils.get_mut(*child) else {
                continue;
            };
            pose.rotation = Quat::from_rotation_y(t * 5.0);
            let wobble = 1.0 + 0.06 * (t * 9.0).sin();
            pose.scale = Vec3::new(wobble, 1.0 / wobble, wobble);
            shown.set_if_neq(if calm {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            });
        }
    }
}

/// Lays the anomalous shadows toward the sun, from their tyre.
pub(super) fn turn_shadows(
    suns: Query<&Transform, (With<Sun>, Without<SunwardShadow>)>,
    mut shadows: Query<&mut Transform, With<SunwardShadow>>,
) {
    let Ok(sun) = suns.single() else {
        return;
    };
    let toward = sun.translation.xz().normalize_or(Vec2::Y);
    for mut shadow in &mut shadows {
        shadow.translation = (toward * 1.4).extend(0.02).xzy();
        shadow.rotation = Quat::from_rotation_y(toward.x.atan2(toward.y));
    }
}

/// Sparks crackle before a bolt; the bolt flashes as it strikes.
pub(super) fn crackle_lightning(
    time: Res<Time>,
    anomalies: Query<(&Cycle, &Children)>,
    mut sparks: Query<(&Spark, &mut Transform, &mut Visibility), Without<Bolt>>,
    mut bolts: Query<&mut Visibility, (With<Bolt>, Without<Spark>)>,
) {
    let t = time.elapsed_secs();
    for (cycle, children) in &anomalies {
        let warning = (cycle.next_strike - STRIKE_WARNING..cycle.next_strike).contains(&t);
        let striking = (cycle.next_strike..cycle.next_strike + STRIKE_FLASH).contains(&t);
        for child in children {
            if let Ok((spark, mut pose, mut shown)) = sparks.get_mut(*child) {
                let jitter = Vec3::new((t * 31.0 + spark.0.x).sin(), 0.0, (t * 27.0).cos());
                pose.translation = spark.0 + jitter * 0.3;
                shown.set_if_neq(visible(warning && (t * 20.0 + spark.0.z).sin() > 0.0));
            }
            if let Ok(mut bolt) = bolts.get_mut(*child) {
                bolt.set_if_neq(visible(striking));
            }
        }
    }
}

fn visible(shown: bool) -> Visibility {
    if shown {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    }
}

/// Drifts each shimmer back and forth across its line.
pub(super) fn drift_shimmers(
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut shimmers: Query<(&Drift, &mut Transform)>,
) {
    let t = time.elapsed_secs();
    for (drift, mut pose) in &mut shimmers {
        let at = drift.at(t);
        pose.translation = at.extend(terrain.mesh_height_at(at)).xzy();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_backing_against_the_canisters_tears_their_threads() {
        let canisters = garage::canisters();
        let out = (garage::full_empty() - canisters).xz().normalize();
        let backing = canisters + (out * 1.0).extend(0.0).xzy();
        let torn = garage::cobweb_threads()
            .into_iter()
            .filter(|&(low, high)| brushed(low, high, backing))
            .count();
        assert!(torn >= 3, "most threads part: {torn}");
        // Whoever stands at the full empty itself is clear of them.
        assert!(
            garage::cobweb_threads()
                .into_iter()
                .all(|(low, high)| !brushed(low, high, garage::full_empty()))
        );
        let clear = canisters + (out * 3.0).extend(0.0).xzy();
        assert!(
            garage::cobweb_threads()
                .into_iter()
                .all(|(low, high)| !brushed(low, high, clear))
        );
    }

    #[test]
    fn the_shimmer_keeps_off_the_marked_road_until_it_is_sent() {
        let terrain = crate::world::Terrain::new();
        let Some(shimmer) = super::super::anomalies::placements(&terrain)
            .into_iter()
            .find(|placement| placement.kind == AnomalyKind::CrawlingShimmer)
        else {
            panic!("a shimmer by the road");
        };
        let drift = Drift::swinging(shimmer.at.xz(), SHIMMER_ALONG);
        let road = super::super::markers::marked_road();
        let off_road = |at: Vec2| {
            road.windows(2)
                .map(|leg| {
                    let (a, b) = (leg[0], leg[1]);
                    let t = ((at - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
                    at.distance(a.lerp(b, t))
                })
                .fold(f32::INFINITY, f32::min)
        };
        let nearest = (0..300)
            .map(|second| off_road(drift.at(second as f32)))
            .fold(f32::INFINITY, f32::min);
        assert!(nearest > 25.0, "{nearest} m off the road at its nearest");
        let sent_from = off_road(drift.at(0.0));
        assert!(sent_from > 30.0, "far enough to clear it beyond");
    }

    #[test]
    fn a_sent_shimmer_crosses_once_and_stops_as_far_beyond() {
        let (from, through) = (Vec2::new(0.0, 40.0), Vec2::ZERO);
        let drift = Drift::crossing(from, through, 100.0);
        assert!(
            drift.at(100.0).distance(from) < 1e-3,
            "sets off from where it is"
        );
        let crossed = 100.0 + DRIFT_PERIOD / 4.0;
        assert!(drift.at(crossed).distance(through) < 1e-3);
        let beyond = Vec2::new(0.0, -40.0);
        assert!(drift.at(crossed + DRIFT_PERIOD / 4.0).distance(beyond) < 1e-3);
        assert!(
            drift.at(crossed + DRIFT_PERIOD).distance(beyond) < 1e-3,
            "and stays"
        );
        let clear = drift.past(25.0);
        assert!((drift.at(clear).length() - 25.0).abs() < 1e-2);
    }

    #[test]
    // A linked pair's poles each draw the arc between them (each flashes it
    // on its own clock), from one shared mesh, as every bolt shares its looks.
    fn linked_bolts_share_one_arc_mesh() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .add_systems(Update, dress_anomalies);
        let (a, b) = (Vec2::new(-795.0, 123.2), Vec2::new(-789.9, 132.9));
        for (index, (at, partner)) in [(20, (a, b)), (21, (b, a))] {
            app.world_mut().spawn((
                Anomaly::new(AnomalyKind::Lightning, index),
                Transform::from_translation(at.extend(0.0).xzy()),
                Link(partner),
            ));
        }
        app.update();
        let world = app.world_mut();
        let arcs: Vec<(AssetId<Mesh>, f32)> = world
            .query_filtered::<(&Mesh3d, &Transform), With<Bolt>>()
            .iter(world)
            .filter(|(_, pose)| pose.translation.y < 2.0)
            .map(|(mesh, pose)| (mesh.id(), pose.scale.z))
            .collect();
        assert_eq!(arcs.len(), 2, "one arc from each pole");
        assert_eq!(arcs[0].0, arcs[1].0, "the same mesh");
        for (_, length) in &arcs {
            assert!((length - a.distance(b)).abs() < 1e-3, "{length}");
        }
        let meshes = world.resource::<Assets<Mesh>>().len();
        assert_eq!(meshes, 3, "spark, strike and arc, made once");
    }

    #[test]
    fn a_bald_patch_is_a_flat_star() {
        let mesh = star_patch(4.0, 7);
        let Some(positions) = mesh
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|values| values.as_float3())
        else {
            panic!("positions");
        };
        assert!(positions.iter().all(|p| p[1] == 0.0));
        let farthest = positions
            .iter()
            .map(|p| Vec2::new(p[0], p[2]).length())
            .fold(0.0, f32::max);
        assert!((farthest - 4.0).abs() < 1e-4);
    }

    #[test]
    fn an_unfound_anomaly_loses_its_stakes() {
        let mut world = World::new();
        let anomaly = world
            .spawn((Anomaly::new(AnomalyKind::MosquitoBald, 1), Found))
            .id();
        let stake = world.spawn((Stake, ChildOf(anomaly))).id();
        let other = world.spawn(ChildOf(anomaly)).id();
        world
            .run_system_cached(pull_stakes)
            .expect("the system runs");
        world.entity_mut(anomaly).remove::<Found>();
        world
            .run_system_cached(pull_stakes)
            .expect("the system runs");
        world.flush();
        assert!(world.get_entity(stake).is_err());
        assert!(world.get_entity(other).is_ok());
    }
}
