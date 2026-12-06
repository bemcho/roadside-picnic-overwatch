//! What gives each anomaly away, built in code under its entity: nothing
//! drawn on the ground, only the phenomenon itself. The jelly's heaving skin
//! and its cold blue flames at night, drifting fluff, cobweb threads that
//! show only to someone standing a while in the dim, a ghost's dust devil
//! over its planks, a shadow that falls toward the sun, lilac sparks and the
//! bolt, the shimmer's refracting tremor, pockets of heat haze rising over a
//! heat patch and a grinder's air wrung into a slow twisting column (`Haze`).
//! The lasting effects on vegetation and soil are in `influence.rs`. Finding
//! an anomaly marks nothing: the stalker's nuts and his map are what he has.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::anomalies::{
    Anomaly, AnomalyKind, Cycle, Link, STRIKE_FLASH, STRIKE_WARNING, Sends, drift_pace, phase,
    whirl_pace,
};
use super::footprint::Footprint;
use super::garage;
use super::scatter::FIRST;
use crate::assets::gpu_scans::{GpuTier, TierLevel};
use crate::player::{Player, Respawn};
use crate::world::{Sun, Terrain, Wind, WorldClock, lattice_hash};

pub(super) mod vapor;
pub(super) mod weathered;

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
pub(super) struct DustDevil {
    /// How big it is against the usual one (`Anomaly::variety`).
    size: f32,
    /// How fast it spins against the usual.
    spin: f32,
}

/// The anomalous shadow, laid toward the sun.
#[derive(Component)]
pub(super) struct SunwardShadow;

#[derive(Component)]
pub(super) struct Spark(Vec3);

#[derive(Component)]
pub(super) struct Bolt;

/// Where a shimmer drifts: back and forth through `home`, `across` times
/// `DRIFT_REACH` either side, one swing in `period`, until `until` (it stops
/// there).
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Drift {
    home: Vec2,
    across: Vec2,
    /// When it passed `home` heading along `across`, in elapsed seconds.
    since: f32,
    until: f32,
    period: f32,
}

impl Drift {
    /// Back and forth along `across`, for good, `pace` times as fast as the
    /// usual shimmer (`drift_pace`).
    fn swinging(home: Vec2, across: Vec2, pace: f32) -> Self {
        Self {
            home,
            across,
            since: 0.0,
            until: f32::INFINITY,
            period: DRIFT_PERIOD / pace,
        }
    }

    /// Still at `home` until sent.
    pub(crate) fn resting(home: Vec2) -> Self {
        Self {
            home,
            across: Vec2::ZERO,
            since: 0.0,
            until: f32::INFINITY,
            period: DRIFT_PERIOD,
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
            period: DRIFT_PERIOD,
        }
    }

    /// Where it is at elapsed second `t`.
    pub(crate) fn at(&self, t: f32) -> Vec2 {
        let t = t.min(self.until);
        let swing = ((t - self.since) / self.period * TAU).sin() * DRIFT_REACH;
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
        self.since + (distance / reach).clamp(0.0, 1.0).asin() / TAU * self.period
    }
}

const TUFTS: usize = 18;
const SPARKS: usize = 7;
/// How far the shimmer drifts either side of home, and in what time.
pub(crate) const DRIFT_REACH: f32 = 45.0;
const DRIFT_PERIOD: f32 = 150.0;
/// The open-ground shimmer's line: parallel to the marked road beside it.
const SHIMMER_ALONG: Vec2 = Vec2::new(0.939, 0.344);

/// The line the shimmer of row `index`, home at `home`, drifts along: the
/// open ground's keeps its own, a scatter row's takes a bearing seeded by its
/// place (the table's 0.1 m grid), so it does not move with the row's index.
pub(crate) fn shimmer_line(index: u16, home: Vec2) -> Vec2 {
    if index < FIRST {
        SHIMMER_ALONG
    } else {
        let tenths = (home * 10.0).round().as_ivec2();
        Vec2::from_angle(TAU * lattice_hash(tenths.x, tenths.y, 0x5417))
    }
}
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

/// The jelly's skin over its `footprint`: a low dome, lumpy so that it does
/// not mirror the sky, meeting the ground at its outline. `seed` varies the
/// lumps.
fn jelly_skin(footprint: Footprint, seed: f32) -> Mesh {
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
            let reach = r * footprint.reach_toward(Vec2::new(cos, sin));
            positions.push([cos * reach, height(r, angle), sin * reach]);
        }
    }
    smooth_mesh(positions, dome_indices(RINGS, SEGMENTS))
}

fn flat(radius: f32) -> Mesh {
    Circle::new(radius)
        .mesh()
        .build()
        .rotated_by(Quat::from_rotation_x(-FRAC_PI_2))
}

/// Whether the anomaly of `kind` at row `index` has a visible tell at all.
/// The forces (bald, grinder, heat, fluff, bolt) and the jelly, which nothing
/// else gives away, always do. Of the cobweb, ghost, shadow and shimmer
/// scatter rows a stable one in three does (a hash of the row, never a
/// roll: the same on every load), and the story's rows 0-40 all do, since
/// Chapters 1 and 4 lean on them. Only what the eye sees is gated: the
/// anomaly's physics, footprint and sounds are the same either way.
pub(crate) fn shows_tell(kind: AnomalyKind, index: u16) -> bool {
    match kind {
        AnomalyKind::SilverCobweb
        | AnomalyKind::MerryGhost
        | AnomalyKind::Shadow
        | AnomalyKind::CrawlingShimmer => index < FIRST || row_hash(index).is_multiple_of(3),
        _ => true,
    }
}

/// A well mixed hash of a row's index; the salt was picked so that each of
/// the gated kinds keeps close to a third of its scatter rows (pinned by
/// `a_third_of_the_four_pale_kinds_keep_their_tell`).
fn row_hash(index: u16) -> u32 {
    const SALT: u32 = 6;
    let mut x = u32::from(index)
        .wrapping_mul(0x9E37_79B9)
        .wrapping_add(SALT);
    x ^= x >> 15;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    x = x.wrapping_mul(0xC2B2_AE35);
    x ^ (x >> 16)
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
    mut air: Local<Option<Handle<StandardMaterial>>>,
    tier: Option<Res<GpuTier>>,
    anomalies: Query<Undressed, Added<Anomaly>>,
) {
    let level = tier.map_or(TierLevel::default(), |tier| tier.level());
    for (entity, anomaly, pose, sent_later, link) in &anomalies {
        let air = air
            .get_or_insert_with(|| materials.add(bent_air(level)))
            .clone();
        let looks = (meshes.as_mut(), materials.as_mut());
        let seed = anomaly.index as i32;
        let tell = shows_tell(anomaly.kind, anomaly.index);
        let mut parent = commands.entity(entity);
        match anomaly.kind {
            // Nothing of its own over the ground: the pressed grass, its
            // thrum and a nut slammed flat tell it.
            AnomalyKind::MosquitoBald => {}
            AnomalyKind::MeatGrinder => grinder(&mut parent, looks.0, &air, anomaly),
            AnomalyKind::WitchsJelly => jelly(&mut parent, looks, seed, anomaly.footprint()),
            AnomalyKind::BurningFluff => fluff(&mut parent, looks, seed, anomaly.radius),
            AnomalyKind::SilverCobweb => cobweb(&mut parent, looks, pose.translation, tell),
            AnomalyKind::MerryGhost if tell => ghost(&mut parent, looks, anomaly.variety()),
            AnomalyKind::Shadow if tell => shadow(&mut parent, looks),
            // Hidden: nothing to see (`shows_tell`).
            AnomalyKind::MerryGhost | AnomalyKind::Shadow => {}
            AnomalyKind::Lightning => {
                let across = link.map(|link| link.0 - pose.translation.xz());
                let look = bolt_look.get_or_insert_with(|| BoltLook::new(looks));
                lightning(&mut parent, look, seed, across);
            }
            AnomalyKind::HeatPatch => heat(&mut parent, looks.0, &air, anomaly),
            AnomalyKind::CrawlingShimmer => {
                let variety = anomaly.variety();
                if tell {
                    shimmer(&mut parent, looks, variety);
                }
                // Along the marked road, well off it, until Chapter 1
                // sends it across; one Chapter 4's walk sends waits still.
                let home = pose.translation.xz();
                parent.insert(if sent_later {
                    Drift::resting(home)
                } else {
                    Drift::swinging(home, shimmer_line(anomaly.index, home), drift_pace(variety))
                });
            }
        }
    }
}

/// By day a dark, lumpy colloid that heaves and bubbles; by night, cold blue
/// tongues over it.
fn jelly(parent: &mut EntityCommands, (meshes, materials): Looks, seed: i32, footprint: Footprint) {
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
        Mesh3d(meshes.add(jelly_skin(footprint, seed))),
        MeshMaterial3d(colloid.clone()),
        Transform::from_xyz(0.0, 0.03, 0.0),
        NotShadowCaster,
    ));
    let bubble = meshes.add(Sphere::new(0.12).mesh().uv(12, 8));
    for i in 0..3 {
        let angle = seed + i as f32 * 2.3;
        let reach = footprint.reach_toward(Vec2::from_angle(angle)) * (0.3 + 0.2 * i as f32);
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

/// The cobweb's threads, drawn if `shown`. A hidden web keeps them as bare
/// transforms with nothing to render, so a body brushing one still tears it
/// with its dry crackle (`tear_threads`).
fn cobweb(parent: &mut EntityCommands, (meshes, materials): Looks, at: Vec3, shown: bool) {
    let silver = shown.then(|| {
        materials.add(StandardMaterial {
            base_color: Color::srgb(0.85, 0.87, 0.9),
            emissive: LinearRgba::rgb(0.25, 0.26, 0.3),
            metallic: 1.0,
            perceptual_roughness: 0.2,
            ..default()
        })
    });
    let strand = shown.then(|| meshes.add(Cylinder::new(0.006, 1.0)));
    parent.with_children(|children| {
        for (low, high) in garage::cobweb_threads() {
            let (low, high) = (low - at, high - at);
            let along = (high - low).normalize_or(Vec3::Y);
            let transform = Transform::from_translation((low + high) / 2.0)
                .with_rotation(Quat::from_rotation_arc(Vec3::Y, along))
                .with_scale(Vec3::new(1.0, low.distance(high), 1.0));
            let mut thread = children.spawn((Thread, transform, Visibility::Hidden));
            if let (Some(strand), Some(silver)) = (&strand, &silver) {
                thread.insert((
                    Mesh3d(strand.clone()),
                    MeshMaterial3d(silver.clone()),
                    NotShadowCaster,
                ));
            }
        }
    });
}

/// A ghost's dust devil and the planks it circles, `variety` times the
/// usual width and height, its planks strewn as wide.
fn ghost(parent: &mut EntityCommands, (meshes, materials): Looks, variety: f32) {
    let wood = materials.add(matte(Color::srgb(0.36, 0.3, 0.22), 0.9));
    let plank = meshes.add(Cuboid::new(2.2, 0.05, 0.22));
    for i in 0..6 {
        parent.with_child((
            Mesh3d(plank.clone()),
            MeshMaterial3d(wood.clone()),
            Transform::from_xyz(0.1 * i as f32 * variety, 0.04 + 0.05 * i as f32, 0.0)
                .with_rotation(Quat::from_rotation_y(i as f32 * 0.7))
                .with_scale(Vec3::splat(variety.sqrt())),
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
        DustDevil {
            size: variety,
            spin: whirl_pace(variety),
        },
        Mesh3d(meshes.add(ConicalFrustum {
            radius_top: 1.6,
            radius_bottom: 0.25,
            height: 4.0,
        })),
        MeshMaterial3d(dust),
        Transform::from_xyz(0.0, 2.1 * variety, 0.0).with_scale(Vec3::splat(variety)),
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

/// Air bending the view over a heat patch or a grinder: a lump of refracting
/// air laid at `home`, turning `spin` radians a second. Over heat it rises
/// `rise` metres and thins out, again and again (`HAZE_RISE_SECONDS`).
#[derive(Component, Clone, Copy)]
pub(super) struct Haze {
    home: Vec3,
    phase: f32,
    rise: f32,
    spin: f32,
}

/// A pocket of hot air: how far it reaches and how high its dome stands.
const HAZE_PUFF: (f32, f32) = (2.4, 0.5);
const HAZE_RISE: f32 = 1.4;
const HAZE_RISE_SECONDS: f32 = 6.5;
/// How hard the air bends the view: a heat shimmer, far weaker than the
/// crawling shimmer's lens.
const HAZE_IOR: f32 = 1.12;
const HAZE_THICKNESS: f32 = 0.8;
/// The air a grinder wrings: how high its column stands.
const GRINDER_AIR_HEIGHT: f32 = 3.5;

impl Haze {
    fn pose(&self, t: f32) -> Transform {
        let turn = Quat::from_rotation_y(self.phase * TAU + t * self.spin);
        if self.rise <= 0.0 {
            let wobble = 1.0 + 0.08 * (t * 1.3 + self.phase * TAU).sin();
            return Transform::from_translation(self.home)
                .with_rotation(turn)
                .with_scale(Vec3::new(wobble, 1.0, 1.0 / wobble));
        }
        let age = (t / HAZE_RISE_SECONDS + self.phase).fract();
        // Never quite flat: a zero scale would break its normals.
        let swell = (age * PI).sin().max(0.05);
        let spread = 0.7 + 0.3 * swell;
        Transform::from_translation(self.home + Vec3::Y * self.rise * age)
            .with_rotation(turn)
            .with_scale(Vec3::new(spread, swell, spread))
    }
}

/// The bent air's material: pure refraction (no blur taps, no glint) where
/// the GPU affords the screen copy, else a faint warm veil.
fn bent_air(level: TierLevel) -> StandardMaterial {
    match level {
        TierLevel::Modest => StandardMaterial {
            base_color: Color::srgba(0.95, 0.92, 0.86, 0.06),
            alpha_mode: AlphaMode::Blend,
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            ..default()
        },
        // Ultra keeps the same haze look.
        TierLevel::Strong | TierLevel::Exceptional | TierLevel::Ultra => StandardMaterial {
            base_color: Color::WHITE,
            specular_transmission: 1.0,
            thickness: HAZE_THICKNESS,
            ior: HAZE_IOR,
            perceptual_roughness: 0.0,
            reflectance: 0.0,
            ..default()
        },
    }
}

/// The triangles of a polar dome, `rings` rings of `segments` round a
/// middle vertex, facing up.
fn dome_indices(rings: u32, segments: u32) -> Vec<u32> {
    let at = |ring: u32, segment: u32| 1 + (ring - 1) * segments + segment % segments;
    let mut indices: Vec<u32> = (0..segments)
        .flat_map(|j| [0, at(1, j + 1), at(1, j)])
        .collect();
    for ring in 1..rings {
        for j in 0..segments {
            let (a, b) = (ring, ring + 1);
            indices.extend([at(a, j), at(b, j + 1), at(b, j)]);
            indices.extend([at(a, j), at(a, j + 1), at(b, j + 1)]);
        }
    }
    indices
}

fn smooth_mesh(positions: Vec<[f32; 3]>, indices: Vec<u32>) -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_indices(Indices::U32(indices))
    .with_computed_smooth_normals()
}

/// A lump of hot air `radius` across and `height` high: a low dome whose
/// rim wanders and whose top is lumpy, so the view through it bends
/// unevenly. `seed` varies it.
fn air_lump(radius: f32, height: f32, seed: f32) -> Mesh {
    const RINGS: u32 = 6;
    const SEGMENTS: u32 = 24;
    let rim = |angle: f32| {
        1.0 + 0.22 * (2.0 * angle + seed).sin() + 0.12 * (5.0 * angle - 1.7 * seed).sin()
    };
    let lift = |r: f32, angle: f32| {
        height * (1.0 - r * r) * (1.0 + 0.3 * (3.0 * angle + 6.0 * r + seed).sin())
    };
    let mut positions = vec![[0.0, lift(0.0, 0.0), 0.0]];
    for ring in 1..=RINGS {
        let r = ring as f32 / RINGS as f32;
        for segment in 0..SEGMENTS {
            let angle = segment as f32 * TAU / SEGMENTS as f32;
            let reach = r * radius * rim(angle);
            positions.push([angle.cos() * reach, lift(r, angle), angle.sin() * reach]);
        }
    }
    smooth_mesh(positions, dome_indices(RINGS, SEGMENTS))
}

/// The air a grinder wrings: a column `radius` across at its foot and
/// `height` high, its lumps twisting a turn and a half from foot to top,
/// under a domed cap. `seed` varies it.
fn twisted_column(radius: f32, height: f32, seed: f32) -> Mesh {
    const RINGS: u32 = 10;
    const SEGMENTS: u32 = 24;
    let reach = |angle: f32, up: f32| {
        let twist = up * 1.5 * TAU;
        radius
            * (0.8 + 0.35 * up)
            * (1.0
                + 0.25 * (3.0 * angle - twist + seed).sin()
                + 0.1 * (5.0 * angle + 0.7 * seed).sin())
    };
    let mut positions = Vec::new();
    for ring in 0..=RINGS {
        let up = ring as f32 / RINGS as f32;
        for segment in 0..SEGMENTS {
            let angle = segment as f32 * TAU / SEGMENTS as f32;
            let out = reach(angle, up);
            positions.push([angle.cos() * out, up * height, angle.sin() * out]);
        }
    }
    let at = |ring: u32, segment: u32| ring * SEGMENTS + segment % SEGMENTS;
    let mut indices = Vec::new();
    for ring in 0..RINGS {
        for j in 0..SEGMENTS {
            let (a, b) = (ring, ring + 1);
            indices.extend([at(a, j), at(b, j), at(a, j + 1)]);
            indices.extend([at(a, j + 1), at(b, j), at(b, j + 1)]);
        }
    }
    let cap = positions.len() as u32;
    positions.push([0.0, height + 0.4 * radius, 0.0]);
    for j in 0..SEGMENTS {
        indices.extend([at(RINGS, j), cap, at(RINGS, j + 1)]);
    }
    smooth_mesh(positions, indices)
}

/// Pockets of hot air over the patch, rising, wavering and thinning, kept
/// inside its own outline.
fn heat(
    parent: &mut EntityCommands,
    meshes: &mut Assets<Mesh>,
    air: &Handle<StandardMaterial>,
    anomaly: &Anomaly,
) {
    let (across, high) = HAZE_PUFF;
    let footprint = anomaly.footprint();
    let pockets = ((anomaly.radius / 2.5) as i32).clamp(2, 6);
    let seed = i32::from(anomaly.index);
    for i in 0..pockets {
        let angle = TAU * (i as f32 + lattice_hash(i, seed, 71)) / pockets as f32;
        // A pocket's rim wanders out to 1.34 of its reach.
        let room = footprint.reach_toward(Vec2::from_angle(angle)) - across * 1.4;
        let reach = room.max(0.0) * lattice_hash(i, seed, 72).sqrt();
        let haze = Haze {
            home: Vec3::new(angle.cos() * reach, 0.0, angle.sin() * reach),
            phase: lattice_hash(i, seed, 73),
            rise: HAZE_RISE,
            spin: 0.15,
        };
        parent.with_child((
            haze,
            haze.pose(0.0),
            Mesh3d(meshes.add(air_lump(across, high, seed as f32 + i as f32 * 1.9))),
            MeshMaterial3d(air.clone()),
            NotShadowCaster,
        ));
    }
}

/// The air over a grinder, wrung into a slow twisting column.
fn grinder(
    parent: &mut EntityCommands,
    meshes: &mut Assets<Mesh>,
    air: &Handle<StandardMaterial>,
    anomaly: &Anomaly,
) {
    let radius = (anomaly.radius * 0.35).clamp(0.6, 1.6);
    let haze = Haze {
        home: Vec3::ZERO,
        phase: lattice_hash(i32::from(anomaly.index), 0, 74),
        rise: 0.0,
        spin: 0.4,
    };
    parent.with_child((
        haze,
        haze.pose(0.0),
        Mesh3d(meshes.add(twisted_column(
            radius,
            GRINDER_AIR_HEIGHT,
            f32::from(anomaly.index),
        ))),
        MeshMaterial3d(air.clone()),
        NotShadowCaster,
    ));
}

/// A shimmer's refracting lump of air, `variety` times the usual size.
fn shimmer(parent: &mut EntityCommands, (meshes, materials): Looks, variety: f32) {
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
        DustDevil {
            size: variety,
            spin: 1.0,
        },
        Mesh3d(meshes.add(Sphere::new(2.4).mesh().uv(32, 18))),
        MeshMaterial3d(air),
        Transform::from_xyz(0.0, 2.0 * variety, 0.0).with_scale(Vec3::splat(variety)),
        NotShadowCaster,
    ));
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
    mut devils: Query<(&DustDevil, &mut Transform, &mut Visibility)>,
) {
    let t = time.elapsed_secs();
    for (cycle, children) in &anomalies {
        let calm = phase(cycle, t).calm;
        for child in children {
            let Ok((devil, mut pose, mut shown)) = devils.get_mut(*child) else {
                continue;
            };
            pose.rotation = Quat::from_rotation_y(t * 5.0 * devil.spin);
            let wobble = 1.0 + 0.06 * (t * 9.0).sin();
            pose.scale = Vec3::new(wobble, 1.0 / wobble, wobble) * devil.size;
            shown.set_if_neq(if calm {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            });
        }
    }
}

/// Wavers the bent air: heat haze rises and thins, a grinder's air turns,
/// and stills while the grinder lies spent.
pub(super) fn waver_haze(
    time: Res<Time>,
    anomalies: Query<(&Cycle, &Children)>,
    mut hazes: Query<(&Haze, &mut Transform, &mut Visibility)>,
) {
    let t = time.elapsed_secs();
    for (cycle, children) in &anomalies {
        let calm = phase(cycle, t).calm;
        for child in children {
            if let Ok((haze, mut pose, mut shown)) = hazes.get_mut(*child) {
                *pose = haze.pose(t);
                shown.set_if_neq(visible(!calm));
            }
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
    use std::sync::LazyLock;

    use super::super::anomalies::Found;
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
        let drift = Drift::swinging(shimmer.at.xz(), SHIMMER_ALONG, 1.0);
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

    /// Dresses one anomaly of `kind`, `radius` across, on a GPU of `level`
    /// (none: the default).
    fn dressed(kind: AnomalyKind, radius: f32, level: Option<TierLevel>) -> (App, Entity) {
        dressed_row(kind, radius, 3, level)
    }

    /// The same, as row `index` of the table.
    fn dressed_row(
        kind: AnomalyKind,
        radius: f32,
        index: u16,
        level: Option<TierLevel>,
    ) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .add_systems(Update, dress_anomalies);
        if let Some(level) = level {
            app.insert_resource(GpuTier::fallback(6.0, Some(level)));
        }
        let anomaly = Anomaly {
            radius,
            ..Anomaly::new(kind, index)
        };
        let entity = app.world_mut().spawn((anomaly, Transform::default())).id();
        app.update();
        (app, entity)
    }

    /// Each mesh under `anomaly`: whether it is haze, its pose, its material
    /// and how high its mesh stands.
    fn looks(app: &mut App, anomaly: Entity) -> Vec<(bool, Transform, StandardMaterial, f32)> {
        let world = app.world_mut();
        let children: Vec<Entity> = world
            .get::<Children>(anomaly)
            .map(|children| children.to_vec())
            .unwrap_or_default();
        children
            .into_iter()
            .filter_map(|child| {
                let child = world.entity(child);
                let mesh = world
                    .resource::<Assets<Mesh>>()
                    .get(&child.get::<Mesh3d>()?.0)?;
                let heights = mesh
                    .attribute(Mesh::ATTRIBUTE_POSITION)?
                    .as_float3()?
                    .iter()
                    .map(|p| p[1]);
                let tall =
                    heights.clone().fold(f32::MIN, f32::max) - heights.fold(f32::MAX, f32::min);
                let material = world
                    .resource::<Assets<StandardMaterial>>()
                    .get(&child.get::<MeshMaterial3d<StandardMaterial>>()?.0)?
                    .clone();
                Some((
                    child.contains::<Haze>(),
                    *child.get::<Transform>()?,
                    material,
                    tall,
                ))
            })
            .collect()
    }

    #[test]
    // A bald, a heat patch and a grinder draw nothing on the ground: the
    // bald has no look of its own, the other two only bent air standing over it.
    fn bald_heat_and_grinder_mark_nothing_on_the_ground() {
        let (mut app, bald) = dressed(AnomalyKind::MosquitoBald, 4.5, None);
        assert!(looks(&mut app, bald).is_empty(), "a bald shows nothing");
        for kind in [AnomalyKind::HeatPatch, AnomalyKind::MeatGrinder] {
            let (mut app, anomaly) = dressed(kind, kind.radius(), None);
            let looks = looks(&mut app, anomaly);
            assert!(!looks.is_empty(), "{kind:?} bends the air");
            for (haze, _, material, tall) in looks {
                assert!(haze, "{kind:?}: nothing but its air");
                assert_eq!(material.specular_transmission, 1.0, "{kind:?} refracts");
                assert_eq!(material.reflectance, 0.0, "{kind:?}: no glint");
                assert_eq!(material.perceptual_roughness, 0.0, "{kind:?}: no blur taps");
                assert!(tall >= 0.3, "{kind:?}: stands up off the ground, {tall} m");
            }
        }
    }

    #[test]
    fn exceptional_and_ultra_bend_air_identically() {
        for level in [TierLevel::Exceptional, TierLevel::Ultra] {
            let material = bent_air(level);
            assert_eq!(material.base_color, Color::WHITE);
            assert_eq!(material.specular_transmission, 1.0);
            assert_eq!(material.thickness, 0.8);
            assert_eq!(material.ior, 1.12);
            assert_eq!(material.reflectance, 0.0);
            assert_eq!(material.perceptual_roughness, 0.0);
        }
    }

    #[test]
    fn on_a_modest_gpu_the_air_is_a_faint_alpha_haze() {
        for kind in [AnomalyKind::HeatPatch, AnomalyKind::MeatGrinder] {
            for level in [TierLevel::Strong, TierLevel::Exceptional, TierLevel::Ultra] {
                let (mut app, anomaly) = dressed(kind, kind.radius(), Some(level));
                assert!(
                    looks(&mut app, anomaly)
                        .iter()
                        .all(|(_, _, material, _)| material.specular_transmission == 1.0)
                );
            }
            let (mut app, anomaly) = dressed(kind, kind.radius(), Some(TierLevel::Modest));
            let looks = looks(&mut app, anomaly);
            assert!(!looks.is_empty());
            for (_, _, material, _) in looks {
                assert_eq!(
                    material.specular_transmission, 0.0,
                    "{kind:?}: no screen copy"
                );
                assert!(matches!(material.alpha_mode, AlphaMode::Blend));
                assert!(material.base_color.alpha() <= 0.1, "{kind:?}: faint");
            }
        }
    }

    #[test]
    // The heat haze is laid out from the anomaly's own radius, not its
    // kind's, and stays over its ground.
    fn the_heat_haze_keeps_over_its_own_patch() {
        for radius in [5.0, 12.0, 20.0] {
            let (mut app, anomaly) = dressed(AnomalyKind::HeatPatch, radius, None);
            let looks = looks(&mut app, anomaly);
            assert!(looks.len() >= 2, "a few pockets of haze: {}", looks.len());
            for (_, pose, _, _) in looks {
                let out = pose.translation.xz().length();
                assert!(out + HAZE_PUFF.0 * 1.4 <= radius, "{out} m out in {radius}");
            }
        }
    }

    #[test]
    // The air is no regular shape: its outline wanders.
    fn the_air_has_a_wandering_outline() {
        let rim = |mesh: Mesh| {
            let Some(positions) = mesh
                .attribute(Mesh::ATTRIBUTE_POSITION)
                .and_then(|values| values.as_float3())
                .map(|positions| positions.to_vec())
            else {
                panic!("positions");
            };
            let low = positions.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
            let reach: Vec<f32> = positions
                .iter()
                .filter(|p| p[1] - low < 1e-3)
                .map(|p| Vec2::new(p[0], p[2]).length())
                .filter(|&r| r > 1e-3)
                .collect();
            let (near, far) = reach
                .iter()
                .fold((f32::MAX, 0.0f32), |(a, b), &r| (a.min(r), b.max(r)));
            (far - near) / far
        };
        for seed in [0.0, 1.7, 5.3] {
            assert!(
                rim(air_lump(2.5, 0.5, seed)) > 0.15,
                "a pocket's rim wanders"
            );
            assert!(
                rim(twisted_column(1.0, 3.5, seed)) > 0.15,
                "the column's foot wanders"
            );
        }
    }

    #[test]
    // Heat haze rises and thins, again and again; a grinder's air turns where
    // it stands and stills while the grinder lies spent.
    fn heat_haze_rises_and_grinder_air_turns_in_place() {
        let puff = Haze {
            home: Vec3::new(2.0, 0.0, 1.0),
            phase: 0.3,
            rise: 1.4,
            spin: 0.15,
        };
        let heights: Vec<f32> = (0..200)
            .map(|i| puff.pose(i as f32 * 0.05).translation.y)
            .collect();
        let (low, high) = heights
            .iter()
            .fold((f32::MAX, f32::MIN), |(a, b), &y| (a.min(y), b.max(y)));
        assert!(
            low >= 0.0 && high <= 1.4 + 1e-4 && high - low > 1.0,
            "{low}..{high}"
        );
        assert!(
            (0..200).all(|i| puff.pose(i as f32 * 0.05).scale.y > 0.0),
            "never flattened to nothing (its normals would break)"
        );
        let column = Haze {
            home: Vec3::ZERO,
            phase: 0.0,
            rise: 0.0,
            spin: 0.4,
        };
        let (a, b) = (column.pose(0.0), column.pose(2.0));
        assert_eq!(a.translation, b.translation);
        assert!(a.rotation.angle_between(b.rotation) > 0.5, "turns");

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Update, waver_haze);
        let spent = app
            .world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::MeatGrinder, 1),
                Cycle {
                    calm_until: 1e6,
                    next_strike: 0.0,
                },
            ))
            .id();
        let air = app
            .world_mut()
            .spawn((
                column,
                Transform::default(),
                Visibility::Inherited,
                ChildOf(spent),
            ))
            .id();
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(air),
            Some(&Visibility::Hidden)
        );
        app.world_mut().entity_mut(spent).insert(Cycle::default());
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(air),
            Some(&Visibility::Inherited)
        );
    }

    /// The dust devil under `anomaly`: its size, spin and pose.
    fn devil(app: &mut App, anomaly: Entity) -> (f32, f32, Transform) {
        let world = app.world_mut();
        let children = world.get::<Children>(anomaly).expect("a tell").to_vec();
        children
            .into_iter()
            .find_map(|child| {
                let entity = world.entity(child);
                Some((
                    entity.get::<DustDevil>()?.size,
                    entity.get::<DustDevil>()?.spin,
                    *entity.get::<Transform>()?,
                ))
            })
            .expect("a dust devil")
    }

    #[test]
    // A scatter row's ghost is drawn as wide and tall as it is big and spins
    // the slower for it; the story's keep the usual one.
    fn a_ghost_is_drawn_and_whirled_by_its_size() {
        let usual = AnomalyKind::MerryGhost.radius();
        let at = |size: f32, index| {
            let (mut app, anomaly) =
                dressed_row(AnomalyKind::MerryGhost, usual * size, index, None);
            devil(&mut app, anomaly)
        };
        let (size, spin, pose) = at(1.0, 3);
        assert_eq!((size, spin), (1.0, 1.0));
        assert_eq!(pose.scale, Vec3::ONE);
        for variety in [0.5, 1.0, 2.0, 4.0] {
            let (size, spin, pose) = at(variety, FIRST + 100);
            assert!((size - variety).abs() < 1e-5);
            assert!(
                (spin * variety - 1.0).abs() < 1e-5,
                "x{variety} spins {spin}"
            );
            assert!((pose.scale.x - variety).abs() < 1e-5);
            assert!((pose.translation.y - 2.1 * variety).abs() < 1e-4);
        }
        // Even a row of the story stays the usual size, whatever its radius.
        assert_eq!(at(3.0, 3).0, 1.0);
    }

    #[test]
    // A scatter row's shimmer is as big as its row and drifts and ticks by
    // its size; the open ground's shimmer and the sent one keep their own.
    fn a_shimmer_is_drawn_and_drifts_by_its_size() {
        let usual = AnomalyKind::CrawlingShimmer.radius();
        let pace = |app: &mut App, anomaly: Entity| {
            let drift = *app.world().get::<Drift>(anomaly).expect("a drift");
            DRIFT_PERIOD / drift.period
        };
        let row = FIRST + 100;
        let (mut small, a) = dressed_row(AnomalyKind::CrawlingShimmer, usual * 0.5, row, None);
        let (mut large, b) = dressed_row(AnomalyKind::CrawlingShimmer, usual * 2.5, row, None);
        let (mut story, c) = dressed_row(AnomalyKind::CrawlingShimmer, usual, 8, None);
        assert!((pace(&mut small, a) - 3.0).abs() < 1e-4, "small and quick");
        assert!((pace(&mut large, b) - 0.5).abs() < 1e-4, "big and slow");
        assert_eq!(pace(&mut story, c), 1.0);
        assert!((devil(&mut small, a).2.scale.x - 0.5).abs() < 1e-5);
        assert!((devil(&mut large, b).2.scale.x - 2.5).abs() < 1e-5);
    }

    #[test]
    // Every other kind keeps the tell it had: the phenomenon itself.
    fn the_other_tells_are_unchanged() {
        let threads = garage::cobweb_threads().len();
        for (kind, count) in [
            (AnomalyKind::WitchsJelly, 9),
            (AnomalyKind::BurningFluff, TUFTS),
            (AnomalyKind::SilverCobweb, threads),
            (AnomalyKind::MerryGhost, 7),
            (AnomalyKind::Shadow, 2),
            (AnomalyKind::Lightning, SPARKS + 1),
            (AnomalyKind::CrawlingShimmer, 1),
        ] {
            let (mut app, anomaly) = dressed(kind, kind.radius(), None);
            let looks = looks(&mut app, anomaly);
            assert_eq!(looks.len(), count, "{kind:?}");
            assert!(looks.iter().all(|(haze, ..)| !haze), "{kind:?}");
        }
    }

    const PALE: [AnomalyKind; 4] = [
        AnomalyKind::SilverCobweb,
        AnomalyKind::MerryGhost,
        AnomalyKind::Shadow,
        AnomalyKind::CrawlingShimmer,
    ];

    /// Every row's kind and index; the Zone's placements are built once for
    /// the tests that count them.
    fn every_row() -> Vec<(AnomalyKind, u16)> {
        static ROWS: LazyLock<Vec<(AnomalyKind, u16)>> = LazyLock::new(|| {
            crate::zone::placements(&Terrain::new())
                .iter()
                .enumerate()
                .map(|(index, row)| (row.kind, index as u16))
                .collect()
        });
        ROWS.clone()
    }

    #[test]
    // The real counts over the 773 rows, pinned: 493 forces (bald, grinder,
    // heat, fluff, bolt) and 75 jellies keep their tell, 8 of the pale kinds'
    // rows are the story's (0-40) and keep it, and of the 197 scatter rows of
    // cobweb, ghost and shimmer (no shadow among them) 65 keep it and 132 are
    // hidden: 641 of 773 rows (83%) show a tell, 132 (17%) none.
    fn a_third_of_the_four_pale_kinds_keep_their_tell() {
        let rows = every_row();
        assert_eq!(rows.len(), 773);
        let count = |keep: &dyn Fn(AnomalyKind, u16) -> bool| {
            rows.iter()
                .filter(|&&(kind, index)| keep(kind, index))
                .count()
        };
        let pale = |kind| PALE.contains(&kind);
        let force = |kind| !pale(kind) && kind != AnomalyKind::WitchsJelly;
        assert_eq!(count(&|kind, _| force(kind)), 493);
        assert_eq!(count(&|kind, _| kind == AnomalyKind::WitchsJelly), 75);
        assert_eq!(count(&|kind, index| pale(kind) && index < FIRST), 8);
        assert_eq!(count(&|kind, index| pale(kind) && index >= FIRST), 197);
        assert_eq!(
            count(&|kind, index| pale(kind) && index >= FIRST && shows_tell(kind, index)),
            65
        );
        assert_eq!(count(&|kind, index| !shows_tell(kind, index)), 132);
        assert_eq!(count(&shows_tell), 641);
        // Each kind close to a third on its own.
        for (kind, scatter, kept) in [
            (AnomalyKind::MerryGhost, 124, 39),
            (AnomalyKind::CrawlingShimmer, 70, 25),
            (AnomalyKind::SilverCobweb, 3, 1),
        ] {
            let rows = || rows.iter().filter(|&&(k, i)| k == kind && i >= FIRST);
            assert_eq!(rows().count(), scatter, "{kind:?}");
            assert_eq!(
                rows().filter(|&&(k, i)| shows_tell(k, i)).count(),
                kept,
                "{kind:?}"
            );
        }
    }

    #[test]
    // A row's answer is a function of its kind and index alone: the same on
    // every call, so on every load. Rows pinned by hand, including the pair
    // the walks visit: 525 kept, 526 hidden.
    fn the_pick_is_stable_and_spares_forces_jellies_and_the_story() {
        let rows = every_row();
        for &(kind, index) in &rows {
            assert_eq!(shows_tell(kind, index), shows_tell(kind, index));
            if !PALE.contains(&kind) || index < FIRST {
                assert!(shows_tell(kind, index), "{kind:?} row {index}");
            }
        }
        // Literal rows: a ghost 42 m from another, one of each answer.
        assert_eq!(rows[525], (AnomalyKind::MerryGhost, 525));
        assert_eq!(rows[526], (AnomalyKind::MerryGhost, 526));
        assert!(shows_tell(AnomalyKind::MerryGhost, 525), "row 525 kept");
        assert!(!shows_tell(AnomalyKind::MerryGhost, 526), "row 526 hidden");
        // And not by kind alone: both answers occur among the pale rows.
        let scatter_pale = rows
            .iter()
            .filter(|&&(kind, index)| PALE.contains(&kind) && index >= FIRST);
        assert!(scatter_pale.clone().any(|&(k, i)| shows_tell(k, i)));
        assert!(scatter_pale.clone().any(|&(k, i)| !shows_tell(k, i)));
    }

    /// The first `n` real rows of `kind` that are hidden, and that are kept.
    fn rows_of(kind: AnomalyKind, shown: bool, n: usize) -> Vec<u16> {
        every_row()
            .into_iter()
            .filter(|&(k, i)| k == kind && shows_tell(k, i) == shown)
            .map(|(_, index)| index)
            .take(n)
            .collect()
    }

    /// Every descendant of `anomaly`, however deep.
    fn descendants(app: &mut App, anomaly: Entity) -> Vec<Entity> {
        let world = app.world_mut();
        let mut found = Vec::new();
        let mut stack = vec![anomaly];
        while let Some(entity) = stack.pop() {
            if entity != anomaly {
                found.push(entity);
            }
            if let Some(children) = world.get::<Children>(entity) {
                stack.extend(children.iter());
            }
        }
        found
    }

    /// How many of `anomaly`'s descendants draw something.
    fn drawn(app: &mut App, anomaly: Entity) -> usize {
        let children = descendants(app, anomaly);
        let world = app.world();
        children
            .iter()
            .filter(|child| world.entity(**child).contains::<Mesh3d>())
            .count()
    }

    #[test]
    // A hidden row of each pale kind spawns nothing to see, a kept one does;
    // the shimmer still drifts and the cobweb still has its threads to tear.
    fn a_hidden_row_dresses_nothing_a_kept_one_does() {
        for kind in PALE {
            let kept = rows_of(kind, true, 2);
            assert!(!kept.is_empty(), "{kind:?}: a kept row to dress");
            for index in kept {
                let (mut app, anomaly) = dressed_row(kind, kind.radius(), index, None);
                assert!(drawn(&mut app, anomaly) > 0, "{kind:?} row {index} kept");
                assert!(
                    !app.world().entity(anomaly).contains::<Mesh3d>(),
                    "{kind:?} row {index}: the anomaly's own entity draws nothing"
                );
            }
            let hidden = rows_of(kind, false, 3);
            // The shadow's three rows are the story's, all kept, so only the
            // other three kinds have a hidden row to prove.
            if kind != AnomalyKind::Shadow {
                assert!(!hidden.is_empty(), "{kind:?}: a hidden row to prove");
            }
            for index in hidden {
                let (mut app, anomaly) = dressed_row(kind, kind.radius(), index, None);
                let children = descendants(&mut app, anomaly);
                assert_eq!(drawn(&mut app, anomaly), 0, "{kind:?} row {index} hidden");
                assert!(
                    !app.world().entity(anomaly).contains::<Mesh3d>(),
                    "{kind:?} row {index}: the anomaly's own entity draws nothing"
                );
                assert!(
                    children
                        .iter()
                        .all(|child| app.world().entity(*child).contains::<Thread>()),
                    "{kind:?} row {index}: nothing but the cobweb's threads"
                );
                let world = app.world_mut();
                assert_eq!(
                    world.entity(anomaly).contains::<Drift>(),
                    kind == AnomalyKind::CrawlingShimmer,
                    "{kind:?}: a hidden shimmer still drifts"
                );
                if kind == AnomalyKind::SilverCobweb {
                    assert_eq!(
                        children.len(),
                        garage::cobweb_threads().len(),
                        "every thread is there to tear"
                    );
                }
            }
        }
    }

    #[test]
    // The forces and the jelly are dressed whatever their row.
    fn forces_and_jellies_are_dressed_on_every_row() {
        for kind in [AnomalyKind::WitchsJelly, AnomalyKind::BurningFluff] {
            for index in [41, 77, 130, 412] {
                let (mut app, anomaly) = dressed_row(kind, kind.radius(), index, None);
                assert!(drawn(&mut app, anomaly) > 0, "{kind:?} row {index}");
            }
        }
    }

    #[test]
    // Finding an anomaly marks nothing in the world: no stakes, no hover
    // text. The stalker's own nuts and his map are what he has.
    fn a_found_anomaly_is_left_unmarked() {
        let mut world = World::new();
        world.insert_resource(super::super::Discoveries::default());
        let anomaly = world
            .spawn((Anomaly::new(AnomalyKind::MosquitoBald, 1), Found))
            .id();
        world
            .run_system_cached(super::super::anomalies::record_found)
            .expect("the system runs");
        world.flush();
        let anomaly = world.entity(anomaly);
        assert!(anomaly.get::<Children>().is_none(), "no stakes");
        assert!(
            !anomaly.contains::<crate::world::Describe>(),
            "no hover text"
        );
        assert!(
            world.resource::<super::super::Discoveries>().0.contains(&1),
            "but the save knows"
        );
    }
}
