//! Regression fixtures use Bevy's real animation graph and frame schedules.

use std::time::Duration;

use bevy::animation::{AnimatedBy, AnimationTargetId, animated_field};
use bevy::app::AnimationSystems;
use bevy::asset::AssetPlugin;
use bevy::ecs::system::RunSystemOnce;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;

use super::super::{
    DeathClock, DeathMotion, DeathPoseSystems, Rig, animate_stalker, death_rig, limp_maimed,
    pause_stalker_animation, pose_stalker_body, remember_stalker_pose, resume_stalker_animation,
    synchronize_stalker_transitions, write_dying_poses,
};
use super::*;
use crate::player::Player;
use crate::states::{AppState, InGamePhase};
use crate::world::Pillar;
use gt_anim::{OverlayPlugin, OverlaySystems, OverlayTree};

const PLATFORM: [Pillar; 1] = [Pillar {
    x: 0.0,
    z: 0.0,
    radius: 1.0,
    bottom: 0.0,
    top: 1.0,
}];

fn target(name: &str) -> AnimationTargetId {
    AnimationTargetId::from_name(&Name::new(name.to_owned()))
}

fn clip(walking: bool) -> AnimationClip {
    let mut clip = AnimationClip::default();
    let hip = Vec3::new(0.0, if walking { 0.72 } else { 0.8 }, 0.0);
    clip.add_curve_to_target(
        target("hips"),
        AnimatableCurve::new(
            animated_field!(Transform::translation),
            UnevenSampleAutoCurve::new([(0.0, hip), (2.0, hip)]).unwrap(),
        ),
    );
    for name in ["thigh.L", "shin.L", "foot.L", "thigh.R", "shin.R", "foot.R"] {
        let rotation = if walking && name == "thigh.L" {
            Quat::from_rotation_x(0.55)
        } else {
            Quat::IDENTITY
        };
        clip.add_curve_to_target(
            target(name),
            AnimatableCurve::new(
                animated_field!(Transform::rotation),
                UnevenSampleAutoCurve::new([(0.0, rotation), (2.0, rotation)]).unwrap(),
            ),
        );
    }
    clip
}

struct Fixture {
    app: App,
    owner: Entity,
    model: Entity,
    hips: Entity,
    left: [Entity; 3],
    right: [Entity; 3],
    animator: Entity,
    idle: AnimationNodeIndex,
    walk: AnimationNodeIndex,
}

impl Fixture {
    fn new() -> Self {
        Self::with_early_rig(false)
    }

    fn with_early_rig(early: bool) -> Self {
        let terrain = Terrain::new();
        let at = Vec2::new(40.0, -60.0);
        let ground = terrain.mesh_height_at(at);
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            AnimationPlugin,
            StatesPlugin,
        ))
        .insert_state(AppState::InGame)
        .add_sub_state::<InGamePhase>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f32(
            1.0 / 60.0,
        )))
        .insert_resource(terrain)
        .init_resource::<DeathClock>()
        .add_plugins(OverlayPlugin)
        .configure_sets(
            PostUpdate,
            (
                DeathPoseSystems
                    .after(AnimationSystems)
                    .before(TransformSystems::Propagate),
                (OverlaySystems::Capture, OverlaySystems::Lay)
                    .after(write_dying_poses)
                    .in_set(DeathPoseSystems),
            ),
        )
        .add_systems(
            Update,
            (
                synchronize_stalker_transitions,
                animate_stalker.run_if(in_state(InGamePhase::Running)),
                pose_stalker_body.run_if(in_state(InGamePhase::Running)),
            )
                .chain(),
        )
        .add_systems(
            PostUpdate,
            (limp_maimed, plant_stalker_feet, write_dying_poses)
                .chain()
                .in_set(DeathPoseSystems),
        )
        .add_systems(
            PostUpdate,
            remember_stalker_pose
                .after(DeathPoseSystems)
                .before(TransformSystems::Propagate),
        )
        .add_systems(OnEnter(InGamePhase::Paused), pause_stalker_animation)
        .add_systems(OnExit(InGamePhase::Paused), resume_stalker_animation)
        .add_observer(crate::player::death::freeze_dying_clips)
        .add_observer(crate::player::death::thaw_dying_clips);

        let (idle_clip, walk_clip) = {
            let mut clips = app.world_mut().resource_mut::<Assets<AnimationClip>>();
            (clips.add(clip(false)), clips.add(clip(true)))
        };
        let (graph, nodes) = AnimationGraph::from_clips([idle_clip.clone(), walk_clip.clone()]);
        let graph = app
            .world_mut()
            .resource_mut::<Assets<AnimationGraph>>()
            .add(graph);
        let (idle, walk) = (nodes[0], nodes[1]);
        app.insert_resource(StalkerAnimations {
            file: Handle::default(),
            graph: Some(graph.clone()),
            nodes: vec![
                (Gait::Idle.into(), idle, idle_clip),
                (Gait::Walk.into(), walk, walk_clip),
            ],
            invalid: false,
        });

        let world = app.world_mut();
        let platform = Transform::from_xyz(at.x, ground, at.y);
        world.spawn((
            Collider(&PLATFORM),
            platform,
            GlobalTransform::from(platform),
        ));
        let root = Transform::from_xyz(at.x, ground + 1.0, at.y);
        let owner = world
            .spawn((
                Player::default(),
                Locomotion {
                    motion: gt_collision::Walker {
                        grounded: true,
                        gait: Gait::Walk,
                        ..default()
                    },
                    ..default()
                },
                root,
            ))
            .id();
        let model = world
            .spawn((
                StalkerModel::new(owner),
                death_rig(Rig::Stalker),
                Transform::default(),
                ChildOf(owner),
            ))
            .id();
        let mut player = AnimationPlayer::default();
        let mut transitions = AnimationTransitions::new();
        transitions.play(&mut player, walk, Duration::ZERO).repeat();
        let animator = world
            .spawn((
                player,
                transitions,
                AnimationGraphHandle(graph),
                StalkerAnimator {
                    idle: Default::default(),
                    player: owner,
                    shown: Gait::Walk.into(),
                    phase: 0.70,
                    previous_position: Some(at),
                },
                ChildOf(model),
            ))
            .id();
        let hips = world
            .spawn((
                Name::new("hips"),
                target("hips"),
                AnimatedBy(animator),
                Transform::from_xyz(0.0, 0.72, 0.0),
                ChildOf(model),
            ))
            .id();
        let leg = |world: &mut World, side: &str, x: f32| {
            let thigh_name = format!("thigh.{side}");
            let shin_name = format!("shin.{side}");
            let foot_name = format!("foot.{side}");
            let thigh = world
                .spawn((
                    Name::new(thigh_name.clone()),
                    target(&thigh_name),
                    AnimatedBy(animator),
                    Transform::from_xyz(x, 0.0, 0.0),
                    ChildOf(hips),
                ))
                .id();
            let shin = world
                .spawn((
                    Name::new(shin_name.clone()),
                    target(&shin_name),
                    AnimatedBy(animator),
                    Transform::from_xyz(0.0, -0.3, 0.16),
                    ChildOf(thigh),
                ))
                .id();
            let foot = world
                .spawn((
                    Name::new(foot_name.clone()),
                    target(&foot_name),
                    AnimatedBy(animator),
                    Transform::from_xyz(0.0, -0.3, -0.16),
                    ChildOf(shin),
                ))
                .id();
            [thigh, shin, foot]
        };
        let left = leg(world, "L", 0.15);
        let right = leg(world, "R", -0.15);
        let rig = FootRig::new(
            model,
            Some(hips),
            [left, right].map(|[thigh, shin, foot]| Leg {
                thigh,
                shin,
                foot,
                sole: 0.15,
                plant: None,
            }),
        );
        if early {
            world.entity_mut(animator).insert(rig.clone());
        }
        world
            .run_system_once(move |mut commands: Commands, tree: OverlayTree| {
                gt_anim::tag_role_bones(&mut commands, model, &tree);
            })
            .expect("tag death-pose bones");

        let mut fixture = Self {
            app,
            owner,
            model,
            hips,
            left,
            right,
            animator,
            idle,
            walk,
        };
        // Let Bevy thread and evaluate the graph before the stance anchor is
        // acquired, as on a loaded walking rig rather than its bind pose.
        fixture.tick(3);
        if !early {
            fixture.app.world_mut().entity_mut(animator).insert(rig);
        }
        fixture.tick(10);
        fixture
    }

    fn tick(&mut self, frames: usize) {
        for _ in 0..frames {
            self.app.update();
        }
    }

    fn gait(&mut self, gait: Gait) {
        self.app
            .world_mut()
            .get_mut::<Locomotion>(self.owner)
            .unwrap()
            .gait = gait;
    }

    fn phase(&mut self, phase: InGamePhase) {
        self.app
            .world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(phase);
    }

    fn cull(&mut self) {
        self.app
            .world_mut()
            .entity_mut(self.animator)
            .remove::<AnimationGraphHandle>();
    }

    fn start_slump(&mut self) {
        self.app.world_mut().entity_mut(self.owner).insert(Dying {
            motion: DeathMotion::Slump,
            t0: 0.0,
            at: Vec3::ZERO,
            yaw: 0.0,
        });
    }

    fn foot(&self, entity: Entity) -> Vec3 {
        self.app
            .world()
            .get::<GlobalTransform>(entity)
            .unwrap()
            .translation()
    }

    fn transforms(&self) -> [Transform; 8] {
        [
            self.model,
            self.hips,
            self.left[0],
            self.left[1],
            self.left[2],
            self.right[0],
            self.right[1],
            self.right[2],
        ]
        .map(|entity| *self.app.world().get::<Transform>(entity).unwrap())
    }

    fn player(&self) -> &AnimationPlayer {
        self.app
            .world()
            .get::<AnimationPlayer>(self.animator)
            .unwrap()
    }
}

fn same_pose(actual: [Transform; 8], expected: [Transform; 8]) {
    for (actual, expected) in actual.into_iter().zip(expected) {
        assert!(actual.translation.distance(expected.translation) < 1e-5);
        assert!(actual.scale.distance(expected.scale) < 1e-5);
        assert!(
            actual.rotation.dot(expected.rotation).abs() > 1.0 - 1e-6,
            "pose changed from {:?} to {:?}",
            expected.rotation,
            actual.rotation
        );
    }
}

#[test]
fn avatar_foot_first_walking_step_narrows_and_stop_restores_the_stance() {
    let mut fixture = Fixture::new();
    let width = |fixture: &Fixture| {
        (fixture.foot(fixture.left[2]).x - fixture.foot(fixture.right[2]).x).abs()
    };
    fixture.gait(Gait::Idle);
    fixture.tick(30);
    let standing = width(&fixture);
    assert!((standing - 0.30).abs() < 0.01, "authored width: {standing}");

    fixture.gait(Gait::Walk);
    fixture.tick(1);
    let first_step = width(&fixture);
    assert!(
        first_step < standing - 0.05,
        "first walking step measures {first_step} against idle width {standing}"
    );
    fixture.tick(20);
    let walking = width(&fixture);
    assert!(walking < standing - 0.05, "walking width: {walking}");

    fixture.gait(Gait::Idle);
    fixture.tick(1);
    let first_stop_frame = width(&fixture);
    assert!(
        first_stop_frame < standing - 0.04,
        "stopping snapped straight to {first_stop_frame} from {walking}"
    );
    fixture.tick(5);
    let releasing = width(&fixture);
    assert!(
        releasing > first_stop_frame + 0.01 && releasing < standing - 0.01,
        "expected the stop blend to widen {first_stop_frame} toward {standing}, got {releasing}"
    );
    fixture.tick(25);
    assert!((width(&fixture) - standing).abs() < 0.01);
}

#[test]
fn avatar_foot_idle_replants_after_stopping_a_stride() {
    let mut fixture = Fixture::new();
    let anchor = fixture.foot(fixture.left[2]);
    fixture.tick(5);
    assert!(fixture.foot(fixture.left[2]).distance(anchor) < 0.005);

    // The test clip moves the ankle about 31 cm between walking and idle,
    // matching the observed GLB stop at phase 0.70.
    fixture.gait(Gait::Idle);
    fixture.tick(30);
    let foot = fixture.foot(fixture.left[2]);
    let root = fixture
        .app
        .world()
        .get::<Transform>(fixture.owner)
        .unwrap()
        .translation;
    assert!(
        (foot.z - root.z).abs() < 0.025,
        "idle foot remained pulled toward the stride anchor: {foot:?} vs {root:?}"
    );
    assert!(
        (foot.y - root.y - 0.15).abs() < 0.025,
        "idle foot lost support"
    );
    fixture.tick(10);
    assert!(fixture.foot(fixture.left[2]).distance(foot) < 0.005);

    fixture.gait(Gait::Walk);
    fixture
        .app
        .world_mut()
        .get_mut::<StalkerAnimator>(fixture.animator)
        .unwrap()
        .phase = 0.5;
    fixture.tick(20);
    let planted = fixture.foot(fixture.left[2]);
    fixture
        .app
        .world_mut()
        .get_mut::<Transform>(fixture.owner)
        .unwrap()
        .translation += Vec3::new(0.03, 0.0, 0.03);
    fixture.tick(1);
    let moved = fixture.foot(fixture.left[2]);
    assert!(
        moved.distance(planted) < 0.015,
        "walking foot slipped from {planted:?} to {moved:?}"
    );
}

#[test]
fn avatar_foot_initial_walk_anchor_uses_the_animated_pose() {
    let fixture = Fixture::with_early_rig(true);
    let root = fixture
        .app
        .world()
        .get::<Transform>(fixture.owner)
        .unwrap()
        .translation;
    let foot = fixture.foot(fixture.left[2]);
    let expected = -0.6 * 0.55_f32.sin();
    assert!(
        ((foot.z - root.z) - expected).abs() < 0.04,
        "walking foot was pulled toward its unanimated bind pose"
    );
}

#[test]
fn avatar_foot_pause_preserves_the_displayed_planted_pose() {
    let mut fixture = Fixture::new();
    let corrected = fixture.transforms();
    assert!(
        corrected[2]
            .rotation
            .angle_between(Quat::from_rotation_x(0.55))
            > 0.01,
        "the fixture must have a visible IK correction"
    );
    fixture.phase(InGamePhase::Paused);
    fixture.tick(1);
    same_pose(fixture.transforms(), corrected);
    fixture.tick(6);
    same_pose(fixture.transforms(), corrected);
}

#[test]
fn avatar_foot_pause_freezes_an_in_progress_animation_blend() {
    let mut fixture = Fixture::new();
    fixture.gait(Gait::Idle);
    fixture.tick(1);
    let before = [
        fixture.player().animation(fixture.idle).unwrap().weight(),
        fixture.player().animation(fixture.walk).unwrap().weight(),
        fixture
            .player()
            .animation(fixture.idle)
            .unwrap()
            .seek_time(),
    ];
    assert!(before[0] > 0.0 && before[0] < 1.0);
    fixture.phase(InGamePhase::Paused);
    fixture.tick(5);
    let after = [
        fixture.player().animation(fixture.idle).unwrap().weight(),
        fixture.player().animation(fixture.walk).unwrap().weight(),
        fixture
            .player()
            .animation(fixture.idle)
            .unwrap()
            .seek_time(),
    ];
    for (before, after) in before.into_iter().zip(after) {
        assert!((before - after).abs() < 1e-6, "blend ticked while paused");
    }
    fixture.phase(InGamePhase::Running);
    fixture.tick(2);
    assert!(
        fixture.player().animation(fixture.idle).unwrap().weight() > before[0],
        "the blend did not resume"
    );
    fixture.tick(20);
    let root = fixture
        .app
        .world()
        .get::<Transform>(fixture.owner)
        .unwrap()
        .translation;
    assert!(
        (fixture.foot(fixture.left[2]).z - root.z).abs() < 0.025,
        "idle must replant after the interrupted fade"
    );
}

#[test]
fn avatar_foot_unseen_graph_does_not_tick_and_pauses_independently() {
    let mut fixture = Fixture::new();
    let displayed = fixture.transforms();
    let seek = fixture
        .player()
        .animation(fixture.walk)
        .unwrap()
        .seek_time();
    let graph = fixture
        .app
        .world_mut()
        .entity_mut(fixture.animator)
        .take::<AnimationGraphHandle>()
        .unwrap();
    for _ in 0..5 {
        fixture
            .app
            .world_mut()
            .get_mut::<Transform>(fixture.owner)
            .unwrap()
            .translation
            .z += 0.03;
        fixture.tick(1);
    }
    assert!(
        (fixture
            .player()
            .animation(fixture.walk)
            .unwrap()
            .seek_time()
            - seek)
            .abs()
            < 1e-6,
        "an unseen graph must not advance"
    );
    fixture.phase(InGamePhase::Paused);
    fixture.tick(1);
    fixture
        .app
        .world_mut()
        .entity_mut(fixture.animator)
        .insert(graph);
    fixture.tick(2);
    same_pose(fixture.transforms(), displayed);
    assert!(
        (fixture
            .player()
            .animation(fixture.walk)
            .unwrap()
            .seek_time()
            - seek)
            .abs()
            < 1e-6
    );
}

#[test]
fn avatar_foot_unseen_graph_freezes_an_in_progress_blend() {
    let mut fixture = Fixture::new();
    fixture.gait(Gait::Idle);
    fixture.tick(1);
    let before = [
        fixture.player().animation(fixture.idle).unwrap().weight(),
        fixture.player().animation(fixture.walk).unwrap().weight(),
    ];
    assert!(before[0] > 0.0 && before[0] < 1.0);
    let graph = fixture
        .app
        .world_mut()
        .entity_mut(fixture.animator)
        .take::<AnimationGraphHandle>()
        .unwrap();
    fixture.tick(5);
    let after = [
        fixture.player().animation(fixture.idle).unwrap().weight(),
        fixture.player().animation(fixture.walk).unwrap().weight(),
    ];
    for (before, after) in before.into_iter().zip(after) {
        assert!((before - after).abs() < 1e-6, "blend ticked while unseen");
    }
    fixture
        .app
        .world_mut()
        .entity_mut(fixture.animator)
        .insert(graph);
    fixture.tick(2);
    assert!(
        fixture.player().animation(fixture.idle).unwrap().weight() > before[0],
        "the blend did not resume when visible"
    );
}

#[test]
fn avatar_foot_death_recovery_during_pause_keeps_the_graph_paused() {
    let mut fixture = Fixture::new();
    fixture.phase(InGamePhase::Paused);
    fixture.tick(1);
    fixture
        .app
        .world_mut()
        .entity_mut(fixture.owner)
        .insert(Dying {
            motion: DeathMotion::Slump,
            t0: 0.0,
            at: Vec3::ZERO,
            yaw: 0.0,
        });
    fixture.tick(1);
    fixture
        .app
        .world_mut()
        .entity_mut(fixture.owner)
        .remove::<Dying>();
    fixture.tick(1);
    assert!(
        fixture
            .player()
            .animation(fixture.walk)
            .unwrap()
            .is_paused(),
        "removing Dying must not restart a paused graph"
    );
    fixture.phase(InGamePhase::Running);
    fixture.tick(1);
    assert!(
        !fixture
            .player()
            .animation(fixture.walk)
            .unwrap()
            .is_paused()
    );
}

#[test]
fn avatar_foot_exclusive_pose_during_pause_discards_the_old_plant() {
    let mut fixture = Fixture::new();
    fixture.phase(InGamePhase::Paused);
    fixture.tick(1);
    fixture
        .app
        .world_mut()
        .entity_mut(fixture.animator)
        .remove::<AnimationGraphHandle>();
    fixture
        .app
        .world_mut()
        .entity_mut(fixture.owner)
        .insert(ExclusiveAvatarPose);
    let exclusive = Quat::from_rotation_z(0.7);
    fixture
        .app
        .world_mut()
        .get_mut::<Transform>(fixture.left[0])
        .unwrap()
        .rotation = exclusive;
    fixture.tick(1);
    fixture
        .app
        .world_mut()
        .entity_mut(fixture.owner)
        .remove::<ExclusiveAvatarPose>();
    fixture.tick(1);
    let after = fixture
        .app
        .world()
        .get::<Transform>(fixture.left[0])
        .unwrap()
        .rotation;
    assert!(
        after.dot(exclusive).abs() > 1.0 - 1e-6,
        "the old planted pose overwrote the exclusive owner"
    );
}

#[test]
fn avatar_foot_death_captures_displayed_pose_visible_and_unseen() {
    for (visible, paused) in [(true, false), (false, false), (true, true), (false, true)] {
        let mut fixture = Fixture::new();
        let displayed = fixture.transforms();
        if !visible {
            fixture
                .app
                .world_mut()
                .entity_mut(fixture.animator)
                .remove::<AnimationGraphHandle>();
            fixture.tick(1);
        }
        if paused {
            fixture.phase(InGamePhase::Paused);
            fixture.tick(1);
            same_pose(fixture.transforms(), displayed);
        }
        fixture
            .app
            .world_mut()
            .entity_mut(fixture.owner)
            .insert(Dying {
                motion: DeathMotion::Slump,
                t0: 0.0,
                at: Vec3::ZERO,
                yaw: 0.0,
            });
        fixture.tick(1);
        same_pose(fixture.transforms(), displayed);

        if paused {
            fixture.phase(InGamePhase::Running);
            fixture.tick(1);
        }
        fixture.app.world_mut().resource_mut::<DeathClock>().0 = 0.6;
        fixture.tick(1);
        let death = fixture.transforms();
        assert!(death[2].rotation.angle_between(displayed[2].rotation) > 0.05);
        fixture.tick(1);
        same_pose(fixture.transforms(), death);
    }
}

#[test]
fn avatar_foot_culled_prone_death_keeps_the_prone_root() {
    for gait in [Gait::Prone, Gait::Crawl] {
        let mut fixture = Fixture::new();
        fixture.cull();
        fixture.gait(gait);
        fixture.tick(20);
        let root = fixture.app.world().get::<Transform>(fixture.model).unwrap();
        assert!(root.rotation.angle_between(Quat::IDENTITY) > std::f32::consts::FRAC_PI_4);
        fixture.start_slump();
        fixture.tick(1);
        let captured = *fixture.app.world().get::<Transform>(fixture.model).unwrap();
        assert!(
            captured.rotation.angle_between(Quat::IDENTITY) > std::f32::consts::FRAC_PI_4,
            "{gait:?} death restored an obsolete upright root"
        );
        fixture.app.world_mut().resource_mut::<DeathClock>().0 = 0.6;
        fixture.tick(1);
        let posed = fixture.app.world().get::<Transform>(fixture.model).unwrap();
        assert!(
            posed.rotation.dot(captured.rotation).abs() > 1.0 - 1e-6
                && posed.translation.distance(captured.translation) < 1e-5,
            "an already prone body was toppled again"
        );
    }
}

#[test]
fn avatar_foot_culled_same_frame_prone_death_keeps_the_live_root() {
    let mut fixture = Fixture::new();
    fixture.cull();
    fixture.gait(Gait::Prone);
    fixture.start_slump();
    fixture.tick(1);
    let root = fixture.app.world().get::<Transform>(fixture.model).unwrap();
    assert!(
        root.rotation.angle_between(Quat::IDENTITY) > 0.1 && root.translation.y > 0.01,
        "same-frame prone death restored an obsolete upright root"
    );
}

#[test]
fn avatar_foot_culled_same_frame_tilted_death_keeps_the_live_root() {
    let mut fixture = Fixture::new();
    fixture.cull();
    fixture
        .app
        .world_mut()
        .get_mut::<StalkerModel>(fixture.model)
        .unwrap()
        .pitch = 1.2;
    fixture
        .app
        .world_mut()
        .get_mut::<Transform>(fixture.model)
        .unwrap()
        .rotation = Quat::from_rotation_x(1.2);
    fixture.start_slump();
    fixture.tick(1);
    let root = fixture.app.world().get::<Transform>(fixture.model).unwrap();
    assert!(
        root.rotation.angle_between(Quat::IDENTITY) > std::f32::consts::FRAC_PI_4,
        "same-frame tilted death restored an obsolete upright root"
    );
}

#[test]
fn avatar_foot_culled_same_frame_death_preserves_an_eligible_pose() {
    let mut fixture = Fixture::new();
    let displayed = fixture.transforms();
    fixture.cull();
    fixture.start_slump();
    fixture.tick(1);
    same_pose(fixture.transforms(), displayed);
}

#[path = "anim_trace.rs"]
mod trace;
