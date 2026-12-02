//! The Mutt's authored Tripo skeleton and in-place walk.

use bevy::gltf::Gltf;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::world_serialization::{WorldAsset, WorldAssetRoot, WorldInstanceReady};

use crate::assets::{self, PreloadedAssets};
use crate::states::InGamePhase;

use super::downed::Downed;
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
        body.rotation = slope
            * body.rotation
            * Quat::from_rotation_x(REST_LEAN)
            * Quat::from_rotation_y(Kind::Mutt.model().2);
        *model = body;
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use bevy::animation::AnimatedBy;
    use bevy::app::AnimationSystems;
    use bevy::asset::AssetPlugin;
    use bevy::camera::visibility::{ViewVisibility, VisibilityRange};
    use bevy::ecs::system::RunSystemOnce;
    use bevy::gltf::GltfPlugin;
    use bevy::image::{CompressedImageFormatSupport, CompressedImageFormats, ImagePlugin};
    use bevy::light::NotShadowCaster;
    use bevy::mesh::{
        MeshPlugin, VertexAttributeValues,
        skinning::{SkinnedMesh, SkinnedMeshInverseBindposes},
    };
    use bevy::time::TimeUpdateStrategy;
    use bevy::transform::TransformSystems;
    use bevy::world_serialization::WorldSerializationPlugin;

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

    fn paw_clearances(world: &mut World) -> [f32; 4] {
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
        let terrain = world.resource::<Terrain>();
        let mut paws = [f32::INFINITY; 4];
        for ((&position, indices), weights) in positions.iter().zip(joints).zip(weights) {
            if position[1] >= 0.045 {
                continue;
            }
            let point = indices
                .iter()
                .zip(weights)
                .fold(Vec3::ZERO, |sum, (&joint, &weight)| {
                    sum + joint_matrices[joint as usize]
                        .transform_point3(Vec3::from_array(position))
                        * weight
                });
            let paw = usize::from(position[0] < 0.0) * 2 + usize::from(position[2] > 0.0);
            paws[paw] = paws[paw].min(point.y - terrain.mesh_height_at(point.xz()));
        }
        paws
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
        .insert_resource(CompressedImageFormatSupport(CompressedImageFormats::BC));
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
            pose_dogs
                .after(AnimationSystems)
                .before(TransformSystems::Propagate),
        );
        let owner = app.world_mut().spawn((motion, pose)).id();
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
        assert!(world.get::<NotShadowCaster>(mesh).is_some());
        assert!(world.get::<VisibilityRange>(mesh).is_some());
        let foot = skin
            .joints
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
    }

    #[test]
    fn moving_dog_matches_walk_and_sprint_and_stops_for_death_or_pause() {
        let mut app = App::new();
        let walk = AnimationNodeIndex::new(1);
        app.insert_resource(Time::<()>::default())
            .insert_resource(State::new(InGamePhase::Running))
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
}
