//! How Arthur looks: the construction worker's rigged model (Kirill and
//! Tender wear the other two townsfolk), its clips cross-faded by his
//! `Stride`, and the body tipped face-down while he lies or crawls (the
//! rig's crawl clip is authored upright, as the stalker's is).

use std::time::Duration;

use bevy::prelude::*;
use bevy::world_serialization::{WorldAssetRoot, WorldInstanceReady};

use super::Arthur;
use crate::assets::{PreloadedAssets, TOWNSFOLK};
use crate::player::{DeathRig, Gait, Rig, Stride};

/// The construction worker, among `TOWNSFOLK`.
const MODEL: usize = 2;
const MODEL_SCALE: f32 = 1.84;
/// The townsfolk rigs' clips (the exporter sorts them by name), and the
/// gaits they show.
const CLIPS: [(usize, Gait); 4] = [
    (0, Gait::Crawl),
    (1, Gait::Idle),
    (3, Gait::Run),
    (4, Gait::Walk),
];
/// The speed each clip's steps match, in m/s; the walk's as the crew's.
const CLIP_PACE: [f32; 4] = [0.7, 1.0, 4.5, 1.6];
const BLEND: Duration = Duration::from_millis(250);
/// Forward pitch of the body prone, short of flat as the stalker's.
const PRONE_PITCH: f32 = 82.0_f32.to_radians();
/// The prone body raised by its chest and pulled back to the hips.
const PRONE_LIFT: f32 = 0.22;
const PRONE_PULL_BACK: f32 = 0.85;
/// How quickly he drops prone or gets up, per second.
const PITCH_RATE: f32 = 6.0;

/// Arthur's animation graph and its nodes, in `CLIPS` order.
#[derive(Resource)]
pub(in crate::story) struct ArthurLook(Handle<AnimationGraph>, [AnimationNodeIndex; 4]);

/// The animation player in Arthur's model, and the clip it plays.
#[derive(Component)]
pub(in crate::story) struct ArthurAnimator {
    owner: Entity,
    clip: usize,
}

/// Arthur's model under his root, and how far it is tipped forward.
#[derive(Component)]
pub(in crate::story) struct ArthurModel {
    pitch: f32,
}

pub(in crate::story) fn preload_arthur(
    mut commands: Commands,
    server: Res<AssetServer>,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut preloaded: ResMut<PreloadedAssets>,
) {
    let path = TOWNSFOLK[MODEL];
    let clips = CLIPS.map(|(index, _)| {
        server.load::<AnimationClip>(GltfAssetLabel::Animation(index).from_asset(path))
    });
    preloaded
        .0
        .extend(clips.iter().cloned().map(Handle::untyped));
    let (graph, nodes) = AnimationGraph::from_clips(clips);
    commands.insert_resource(ArthurLook(
        graphs.add(graph),
        [nodes[0], nodes[1], nodes[2], nodes[3]],
    ));
}

pub(super) fn spawn_model(arthur: &mut ChildSpawnerCommands, server: &AssetServer) {
    let scene = GltfAssetLabel::Scene(0).from_asset(TOWNSFOLK[MODEL]);
    arthur
        .spawn((
            ArthurModel { pitch: 0.0 },
            DeathRig::new(Rig::TOWNSFOLK[MODEL]),
            Transform::from_scale(Vec3::splat(MODEL_SCALE)),
            WorldAssetRoot(server.load(scene)),
        ))
        .observe(attach_animator);
}

/// Which of `CLIPS` shows `gait`: lying still holds the crawl.
fn clip_of(gait: Gait) -> usize {
    let shown = if gait.is_prone() { Gait::Crawl } else { gait };
    CLIPS
        .iter()
        .position(|&(_, clip)| clip == shown)
        .unwrap_or(1)
}

fn attach_animator(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    look: Res<ArthurLook>,
    models: Query<&ChildOf>,
    children: Query<&Children>,
    mut players: Query<&mut AnimationPlayer>,
) {
    let Ok(parent) = models.get(ready.entity) else {
        return;
    };
    let idle = clip_of(Gait::Idle);
    for entity in children.iter_descendants(ready.entity) {
        let Ok(mut player) = players.get_mut(entity) else {
            continue;
        };
        let mut transitions = AnimationTransitions::new();
        transitions
            .play(&mut player, look.1[idle], Duration::ZERO)
            .repeat();
        commands.entity(entity).insert((
            AnimationGraphHandle(look.0.clone()),
            transitions,
            ArthurAnimator {
                owner: parent.parent(),
                clip: idle,
            },
        ));
    }
}

/// Plays the clip of his gait, in step with his pace.
pub(in crate::story) fn animate_arthur(
    look: Res<ArthurLook>,
    arthurs: Query<(&Arthur, &Stride)>,
    mut animators: Query<(
        &mut ArthurAnimator,
        &mut AnimationPlayer,
        &mut AnimationTransitions,
    )>,
) {
    for (mut animator, mut player, mut transitions) in &mut animators {
        let Ok((arthur, stride)) = arthurs.get(animator.owner) else {
            continue;
        };
        let clip = clip_of(stride.0);
        if clip != animator.clip {
            transitions.play(&mut player, look.1[clip], BLEND).repeat();
            animator.clip = clip;
        }
        if let Some(playing) = player.animation_mut(look.1[clip]) {
            let speed = match stride.0 {
                Gait::Idle => 1.0,
                _ => arthur.pace() / CLIP_PACE[clip],
            };
            playing.set_speed(speed);
        }
    }
}

/// Tips him face-down while he lies or crawls, and stands him up after.
pub(in crate::story) fn pose_arthur(
    time: Res<Time>,
    arthurs: Query<&Stride, With<Arthur>>,
    mut models: Query<(&mut ArthurModel, &mut Transform, &ChildOf)>,
) {
    let blend = 1.0 - (-PITCH_RATE * time.delta_secs()).exp();
    for (mut model, mut transform, parent) in &mut models {
        let Ok(stride) = arthurs.get(parent.parent()) else {
            continue;
        };
        let target = if stride.0.is_prone() {
            PRONE_PITCH
        } else {
            0.0
        };
        model.pitch += (target - model.pitch) * blend;
        let down = model.pitch / PRONE_PITCH;
        transform.rotation = Quat::from_rotation_x(model.pitch);
        transform.translation = Vec3::new(0.0, PRONE_LIFT * down, -PRONE_PULL_BACK * down);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::Player;

    #[test]
    fn each_gait_has_a_clip_and_lying_still_holds_the_crawl() {
        assert_eq!(CLIPS[clip_of(Gait::Prone)].1, Gait::Crawl);
        assert_eq!(CLIPS[clip_of(Gait::Run)].1, Gait::Run);
        assert_eq!(CLIPS[clip_of(Gait::Jump)].1, Gait::Idle);
        assert_eq!(
            CLIP_PACE[clip_of(Gait::Crawl)],
            Player::default().crawl_speed
        );
    }
}
