use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::world::{Collider, Terrain};

use super::ZoneRoot;

const PER_BALD: usize = 24;
const TOTAL: usize = 60;
/// The heaped rim's reach, kept clear of solids.
const RADIUS: f32 = 0.62;
const BURST_SECONDS: f32 = 0.75;
pub(super) const BURST_CLODS: usize = 8;

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Impact {
    pub id: u64,
    pub bald: u16,
    pub at: Vec2,
}

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub(crate) struct BaldImpacts(Vec<Impact>);

impl BaldImpacts {
    pub(crate) fn records(&self) -> &[Impact] {
        &self.0
    }

    pub(crate) fn insert(&mut self, mark: Impact) {
        if !mark.at.is_finite() || mark.id == u64::MAX || self.0.iter().any(|m| m.id == mark.id) {
            return;
        }
        self.0.push(mark);
        self.0.sort_by_key(|m| m.id);
        let same = |m: &Impact| m.bald == mark.bald;
        if self.0.iter().filter(|m| same(m)).count() > PER_BALD
            && let Some(oldest) = self.0.iter().position(same)
        {
            self.0.remove(oldest);
        }
        if self.0.len() > TOTAL {
            self.0.remove(0);
        }
    }

    fn record(&mut self, bald: u16, at: Vec2) -> u64 {
        let id = self.0.last().map_or(0, |mark| mark.id + 1);
        self.insert(Impact { id, bald, at });
        id
    }
}

#[derive(Message, Clone, Copy)]
pub(in crate::zone) struct BaldHit {
    pub bald: u16,
    pub at: Vec2,
}

#[derive(Resource)]
pub(in crate::zone) struct ImpactLook {
    crater: Handle<Mesh>,
    crest: Handle<Mesh>,
    feather: Handle<Mesh>,
    puddle: Handle<Mesh>,
    clod: Handle<Mesh>,
    mud: Handle<StandardMaterial>,
    wet: Handle<StandardMaterial>,
    shade: Handle<StandardMaterial>,
    water: Handle<StandardMaterial>,
}

impl ImpactLook {
    pub(super) fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Self {
        let (crater, crest) = crater();
        Self {
            crater: meshes.add(crater),
            crest: meshes.add(crest),
            feather: meshes.add(feather()),
            puddle: meshes.add(Circle::new(PUDDLE_RADIUS).mesh().resolution(16)),
            clod: meshes.add(
                Sphere::new(1.0)
                    .mesh()
                    .ico(0)
                    .expect("an icosahedral mud clod"),
            ),
            // The bald's own dark olive-brown mud (`terrain.wesl`), freshly turned.
            mud: materials.add(StandardMaterial {
                base_color: MUD,
                perceptual_roughness: 0.8,
                ..default()
            }),
            // The heaped crest's wet top: the same mud with a soft sheen.
            wet: materials.add(StandardMaterial {
                base_color: MUD,
                perceptual_roughness: 0.5,
                reflectance: 0.3,
                ..default()
            }),
            // The darkened ground round the hole: vertex alpha fades it out.
            shade: materials.add(StandardMaterial {
                base_color: Color::srgb(0.03, 0.022, 0.015),
                perceptual_roughness: 1.0,
                reflectance: 0.0,
                alpha_mode: AlphaMode::Blend,
                depth_bias: 2.0,
                ..default()
            }),
            // Standing water at the bottom: darker than the wall, with a dull glint.
            water: materials.add(StandardMaterial {
                base_color: Color::srgb(0.006, 0.007, 0.005),
                perceptual_roughness: 0.15,
                reflectance: 0.12,
                ..default()
            }),
        }
    }
}

/// Dark olive-brown mud, a shade darker than the bald's (fresh and wet).
const MUD: Color = Color::linear_rgb(0.062, 0.059, 0.038);

/// The hole's profile, rim-ward from the middle: radius, lift above the
/// ground, tone, and how far the rim's unevenness shapes that ring. The
/// terrain mesh cannot be cut, so the basin floor lies on the ground and the
/// depth is sold by shading: a near-black floor and wall, 0.7 m across at
/// its top, under a low heaped crest whose top is wet.
const PROFILE: [(f32, f32, f32, f32); 8] = [
    (0.22, 0.010, 0.03, 0.0),
    (0.30, 0.018, 0.035, 0.1),
    (0.35, 0.045, 0.06, 0.4),
    (0.40, 0.082, 0.30, 0.8),
    (0.47, 0.100, 0.75, 1.0),
    (0.55, 0.086, 0.62, 0.9),
    (0.68, 0.040, 0.50, 0.5),
    (0.82, 0.005, 0.42, 0.0),
];
/// The rings whose strips to the ring before are the wet crest.
const CREST: std::ops::RangeInclusive<usize> = 4..=5;
const SIDES: u32 = 20;
const FEATHER_RADIUS: f32 = 1.35;
const PUDDLE_RADIUS: f32 = 0.28;
const PUDDLE_LIFT: f32 = 0.014;
/// The flung clods lying round the hole: angle, radius, size.
const LUMPS: [(f32, f32, f32); 5] = [
    (0.4, 0.95, 0.08),
    (1.9, 1.08, 0.06),
    (3.1, 0.92, 0.07),
    (4.2, 1.12, 0.05),
    (5.4, 1.0, 0.075),
];

/// Uneven angular scale of a ring, so no two sides of a crater match.
fn wobble(angle: f32, ring: usize) -> f32 {
    1.0 + 0.13 * (angle * 5.0 + 0.7 + ring as f32).sin() + 0.07 * (angle * 3.0 + 2.1).sin()
}

/// A crater: basin, steep dark wall, irregular heaped rim, and a few clods
/// lying outside it, then its wet crest band. Both share one vertex buffer
/// (normals smoothed across the seam) and differ only in their triangles. All
/// impacts reuse the pair and rotate it independently.
fn crater() -> (Mesh, Mesh) {
    let mut positions = vec![[0.0, PROFILE[0].1, 0.0]];
    let mut colors = vec![tinted(PROFILE[0].2)];
    let mut body = Vec::new();
    let mut crest = Vec::new();
    for (ring, &(radius, lift, tone, shaped)) in PROFILE.iter().enumerate() {
        let strip = if CREST.contains(&ring) {
            &mut crest
        } else {
            &mut body
        };
        for i in 0..SIDES {
            let angle = TAU * i as f32 / SIDES as f32;
            let spoke = Vec2::from_angle(angle) * radius * wobble(angle, ring);
            let ridge = 0.72 + 0.20 * (angle * 3.0).cos() + 0.08 * (angle * 7.0 + 1.3).sin();
            let heap = 1.0 - shaped + shaped * ridge;
            positions.push([spoke.x, lift * heap, spoke.y]);
            colors.push(tinted(tone * (1.0 - shaped * 0.2 + shaped * 0.2 * ridge)));
            let u = 1 + ring as u32 * SIDES + i;
            let v = 1 + ring as u32 * SIDES + (i + 1) % SIDES;
            if ring == 0 {
                strip.extend([0, v, u]);
            } else {
                strip.extend([u - SIDES, v - SIDES, u, v - SIDES, v, u]);
            }
        }
    }
    for (angle, radius, size) in LUMPS {
        add_lump(&mut positions, &mut colors, &mut body, angle, radius, size);
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(body.iter().chain(&crest).copied().collect()));
    mesh.compute_smooth_normals();
    let mut top = mesh.clone();
    top.insert_indices(Indices::U32(crest));
    mesh.insert_indices(Indices::U32(body));
    (mesh, top)
}

/// A grey vertex tone, a touch cooler in blue, over the mud's colour.
fn tinted(tone: f32) -> [f32; 4] {
    [tone, tone, tone * 0.92, 1.0]
}

/// A flung clod lying on the ground: an octahedron with its own vertices.
fn add_lump(
    positions: &mut Vec<[f32; 3]>,
    colors: &mut Vec<[f32; 4]>,
    indices: &mut Vec<u32>,
    angle: f32,
    radius: f32,
    size: f32,
) {
    let base = positions.len() as u32;
    let centre = Vec2::from_angle(angle) * radius;
    for [x, y, z] in [
        [size, size * 0.3, 0.0],
        [0.0, size * 0.3, size * 0.8],
        [-size, size * 0.3, 0.0],
        [0.0, size * 0.3, -size * 0.8],
        [0.0, size * 0.8, 0.0],
        [0.0, -size * 0.2, 0.0],
    ] {
        positions.push([centre.x + x, y, centre.y + z]);
        colors.push(tinted(0.5));
    }
    for i in 0..4 {
        let next = (i + 1) % 4;
        indices.extend([base + i, base + next, base + 4]);
        indices.extend([base + next, base + i, base + 5]);
    }
}

/// The ground darkened round the hole, fading to nothing at 1.35 m.
fn feather() -> Mesh {
    let rings = [
        (0.45, 0.55),
        (0.85, 0.38),
        (1.1, 0.18),
        (FEATHER_RADIUS, 0.0),
    ];
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    for (ring, (radius, alpha)) in rings.into_iter().enumerate() {
        for i in 0..SIDES {
            let angle = TAU * i as f32 / SIDES as f32;
            let spoke = Vec2::from_angle(angle) * radius * wobble(angle, ring + 3).min(1.0);
            positions.push([spoke.x, 0.0, spoke.y]);
            colors.push([1.0, 1.0, 1.0, alpha]);
            if ring > 0 {
                let u = ring as u32 * SIDES + i;
                let v = ring as u32 * SIDES + (i + 1) % SIDES;
                indices.extend([u - SIDES, v - SIDES, u, v - SIDES, v, u]);
            }
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_indices(Indices::U32(indices));
    mesh.compute_smooth_normals();
    mesh
}

type Solids<'w, 's> = Query<'w, 's, (&'static Collider, &'static GlobalTransform)>;

fn clear_ground(terrain: &Terrain, at: Vec2, solids: &Solids) -> Option<Vec2> {
    std::iter::once(at)
        .chain((0..8).map(|i| at + Vec2::from_angle(TAU * i as f32 / 8.0) * 0.85))
        .find(|&point| {
            let ground = terrain.mesh_height_at(point);
            solids.iter().all(|(collider, pose)| {
                collider.posed(pose).all(|p| {
                    p.bottom > ground + 0.18
                        || p.top < ground
                        || point.distance_squared(p.xz()) >= (p.radius + RADIUS * 1.15).powi(2)
                })
            })
        })
}

fn on_ground(terrain: &Terrain, at: Vec2) -> Vec3 {
    at.extend(terrain.mesh_height_at(at)).xzy()
}

/// How far a crater floats above the ground. Nearby impacts differ by a few
/// millimetres by id, so overlapping craters never fight for the same depth.
fn layer_lift(id: u64) -> f32 {
    0.018 + (id % 8) as f32 * 0.0025
}

fn mud_pose(terrain: &Terrain, mark: Impact) -> Transform {
    let height = |side| terrain.mesh_height_at(mark.at + side);
    let x = height(Vec2::X * 0.5) - height(Vec2::NEG_X * 0.5);
    let z = height(Vec2::Y * 0.5) - height(Vec2::NEG_Y * 0.5);
    let normal = Vec3::new(-x, 1.0, -z).normalize();
    Transform::from_translation(on_ground(terrain, mark.at) + Vec3::Y * layer_lift(mark.id))
        .with_rotation(
            Quat::from_rotation_arc(Vec3::Y, normal)
                * Quat::from_rotation_y((mark.id % 37) as f32 * 0.71),
        )
}

#[derive(Component)]
pub(in crate::zone) struct MudClod {
    born: f32,
    origin: Vec3,
    velocity: Vec3,
}

pub(in crate::zone) fn show_impacts(
    mut commands: Commands,
    (time, terrain, look): (Res<Time>, Res<Terrain>, Res<ImpactLook>),
    mut hits: MessageReader<BaldHit>,
    mut log: ResMut<BaldImpacts>,
    roots: Query<Entity, With<ZoneRoot>>,
    marks: Query<(Entity, &Impact)>,
    solids: Solids,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    for &BaldHit { bald, at } in hits.read() {
        let Some(at) = clear_ground(&terrain, at, &solids) else {
            continue;
        };
        let id = log.record(bald, at);
        let origin = on_ground(&terrain, at) + Vec3::Y * 0.075;
        for i in 0..BURST_CLODS {
            let angle = (i as f32 + id as f32 * 0.37) * TAU / BURST_CLODS as f32;
            let speed = 1.1 + (i % 3) as f32 * 0.4;
            commands.spawn((
                MudClod {
                    born: time.elapsed_secs(),
                    origin,
                    velocity: (Vec2::from_angle(angle) * speed)
                        .extend(2.0 + 0.2 * i as f32)
                        .xzy(),
                },
                Mesh3d(look.clod.clone()),
                MeshMaterial3d(look.mud.clone()),
                Transform::from_translation(origin)
                    .with_scale(Vec3::new(0.095, 0.060, 0.072) * (1.0 - 0.07 * i as f32)),
                NotShadowCaster,
                ChildOf(root),
            ));
        }
    }
    if !log.is_changed() {
        return;
    }
    for (entity, mark) in &marks {
        if !log.records().contains(mark) {
            commands.entity(entity).despawn();
        }
    }
    for &mark in log.records() {
        if !marks.iter().any(|(_, shown)| *shown == mark) {
            commands
                .spawn((
                    mark,
                    Mesh3d(look.crater.clone()),
                    MeshMaterial3d(look.mud.clone()),
                    mud_pose(&terrain, mark),
                    ChildOf(root),
                ))
                .with_children(|mark| {
                    mark.spawn((Mesh3d(look.crest.clone()), MeshMaterial3d(look.wet.clone())));
                    mark.spawn((
                        Mesh3d(look.feather.clone()),
                        MeshMaterial3d(look.shade.clone()),
                        NotShadowCaster,
                    ));
                    mark.spawn((
                        Mesh3d(look.puddle.clone()),
                        MeshMaterial3d(look.water.clone()),
                        Transform::from_xyz(0.0, PUDDLE_LIFT, 0.0)
                            .with_rotation(Quat::from_rotation_x(-FRAC_PI_2)),
                        NotShadowCaster,
                    ));
                });
        }
    }
}

pub(in crate::zone) fn fly_mud(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut clods: Query<(Entity, &MudClod, &mut Transform)>,
) {
    for (entity, clod, mut pose) in &mut clods {
        let age = time.elapsed_secs() - clod.born;
        let at = clod.origin + clod.velocity * age - Vec3::Y * (4.905 * age * age);
        if age >= BURST_SECONDS || at.y < terrain.mesh_height_at(at.xz()) {
            commands.entity(entity).despawn();
        } else {
            pose.translation = at;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bald_impacts_keep_the_newest_at_both_caps() {
        let mut log = BaldImpacts::default();
        for i in 0..30 {
            log.record(0, Vec2::splat(i as f32));
        }
        assert_eq!(log.records().len(), 24);
        assert_eq!(log.records()[0].id, 6);
        for i in 1..=4 {
            for n in 0..14 {
                log.record(i, Vec2::splat(n as f32));
            }
        }
        assert_eq!(log.records().len(), 60);
        assert_eq!(log.records()[0].id, 26);
        assert_eq!(log.records().last().unwrap().id, 85);
    }

    fn positions(mesh: &Mesh) -> Vec<Vec3> {
        mesh.attribute(Mesh::ATTRIBUTE_POSITION)
            .and_then(|a| a.as_float3())
            .expect("positions")
            .iter()
            .map(|&p| Vec3::from(p))
            .collect()
    }

    #[test]
    fn the_crater_basin_lies_below_its_rim_and_the_edge_meets_the_ground() {
        let (body, _) = crater();
        let points = positions(&body);
        let flat = |p: &Vec3| p.xz().length();
        let floor = points.iter().filter(|p| flat(p) < 0.22);
        let crest = points
            .iter()
            .filter(|p| (0.3..0.65).contains(&flat(p)))
            .map(|p| p.y)
            .fold(0.0, f32::max);
        assert!(floor.clone().count() > 0);
        assert!(floor.into_iter().all(|p| p.y < 0.02), "a flat basin floor");
        assert!((0.05..0.11).contains(&crest), "a low heaped rim, {crest}");
        let edge = points
            .iter()
            .filter(|p| flat(p) > 0.6 && flat(p) < 1.0 && p.y < 0.01)
            .count();
        assert!(edge >= 20, "the rim feathers down to the ground");
        let widest = points.iter().map(flat).fold(0.0, f32::max);
        assert!(widest < 1.25, "clods lie close round it, {widest}");
    }

    #[test]
    fn the_hole_is_dark_half_a_metre_across_and_only_the_crest_is_wet() {
        let (body, top) = crater();
        let points = positions(&body);
        let Some(bevy::mesh::VertexAttributeValues::Float32x4(colors)) =
            body.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("vertex colours");
        };
        for (p, c) in points.iter().zip(colors) {
            if p.xz().length() < 0.28 {
                assert!(c[0] < 0.1, "the hole is near black at {p}");
            }
        }
        let Some(Indices::U32(wet)) = top.indices() else {
            panic!("crest indices");
        };
        assert!(!wet.is_empty());
        for &i in wet {
            let p = points[i as usize];
            assert!(p.y > 0.03, "the sheen keeps to the crest's top, {p}");
        }
    }

    #[test]
    fn the_shade_feather_fades_to_the_ground_by_1_35_m() {
        let mesh = feather();
        let points = positions(&mesh);
        let reach = points.iter().map(|p| p.xz().length()).fold(0.0, f32::max);
        assert!((1.2..=FEATHER_RADIUS * 1.001).contains(&reach), "{reach}");
        assert!(points.iter().all(|p| p.y == 0.0), "it lies on the ground");
        let Some(bevy::mesh::VertexAttributeValues::Float32x4(colors)) =
            mesh.attribute(Mesh::ATTRIBUTE_COLOR)
        else {
            panic!("vertex colours");
        };
        for (p, c) in points.iter().zip(colors) {
            if p.xz().length() > 1.2 {
                assert_eq!(c[3], 0.0, "the outer ring is clear");
            }
        }
    }

    #[test]
    fn overlapping_craters_lie_at_different_heights() {
        let lifts: Vec<f32> = (100..108).map(layer_lift).collect();
        for (i, a) in lifts.iter().enumerate() {
            for b in &lifts[i + 1..] {
                assert!((a - b).abs() >= 0.002, "{a} {b}");
            }
        }
        assert!(lifts.iter().all(|l| (0.018..0.04).contains(l)));
    }
}
