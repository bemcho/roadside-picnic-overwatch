//! The small clouds of a heat patch that keeps no pillars: one to four soft
//! puffs hovering about 2 m above the ground, bobbing and wandering in a
//! lazy loop like pets, never past the patch's outline. They do not shy from
//! the stalker. One shared mesh and material serve every cloud.

use std::f32::consts::TAU;

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use super::super::super::anomalies::{Anomaly, Cycle, phase};
use super::super::super::footprint::Footprint;
use super::Cloud;
use crate::player::PlayerCamera;
use crate::world::{Terrain, Weather, lattice_hash};

/// How high a cloud hovers over the ground under it (m).
pub(super) const CLOUD_HEIGHT: f32 = 2.0;
/// How far a cloud bobs up and down (m).
const BOB: f32 = 0.25;
/// How far a cloud's puffs reach from its middle (m): the clearance it keeps
/// from the outline.
pub(super) const CLOUD_MARGIN: f32 = 2.4;
/// Clouds farther than this from the camera (m) are hidden and not moved:
/// the ground under each is sampled only for the few near ones, not for all
/// of the map's clouds every frame.
const CLOUD_REACH: f32 = 300.0;
/// The most the wind pushes a cloud off its loop (m).
const WIND_DRIFT: f32 = 3.0;

/// How many clouds a patch of `radius` m stands: one on the smallest of the
/// Zone's heat patches (7 m) up to four on the largest (19 m).
pub(super) fn cloud_count(radius: f32) -> usize {
    match radius {
        r if r < 10.0 => 1,
        r if r < 13.0 => 2,
        r if r < 16.0 => 3,
        _ => 4,
    }
}

/// Where cloud `slot` of `count` floats over a patch at second `t`: its offset
/// from the patch's centre, a lazy loop about its own home, pushed downwind by
/// `wind` (m/s), and held inside the outline with `CLOUD_MARGIN` to spare.
pub(super) fn cloud_offset(
    footprint: &Footprint,
    slot: usize,
    count: usize,
    phase: f32,
    t: f32,
    wind: Vec2,
) -> Vec2 {
    let home = Vec2::from_angle(TAU * (slot as f32 + phase) / count as f32);
    let spread = footprint.reach_toward(home) - CLOUD_MARGIN;
    let around = TAU * phase;
    let lap = Vec2::new((0.11 * t + around).sin(), (0.083 * t + 2.0 * around).cos());
    let drift = (wind * 4.0).clamp_length_max(WIND_DRIFT);
    let wanted = home * spread * if count == 1 { 0.0 } else { 0.5 } + lap * spread * 0.4 + drift;
    hold_inside(footprint, wanted)
}

/// `at` pulled back inside the outline by the margin.
fn hold_inside(footprint: &Footprint, at: Vec2) -> Vec2 {
    let room = (footprint.reach_toward(at) - CLOUD_MARGIN).max(0.0);
    at.clamp_length_max(room)
}

/// A cloud's height over the ground under it at second `t` (m).
pub(super) fn cloud_lift(phase: f32, t: f32) -> f32 {
    CLOUD_HEIGHT + BOB * (0.4 * t + phase * TAU).sin()
}

/// One small cloud of a patch: its slot, its place in the patch's count and a
/// phase that sets its loop and bob apart from the others.
#[derive(Component)]
pub(in crate::zone) struct PetCloud {
    slot: usize,
    count: usize,
    phase: f32,
}

/// A cloud's mesh, about 1 unit across: a few overlapping lobes, each of
/// three nested shells, so the density falls off softly toward the rim.
fn cloud_mesh() -> Mesh {
    const LOBES: [(Vec3, f32); 5] = [
        (Vec3::new(0.0, 0.0, 0.0), 1.0),
        (Vec3::new(0.8, -0.1, 0.2), 0.7),
        (Vec3::new(-0.7, 0.0, 0.3), 0.75),
        (Vec3::new(0.1, 0.2, -0.7), 0.65),
        (Vec3::new(0.0, 0.45, 0.0), 0.6),
    ];
    const SHELLS: [f32; 3] = [1.0, 0.72, 0.45];
    const RINGS: usize = 6;
    const SIDES: usize = 10;
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    let mut indices = Vec::new();
    for (centre, size) in LOBES {
        for shell in SHELLS {
            let base = positions.len() as u32;
            for ring in 0..=RINGS {
                let polar = std::f32::consts::PI * ring as f32 / RINGS as f32;
                for side in 0..SIDES {
                    let azimuth = TAU * side as f32 / SIDES as f32;
                    let unit = Vec3::new(
                        polar.sin() * azimuth.cos(),
                        polar.cos(),
                        polar.sin() * azimuth.sin(),
                    );
                    // A squashed puff, flatter than wide.
                    let at = centre * 0.55 + unit * Vec3::new(1.0, 0.7, 1.0) * 0.5 * size * shell;
                    positions.push(at.to_array());
                    colors.push([1.0, 1.0, 1.0, 0.17]);
                }
            }
            for ring in 0..RINGS as u32 {
                for side in 0..SIDES as u32 {
                    let a = base + ring * SIDES as u32 + side;
                    let b = base + ring * SIDES as u32 + (side + 1) % SIDES as u32;
                    let (c, d) = (a + SIDES as u32, b + SIDES as u32);
                    indices.extend([a, b, c, b, d, c]);
                }
            }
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

/// Lit like the pillars' vapor (so the day and the ground fog pass shade it),
/// with a faint warm glow of the heat that shows after dark.
fn cloud_material() -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgba(0.93, 0.95, 0.97, 1.0),
        emissive: LinearRgba::rgb(30.0, 14.0, 5.0),
        alpha_mode: AlphaMode::Blend,
        perceptual_roughness: 1.0,
        reflectance: 0.0,
        double_sided: true,
        cull_mode: None,
        ..default()
    }
}

/// The handles every cloud shares, made once.
pub(super) type CloudLook = (Handle<Mesh>, Handle<StandardMaterial>);

pub(super) fn cloud_look(
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) -> CloudLook {
    (meshes.add(cloud_mesh()), materials.add(cloud_material()))
}

/// Stands the clouds of a clouded heat patch: as many as its size gives.
pub(super) fn stand_clouds(
    commands: &mut Commands,
    patch: Entity,
    anomaly: &Anomaly,
    look: &CloudLook,
) {
    let count = cloud_count(anomaly.radius);
    let seed = i32::from(anomaly.index);
    for slot in 0..count {
        commands.spawn((
            PetCloud {
                slot,
                count,
                phase: lattice_hash(slot as i32, seed, 91),
            },
            Mesh3d(look.0.clone()),
            MeshMaterial3d(look.1.clone()),
            Transform::from_scale(Vec3::splat(3.0)),
            Visibility::Hidden,
            NotShadowCaster,
            ChildOf(patch),
        ));
    }
}

/// Floats each cloud over its patch: along its loop, 2 m over the ground
/// beneath it, hidden while the patch is calm or far from the camera.
pub(in crate::zone) fn drift_clouds(
    time: Res<Time>,
    weather: Res<Weather>,
    terrain: Res<Terrain>,
    cameras: Query<&GlobalTransform, With<PlayerCamera>>,
    patches: Query<(&Anomaly, &Cycle, &GlobalTransform, &Children), With<Cloud>>,
    mut clouds: Query<(&PetCloud, &mut Transform, &mut Visibility)>,
) {
    let Ok(camera) = cameras.single() else {
        return;
    };
    let t = time.elapsed_secs();
    for (anomaly, cycle, at, children) in &patches {
        let centre = at.translation();
        let hidden = phase(cycle, t).calm || centre.distance(camera.translation()) > CLOUD_REACH;
        let footprint = anomaly.footprint();
        for child in children {
            let Ok((cloud, mut pose, mut shown)) = clouds.get_mut(*child) else {
                continue;
            };
            shown.set_if_neq(if hidden {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            });
            if hidden {
                continue;
            }
            let offset = cloud_offset(
                &footprint,
                cloud.slot,
                cloud.count,
                cloud.phase,
                t,
                weather.wind,
            );
            let ground = terrain.height_at(centre.x + offset.x, centre.z + offset.y);
            pose.translation = Vec3::new(
                offset.x,
                ground + cloud_lift(cloud.phase, t) - centre.y,
                offset.y,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone::anomalies::{AnomalyKind, placements};

    /// Every heat patch of the real table: its footprint and radius.
    fn heat_patches() -> Vec<(Footprint, f32)> {
        placements(&Terrain::new())
            .iter()
            .filter(|row| row.kind == AnomalyKind::HeatPatch)
            .map(|row| (row.footprint(), row.radius))
            .collect()
    }

    #[test]
    fn the_smallest_heat_patch_gets_one_cloud_and_the_largest_four() {
        let radii: Vec<f32> = heat_patches().iter().map(|(_, radius)| *radius).collect();
        let smallest = radii.iter().copied().fold(f32::MAX, f32::min);
        let largest = radii.iter().copied().fold(0.0, f32::max);
        assert_eq!(cloud_count(smallest), 1, "{smallest} m");
        assert_eq!(cloud_count(largest), 4, "{largest} m");
        let mut last = 1;
        for step in 0..=100 {
            let count = cloud_count(5.0 + 0.2 * step as f32);
            assert!(
                (last..=4).contains(&count),
                "never fewer for a bigger patch"
            );
            last = count;
        }
    }

    #[test]
    fn every_cloud_stays_inside_its_patch_in_every_wind() {
        for (footprint, radius) in heat_patches() {
            let count = cloud_count(radius);
            for slot in 0..count {
                for phase in [0.0, 0.3, 0.77, 0.99] {
                    for wind in [
                        Vec2::ZERO,
                        Vec2::new(6.0, 0.0),
                        Vec2::new(-3.0, 9.0),
                        Vec2::new(0.0, -20.0),
                    ] {
                        for step in 0..400 {
                            let t = step as f32 * 7.3;
                            let offset = cloud_offset(&footprint, slot, count, phase, t, wind);
                            assert!(
                                footprint.edge(offset) <= -CLOUD_MARGIN + 0.01,
                                "{radius} m: {offset} at {t}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_cloud_wanders_instead_of_standing_still() {
        let footprint = Footprint::round(12.0);
        let a = cloud_offset(&footprint, 0, 2, 0.3, 0.0, Vec2::ZERO);
        let b = cloud_offset(&footprint, 0, 2, 0.3, 30.0, Vec2::ZERO);
        assert!(a.distance(b) > 1.0, "{a} {b}");
    }

    #[test]
    fn the_lift_bobs_around_two_metres() {
        for step in 0..500 {
            let lift = cloud_lift(0.4, step as f32 * 0.9);
            assert!((lift - CLOUD_HEIGHT).abs() <= BOB + 1e-4, "{lift}");
        }
    }

    #[test]
    fn the_system_floats_each_cloud_two_metres_over_the_ground_under_it() {
        let terrain = Terrain::new();
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Weather::default())
            .insert_resource(terrain.clone())
            .add_systems(Update, drift_clouds);
        let at = Vec3::new(-300.0, terrain.height_at(-300.0, 200.0), 200.0);
        app.world_mut().spawn((
            PlayerCamera,
            GlobalTransform::from(Transform::from_translation(at + Vec3::new(20.0, 10.0, 0.0))),
        ));
        let patch = app
            .world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::HeatPatch, 3),
                Cycle::default(),
                Cloud,
                GlobalTransform::from(Transform::from_translation(at)),
            ))
            .id();
        let look = (
            Handle::<Mesh>::default(),
            Handle::<StandardMaterial>::default(),
        );
        let mut commands = app.world_mut().commands();
        stand_clouds(
            &mut commands,
            patch,
            &Anomaly::new(AnomalyKind::HeatPatch, 3),
            &look,
        );
        app.world_mut().flush();
        app.update();
        app.update();
        let world = app.world_mut();
        let mut found = 0;
        let mut query = world.query::<(&PetCloud, &Transform, &ChildOf)>();
        let drawn: Vec<Vec3> = query
            .iter(world)
            .map(|(_, pose, _)| pose.translation)
            .collect();
        for local in drawn {
            let above = at.y + local.y - terrain.height_at(at.x + local.x, at.z + local.z);
            assert!((above - CLOUD_HEIGHT).abs() <= BOB + 0.01, "{above} m");
            found += 1;
        }
        assert_eq!(
            found,
            cloud_count(Anomaly::new(AnomalyKind::HeatPatch, 3).radius)
        );
    }

    #[test]
    fn clouds_far_from_the_camera_are_hidden_and_left_alone() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(Weather::default())
            .insert_resource(Terrain::new())
            .add_systems(Update, drift_clouds);
        app.world_mut().spawn((
            PlayerCamera,
            GlobalTransform::from(Transform::from_xyz(-300.0 + CLOUD_REACH + 50.0, 5.0, 200.0)),
        ));
        let anomaly = Anomaly::new(AnomalyKind::HeatPatch, 3);
        let patch = app
            .world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::HeatPatch, 3),
                Cycle::default(),
                Cloud,
                GlobalTransform::from(Transform::from_xyz(-300.0, 0.0, 200.0)),
            ))
            .id();
        let look = (
            Handle::<Mesh>::default(),
            Handle::<StandardMaterial>::default(),
        );
        let mut commands = app.world_mut().commands();
        stand_clouds(&mut commands, patch, &anomaly, &look);
        app.world_mut().flush();
        app.update();
        let world = app.world_mut();
        let mut query = world.query::<(&PetCloud, &Transform, &Visibility)>();
        let seen: Vec<(Vec3, Visibility)> = query
            .iter(world)
            .map(|(_, pose, shown)| (pose.translation, *shown))
            .collect();
        assert_eq!(seen.len(), cloud_count(anomaly.radius));
        for (at, shown) in seen {
            assert_eq!(shown, Visibility::Hidden);
            assert_eq!(at, Vec3::ZERO, "not moved, so no ground was sampled");
        }
    }
}
