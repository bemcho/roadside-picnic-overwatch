//! Columns of vapor rising from heat patches and burning fluff. The bigger
//! the patch and the more humid the air, the more and the taller and wider
//! the pillars. Burning fluff under fog thickens the ground fog over its
//! footprint into dense vapor (`VaporFog`, the fog pass's local sources), with
//! no clean fog line; a heat patch covers no fog.
//!
//! Only one heat patch in three keeps its pillars; the others stand one to
//! four small pet clouds instead (`Cloud`, `clouds.rs`), which show in clear
//! air too.

mod clouds;

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::super::anomalies::{Anomaly, AnomalyKind, Cycle, phase};
use crate::assets::gpu_scans::{GpuTier, TierLevel};
use crate::player::PlayerCamera;
use crate::world::{VAPOR_SOURCES, VaporFog, Weather, WorldClock, fog_tendency, lattice_hash};

pub(in crate::zone) use clouds::drift_clouds;

/// The most pillars one patch may stand, by GPU tier.
const fn pillar_cap(level: TierLevel) -> usize {
    match level {
        TierLevel::Modest => 3,
        TierLevel::Strong => 5,
        // Ultra keeps the existing effect.
        TierLevel::Exceptional | TierLevel::Ultra => 7,
    }
}

#[test]
fn pillar_caps_preserve_the_existing_effect() {
    assert_eq!(pillar_cap(TierLevel::Modest), 3);
    assert_eq!(pillar_cap(TierLevel::Strong), 5);
    assert_eq!(pillar_cap(TierLevel::Exceptional), 7);
    assert_eq!(pillar_cap(TierLevel::Ultra), 7);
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

/// A heat patch that stands small pet clouds in place of pillars.
#[derive(Component)]
pub(in crate::zone) struct Cloud;

/// Whether the heat patch at row `index` keeps its pillars: one in three,
/// counted among the heat rows (`heat`: every one's row) in row order, so
/// appended rows never change an earlier pick. It is the rank the plain
/// rows share (`influence::plain_rows`, `rank % 3 == 2`): a plain patch has
/// no soil look, so it keeps its pillars and is never only a cloud.
fn keeps_pillars(index: u16, heat: impl IntoIterator<Item = u16>) -> bool {
    heat.into_iter().filter(|&row| row < index).count() % 3 == 2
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

/// The meshes and materials `dress_vapor` makes once and shares.
#[derive(Default)]
pub(in crate::zone) struct Looks {
    pillar: Option<(Handle<Mesh>, Handle<StandardMaterial>)>,
    cloud: Option<clouds::CloudLook>,
}

/// Stands the most pillars a heat patch or burning fluff can show in its
/// footprint; `raise_vapor` shows as many as the air allows. A heat patch
/// that does not keep its pillars is marked a `Cloud` and stands its small
/// clouds instead.
pub(in crate::zone) fn dress_vapor(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut looks: Local<Looks>,
    tier: Option<Res<GpuTier>>,
    anomalies: Query<(Entity, &Anomaly), Added<Anomaly>>,
    every: Query<&Anomaly>,
) {
    if anomalies.is_empty() {
        return;
    }
    // Once, as the Zone is raised: every heat row, for the pick.
    let heat: Vec<u16> = every
        .iter()
        .filter(|anomaly| anomaly.kind == AnomalyKind::HeatPatch)
        .map(|anomaly| anomaly.index)
        .collect();
    let cap = pillar_cap(tier.map_or(TierLevel::default(), |tier| tier.level()));
    for (entity, anomaly) in &anomalies {
        if !steams(anomaly.kind) {
            continue;
        }
        if anomaly.kind == AnomalyKind::HeatPatch
            && !keeps_pillars(anomaly.index, heat.iter().copied())
        {
            commands.entity(entity).insert(Cloud);
            let look = looks
                .cloud
                .get_or_insert_with(|| clouds::cloud_look(&mut meshes, &mut materials));
            clouds::stand_clouds(&mut commands, entity, anomaly, look);
            continue;
        }
        let (mesh, material) = looks
            .pillar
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
    anomalies: Query<(&Anomaly, &Cycle, &Children), Without<Cloud>>,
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

/// One patch that may thicken the fog: where it is and how big.
pub(super) struct Patch {
    pub at: Vec3,
    pub radius: f32,
}

/// The patches nearest the camera that thicken the fog, as the fog pass's
/// sources: (x, z, radius, strength). A patch gone calm is not one. The dense
/// vapor spills a little past the footprint.
pub(super) fn vapor_sources(
    camera: Vec3,
    tendency: f32,
    patches: impl Iterator<Item = Patch>,
) -> VaporFog {
    let mut near: Vec<(f32, Vec4)> = patches
        .map(|patch| {
            let source = Vec4::new(
                patch.at.x,
                patch.at.z,
                patch.radius * 1.15,
                vapor_strength(tendency, patch.radius),
            );
            (patch.at.xz().distance(camera.xz()), source)
        })
        .filter(|(distance, source)| *distance < FOG_REACH && source.w > 0.0)
        .collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut fog = VaporFog::default();
    for (slot, (_, source)) in near.into_iter().take(VAPOR_SOURCES).enumerate() {
        fog.sources[slot] = source;
    }
    fog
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
        .filter(|(anomaly, cycle, _)| {
            anomaly.kind == AnomalyKind::BurningFluff && !phase(cycle, t).calm
        })
        .map(|(anomaly, _, at)| Patch {
            at: at.translation(),
            radius: anomaly.radius,
        });
    *fog = vapor_sources(camera.translation(), tendency, patches);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Terrain;
    use crate::zone::anomalies::{Placement, placements};
    use crate::zone::influence::plain_rows;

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

    fn pillared(at: Vec3, radius: f32) -> Patch {
        Patch { at, radius }
    }

    #[test]
    fn under_fog_a_patch_thickens_the_fog_and_in_clear_air_it_does_not() {
        let patch = || [pillared(Vec3::new(100.0, 0.0, 50.0), 12.0)].into_iter();
        let camera = Vec3::new(90.0, 2.0, 50.0);
        let clear = vapor_sources(camera, 0.0, patch());
        assert_eq!(clear, VaporFog::default(), "no fog, no dense vapor");
        let fogged = vapor_sources(camera, 0.7, patch()).sources;
        assert_eq!(fogged[0].xy(), Vec2::new(100.0, 50.0));
        assert!(fogged[0].z >= 12.0, "it covers the footprint");
        assert!(fogged[0].w > 0.9, "dense: {}", fogged[0].w);
        assert_eq!(fogged[1], Vec4::ZERO);
        let small = vapor_sources(camera, 0.7, [pillared(Vec3::ZERO, 5.0)].into_iter()).sources;
        assert!(
            small[0].w < fogged[0].w && small[0].w > 0.0,
            "less, not none"
        );
    }

    #[test]
    fn the_fog_pass_gets_the_nearest_patches_only() {
        let patches: Vec<Patch> = (1..=6)
            .map(|i| pillared(Vec3::new(40.0 * i as f32, 0.0, 0.0), 12.0))
            .chain([pillared(Vec3::new(5_000.0, 0.0, 0.0), 12.0)])
            .collect();
        let sources = vapor_sources(Vec3::ZERO, 0.7, patches.into_iter()).sources;
        let xs: Vec<f32> = sources.iter().map(|s| s.x).collect();
        assert_eq!(xs, [40.0, 80.0, 120.0, 160.0]);
    }

    /// The heat rows of the real table: their row ids, in order.
    fn heat_rows() -> (Vec<Placement>, Vec<u16>) {
        let rows = placements(&Terrain::new());
        let heat = (0..rows.len())
            .filter(|&id| rows[id].kind == AnomalyKind::HeatPatch)
            .map(|id| id as u16)
            .collect();
        (rows, heat)
    }

    fn pillared_rows(heat: &[u16]) -> Vec<u16> {
        heat.iter()
            .copied()
            .filter(|&row| keeps_pillars(row, heat.iter().copied()))
            .collect()
    }

    #[test]
    fn one_heat_row_in_three_keeps_its_pillars() {
        let (_, heat) = heat_rows();
        assert!(heat.len() > 30, "{} heat rows", heat.len());
        let kept = pillared_rows(&heat);
        let third: Vec<u16> = heat.iter().copied().skip(2).step_by(3).collect();
        assert_eq!(kept, third, "every third heat row, by position");
    }

    #[test]
    fn appended_rows_never_change_an_earlier_pick() {
        let (_, heat) = heat_rows();
        let before = pillared_rows(&heat);
        let mut longer = heat.clone();
        let last = heat.last().copied().unwrap_or_default();
        longer.extend([last + 40, last + 41, last + 42, last + 43]);
        let after: Vec<u16> = pillared_rows(&longer)
            .into_iter()
            .filter(|row| heat.contains(row))
            .collect();
        assert_eq!(before, after);
    }

    #[test]
    fn the_clouded_rows_are_never_the_plain_rows() {
        let (rows, heat) = heat_rows();
        let plain = plain_rows(&rows);
        for &row in &heat {
            if plain[usize::from(row)] {
                assert!(keeps_pillars(row, heat.iter().copied()), "row {row}");
            }
        }
        assert!(heat.iter().any(|&row| plain[usize::from(row)]));
    }

    /// Dresses one `kind` anomaly as row `before`, after `before` heat rows
    /// (so a heat patch there ranks `before` among the heat rows).
    fn dressed_vapor(kind: AnomalyKind, before: u16) -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .add_systems(Update, dress_vapor);
        for row in 0..before {
            app.world_mut()
                .spawn(Anomaly::new(AnomalyKind::HeatPatch, row));
        }
        let entity = app
            .world_mut()
            .spawn((Anomaly::new(kind, before), Transform::default()))
            .id();
        app.update();
        (app, entity)
    }

    fn pillars_of(app: &mut App, entity: Entity) -> usize {
        let world = app.world_mut();
        let children: Vec<Entity> = world
            .get::<Children>(entity)
            .map(|children| children.to_vec())
            .unwrap_or_default();
        children
            .into_iter()
            .filter(|&child| world.get::<Pillar>(child).is_some())
            .count()
    }

    #[test]
    fn a_clouded_patch_stands_no_pillar_and_a_pillared_one_does() {
        let (mut app, clouded) = dressed_vapor(AnomalyKind::HeatPatch, 3); // rank 3: clouded
        assert_eq!(pillars_of(&mut app, clouded), 0);
        assert!(app.world().get::<Cloud>(clouded).is_some());
        let kids = app
            .world()
            .get::<Children>(clouded)
            .map_or(0, |kids| kids.len());
        assert_eq!(
            kids,
            clouds::cloud_count(Anomaly::new(AnomalyKind::HeatPatch, 3).radius)
        );
        let (mut app, kept) = dressed_vapor(AnomalyKind::HeatPatch, 2); // rank 2: keeps pillars
        assert_eq!(pillars_of(&mut app, kept), pillar_cap(TierLevel::default()));
        assert!(app.world().get::<Cloud>(kept).is_none());
    }

    #[test]
    fn burning_fluff_keeps_its_pillars_whatever_its_row() {
        for row in [3, 4, 5] {
            let (mut app, fluff) = dressed_vapor(AnomalyKind::BurningFluff, row);
            assert_eq!(
                pillars_of(&mut app, fluff),
                pillar_cap(TierLevel::default())
            );
            assert!(app.world().get::<Cloud>(fluff).is_none());
        }
    }

    #[test]
    fn burning_fluff_feeds_the_fog_pass_and_a_heat_patch_does_not() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Weather {
                fog: 1.0,
                ..default()
            })
            .insert_resource(WorldClock::default())
            .init_resource::<VaporFog>()
            .add_systems(Update, feed_vapor_fog);
        app.world_mut()
            .spawn((PlayerCamera, GlobalTransform::default()));
        let heat = Anomaly::new(AnomalyKind::HeatPatch, 5);
        let fluff = Anomaly::new(AnomalyKind::BurningFluff, 6);
        let radius = fluff.radius;
        for (anomaly, x) in [(heat, 5.0), (fluff, 10.0)] {
            app.world_mut().spawn((
                anomaly,
                Cycle::default(),
                GlobalTransform::from(Transform::from_xyz(x, 0.0, 0.0)),
            ));
        }
        app.update();
        let fog = app.world().resource::<VaporFog>();
        let strength = vapor_strength(1.0, radius);
        assert!(strength > 0.0);
        assert_eq!(
            fog.sources[0],
            Vec4::new(10.0, 0.0, radius * 1.15, strength)
        );
        assert_eq!(fog.sources[1], Vec4::ZERO, "the heat patch took no slot");
    }

    #[test]
    fn fluff_and_pillared_patches_keep_their_fog_strengths() {
        // Literals, so a change to the curve shows: clear air gives none,
        // a thick fog gives a big patch 1 and a small one half.
        assert_eq!(vapor_strength(0.0, 12.0), 0.0);
        assert_eq!(vapor_strength(0.7, 12.0), 1.0);
        // 4 m is below the clamp (4/12 = 0.33 -> 0.5), 24 m above it (-> 1.0), 9 m on the ratio itself.
        assert_eq!(vapor_strength(0.7, 4.0), 0.5);
        assert_eq!(vapor_strength(0.7, 9.0), 0.75);
        assert_eq!(vapor_strength(0.7, 24.0), 1.0);
        let fluff = || pillared(Vec3::new(10.0, 0.0, 0.0), 12.0);
        let fog = vapor_sources(Vec3::ZERO, 0.0, [fluff()].into_iter());
        assert_eq!(fog, VaporFog::default(), "pillars: no fog, no vapor");
        let fog = vapor_sources(Vec3::ZERO, 0.7, [fluff()].into_iter());
        assert_eq!(fog.sources[0].w, 1.0);
        let small = vapor_sources(Vec3::ZERO, 0.7, [pillared(Vec3::X, 4.0)].into_iter());
        assert_eq!(small.sources[0].w, 0.5);
    }

    /// The rows below row 151 that keep their pillars: the plain heat rows
    /// (`PINNED` in `zone/influence.rs`), written out. Kept equal to `PINNED`'s HeatPatch rows by hand and
    /// never derived from the code (`keeps_pillars`): a change to either must show here.
    const PILLARED_BELOW_151: [u16; 12] = [82, 85, 88, 96, 106, 111, 117, 121, 129, 141, 147, 150];

    #[test]
    fn the_pillared_heat_rows_below_151_are_the_pinned_ones() {
        let (_, heat) = heat_rows();
        let below: Vec<u16> = pillared_rows(&heat)
            .into_iter()
            .filter(|&row| row < 151)
            .collect();
        assert_eq!(below, PILLARED_BELOW_151);
    }

    #[test]
    fn dressing_the_real_rows_clouds_exactly_the_heat_rows_not_every_third() {
        let (rows, heat) = heat_rows();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .add_systems(Update, dress_vapor);
        // Every row of every kind, interleaved as in the Zone.
        for (index, row) in rows.iter().enumerate() {
            app.world_mut().spawn((
                Anomaly {
                    kind: row.kind,
                    index: index as u16,
                    radius: row.radius,
                    shape: row.shape,
                },
                Transform::default(),
            ));
        }
        app.update();
        let world = app.world_mut();
        let mut clouded: Vec<u16> = world
            .query_filtered::<&Anomaly, With<Cloud>>()
            .iter(world)
            .map(|anomaly| anomaly.index)
            .collect();
        clouded.sort_unstable();
        let third: Vec<u16> = heat.iter().copied().skip(2).step_by(3).collect();
        let expected: Vec<u16> = heat
            .iter()
            .copied()
            .filter(|row| !third.contains(row))
            .collect();
        assert_eq!(clouded, expected);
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
