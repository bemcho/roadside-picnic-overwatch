//! Columns of vapor rising from heat patches and burning fluff. The bigger
//! the patch and the more humid the air, the more and the taller and wider
//! the pillars. Under fog the same patch is not fogged any other way: the
//! ground fog thickens over its footprint into dense vapor (`VaporFog`, the
//! fog pass's local sources), with no clean fog line.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::super::anomalies::{Anomaly, AnomalyKind, Cycle, phase};
use crate::assets::gpu_scans::{GpuTier, TierLevel};
use crate::player::PlayerCamera;
use crate::world::{VAPOR_SOURCES, VaporFog, Weather, WorldClock, fog_tendency, lattice_hash};

/// The most pillars one patch may stand, by GPU tier.
const fn pillar_cap(level: TierLevel) -> usize {
    match level {
        TierLevel::Modest => 3,
        TierLevel::Strong => 5,
        TierLevel::Exceptional => 7,
    }
}

/// How the pillars of one patch stand: how many show, how tall and how
/// wide at the foot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Plumes {
    pub count: usize,
    pub height: f32,
    pub width: f32,
}

/// The pillars of a patch `radius` m across in air of `humidity` (0-1),
/// at most `cap` of them. Never fewer than one, and never less in bigger or
/// damper air.
pub(super) fn plumes(radius: f32, humidity: f32, cap: usize) -> Plumes {
    let humidity = humidity.clamp(0.0, 1.0);
    let count = (radius / 6.0 * (0.5 + 1.5 * humidity)).round() as usize;
    Plumes {
        count: count.clamp(1, cap),
        height: (3.0 + 0.6 * radius) * (0.6 + 0.8 * humidity),
        width: (0.5 + 0.1 * radius) * (0.7 + 0.6 * humidity),
    }
}

/// The kinds that stand in pillars of vapor.
fn steams(kind: AnomalyKind) -> bool {
    matches!(kind, AnomalyKind::HeatPatch | AnomalyKind::BurningFluff)
}

/// One pillar of an anomaly: its slot among the patch's pillars, its phase
/// and where it stands.
#[derive(Component)]
pub(in crate::zone) struct Pillar {
    slot: usize,
    phase: f32,
}

/// A pillar's mesh, one unit tall with a foot of radius 1, widening and
/// fading as it rises: no part of it has an edge to show.
fn pillar_mesh() -> Mesh {
    const RINGS: usize = 6;
    const SIDES: usize = 10;
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    for ring in 0..=RINGS {
        let up = ring as f32 / RINGS as f32;
        let radius = 1.0 + 0.9 * up;
        // Faint at the foot, fullest a third of the way up, gone at the top.
        let alpha = (up * 3.0).min(1.0) * (1.0 - up).powf(0.8);
        for side in 0..SIDES {
            let angle = TAU * side as f32 / SIDES as f32;
            positions.push([radius * angle.cos(), up, radius * angle.sin()]);
            colors.push([1.0, 1.0, 1.0, alpha]);
        }
    }
    let mut indices = Vec::new();
    for ring in 0..RINGS {
        for side in 0..SIDES {
            let a = (ring * SIDES + side) as u32;
            let b = (ring * SIDES + (side + 1) % SIDES) as u32;
            let (c, d) = (a + SIDES as u32, b + SIDES as u32);
            indices.extend([a, b, c, b, d, c]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
    .with_computed_normals()
}

fn vapor_material() -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgba(0.93, 0.95, 0.97, 0.5),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 1.0,
        reflectance: 0.0,
        double_sided: true,
        cull_mode: None,
        ..default()
    }
}

/// Stands the most pillars a heat patch or burning fluff can show in its
/// footprint; `raise_vapor` shows as many as the air allows.
pub(in crate::zone) fn dress_vapor(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut looks: Local<Option<(Handle<Mesh>, Handle<StandardMaterial>)>>,
    tier: Option<Res<GpuTier>>,
    anomalies: Query<(Entity, &Anomaly), Added<Anomaly>>,
) {
    let cap = pillar_cap(tier.map_or(TierLevel::default(), |tier| tier.level()));
    for (entity, anomaly) in &anomalies {
        if !steams(anomaly.kind) {
            continue;
        }
        let (mesh, material) = looks
            .get_or_insert_with(|| (meshes.add(pillar_mesh()), materials.add(vapor_material())));
        let footprint = anomaly.footprint();
        let seed = i32::from(anomaly.index);
        for slot in 0..cap {
            let angle = TAU * (slot as f32 + lattice_hash(slot as i32, seed, 81)) / cap as f32;
            // Inside its own outline: a pillar's foot is a few metres wide.
            let room = (footprint.reach_toward(Vec2::from_angle(angle)) - 2.0).max(0.0);
            let reach = room * lattice_hash(slot as i32, seed, 82).sqrt();
            commands.spawn((
                Pillar {
                    slot,
                    phase: lattice_hash(slot as i32, seed, 83),
                },
                Mesh3d(mesh.clone()),
                MeshMaterial3d(material.clone()),
                Transform::from_xyz(angle.cos() * reach, 0.0, angle.sin() * reach)
                    .with_scale(Vec3::splat(0.01)),
                Visibility::Hidden,
                NotShadowCaster,
                ChildOf(entity),
            ));
        }
    }
}

/// Raises and sways the pillars with the air's humidity: more of them, taller
/// and wider where the patch is big and the air damp. A patch gone calm
/// lets them fall.
pub(in crate::zone) fn raise_vapor(
    time: Res<Time>,
    weather: Res<Weather>,
    tier: Option<Res<GpuTier>>,
    anomalies: Query<(&Anomaly, &Cycle, &Children)>,
    mut pillars: Query<(&Pillar, &mut Transform, &mut Visibility)>,
) {
    let t = time.elapsed_secs();
    let cap = pillar_cap(tier.map_or(TierLevel::default(), |tier| tier.level()));
    let lean = weather.wind * 0.04;
    for (anomaly, cycle, children) in &anomalies {
        if !steams(anomaly.kind) {
            continue;
        }
        let calm = phase(cycle, t).calm;
        let plumes = plumes(anomaly.radius, weather.humidity, cap);
        for child in children {
            let Ok((pillar, mut pose, mut shown)) = pillars.get_mut(*child) else {
                continue;
            };
            let standing = !calm && pillar.slot < plumes.count;
            shown.set_if_neq(if standing {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
            if standing {
                let breathe = 1.0 + 0.12 * (t * 0.35 + pillar.phase * TAU).sin();
                pose.scale = Vec3::new(plumes.width, plumes.height * breathe, plumes.width);
                // Leans downwind, a little more the higher it goes.
                pose.rotation = Quat::from_euler(EulerRot::XYZ, lean.y, 0.0, -lean.x);
            }
        }
    }
}

/// Strength of a patch's dense vapor in the fog pass, 0 in clear air up to
/// 1: the ground fog it thickens is only there while the fog is out, and
/// a big patch gives more of it.
fn vapor_strength(tendency: f32, radius: f32) -> f32 {
    let fog = smoothstep(0.15, 0.5, tendency);
    fog * (radius / 12.0).clamp(0.5, 1.0)
}

fn smoothstep(from: f32, to: f32, value: f32) -> f32 {
    let t = ((value - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// How far from the camera a patch still thickens the fog (m).
const FOG_REACH: f32 = 900.0;

/// The patches nearest the camera that thicken the fog, as the fog pass's
/// sources: (x, z, radius, strength). A patch gone calm is not one.
pub(super) fn vapor_sources(
    camera: Vec3,
    tendency: f32,
    patches: impl Iterator<Item = (Vec3, f32)>,
) -> [Vec4; VAPOR_SOURCES] {
    let mut near: Vec<(f32, Vec4)> = patches
        .map(|(at, radius)| {
            (
                at.xz().distance(camera.xz()),
                Vec4::new(at.x, at.z, radius * 1.15, vapor_strength(tendency, radius)),
            )
        })
        .filter(|(distance, source)| *distance < FOG_REACH && source.w > 0.0)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut sources = [Vec4::ZERO; VAPOR_SOURCES];
    for (slot, (_, source)) in sources.iter_mut().zip(near) {
        *slot = source;
    }
    sources
}

/// Gives the fog pass the patches that thicken it, the nearest few.
pub(in crate::zone) fn feed_vapor_fog(
    clock: Res<WorldClock>,
    weather: Res<Weather>,
    time: Res<Time>,
    cameras: Query<&GlobalTransform, With<PlayerCamera>>,
    anomalies: Query<(&Anomaly, &Cycle, &GlobalTransform)>,
    mut fog: ResMut<VaporFog>,
) {
    let Ok(camera) = cameras.single() else {
        return;
    };
    let t = time.elapsed_secs();
    let tendency = fog_tendency(&weather, clock.hour());
    let patches = anomalies
        .iter()
        .filter(|(anomaly, cycle, _)| steams(anomaly.kind) && !phase(cycle, t).calm)
        .map(|(anomaly, _, at)| (at.translation(), anomaly.radius));
    fog.sources = vapor_sources(camera.translation(), tendency, patches);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bigger_and_damper_patches_stand_more_taller_and_wider_pillars() {
        let cap = 7;
        for radius in [6.0, 12.0, 20.0] {
            let mut last = plumes(radius, 0.0, cap);
            for humidity in [0.25, 0.5, 0.75, 1.0] {
                let now = plumes(radius, humidity, cap);
                assert!(now.count >= last.count, "{radius} m at {humidity}");
                assert!(now.height > last.height && now.width > last.width);
                last = now;
            }
        }
        for humidity in [0.0, 0.5, 1.0] {
            let mut last = plumes(4.0, humidity, cap);
            for radius in [8.0, 12.0, 20.0] {
                let now = plumes(radius, humidity, cap);
                assert!(now.count >= last.count && now.height > last.height);
                assert!(now.width > last.width);
                last = now;
            }
        }
        // And the extremes differ in the count too.
        assert!(plumes(20.0, 1.0, cap).count > plumes(6.0, 0.0, cap).count);
        assert_eq!(plumes(2.0, 0.0, cap).count, 1, "never none");
        assert_eq!(plumes(40.0, 1.0, 3).count, 3, "the tier's cap");
    }

    #[test]
    fn under_fog_a_patch_thickens_the_fog_and_in_clear_air_it_does_not() {
        let patch = [(Vec3::new(100.0, 0.0, 50.0), 12.0)];
        let camera = Vec3::new(90.0, 2.0, 50.0);
        let clear = vapor_sources(camera, 0.0, patch.into_iter());
        assert_eq!(clear, [Vec4::ZERO; VAPOR_SOURCES], "no fog, no dense vapor");
        let fogged = vapor_sources(camera, 0.7, patch.into_iter());
        assert_eq!(fogged[0].xy(), Vec2::new(100.0, 50.0));
        assert!(fogged[0].z >= 12.0, "it covers the footprint");
        assert!(fogged[0].w > 0.9, "dense: {}", fogged[0].w);
        assert_eq!(fogged[1], Vec4::ZERO);
        let small = vapor_sources(camera, 0.7, [(Vec3::ZERO, 5.0)].into_iter());
        assert!(
            small[0].w < fogged[0].w && small[0].w > 0.0,
            "less, not none"
        );
    }

    #[test]
    fn the_fog_pass_gets_the_nearest_patches_only() {
        let patches: Vec<(Vec3, f32)> = (1..=6)
            .map(|i| (Vec3::new(40.0 * i as f32, 0.0, 0.0), 12.0))
            .chain([(Vec3::new(5_000.0, 0.0, 0.0), 12.0)])
            .collect();
        let sources = vapor_sources(Vec3::ZERO, 0.7, patches.into_iter());
        let xs: Vec<f32> = sources.iter().map(|s| s.x).collect();
        assert_eq!(xs, [40.0, 80.0, 120.0, 160.0]);
    }

    #[test]
    fn the_pillar_stands_one_unit_tall_and_fades_out_at_both_ends() {
        let mesh = pillar_mesh();
        let Some(colors) = mesh
            .attribute(Mesh::ATTRIBUTE_COLOR)
            .and_then(|values| match values {
                bevy::mesh::VertexAttributeValues::Float32x4(colors) => Some(colors.clone()),
                _ => None,
            })
        else {
            panic!("colors");
        };
        assert_eq!(colors.first().map(|c| c[3]), Some(0.0));
        assert_eq!(colors.last().map(|c| c[3]), Some(0.0));
        assert!(colors.iter().any(|c| c[3] > 0.6));
    }
}
