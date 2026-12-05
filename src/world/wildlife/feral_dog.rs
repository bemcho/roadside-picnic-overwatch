//! The Mutt's authored Tripo skeleton and in-place walk.

use std::f32::consts::TAU;

use bevy::animation::AnimatedBy;
use bevy::gltf::Gltf;
use bevy::light::NotShadowCaster;
use bevy::mesh::{
    VertexAttributeValues,
    skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
};
use bevy::prelude::*;
use bevy::world_serialization::{WorldAsset, WorldAssetRoot, WorldInstanceReady};

use crate::assets::{self, PreloadedAssets};
use crate::states::InGamePhase;
use crate::world::terrain::MeshPatch;

use super::downed::Downed;
use super::looks::Colloid;
use super::movement::Wildlife;
use super::{Kind, Terrain, detail_range, rig};

const WALK_CLIP: &str = "preset:quadruped:walk";
const REST_LEAN: f32 = 0.03;
pub(super) const WALK_CYCLE_SECONDS: f32 = 2.6 / 3.0;
pub(super) const WALK_PACE: f32 = 0.72;
pub(super) const WALK_CYCLE_DISTANCE: f32 = WALK_CYCLE_SECONDS * WALK_PACE;

#[derive(Resource, Clone)]
pub(in crate::world) struct DogLook {
    pub(super) scene: Handle<WorldAsset>,
    pub(super) graph: Handle<AnimationGraph>,
    pub(super) walk: AnimationNodeIndex,
}

#[derive(Component)]
pub(in crate::world) struct DogModel;

#[derive(Component)]
pub(in crate::world) struct DogAnimator {
    owner: Entity,
    model: Entity,
    previous: Vec2,
    was_downed: bool,
    had_graph: bool,
}

pub(in crate::world) fn preload_dog(
    server: Res<AssetServer>,
    mut preloaded: ResMut<PreloadedAssets>,
) {
    let path = assets::FERAL_DOG;
    preloaded.0.extend([
        server.load::<Gltf>(path).untyped(),
        server
            .load::<WorldAsset>(GltfAssetLabel::Scene(0).from_asset(path))
            .untyped(),
        server
            .load::<AnimationClip>(GltfAssetLabel::Animation(0).from_asset(path))
            .untyped(),
    ]);
}

pub(in crate::world) fn prepare_dog(
    mut commands: Commands,
    server: Res<AssetServer>,
    files: Res<Assets<Gltf>>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
) {
    let file = server.load::<Gltf>(assets::FERAL_DOG);
    let file = files.get(&file).expect("the dog is preloaded");
    let scene = file.default_scene.clone().expect("the dog has a scene");
    let walk = file
        .named_animations
        .get(WALK_CLIP)
        .expect("the dog's walk is preloaded")
        .clone();
    let (graph, walk) = AnimationGraph::from_clip(walk);
    commands.insert_resource(DogLook {
        scene,
        graph: graphs.add(graph),
        walk,
    });
}

pub(super) fn spawn_dog(creature: &mut EntityCommands, look: &DogLook, distance: f32) {
    creature.with_children(|parts| {
        parts
            .spawn((
                DogModel,
                WorldAssetRoot(look.scene.clone()),
                Transform::from_rotation(Quat::from_rotation_y(Kind::Mutt.model().2)),
                detail_range(distance, 20.0),
            ))
            .observe(super::super::range_scene_meshes)
            .observe(attach_dog_animator);
    });
}

type DogSceneOwners<'w, 's> = (
    Query<'w, 's, &'static ChildOf, With<DogModel>>,
    Query<'w, 's, (&'static Wildlife, &'static Transform, Has<Downed>)>,
);

fn attach_dog_animator(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    look: Res<DogLook>,
    (models, animals): DogSceneOwners,
    children: Query<&Children>,
    mut players: Query<&mut AnimationPlayer>,
    meshes: Query<(), With<Mesh3d>>,
) {
    let Ok(parent) = models.get(ready.entity) else {
        return;
    };
    let owner = parent.parent();
    let Ok((motion, pose, downed)) = animals.get(owner) else {
        return;
    };
    for entity in children.iter_descendants(ready.entity) {
        if meshes.contains(entity) {
            commands.entity(entity).insert(NotShadowCaster);
        }
        let Ok(mut player) = players.get_mut(entity) else {
            continue;
        };
        player
            .play(look.walk)
            .repeat()
            .set_seek_time(motion.gait * WALK_CYCLE_SECONDS)
            .pause();
        commands.entity(entity).insert((
            AnimationGraphHandle(look.graph.clone()),
            DogAnimator {
                owner,
                model: ready.entity,
                previous: pose.translation.xz(),
                was_downed: downed,
                had_graph: true,
            },
        ));
    }
}

/// Playback follows actual accepted travel, not the mutant's intended speed.
pub(in crate::world) fn animate_dogs(
    time: Res<Time>,
    phase: Res<State<InGamePhase>>,
    look: Res<DogLook>,
    animals: Query<(&Wildlife, &Transform, Has<Downed>)>,
    mut animators: Query<(
        &mut DogAnimator,
        &mut AnimationPlayer,
        Has<AnimationGraphHandle>,
    )>,
) {
    let dt = time.delta_secs();
    for (mut animator, mut player, has_graph) in &mut animators {
        let Ok((motion, pose, downed)) = animals.get(animator.owner) else {
            continue;
        };
        let at = pose.translation.xz();
        let distance = at.distance(animator.previous);
        let was_downed = animator.was_downed;
        animator.previous = at;
        animator.was_downed = downed;
        let moving = *phase.get() == InGamePhase::Running
            && !downed
            && !was_downed
            && dt > 0.0
            && distance > 0.00001;
        if let Some(clip) = player.animation_mut(look.walk) {
            if has_graph && !downed && (!animator.had_graph || was_downed) {
                let travelled = if moving { distance } else { 0.0 };
                let gait = (motion.gait - travelled / WALK_CYCLE_DISTANCE).rem_euclid(1.0);
                clip.set_seek_time(gait * WALK_CYCLE_SECONDS);
            }
            if moving {
                clip.set_speed(distance / (dt * WALK_PACE)).resume();
            } else {
                clip.pause();
            }
        }
        animator.had_graph = has_graph;
    }
}

/// Samples one of the source clip's three identical 30 Hz gait cycles.
fn sample_gait(time: f32, values: &[f32; 26]) -> f32 {
    let key = (time.rem_euclid(WALK_CYCLE_SECONDS) * 30.0 - 1.0).clamp(0.0, 25.0);
    let first = key as usize;
    let next = (first + 1).min(values.len() - 1);
    values[first] + (values[next] - values[first]) * (key - first as f32)
}

/// The animated paws dip below the rest floor; lift their measured envelope.
fn ground_lift(time: f32) -> f32 {
    const LIFT: [f32; 26] = [
        0.00908, 0.01857, 0.02192, 0.02544, 0.02905, 0.03223, 0.03452, 0.03263, 0.02773, 0.02379,
        0.01996, 0.01178, 0.00939, 0.01269, 0.01923, 0.02441, 0.03000, 0.03529, 0.03712, 0.03513,
        0.03314, 0.02638, 0.01893, 0.01076, 0.00320, 0.00908,
    ];
    sample_gait(time, &LIFT)
}

/// Extra lift for the full attack brace, measured on the same posed mesh.
fn brace_lift(time: f32) -> f32 {
    const LIFT: [f32; 26] = [
        0.07804, 0.07330, 0.07214, 0.06816, 0.06327, 0.06019, 0.06120, 0.06231, 0.06514, 0.06885,
        0.06887, 0.07624, 0.07248, 0.05806, 0.05314, 0.05038, 0.04757, 0.04456, 0.04150, 0.03832,
        0.04948, 0.06482, 0.07746, 0.08462, 0.08986, 0.07804,
    ];
    sample_gait(time, &LIFT)
}

/// A small cyclic body shift fitted to the planted toes; it reduces, but
/// cannot eliminate, their differing stance speeds.
fn stance_shift(time: f32) -> f32 {
    let phase = time * TAU / WALK_CYCLE_SECONDS;
    let (sin, cos) = phase.sin_cos();
    let (double_sin, double_cos) = (2.0 * phase).sin_cos();
    -0.007_117 * sin + 0.004_119 * cos + 0.012_604 * double_sin + 0.015_030 * double_cos
}

/// Aligns the dog's foot plane to the local rendered terrain.
fn ground_tilt(front: f32, back: f32, right: f32, left: f32) -> Quat {
    let pitch = -(front - back).atan2(0.5).clamp(-0.5, 0.5);
    let roll = (right - left).atan2(0.5).clamp(-0.5, 0.5);
    Quat::from_euler(EulerRot::XYZ, pitch, 0.0, roll)
}

/// Applies the mutant's brace/lunge and the clip's measured ground offset
/// after Bevy evaluates its bones.
pub(in crate::world) fn pose_dogs(
    terrain: Res<Terrain>,
    look: Res<DogLook>,
    animals: Query<(&Wildlife, &Transform, Has<Downed>), Without<DogModel>>,
    animators: Query<(&DogAnimator, &AnimationPlayer)>,
    mut models: Query<&mut Transform, With<DogModel>>,
) {
    for (animator, player) in &animators {
        let Ok((motion, at, downed)) = animals.get(animator.owner) else {
            continue;
        };
        if downed {
            continue;
        }
        let (Ok(mut model), Some(clip)) =
            (models.get_mut(animator.model), player.animation(look.walk))
        else {
            continue;
        };
        let origin = at.translation.xz();
        let forward = (at.rotation * Vec3::Z).xz() * 0.25;
        let right = (at.rotation * Vec3::X).xz() * 0.25;
        let height = |offset| terrain.mesh_height_at(origin + offset);
        let slope = ground_tilt(
            height(forward),
            height(-forward),
            height(right),
            height(-right),
        );
        let mut body = rig::carrier(motion);
        // The source's forepaws sit above its hind paws; pitch about the rear
        // contact instead of lifting the whole dog farther off the ground.
        let brace = (-motion.lunge).clamp(0.0, 1.0);
        body.translation.y += ground_lift(clip.seek_time()) + brace * brace_lift(clip.seek_time())
            - 0.23 * REST_LEAN.sin();
        let shift = stance_shift(clip.seek_time());
        body.translation.z += shift;
        body.translation.y += height((at.rotation * Vec3::Z).xz() * shift) - height(Vec2::ZERO);
        body.rotation = slope
            * body.rotation
            * Quat::from_rotation_x(REST_LEAN)
            * Quat::from_rotation_y(Kind::Mutt.model().2);
        *model = body;
    }
}

#[derive(Component)]
pub(in crate::world) struct WrungDog(Vec<(Entity, Quat)>);

/// The dog's long axis is +X in its source armature. Twist the front and
/// rear in opposing directions, caching the resulting local rotations so
/// paused and culled animation cannot repeatedly compound the bend.
pub(in crate::world) fn wring_dogs(
    mut commands: Commands,
    downed: Query<&Downed>,
    dogs: Query<(Entity, &DogAnimator, Option<&WrungDog>)>,
    children: Query<&Children>,
    mut joints: Query<(&AnimatedBy, &Name, &mut Transform)>,
) {
    for (entity, dog, frozen) in &dogs {
        let side = downed.get(dog.owner).ok().and_then(Downed::wring_side);
        match (side, frozen) {
            (None, Some(_)) => {
                commands.entity(entity).remove::<WrungDog>();
            }
            (Some(_), Some(frozen)) => {
                for &(joint, rotation) in &frozen.0 {
                    if let Ok((_, _, pose)) = joints.get_mut(joint) {
                        pose.map_unchanged(|pose| &mut pose.rotation)
                            .set_if_neq(rotation);
                    }
                }
            }
            (Some(side), None) => {
                let mut frozen = Vec::new();
                for joint in children.iter_descendants(entity) {
                    let Ok((by, name, mut pose)) = joints.get_mut(joint) else {
                        continue;
                    };
                    if by.0 != entity {
                        continue;
                    }
                    let rotation = match name.as_str() {
                        "tripo::Spine_0" => Quat::from_rotation_x(0.50 * side) * pose.rotation,
                        "tripo::Spine_1" => pose.rotation * Quat::from_rotation_y(0.27 * side),
                        "tripo::1_Left_Limb_0" | "tripo::1_Right_Limb_0" => {
                            Quat::from_rotation_x(-0.45 * side) * pose.rotation
                        }
                        _ => continue,
                    };
                    pose.rotation = rotation;
                    frozen.push((joint, rotation));
                }
                if !frozen.is_empty() {
                    commands.entity(entity).insert(WrungDog(frozen));
                }
            }
            (None, None) => {}
        }
    }
}

/// The frozen skinned surface, in owner space, and the ground beneath its fall.
#[derive(Component)]
pub(in crate::world) struct FallenDogGround {
    points: Vec<Vec3>,
    patch: Option<MeshPatch>,
    extent: f32,
    center: Vec2,
    rotation: Quat,
    scale: Vec3,
    resting_y: f32,
    skin_height: f32,
}

impl FallenDogGround {
    fn new(points: Vec<Vec3>, pose: &Transform, terrain: &Terrain) -> Self {
        // A bald stretches the body at most 1.3x across its local X axis.
        let extent = points
            .iter()
            .map(|point| point.length())
            .fold(0.0, f32::max)
            * pose.scale.abs().max_element()
            * 1.31
            + 0.05;
        let center = pose.translation.xz();
        let patch = terrain.sampled_mesh_patch(center - extent, center + extent);
        let mut ground = Self {
            points,
            patch,
            extent,
            center,
            rotation: pose.rotation,
            scale: pose.scale,
            resting_y: 0.0,
            skin_height: 0.0,
        };
        ground.measure(pose, terrain);
        ground
    }

    fn measure(&mut self, pose: &Transform, terrain: &Terrain) {
        let center = pose.translation.xz();
        if center != self.center {
            self.patch = terrain.sampled_mesh_patch(center - self.extent, center + self.extent);
        }
        let matrix = Mat4::from_scale_rotation_translation(
            pose.scale,
            pose.rotation,
            Vec3::new(center.x, 0.0, center.y),
        );
        let mut lowest = f32::INFINITY;
        let mut highest = f32::NEG_INFINITY;
        for point in &self.points {
            let point = matrix.transform_point3(*point);
            let height = self.patch.as_ref().map_or_else(
                || terrain.mesh_height_at(point.xz()),
                |patch| patch.height_at(point.xz()),
            );
            let clearance = point.y - height;
            lowest = lowest.min(clearance);
            highest = highest.max(clearance);
        }
        self.center = center;
        self.rotation = pose.rotation;
        self.scale = pose.scale;
        self.resting_y = 0.01 - lowest;
        self.skin_height = highest - lowest;
    }

    fn resting_height(&self, down: &Downed) -> f32 {
        let sink = down.sink_depth();
        let bottom = 0.01 - sink;
        // Leave exposed fur above the opaque heaving skin, with the underside
        // still below the material's wetting line even for a thin pose.
        let rise = (Colloid::WET_LINE + 0.12 - self.skin_height - bottom)
            .clamp(0.0, Colloid::WET_LINE - 0.06 - bottom);
        self.resting_y - sink + down.jelly_float() * rise
    }

    fn needs_measure(&self, pose: &Transform) -> bool {
        self.center != pose.translation.xz()
            || self.rotation != pose.rotation
            || self.scale != pose.scale
    }
}

type DogNodes<'w, 's> =
    Query<'w, 's, (&'static Transform, Option<&'static ChildOf>), Without<Wildlife>>;
type DogSkins<'w, 's> = Query<'w, 's, (&'static Mesh3d, &'static SkinnedMesh)>;
type FrozenScene<'w, 's> = (
    Query<'w, 's, &'static Children>,
    DogNodes<'w, 's>,
    DogSkins<'w, 's>,
    Res<'w, Assets<Mesh>>,
    Res<'w, Assets<SkinnedMeshInverseBindposes>>,
);

fn joint_in_owner(mut joint: Entity, owner: Entity, nodes: &DogNodes) -> Option<Mat4> {
    let mut matrix = Mat4::IDENTITY;
    while joint != owner {
        let (pose, parent) = nodes.get(joint).ok()?;
        matrix = pose.to_matrix() * matrix;
        joint = parent?.parent();
    }
    Some(matrix)
}

fn frozen_surface(
    animator: &DogAnimator,
    children: &Query<&Children>,
    nodes: &DogNodes,
    skins: &DogSkins,
    meshes: &Assets<Mesh>,
    bindposes: &Assets<SkinnedMeshInverseBindposes>,
) -> Option<Vec<Vec3>> {
    let mut points = Vec::new();
    for entity in children.iter_descendants(animator.model) {
        let Ok((mesh, skin)) = skins.get(entity) else {
            continue;
        };
        let bind = bindposes.get(&skin.inverse_bindposes)?;
        if bind.len() != skin.joints.len() {
            return None;
        }
        let matrices: Vec<_> = skin
            .joints
            .iter()
            .zip(bind.iter())
            .map(|(&joint, inverse)| Some(joint_in_owner(joint, animator.owner, nodes)? * *inverse))
            .collect::<Option<_>>()?;
        let mesh = meshes.get(&mesh.0)?;
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            return None;
        };
        let Some(VertexAttributeValues::Uint16x4(joints)) =
            mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX)
        else {
            return None;
        };
        let Some(VertexAttributeValues::Float32x4(weights)) =
            mesh.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT)
        else {
            return None;
        };
        if positions.len() != joints.len() || positions.len() != weights.len() {
            return None;
        }
        for ((&position, joints), weights) in positions.iter().zip(joints).zip(weights) {
            let point =
                joints
                    .iter()
                    .zip(weights)
                    .try_fold(Vec3::ZERO, |sum, (&joint, &weight)| {
                        Some(
                            sum + matrices
                                .get(joint as usize)?
                                .transform_point3(position.into())
                                * weight,
                        )
                    })?;
            points.push(point);
        }
    }
    (!points.is_empty()).then_some(points)
}

/// Ground the paused native skin as the owner tips or crushes. Once it lies
/// still, the measured surface and terrain are reused throughout the sink.
pub(in crate::world) fn ground_fallen_dogs(
    mut commands: Commands,
    terrain: Res<Terrain>,
    mut owners: Query<(&Downed, &mut Transform), With<Wildlife>>,
    mut dogs: Query<(Entity, &DogAnimator, Option<&mut FallenDogGround>)>,
    (children, nodes, skins, meshes, bindposes): FrozenScene,
) {
    for (entity, animator, ground) in &mut dogs {
        let Ok((down, mut pose)) = owners.get_mut(animator.owner) else {
            if ground.is_some() {
                commands.entity(entity).remove::<FallenDogGround>();
            }
            continue;
        };
        if let Some(mut ground) = ground {
            if ground.needs_measure(&pose) {
                ground.measure(&pose, &terrain);
            }
            pose.translation.y = ground.resting_height(down);
        } else if let Some(points) =
            frozen_surface(animator, &children, &nodes, &skins, &meshes, &bindposes)
        {
            let ground = FallenDogGround::new(points, &pose, &terrain);
            pose.translation.y = ground.resting_height(down);
            commands.entity(entity).insert(ground);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use bevy::app::AnimationSystems;
    use bevy::asset::AssetPlugin;
    use bevy::camera::visibility::{ViewVisibility, VisibilityRange};
    use bevy::ecs::system::RunSystemOnce;
    use bevy::gltf::{GltfMaterial, GltfPlugin};
    use bevy::image::{CompressedImageFormatSupport, CompressedImageFormats, ImagePlugin};
    use bevy::light::NotShadowCaster;
    use bevy::mesh::{
        MeshPlugin, VertexAttributeValues,
        skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
    };
    use bevy::pbr::gltf::standard_material_from_gltf_material;
    use bevy::time::TimeUpdateStrategy;
    use bevy::transform::TransformSystems;
    use bevy::world_serialization::WorldSerializationPlugin;

    use super::super::looks::{ColloidMaterial, Dressed, dress_bodies};
    use super::*;
    use crate::render::{SeenRigs, freeze_unseen_rigs, note_seen_rigs};
    use crate::states::InGamePhase;
    use crate::world::wildlife::{Downed, Route, Wildlife};

    fn route() -> Route {
        Route {
            center: Vec2::ZERO,
            radius: Vec2::ZERO,
            phase: 0.0,
            speed: 0.0,
        }
    }

    fn skinned_points(world: &mut World) -> Vec<(Vec3, Vec3)> {
        let mut meshes = world.query::<(&SkinnedMesh, &Mesh3d)>();
        let (skin, mesh) = meshes.single(world).unwrap();
        let binds = world
            .resource::<Assets<SkinnedMeshInverseBindposes>>()
            .get(&skin.inverse_bindposes)
            .unwrap();
        let joint_matrices: Vec<_> = skin
            .joints
            .iter()
            .zip(binds.iter())
            .map(|(&joint, inverse)| {
                world.get::<GlobalTransform>(joint).unwrap().to_matrix() * *inverse
            })
            .collect();
        let mesh = world.resource::<Assets<Mesh>>().get(&mesh.0).unwrap();
        let Some(VertexAttributeValues::Float32x3(positions)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("dog positions");
        };
        let Some(VertexAttributeValues::Uint16x4(joints)) =
            mesh.attribute(Mesh::ATTRIBUTE_JOINT_INDEX)
        else {
            panic!("dog joint indices");
        };
        let Some(VertexAttributeValues::Float32x4(weights)) =
            mesh.attribute(Mesh::ATTRIBUTE_JOINT_WEIGHT)
        else {
            panic!("dog skin weights");
        };
        let mut points = Vec::new();
        for ((&position, indices), weights) in positions.iter().zip(joints).zip(weights) {
            let point = indices
                .iter()
                .zip(weights)
                .fold(Vec3::ZERO, |sum, (&joint, &weight)| {
                    sum + joint_matrices[joint as usize]
                        .transform_point3(Vec3::from_array(position))
                        * weight
                });
            points.push((Vec3::from_array(position), point));
        }
        points
    }

    fn skinned_soles(world: &mut World) -> Vec<(Vec3, Vec3)> {
        skinned_points(world)
            .into_iter()
            .filter(|(rest, _)| rest.y < 0.045)
            .collect()
    }

    fn mesh_clearance(world: &mut World) -> f32 {
        let points = skinned_points(world);
        let terrain = world.resource::<Terrain>();
        points
            .into_iter()
            .map(|(_, point)| point.y - terrain.mesh_height_at(point.xz()))
            .fold(f32::INFINITY, f32::min)
    }

    fn a_steep_dry_ground(terrain: &Terrain) -> (Vec2, Vec2) {
        for x in (-1200..=600).step_by(12) {
            for z in (-1200..=1200).step_by(12) {
                let at = Vec2::new(x as f32 + 0.5, z as f32 + 0.5);
                let rise = |axis| {
                    (terrain.mesh_height_at(at + axis * 0.1)
                        - terrain.mesh_height_at(at - axis * 0.1))
                        / 0.2
                };
                let grade = Vec2::new(rise(Vec2::X), rise(Vec2::Y));
                if (0.42..0.48).contains(&grade.length())
                    && terrain.water_depth_at(at.x, at.y) < 0.08
                {
                    return (at, grade);
                }
            }
        }
        panic!("no 24-degree dry rendered slope");
    }

    fn paw_clearances(world: &mut World) -> [f32; 4] {
        let soles = skinned_soles(world);
        let terrain = world.resource::<Terrain>();
        let mut paws = [f32::INFINITY; 4];
        for (rest, point) in soles {
            let paw = usize::from(rest.x < 0.0) * 2 + usize::from(rest.z > 0.0);
            paws[paw] = paws[paw].min(point.y - terrain.mesh_height_at(point.xz()));
        }
        paws
    }

    fn toe_forward(world: &mut World, front: bool, left: bool) -> f32 {
        let soles = skinned_soles(world);
        let paw: Vec<_> = soles
            .into_iter()
            .filter(|(rest, _)| (rest.x > 0.0) == front && (rest.z < 0.0) == left)
            .collect();
        let mut forward: Vec<_> = paw.iter().map(|(rest, _)| rest.x).collect();
        forward.sort_by(f32::total_cmp);
        let q = (forward.len() - 1) as f32 * 0.8;
        let index = q as usize;
        let cutoff = forward[index] + (forward[index + 1] - forward[index]) * (q - index as f32);
        let mut toes: Vec<_> = paw
            .iter()
            .filter(|(rest, _)| rest.x >= cutoff)
            .map(|(_, point)| point.z)
            .collect();
        toes.sort_by(f32::total_cmp);
        let middle = toes.len() / 2;
        if toes.len() % 2 == 0 {
            (toes[middle - 1] + toes[middle]) * 0.5
        } else {
            toes[middle]
        }
    }

    #[test]
    fn bevy_loads_the_dogs_original_animated_skin_without_a_renderer() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            WorldSerializationPlugin,
            ImagePlugin::default(),
            MeshPlugin,
            TransformPlugin,
            bevy::animation::AnimationPlugin,
            GltfPlugin::default(),
        ))
        .insert_resource(CompressedImageFormatSupport(CompressedImageFormats::BC))
        .init_asset::<StandardMaterial>();
        app.finish();
        app.cleanup();
        let server = app.world().resource::<AssetServer>().clone();
        let handle = server.load::<Gltf>(assets::FERAL_DOG);
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            app.update();
            if server.is_loaded_with_dependencies(handle.id()) {
                break;
            }
            if let Some(bevy::asset::LoadState::Failed(error)) = server.get_load_state(handle.id())
            {
                panic!("dog GLB failed to load: {error}");
            }
            assert!(
                Instant::now() < deadline,
                "dog asset did not load: {:?}",
                server.get_load_states(handle.id())
            );
            std::thread::yield_now();
        }
        let file = app.world().resource::<Assets<Gltf>>().get(&handle).unwrap();
        let clip = file.named_animations.get(WALK_CLIP).unwrap().clone();
        let duration = app
            .world()
            .resource::<Assets<AnimationClip>>()
            .get(&clip)
            .unwrap()
            .duration();
        assert!((duration - 2.6).abs() < 0.0001);
        let scene_handle = file.default_scene.as_ref().unwrap().clone();
        let [material] = file.materials.as_slice() else {
            panic!("the Mutt fixture should have one authored material");
        };
        let skin_material = app
            .world()
            .resource::<Assets<GltfMaterial>>()
            .get(material)
            .expect("the authored Mutt material was loaded");
        // The PBR glTF extension normally converts and attaches this material.
        let skin_material = standard_material_from_gltf_material(skin_material);
        let scene = app
            .world()
            .resource::<Assets<WorldAsset>>()
            .get(&scene_handle)
            .unwrap();
        let players: Vec<_> = scene
            .world
            .iter_entities()
            .filter(|entity| entity.contains::<AnimationPlayer>())
            .map(|entity| entity.id())
            .collect();
        let skins: Vec<_> = scene
            .world
            .iter_entities()
            .filter_map(|entity| entity.get::<SkinnedMesh>())
            .collect();
        assert_eq!(players.len(), 1);
        assert_eq!(skins.len(), 1);
        assert_eq!(skins[0].joints.len(), 21);
        for joint in &skins[0].joints {
            assert_eq!(
                scene.world.get::<AnimatedBy>(*joint).map(|by| by.0),
                Some(players[0])
            );
        }
        app.world_mut()
            .run_system_once(prepare_dog)
            .expect("the preloaded dog's graph is prepared");
        let walk = app.world().resource::<DogLook>().walk;
        let terrain = Terrain::new();
        let home = Route {
            center: Vec2::from(super::super::BASE),
            ..route()
        };
        let motion = Wildlife::new(Kind::Mutt, home, None);
        let pose = motion.initial_pose(&terrain);
        app.insert_resource(terrain).add_systems(
            PostUpdate,
            (
                pose_dogs.after(AnimationSystems),
                wring_dogs.after(pose_dogs),
                ground_fallen_dogs.after(wring_dogs),
            )
                .before(TransformSystems::Propagate),
        );
        let owner = app
            .world_mut()
            .spawn((motion, pose, Visibility::default()))
            .id();
        let model = app
            .world_mut()
            .spawn((
                DogModel,
                ChildOf(owner),
                WorldAssetRoot(scene_handle),
                detail_range(125.0, 20.0),
            ))
            .observe(super::super::super::range_scene_meshes)
            .observe(attach_dog_animator)
            .id();
        app.update();
        app.update();
        let world = app.world_mut();
        let mut animators = world.query::<(Entity, &DogAnimator)>();
        let (player, animator) = animators.single(world).expect("native player bound");
        assert_eq!(animator.owner, owner);
        let mut meshes = world.query::<(Entity, &SkinnedMesh)>();
        let (mesh, skin) = meshes.single(world).expect("native skin spawned");
        for joint in &skin.joints {
            assert_eq!(world.get::<AnimatedBy>(*joint).map(|by| by.0), Some(player));
        }
        let joints = skin.joints.clone();
        assert!(world.get::<NotShadowCaster>(mesh).is_some());
        assert!(world.get::<VisibilityRange>(mesh).is_some());
        let foot = joints
            .iter()
            .copied()
            .find(|&joint| {
                world
                    .get::<Name>(joint)
                    .is_some_and(|name| name.as_str() == "tripo::0_Left_Limb_1")
            })
            .unwrap();
        let sample = |app: &mut App, time| {
            app.world_mut()
                .get_mut::<AnimationPlayer>(player)
                .unwrap()
                .animation_mut(walk)
                .unwrap()
                .set_seek_time(time)
                .pause();
            app.update();
            app.world().get::<Transform>(foot).unwrap().rotation
        };
        assert!(
            sample(&mut app, 0.1).angle_between(sample(&mut app, 0.6)) > 0.1,
            "the named clip must move the native limb"
        );

        sample(&mut app, 1.7);
        let paws = paw_clearances(app.world_mut());
        assert!(
            paws.iter().all(|&height| (-0.004..0.023).contains(&height)),
            "stance paws should meet the drawn ground: {paws:?}"
        );
        let neutral = app.world().get::<Transform>(model).unwrap().rotation * Vec3::X;
        app.world_mut().get_mut::<Wildlife>(owner).unwrap().lunge = -1.0;
        sample(&mut app, 1.7);
        let brace = app.world().get::<Transform>(model).unwrap().rotation * Vec3::X;
        assert!(
            brace.y < neutral.y - 0.1,
            "the dog must telegraph its strike"
        );
        let paws = paw_clearances(app.world_mut());
        let lowest = paws.into_iter().fold(f32::INFINITY, f32::min);
        assert!(
            (0.004..0.03).contains(&lowest),
            "the warning must not sink the dog into the ground: {lowest}"
        );

        let scenarios = [
            (1.25, true, true, 0.766_666_65, 0.866_666_7, 0.035),
            (1.25, true, false, 0.383_333_33, 0.466_666_67, 0.032),
            (1.25, false, true, 1.3, 1.741_666_7, 0.067),
            (1.25, false, false, 0.841_666_64, 1.333_333_4, 0.070),
            (5.3, true, true, 0.791_666_7, 0.866_666_7, 0.032),
            (5.3, true, false, 0.275, 0.45, 0.037),
            (5.3, false, true, 0.433_333_34, 0.866_666_7, 0.060),
            (5.3, false, false, 0.841_666_64, 1.333_333_4, 0.066),
        ];
        let mut failures = Vec::new();
        for (speed, front, left, start, end, limit) in scenarios {
            let mut toes = Vec::new();
            for step in 0..=6 {
                let time = start + (end - start) * step as f32 / 6.0;
                let elapsed = (time - start) / (speed / WALK_PACE);
                app.world_mut()
                    .get_mut::<Transform>(owner)
                    .unwrap()
                    .translation = pose.translation + Vec3::Z * speed * elapsed;
                let mut motion = app.world_mut().get_mut::<Wildlife>(owner).unwrap();
                motion.gait = (time / WALK_CYCLE_SECONDS).fract();
                motion.pace = 1.0;
                motion.run = if speed > 2.0 { 1.0 } else { 0.0 };
                motion.lunge = 0.0;
                sample(&mut app, time);
                toes.push(toe_forward(app.world_mut(), front, left));
            }
            let min = toes.iter().copied().fold(f32::INFINITY, f32::min);
            let max = toes.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let drift = max - min;
            println!("speed {speed}, front {front}, left {left}: {drift:.4} m");
            if drift >= limit {
                failures.push((speed, front, left, drift, limit));
            }
        }
        assert!(failures.is_empty(), "planted-toe travel: {failures:?}");

        let description = {
            let (world, dog) = super::super::tests::spawn_test_mutt();
            *world.get::<crate::world::Describe>(dog).unwrap()
        };
        let terrain = app.world().resource::<Terrain>().clone();
        let (slope, grade) = a_steep_dry_ground(&terrain);
        let direction = grade.normalize();
        let mut steep_pose = pose;
        steep_pose.translation = slope.extend(terrain.mesh_height_at(slope) + 0.012).xzy();
        steep_pose.rotation = Quat::from_rotation_y(direction.x.atan2(direction.y));
        *app.world_mut().get_mut::<Transform>(owner).unwrap() = steep_pose;
        {
            let mut motion = app.world_mut().get_mut::<Wildlife>(owner).unwrap();
            motion.gait = (1.7 / WALK_CYCLE_SECONDS).fract();
            motion.pace = 0.0;
            motion.run = 0.0;
            motion.lunge = 0.0;
        }
        sample(&mut app, 1.7);
        let points = skinned_points(app.world_mut());
        let head = points
            .iter()
            .map(|(_, point)| point.y - steep_pose.translation.y)
            .fold(f32::NEG_INFINITY, f32::max);
        let radius = points
            .iter()
            .map(|(_, point)| point.xz().distance(steep_pose.translation.xz()))
            .fold(0.0, f32::max);
        println!(
            "dog head on slope {:.3} m; described {:.3} m",
            head, description.height
        );
        println!(
            "dog radius on slope {:.3} m; described {:.3} m",
            radius, description.radius
        );
        let standing = mesh_clearance(app.world_mut());
        println!(
            "slope {slope:?}, grade {}, standing clearance {standing}",
            grade.length()
        );
        let mut envelope = Vec2::ZERO;
        for heading in [direction, -direction, direction.perp(), -direction.perp()] {
            steep_pose.rotation = Quat::from_rotation_y(heading.x.atan2(heading.y));
            *app.world_mut().get_mut::<Transform>(owner).unwrap() = steep_pose;
            for time in [0.1, 0.6, 1.7] {
                for (run, lunge) in [(0.0, 0.0), (1.0, 0.0), (0.0, -1.0), (0.0, 1.0)] {
                    let mut motion = app.world_mut().get_mut::<Wildlife>(owner).unwrap();
                    motion.gait = (time / WALK_CYCLE_SECONDS).fract();
                    motion.pace = 1.0;
                    motion.run = run;
                    motion.lunge = lunge;
                    sample(&mut app, time);
                    for (_, point) in skinned_points(app.world_mut()) {
                        envelope.x = envelope.x.max(point.xz().distance(slope));
                        envelope.y = envelope.y.max(point.y - steep_pose.translation.y);
                    }
                }
            }
        }
        println!("sampled slope-pose target envelope {envelope:?}");
        assert!(
            envelope.x <= description.radius && envelope.y <= description.height,
            "target {:?} does not cover sampled slope poses {envelope:?}",
            (description.radius, description.height)
        );
        {
            let mut motion = app.world_mut().get_mut::<Wildlife>(owner).unwrap();
            motion.pace = 0.0;
            motion.run = 0.0;
            motion.lunge = 0.0;
        }

        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .add_message::<crate::world::explosions::Blast>()
        .add_systems(
            PostUpdate,
            super::super::fell_downed.before(AnimationSystems),
        );
        let mut failures = Vec::new();
        let mut last_held = Vec::new();
        for heading in [direction, -direction, direction.perp(), -direction.perp()] {
            steep_pose.rotation = Quat::from_rotation_y(heading.x.atan2(heading.y));
            for time in [0.1, 1.7] {
                for (name, downed) in [
                    (
                        "crushed",
                        Downed::remains(1.0, crate::zone::remains::Pose::Flattened),
                    ),
                    ("right", Downed::new(1.0)),
                    ("left", Downed::new(-1.0)),
                ] {
                    app.world_mut().entity_mut(owner).remove::<Downed>();
                    *app.world_mut().get_mut::<Transform>(owner).unwrap() = steep_pose;
                    app.world_mut().get_mut::<Wildlife>(owner).unwrap().gait =
                        (time / WALK_CYCLE_SECONDS).fract();
                    sample(&mut app, time);
                    let held: Vec<_> = joints
                        .iter()
                        .map(|&joint| *app.world().get::<Transform>(joint).unwrap())
                        .collect();
                    app.world_mut().entity_mut(owner).insert(downed);
                    for frame in 0..7 {
                        app.update();
                        if [0, 2, 6].contains(&frame) {
                            let clearance = mesh_clearance(app.world_mut());
                            if !(-0.005..0.03).contains(&clearance) {
                                failures.push((heading, time, name, frame, clearance));
                            }
                            if heading == direction && time == 1.7 && frame == 6 {
                                println!("{name} clearance {clearance}");
                            }
                        }
                        for (&joint, &before) in joints.iter().zip(&held) {
                            assert_eq!(*app.world().get::<Transform>(joint).unwrap(), before);
                        }
                    }
                    app.world_mut().clear_trackers();
                    app.update();
                    let cached = app
                        .world()
                        .entity(player)
                        .get_ref::<FallenDogGround>()
                        .unwrap();
                    assert!(
                        !cached.is_changed(),
                        "a settled carcass must reuse its ground"
                    );
                    last_held = held;
                }
            }
        }
        for _ in 0..90 {
            app.update();
        }
        for (&joint, &before) in joints.iter().zip(&last_held) {
            assert_eq!(*app.world().get::<Transform>(joint).unwrap(), before);
        }
        if std::env::var_os("DOG_GROUND_BENCH").is_some() {
            let started = Instant::now();
            let points = app
                .world_mut()
                .run_system_once(
                    |dogs: Query<&DogAnimator>,
                     children: Query<&Children>,
                     nodes: DogNodes,
                     skins: DogSkins,
                     meshes: Res<Assets<Mesh>>,
                     binds: Res<Assets<SkinnedMeshInverseBindposes>>| {
                        frozen_surface(
                            dogs.single().unwrap(),
                            &children,
                            &nodes,
                            &skins,
                            &meshes,
                            &binds,
                        )
                        .unwrap()
                    },
                )
                .unwrap();
            let capture = started.elapsed();
            let count = points.len();
            let started = Instant::now();
            let mut ground = FallenDogGround::new(points, &steep_pose, &terrain);
            let first = started.elapsed();
            let started = Instant::now();
            for frame in 0..120 {
                let mut pose = steep_pose;
                pose.rotation *= Quat::from_rotation_z(frame as f32 * 0.01);
                ground.measure(&pose, &terrain);
            }
            let measure = started.elapsed() / 120;
            std::hint::black_box(ground.resting_y);
            println!(
                "ground CPU: {count} vertices, capture {capture:?}, first patch+measure {first:?}, average fall measure {measure:?}"
            );
        }
        let sink = app.world().get::<Downed>(owner).unwrap().sink_depth();
        assert!(sink > 0.1, "the carcass must still sink");
        let clearance = mesh_clearance(app.world_mut());
        assert!(
            (clearance + sink - 0.01).abs() < 0.005,
            "sunk clearance {clearance}"
        );
        app.world_mut().clear_trackers();
        app.update();
        assert!(
            !app.world()
                .entity(player)
                .get_ref::<FallenDogGround>()
                .unwrap()
                .is_changed(),
            "sinking must not remeasure a settled surface"
        );
        assert!(
            description.height >= head,
            "the target ends below the visible head"
        );
        assert!(
            description.radius >= radius,
            "the target ends inside the visible body"
        );
        assert!(
            failures.is_empty(),
            "fallen mesh ground clearance: {failures:?}"
        );

        use crate::zone::remains::Pose;
        app.init_asset::<ColloidMaterial>()
            .add_systems(Update, dress_bodies);
        app.world_mut().entity_mut(owner).remove::<Downed>();
        *app.world_mut().get_mut::<Transform>(owner).unwrap() = steep_pose;
        sample(&mut app, 1.7);
        let scene_paint = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(skin_material);
        app.world_mut()
            .entity_mut(mesh)
            .insert(MeshMaterial3d(scene_paint.clone()));
        app.world_mut()
            .entity_mut(owner)
            .insert(Downed::remains(1.0, Pose::Scorched));
        app.update();
        let painted = app
            .world()
            .get::<Dressed>(owner)
            .expect("the real dog wears soot");
        assert!(
            painted
                .own
                .iter()
                .any(|(entity, source)| *entity == mesh && *source == scene_paint)
        );
        assert_ne!(
            app.world()
                .get::<MeshMaterial3d<StandardMaterial>>(mesh)
                .unwrap()
                .0,
            scene_paint
        );

        app.world_mut().entity_mut(owner).remove::<Downed>();
        *app.world_mut().get_mut::<Transform>(owner).unwrap() = steep_pose;
        sample(&mut app, 1.7);
        let held: Vec<_> = joints
            .iter()
            .map(|&joint| app.world().get::<Transform>(joint).unwrap().rotation)
            .collect();
        app.world_mut()
            .entity_mut(owner)
            .insert(Downed::remains(1.0, Pose::Wrung));
        for _ in 0..7 {
            app.update();
        }
        let twisted = app
            .world()
            .get::<WrungDog>(player)
            .expect("the real rig is twisted");
        assert_eq!(twisted.0.len(), 4);
        for (&joint, before) in joints.iter().zip(held) {
            let after = app.world().get::<Transform>(joint).unwrap().rotation;
            if twisted.0.iter().any(|(bent, _)| *bent == joint) {
                assert!(after.angle_between(before) > 0.2);
            }
        }
        let clearance = mesh_clearance(app.world_mut());
        assert!(
            (-0.005..0.03).contains(&clearance),
            "wrung clearance {clearance}"
        );

        app.world_mut().entity_mut(owner).remove::<Downed>();
        let colloid = Vec2::new(-278.48236, -253.7);
        let ground = terrain.mesh_height_at(colloid);
        let mut jelly_pose = steep_pose;
        jelly_pose.translation = Vec3::new(colloid.x, ground, colloid.y);
        jelly_pose.rotation = Quat::from_rotation_y(std::f32::consts::FRAC_PI_2);
        *app.world_mut().get_mut::<Transform>(owner).unwrap() = jelly_pose;
        sample(&mut app, 1.7);
        app.world_mut()
            .entity_mut(owner)
            .insert(Downed::remains(-1.0, Pose::HalfSunk));
        for _ in 0..7 {
            app.update();
        }
        let skin = skinned_points(app.world_mut());
        let (low, high) = skin.iter().fold(
            (f32::INFINITY, f32::NEG_INFINITY),
            |(low, high), (_, point)| {
                let height = point.y - terrain.mesh_height_at(point.xz());
                (low.min(height), high.max(height))
            },
        );
        assert!(low < 0.09 && high >= 0.23, "wet skin span {low}..{high}");
        assert!(
            app.world()
                .get::<MeshMaterial3d<ColloidMaterial>>(mesh)
                .is_some()
        );
    }

    #[test]
    fn a_mutt_crossing_an_anomaly_is_taken_and_frozen_in_the_same_frame() {
        use crate::player::{Died, Player};
        use crate::world::{
            cordon::in_zone,
            explosions::Blast,
            wildlife::{
                CreatureSound,
                mutants::{self, Mutant},
            },
        };
        use crate::zone::{Anomaly, AnomalyDischarged, AnomalyKind, Cycle, senses::WildlifeTaken};
        use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings};

        let terrain = Terrain::new();
        let (origin, heading) = mutants::routes(&terrain)
            .into_iter()
            .filter(|(kind, _)| *kind == Kind::Mutt)
            .flat_map(|(_, route)| {
                (0..24).map(move |i| (route.center, Vec2::from_angle(i as f32 * TAU / 24.0)))
            })
            .find(|&(at, heading)| {
                (0..=11).all(|n| {
                    let point = at + heading * n as f32;
                    in_zone(point) && mutants::traversable(&terrain, point)
                })
            })
            .expect("an open line on a real Mutt circuit");
        let ground = |at: Vec2| at.extend(terrain.mesh_height_at(at)).xzy();
        let home = Route {
            center: origin,
            ..route()
        };
        let motion = Wildlife::new(Kind::Mutt, home, None);
        let mut pose = motion.initial_pose(&terrain);
        pose.rotation = Quat::from_rotation_y(heading.x.atan2(heading.y));
        let bald = origin + heading * (AnomalyKind::MosquitoBald.radius() + 0.03);
        let walk = AnimationNodeIndex::new(1);
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(terrain.clone())
            .insert_resource(State::new(InGamePhase::Running))
            .init_resource::<crate::zone::RemainsLog>()
            .init_resource::<Assets<StandardMaterial>>()
            .init_resource::<Assets<ColloidMaterial>>()
            .insert_resource(DogLook {
                scene: Handle::default(),
                graph: Handle::default(),
                walk,
            })
            .add_message::<Died>()
            .add_message::<CreatureSound>()
            .add_message::<AnomalyDischarged>()
            .add_message::<WildlifeTaken>()
            .add_message::<Blast>()
            .add_systems(
                Update,
                (
                    super::super::mutant_steps(),
                    animate_dogs
                        .after(super::super::move_mutants)
                        .after(super::super::take_mutants)
                        .after(super::super::fell_downed),
                ),
            )
            .edit_schedule(Update, |schedule| {
                schedule.set_build_settings(ScheduleBuildSettings {
                    ambiguity_detection: LogLevel::Error,
                    ..default()
                });
            });
        app.world_mut().spawn((
            Anomaly::new(AnomalyKind::MosquitoBald, 7),
            Cycle::default(),
            GlobalTransform::from_translation(ground(bald)),
        ));
        app.world_mut().spawn((
            Player::default(),
            Transform::from_translation(ground(origin + heading * 10.5)),
        ));
        let owner = app
            .world_mut()
            .spawn((
                Mutant::new(Kind::Mutt, home),
                motion,
                pose,
                Visibility::default(),
            ))
            .id();
        let model = app.world_mut().spawn(DogModel).id();
        let mut player = AnimationPlayer::default();
        player.play(walk).repeat().set_seek_time(1.7).resume();
        let player = app
            .world_mut()
            .spawn((
                player,
                AnimationGraphHandle::default(),
                DogAnimator {
                    owner,
                    model,
                    previous: origin,
                    was_downed: false,
                    had_graph: true,
                },
            ))
            .id();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(50));
        let update = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.update()));
        assert!(
            update.is_ok(),
            "mutant movement, casualty and fall must be ordered"
        );
        let after = *app.world().get::<Transform>(owner).unwrap();
        assert!(after.translation.xz().distance(origin) > 0.04);
        assert!(after.translation.xz().distance(bald) < AnomalyKind::MosquitoBald.radius());
        assert!(app.world().get::<Downed>(owner).is_some());
        assert!(
            after.scale.y < pose.scale.y,
            "the fall must start immediately"
        );
        let clip = app
            .world()
            .get::<AnimationPlayer>(player)
            .unwrap()
            .animation(walk)
            .unwrap();
        assert!(clip.is_paused());
        assert!((clip.seek_time() - 1.7).abs() < 0.0001);
        let taken: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<WildlifeTaken>>()
            .drain()
            .collect();
        assert_eq!(taken.len(), 1);
        assert_eq!(taken[0].species, Kind::Mutt);
        assert!((taken[0].at.xz() - after.translation.xz()).length() < 0.0001);
    }

    #[test]
    fn moving_dog_matches_walk_and_sprint_and_stops_for_death_or_pause() {
        let mut app = App::new();
        let walk = AnimationNodeIndex::new(1);
        app.insert_resource(Time::<()>::default())
            .insert_resource(State::new(InGamePhase::Running))
            .init_resource::<crate::zone::RemainsLog>()
            .insert_resource(DogLook {
                scene: Handle::default(),
                graph: Handle::default(),
                walk,
            })
            .add_systems(Update, animate_dogs);
        let owner = app
            .world_mut()
            .spawn((
                Wildlife::new(Kind::Mutt, route(), None),
                Transform::IDENTITY,
            ))
            .id();
        let model = app.world_mut().spawn((DogModel, Transform::IDENTITY)).id();
        let mut player = AnimationPlayer::default();
        player.play(walk).repeat().pause();
        let player = app
            .world_mut()
            .spawn((
                player,
                AnimationGraphHandle::default(),
                DogAnimator {
                    owner,
                    model,
                    previous: Vec2::ZERO,
                    was_downed: false,
                    had_graph: true,
                },
            ))
            .id();
        let step = |app: &mut App, distance: f32| {
            app.world_mut()
                .get_mut::<Transform>(owner)
                .unwrap()
                .translation
                .x += distance;
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(100));
            app.update();
        };
        let state = |app: &App| {
            let player = app.world().get::<AnimationPlayer>(player).unwrap();
            let clip = player.animation(walk).unwrap();
            (clip.is_paused(), clip.speed())
        };

        step(&mut app, 0.125);
        let (paused, speed) = state(&app);
        assert!(!paused && (speed - 1.25 / 0.72).abs() < 0.002, "{speed}");
        step(&mut app, 0.0);
        assert!(state(&app).0);
        step(&mut app, 0.53);
        let (paused, speed) = state(&app);
        assert!(!paused && (speed - 5.3 / 0.72).abs() < 0.002, "{speed}");

        app.world_mut()
            .get_mut::<AnimationPlayer>(player)
            .unwrap()
            .animation_mut(walk)
            .unwrap()
            .set_seek_time(1.17);
        app.world_mut().entity_mut(owner).insert(Downed::new(1.0));
        step(&mut app, 0.1);
        assert!(state(&app).0, "a carcass holds its last pose");
        step(&mut app, 0.0);
        assert_eq!(
            app.world()
                .get::<AnimationPlayer>(player)
                .unwrap()
                .animation(walk)
                .unwrap()
                .seek_time(),
            1.17,
            "a downed dog must keep the pose it fell in"
        );
        app.world_mut().entity_mut(owner).remove::<Downed>();
        step(&mut app, 30.0);
        assert!(state(&app).0, "returning home is not a stride");
        step(&mut app, 0.125);
        assert!(!state(&app).0);
        app.insert_resource(State::new(InGamePhase::Paused));
        step(&mut app, 0.0);
        assert!(state(&app).0, "the pause menu freezes the dog");
    }

    #[test]
    fn scene_binding_uses_the_native_player_and_obeys_visibility_culling() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            WorldSerializationPlugin,
            bevy::animation::AnimationPlugin,
        ))
        .init_resource::<SeenRigs>()
        .insert_resource(State::new(InGamePhase::Running))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            100,
        )))
        .add_systems(PostUpdate, animate_dogs.before(AnimationSystems))
        .add_systems(
            PostUpdate,
            (note_seen_rigs, freeze_unseen_rigs)
                .chain()
                .after(AnimationSystems),
        );
        let mut clip = AnimationClip::default();
        clip.set_duration(2.6);
        let clip = app
            .world_mut()
            .resource_mut::<Assets<AnimationClip>>()
            .add(clip);
        let (graph, walk) = AnimationGraph::from_clip(clip);
        let graph = app
            .world_mut()
            .resource_mut::<Assets<AnimationGraph>>()
            .add(graph);
        let scene = app
            .world_mut()
            .resource_mut::<Assets<WorldAsset>>()
            .add(WorldAsset::new(World::new()));
        app.insert_resource(DogLook {
            scene: scene.clone(),
            graph,
            walk,
        });
        let owner = app
            .world_mut()
            .spawn((
                Wildlife::new(Kind::Mutt, route(), None),
                Transform::IDENTITY,
            ))
            .id();
        let model = app
            .world_mut()
            .spawn((
                DogModel,
                ChildOf(owner),
                WorldAssetRoot(scene),
                detail_range(125.0, 20.0),
            ))
            .observe(super::super::super::range_scene_meshes)
            .observe(attach_dog_animator)
            .id();
        let player = app
            .world_mut()
            .spawn((AnimationPlayer::default(), ChildOf(model)))
            .id();
        let bone = app
            .world_mut()
            .spawn((AnimatedBy(player), ChildOf(player)))
            .id();
        let mesh = app
            .world_mut()
            .spawn((
                Mesh3d(Handle::default()),
                SkinnedMesh {
                    inverse_bindposes: Handle::default(),
                    joints: vec![bone],
                },
                ViewVisibility::VISIBLE,
                ChildOf(model),
            ))
            .id();
        app.update();
        app.update();
        assert!(app.world().get::<AnimationGraphHandle>(player).is_some());
        assert!(app.world().get::<DogAnimator>(player).is_some());
        assert!(app.world().get::<NotShadowCaster>(mesh).is_some());
        assert!(app.world().get::<VisibilityRange>(mesh).is_some());
        let step = |app: &mut App| {
            app.world_mut()
                .get_mut::<Transform>(owner)
                .unwrap()
                .translation
                .x += 0.1;
            let mut motion = app.world_mut().get_mut::<Wildlife>(owner).unwrap();
            motion.gait = (motion.gait + 0.1 / 0.624).fract();
            app.update();
        };
        step(&mut app);

        *app.world_mut().get_mut::<ViewVisibility>(mesh).unwrap() = ViewVisibility::HIDDEN;
        step(&mut app);
        assert!(app.world().get::<AnimationGraphHandle>(player).is_none());
        let elapsed = app
            .world()
            .get::<AnimationPlayer>(player)
            .unwrap()
            .animation(walk)
            .unwrap()
            .elapsed();
        step(&mut app);
        assert_eq!(
            app.world()
                .get::<AnimationPlayer>(player)
                .unwrap()
                .animation(walk)
                .unwrap()
                .elapsed(),
            elapsed,
            "an unseen native skeleton must not tick"
        );
        *app.world_mut().get_mut::<ViewVisibility>(mesh).unwrap() = ViewVisibility::VISIBLE;
        step(&mut app);
        assert!(app.world().get::<AnimationGraphHandle>(player).is_some());
        step(&mut app);
        let clip = app
            .world()
            .get::<AnimationPlayer>(player)
            .unwrap()
            .animation(walk)
            .unwrap();
        assert!(clip.elapsed() > elapsed, "a seen rig resumes ticking");
        let gait = app.world().get::<Wildlife>(owner).unwrap().gait;
        let displayed = (clip.seek_time() / WALK_CYCLE_SECONDS).fract();
        let error = (displayed - gait + 0.5).rem_euclid(1.0) - 0.5;
        assert!(error.abs() < 0.002, "the gait catches up on thaw: {error}");
    }

    #[test]
    fn floor_correction_tracks_the_measured_clip_and_wraps() {
        for (time, measured) in [(0.0, 0.00908), (0.2, 0.03223), (25.0 / 30.0, 0.00320)] {
            assert!((ground_lift(time) - measured).abs() < 0.0002, "{time}");
        }
        assert!((ground_lift(0.0) - ground_lift(2.6)).abs() < 0.0001);
    }

    #[test]
    fn the_scene_tilts_with_the_rendered_ground() {
        let uphill = ground_tilt(0.10, -0.10, 0.0, 0.0) * Vec3::Z;
        let higher_right = ground_tilt(0.0, 0.0, 0.05, -0.05) * Vec3::X;
        assert!(uphill.y > 0.35);
        assert!(higher_right.y > 0.19);
    }

    #[test]
    fn stride_shift_follows_the_rendered_ground_on_a_slope() {
        let terrain = Terrain::new();
        let home = super::super::mutants::routes(&terrain)
            .into_iter()
            .find(|(kind, route)| {
                *kind == Kind::Mutt && route.center.distance(Vec2::new(0.0, -240.0)) < 10.0
            })
            .unwrap()
            .1;
        let origin = home
            .circuit()
            .find(|&at| {
                (terrain.mesh_height_at(at + Vec2::Y * 0.02)
                    - terrain.mesh_height_at(at - Vec2::Y * 0.02))
                .abs()
                    > 0.001
            })
            .expect("the route has a measurable slope");
        let motion = Wildlife::new(Kind::Mutt, home, None);
        let mut pose = motion.initial_pose(&terrain);
        pose.translation = origin.extend(terrain.mesh_height_at(origin) + 0.012).xzy();
        pose.rotation = Quat::IDENTITY;
        let walk = AnimationNodeIndex::new(1);
        let mut app = App::new();
        app.insert_resource(terrain.clone())
            .insert_resource(DogLook {
                scene: Handle::default(),
                graph: Handle::default(),
                walk,
            })
            .add_systems(Update, pose_dogs);
        let owner = app.world_mut().spawn((motion, pose)).id();
        let model = app.world_mut().spawn((DogModel, Transform::IDENTITY)).id();
        let mut player = AnimationPlayer::default();
        player.play(walk).set_seek_time(0.0).pause();
        app.world_mut().spawn((
            player,
            DogAnimator {
                owner,
                model,
                previous: origin,
                was_downed: false,
                had_graph: true,
            },
        ));
        app.update();
        let forward = *app.world().get::<Transform>(model).unwrap();
        assert!(forward.translation.z.abs() > 0.01);
        app.world_mut()
            .get_mut::<Transform>(owner)
            .unwrap()
            .rotation = Quat::from_rotation_y(std::f32::consts::PI);
        app.update();
        let backward = *app.world().get::<Transform>(model).unwrap();
        let shift = forward.translation.z;
        let expected = terrain.mesh_height_at(origin + Vec2::Y * shift)
            - terrain.mesh_height_at(origin - Vec2::Y * shift);
        assert!(
            (forward.translation.y - backward.translation.y - expected).abs() < 0.0005,
            "visual shift must follow ground: expected {expected}"
        );
    }
}
