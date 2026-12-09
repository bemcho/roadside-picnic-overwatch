//! Small traces left by a ghost, a wet heat patch, a grinder and a bald.

use std::f32::consts::{PI, TAU};

use bevy::camera::visibility::VisibilityRange;
use bevy::gltf::GltfMaterial;
use bevy::light::NotShadowCaster;
use bevy::pbr::gltf::standard_material_from_gltf_material;
use bevy::prelude::*;
use gt_atmos::Atmos;

use super::{Anomaly, AnomalyKind, Cycle, air_lump, phase, smooth_mesh};
use crate::assets::zone::ZoneProp;
use crate::world::{Terrain, Weather, WorldClock, detail_range, lattice_hash};

const LEAVES: u32 = 12;
const WISPS: u32 = 3;

#[derive(Component, Clone, Copy)]
pub(in crate::zone) enum Particle {
    Leaf { phase: f32, radius: f32 },
    Steam { phase: f32, foot: Vec3 },
}

impl Particle {
    fn pose(self, time: f32, ghost_active: bool, wetness: f32) -> Option<Transform> {
        match self {
            Self::Leaf { phase, radius } if ghost_active => {
                let angle = phase * TAU + time * (2.8 + phase);
                let up = (phase + time * 0.38).fract();
                let out = Vec2::from_angle(angle) * radius * (0.18 + 0.44 * up);
                Some(
                    Transform::from_translation(out.extend(0.25 + up * 3.2).xzy()).with_rotation(
                        Quat::from_euler(
                            EulerRot::YXZ,
                            -angle,
                            (8.0 * time + phase * TAU).sin(),
                            3.1 * time + phase,
                        ),
                    ),
                )
            }
            Self::Steam { phase, foot } if wetness > 0.04 => {
                let age = (phase + time * 0.41).fract();
                let swell = (PI * age).sin() * wetness.sqrt();
                let drift = Vec3::new(0.13 * age, 0.26 + 1.7 * age, 0.10 * age);
                Some(
                    Transform::from_translation(foot + drift)
                        .with_scale(swell * Vec3::new(0.44, 1.1 + age, 0.44)),
                )
            }
            _ => None,
        }
    }
}

fn scraps(terrain: &Terrain, anomaly: &Anomaly, feet: Vec3) -> Vec<Transform> {
    let squash = match anomaly.kind {
        AnomalyKind::MosquitoBald => 0.08,
        AnomalyKind::MeatGrinder => 1.0,
        _ => return Vec::new(),
    };
    let seed = i32::from(anomaly.index);
    let extent = anomaly.footprint();
    (0..4)
        .filter_map(|piece| {
            let roll = |n: u32| lattice_hash(seed, piece, 0xD2AF_2150 + n);
            let bearing = Vec2::from_angle(TAU * (piece as f32 + 0.6 * roll(0)) / 4.0);
            let offset = bearing * extent.reach_toward(bearing) * (0.20 + 0.52 * roll(1));
            let at = feet.xz() + offset;
            if terrain.water_depth_at(at.x, at.y) > 0.04 {
                return None;
            }
            let heading = Quat::from_rotation_y(offset.x.atan2(offset.y) + (roll(2) - 0.5) * 1.7);
            let y = terrain.mesh_height_at(at);
            let across = terrain.mesh_height_at(at + 0.5 * Vec2::X)
                - terrain.mesh_height_at(at - 0.5 * Vec2::X);
            let along = terrain.mesh_height_at(at + 0.5 * Vec2::Y)
                - terrain.mesh_height_at(at - 0.5 * Vec2::Y);
            let normal = Vec3::new(-across, 1.0, -along).normalize();
            let scale = 0.66 + 0.43 * roll(3);
            Some(
                Transform::from_translation(offset.extend(y - feet.y + 0.025).xzy())
                    .with_rotation(Quat::from_rotation_arc(Vec3::Y, normal) * heading)
                    .with_scale(Vec3::new(scale, scale * squash, scale)),
            )
        })
        .collect()
}

struct ParticleLooks {
    leaf: Handle<Mesh>,
    paper: Handle<StandardMaterial>,
    steam: Handle<Mesh>,
    mist: Handle<StandardMaterial>,
}

struct ScrapLook {
    near: Handle<Mesh>,
    far: Handle<Mesh>,
    paint: Handle<StandardMaterial>,
}

impl ScrapLook {
    fn new(
        server: &AssetServer,
        paints: &Assets<GltfMaterial>,
        materials: &mut Assets<StandardMaterial>,
    ) -> Self {
        let model = ZoneProp::MetalScrap.model();
        let (near, paint) = crate::assets::load_single_primitive(server, model.near);
        let far = server.load(crate::assets::zone::far_mesh(
            model.far.expect("scrap far tier"),
        ));
        let paint = paints
            .get(&paint)
            .expect("metal debris preloads before the Zone opens");
        Self {
            near,
            far,
            paint: materials.add(standard_material_from_gltf_material(paint)),
        }
    }

    fn spawn(&self, commands: &mut Commands, parent: Entity, pose: Transform) {
        let near = commands
            .spawn((
                Mesh3d(self.near.clone()),
                MeshMaterial3d(self.paint.clone()),
                pose,
                VisibilityRange {
                    end_margin: 22.0..26.0,
                    ..default()
                },
                ChildOf(parent),
            ))
            .id();
        commands.spawn((
            Mesh3d(self.far.clone()),
            MeshMaterial3d(self.paint.clone()),
            Transform::IDENTITY,
            VisibilityRange {
                start_margin: 22.0..26.0,
                ..detail_range(65.0, 8.0)
            },
            ChildOf(near),
        ));
    }
}

impl ParticleLooks {
    fn new(meshes: &mut Assets<Mesh>, materials: &mut Assets<StandardMaterial>) -> Self {
        let leaf = meshes.add(smooth_mesh(
            vec![
                [0.0, 0.036, 0.0],
                [0.0, 0.0, -0.11],
                [0.066, 0.0, -0.050],
                [0.054, -0.009, 0.050],
                [-0.01, 0.014, 0.15],
                [-0.072, 0.0, 0.043],
                [-0.064, 0.009, -0.043],
            ],
            vec![0, 1, 2, 0, 2, 3, 0, 3, 4, 0, 4, 5, 0, 5, 6, 0, 6, 1],
        ));
        let paper = materials.add(StandardMaterial {
            base_color: Color::srgb(0.49, 0.30, 0.12),
            perceptual_roughness: 0.9,
            cull_mode: None,
            double_sided: true,
            ..default()
        });
        let steam = meshes.add(air_lump(0.56, 1.0, 4.0));
        let mist = materials.add(StandardMaterial {
            base_color: Color::srgba(0.74, 0.79, 0.78, 0.18),
            perceptual_roughness: 1.0,
            alpha_mode: AlphaMode::Blend,
            ..default()
        });
        Self {
            leaf,
            paper,
            steam,
            mist,
        }
    }
}

#[derive(Default)]
pub(in crate::zone) struct Tells {
    particles: Option<ParticleLooks>,
    scrap: Option<ScrapLook>,
}

pub(in crate::zone) fn dress_weathered(
    mut commands: Commands,
    terrain: Res<Terrain>,
    (server, paints): (Res<AssetServer>, Res<Assets<GltfMaterial>>),
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut looks: Local<Tells>,
    anomalies: Query<(Entity, &Anomaly, &Transform), Added<Anomaly>>,
) {
    for (entity, anomaly, pose) in &anomalies {
        // A hidden ghost has no leaves in its air either.
        if !super::shows_tell(anomaly.kind, anomaly.index) {
            continue;
        }
        let feet = pose.translation;
        match anomaly.kind {
            AnomalyKind::MerryGhost | AnomalyKind::HeatPatch => {
                let looks = looks
                    .particles
                    .get_or_insert_with(|| ParticleLooks::new(&mut meshes, &mut materials));
                let leaf = anomaly.kind == AnomalyKind::MerryGhost;
                let count = if leaf { LEAVES } else { WISPS };
                let footprint = anomaly.footprint();
                for i in 0..count {
                    let phase = (i as f32 + 0.35) / count as f32;
                    let bearing = Vec2::from_angle(TAU * phase);
                    let (particle, mesh, material) = if leaf {
                        (
                            Particle::Leaf {
                                phase,
                                radius: footprint.reach_toward(bearing),
                            },
                            looks.leaf.clone(),
                            looks.paper.clone(),
                        )
                    } else {
                        let offset = bearing * footprint.reach_toward(bearing) * 0.46;
                        let y = terrain.mesh_height_at(feet.xz() + offset);
                        (
                            Particle::Steam {
                                phase,
                                foot: offset.extend(y - feet.y).xzy(),
                            },
                            looks.steam.clone(),
                            looks.mist.clone(),
                        )
                    };
                    commands.spawn((
                        particle,
                        Mesh3d(mesh),
                        MeshMaterial3d(material),
                        Transform::IDENTITY,
                        Visibility::Hidden,
                        NotShadowCaster,
                        ChildOf(entity),
                    ));
                }
            }
            AnomalyKind::MosquitoBald | AnomalyKind::MeatGrinder => {
                let look = looks
                    .scrap
                    .get_or_insert_with(|| ScrapLook::new(&server, &paints, &mut materials));
                for pose in scraps(&terrain, anomaly, feet) {
                    look.spawn(&mut commands, entity, pose);
                }
            }
            _ => (),
        }
    }
}

pub(in crate::zone) fn animate_weathered(
    time: Res<Time>,
    weather: Res<Weather>,
    clock: Res<WorldClock>,
    atmos: Res<Atmos>,
    anomalies: Query<&Cycle>,
    mut particles: Query<(&Particle, &ChildOf, &mut Transform, &mut Visibility)>,
) {
    let now = time.elapsed_secs();
    let wetness = atmos.ground_wetness(&weather, &clock);
    for (&particle, parent, mut pose, mut visibility) in &mut particles {
        let active = matches!(particle, Particle::Leaf { .. })
            && anomalies
                .get(parent.parent())
                .is_ok_and(|cycle| !phase(cycle, now).calm);
        if let Some(next) = particle.pose(now, active, wetness) {
            *pose = next;
            visibility.set_if_neq(Visibility::Inherited);
        } else {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dead_leaf_circles_when_the_ghost_whirls_and_falls_quiet_with_it() {
        let leaf = Particle::Leaf {
            phase: 0.2,
            radius: 3.5,
        };
        assert!(leaf.pose(0.0, false, 1.0).is_none());
        let first = leaf.pose(0.0, true, 0.0).expect("a leaf in the devil");
        let second = leaf.pose(0.35, true, 0.0).expect("a leaf still circling");
        assert!(first.translation.y > 0.1 && second.translation.y > 0.1);
        assert!((first.translation.xz() - second.translation.xz()).length() > 0.15);
        assert!(second.translation.xz().length() < 3.5);
    }

    #[test]
    // A ghost whose row hides its tell has no leaves in its air; one that
    // keeps it has them.
    fn a_hidden_ghost_has_no_leaves() {
        use crate::zone::tells::shows_tell;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<GltfMaterial>()
            .insert_resource(Terrain::new())
            .add_systems(Update, dress_weathered);
        let ghost = AnomalyKind::MerryGhost;
        let row = |shown| (41..).find(|&index| shows_tell(ghost, index) == shown);
        let [kept, hidden] = [true, false].map(|shown| {
            let index = row(shown).expect("both occur");
            app.world_mut()
                .spawn((Anomaly::new(ghost, index), Transform::default()))
                .id()
        });
        app.update();
        let leaves = |app: &App, entity| {
            app.world()
                .get::<Children>(entity)
                .map_or(0, |children| children.len())
        };
        assert_eq!(leaves(&app, kept), LEAVES as usize);
        assert_eq!(leaves(&app, hidden), 0);
    }

    #[test]
    fn heated_rainwater_rises_in_a_wisp_but_dry_heat_does_not_steam() {
        let steam = Particle::Steam {
            foot: Vec3::new(0.7, 0.2, 0.4),
            phase: 0.2,
        };
        assert!(steam.pose(0.0, false, 0.0).is_none());
        let first = steam.pose(0.0, false, 1.0).expect("a damp patch steams");
        let later = steam.pose(0.8, false, 1.0).expect("the wisp rises");
        assert!(later.translation.y > first.translation.y + 0.1);
        let drying = steam.pose(0.8, false, 0.3).expect("a weaker wisp");
        assert!(drying.scale.length() < later.scale.length());
    }

    #[test]
    fn scraps_show_the_balds_pressure_and_grinders_wrings_on_the_ground() {
        let terrain = Terrain::new();
        let at = Vec2::new(65.0, -629.0);
        let feet = at.extend(terrain.mesh_height_at(at)).xzy();
        let bald = Anomaly::new(AnomalyKind::MosquitoBald, 8);
        let grinder = Anomaly::new(AnomalyKind::MeatGrinder, 8);
        let flat = scraps(&terrain, &bald, feet);
        let bent = scraps(&terrain, &grinder, feet);
        assert!((2..=5).contains(&flat.len()));
        assert!((2..=5).contains(&bent.len()));
        assert!(flat.iter().all(|pose| pose.scale.y < 0.15 * pose.scale.x));
        assert!(bent.iter().all(|pose| pose.scale.y > 0.5 * pose.scale.x));
        for pose in flat.into_iter().chain(bent) {
            let at = (pose.translation + feet).xz();
            let ground = terrain.mesh_height_at(at);
            assert!((pose.translation.y + feet.y - ground).abs() < 0.1);
        }
        let ghost = Anomaly::new(AnomalyKind::MerryGhost, 8);
        assert!(scraps(&terrain, &ghost, feet).is_empty());
    }
}
