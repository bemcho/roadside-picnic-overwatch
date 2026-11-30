//! Rigs nobody sees skip Bevy's bone animation. `animate_targets` evaluates
//! every bone of every rig each frame (1.7 ms on a Zone walk, most of it guards
//! and townsfolk out of sight), and skips a bone only when its player has no
//! animation graph. So a rig none of whose skinned meshes any view (camera or
//! shadow cascade) saw this frame lends its graph to [`UnseenRig`] until one is
//! seen again: its clips hold still meanwhile, which nothing on screen shows.
//! A player no skinned mesh is known to belong to always runs.

use bevy::animation::{AnimatedBy, AnimationPlayer};
use bevy::ecs::entity::EntityHashSet;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::prelude::*;

/// A rig's animation graph, held aside while none of its meshes is in a view.
#[derive(Component)]
pub(crate) struct UnseenRig(AnimationGraphHandle);

/// The animation players whose skinned meshes the views saw this frame, and
/// every player some skinned mesh is known to belong to.
#[derive(Resource, Default)]
pub(crate) struct SeenRigs {
    pub(crate) seen: EntityHashSet,
    known: EntityHashSet,
}

/// Notes which players' skinned meshes are in a view, after visibility checks.
pub(crate) fn note_seen_rigs(
    meshes: Query<(&SkinnedMesh, &ViewVisibility)>,
    bones: Query<&AnimatedBy>,
    mut rigs: ResMut<SeenRigs>,
) {
    rigs.seen.clear();
    rigs.known.clear();
    for (mesh, sight) in &meshes {
        let Some(&AnimatedBy(player)) = mesh.joints.iter().find_map(|&bone| bones.get(bone).ok())
        else {
            continue;
        };
        rigs.known.insert(player);
        if sight.get() {
            rigs.seen.insert(player);
        }
    }
}

/// Lends unseen rigs' graphs aside and gives seen ones theirs back; the change
/// takes effect at the next frame's animation.
pub(crate) fn freeze_unseen_rigs(
    mut commands: Commands,
    rigs: Res<SeenRigs>,
    running: Query<(Entity, &AnimationGraphHandle), With<AnimationPlayer>>,
    frozen: Query<(Entity, &UnseenRig)>,
) {
    for (player, graph) in &running {
        if rigs.known.contains(&player) && !rigs.seen.contains(&player) {
            commands
                .entity(player)
                .remove::<AnimationGraphHandle>()
                .insert(UnseenRig(graph.clone()));
        }
    }
    for (player, UnseenRig(graph)) in &frozen {
        if rigs.seen.contains(&player) || !rigs.known.contains(&player) {
            commands
                .entity(player)
                .remove::<UnseenRig>()
                .insert(graph.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::camera::visibility::ViewVisibility;

    use super::*;

    /// A player, one bone it animates and a skinned mesh on that bone.
    fn rig(app: &mut App, sight: ViewVisibility) -> (Entity, Entity) {
        let world = app.world_mut();
        let player = world
            .spawn((AnimationPlayer::default(), AnimationGraphHandle::default()))
            .id();
        let bone = world.spawn(AnimatedBy(player)).id();
        let mesh = world
            .spawn((
                SkinnedMesh {
                    inverse_bindposes: Handle::default(),
                    joints: vec![bone],
                },
                sight,
            ))
            .id();
        (player, mesh)
    }

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<SeenRigs>()
            .add_systems(Update, (note_seen_rigs, freeze_unseen_rigs).chain());
        app
    }

    fn running(app: &App, player: Entity) -> bool {
        let entity = app.world().entity(player);
        assert!(entity.contains::<UnseenRig>() != entity.contains::<AnimationGraphHandle>());
        entity.contains::<AnimationGraphHandle>()
    }

    #[test]
    fn an_unseen_rig_freezes_and_thaws_when_seen() {
        let mut app = app();
        let (player, mesh) = rig(&mut app, ViewVisibility::HIDDEN);
        let (shown, _) = rig(&mut app, ViewVisibility::VISIBLE);
        app.update();
        assert!(!running(&app, player));
        assert!(running(&app, shown));

        *app.world_mut().get_mut::<ViewVisibility>(mesh).unwrap() = ViewVisibility::VISIBLE;
        app.update();
        assert!(running(&app, player));
    }

    #[test]
    fn a_player_without_a_known_mesh_keeps_running() {
        let mut app = app();
        let player = app
            .world_mut()
            .spawn((AnimationPlayer::default(), AnimationGraphHandle::default()))
            .id();
        app.update();
        assert!(running(&app, player));
    }

    #[test]
    fn one_seen_mesh_keeps_its_rig_running() {
        let mut app = app();
        let (player, _) = rig(&mut app, ViewVisibility::HIDDEN);
        let bone = app.world_mut().spawn(AnimatedBy(player)).id();
        app.world_mut().spawn((
            SkinnedMesh {
                inverse_bindposes: Handle::default(),
                joints: vec![bone],
            },
            ViewVisibility::VISIBLE,
        ));
        app.update();
        assert!(running(&app, player));
    }
}
