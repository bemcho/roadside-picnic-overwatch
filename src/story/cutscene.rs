//! Cut scenes: Roadside's side of `gt_cutscene`, whose reel moves the camera
//! shot by shot and draws the letterbox and its captions. While a scene plays
//! (`CutScene::Playing`) the follow camera stands aside, the stalker's keys
//! and clicks are swallowed (all but the playtest shortcut, mute and save) and
//! any click order is dropped, so the galosh settles and the stalker stands;
//! Esc or Enter skips. The world goes on: a shimmer still crawls, Kirill still
//! walks. A shot can also drain the colour or be filmed in an interior set,
//! the camera keeps above the ground, and the view's focus moves with the
//! shot, so detail streams in where it looks.

use std::ops::Deref;

use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::ColorGrading;
use gt_cutscene::{
    Cutscene, CutsceneEnded, CutsceneOverlay, CutscenePlaying, CutscenePlugin, CutsceneStyle,
    CutsceneSystems, Outcome, PlayCutscene, SkipCutscene, StopCutscene,
};

use gt_settings::{Actions, Binding, Bindings, SettingsSystems};

use crate::player::controls::GameAction;
use crate::player::{
    MoveOrder, OrbitCamera, OrbitView, Player, PlayerCamera, Respawn, ViewRoam, recall,
};
use crate::states::{CutScene, InGamePhase, InputCapture};
use crate::ui::text;
use crate::world::{Indoors, Terrain, ViewFocus};

use super::Epilogue;

pub(super) use gt_cutscene::Mark;

/// Fixed keys a cut scene leaves to the player: playtest quit and save.
/// The mute action is kept separately, by its current binding.
const KEPT: [KeyCode; 2] = [KeyCode::F12, KeyCode::F5];
/// How fast the colour drains, per second.
const DRAIN_RATE: f32 = 1.2;
/// How far the view dims once fully drained, in stops.
const DIM: f32 = -0.8;
/// The camera keeps this far above the ground.
const CLEARANCE: f32 = 0.4;
/// The letterbox's place among the game's screens.
const LETTERBOX_Z: i32 = 40;
/// The name of Chapter 1's epilogue, whose end the save waits for.
pub(super) const EPILOGUE: &str = "chapter1 Done";

/// One shot: the reel's camera move and caption, and what the game adds.
#[derive(Clone, Debug)]
pub(super) struct Shot {
    take: gt_cutscene::Shot,
    /// How much of the colour drains out of the view, 0 to 1.
    pub drain: f32,
    /// Filmed in an interior set: the camera sees only the set, ignores the
    /// ground, and leaves the view's focus where the last outdoor shot put it.
    pub indoors: Option<Indoors>,
}

impl Deref for Shot {
    type Target = gt_cutscene::Shot;

    fn deref(&self) -> &Self::Target {
        &self.take
    }
}

impl Shot {
    pub(super) fn moving(seconds: f32, eye: [Mark; 2], look: [Mark; 2]) -> Self {
        Self {
            take: gt_cutscene::Shot::moving(seconds, eye, look),
            drain: 0.0,
            indoors: None,
        }
    }

    pub(super) fn held(seconds: f32, eye: Mark, look: Mark) -> Self {
        Self::moving(seconds, [eye; 2], [look; 2])
    }

    /// A black card, the camera meanwhile over `over` so its detail streams in.
    pub(super) fn card(seconds: f32, caption: &'static str, over: Vec3) -> Self {
        let framed = Self::held(
            seconds,
            Mark::at(over + Vec3::new(0.0, 12.0, 12.0)),
            Mark::at(over),
        );
        Self {
            take: framed.take.card(),
            ..framed
        }
        .saying(caption)
    }

    pub(super) fn saying(self, caption: &'static str) -> Self {
        Self {
            take: self.take.saying(caption),
            ..self
        }
    }

    pub(super) fn drained(self, drain: f32) -> Self {
        Self { drain, ..self }
    }

    pub(super) fn inside(self, indoors: Indoors) -> Self {
        Self {
            indoors: Some(indoors),
            ..self
        }
    }
}

/// The scenes on their way through the reel, while `CutScene` is `Playing`.
#[derive(Resource, Default)]
pub(super) struct Takes {
    /// Cued, not yet handed to the reel.
    pending: Option<(String, Vec<Shot>)>,
    /// The shots of the scene the reel plays now. A scene cued over it waits
    /// in `pending`, so it never lends its drain or interiors to this one.
    playing: Vec<Shot>,
    /// The drain's eased amount.
    drain: f32,
}

/// Starts a cut scene (an empty one is none). It rolls from the next frame.
pub(super) fn play(
    commands: &mut Commands,
    next: &mut NextState<CutScene>,
    name: impl Into<String>,
    shots: Vec<Shot>,
) {
    if shots.is_empty() {
        return;
    }
    let cued = (name.into(), shots);
    commands.queue(move |world: &mut World| {
        world.get_resource_or_init::<Takes>().pending = Some(cued);
    });
    // Never re-entered: that would run OnExit, dropping the new scene.
    next.set_if_different(CutScene::Playing);
}

pub(super) struct ScenesPlugin;

impl Plugin for ScenesPlugin {
    fn build(&self, app: &mut App) {
        let playing = || in_state(CutScene::Playing);
        let running = || in_state(InGamePhase::Running);
        app.add_plugins(CutscenePlugin {
            style: CutsceneStyle {
                z: LETTERBOX_Z,
                hint_text: text::SCENE_SKIP.into(),
                ..default()
            },
        })
        // Paused or dead, the reel stands still.
        .configure_sets(PostUpdate, CutsceneSystems::Roll.run_if(running()))
        .add_systems(
            PreUpdate,
            (
                send_takes,
                // Not while paused, so Esc can still resume a game paused
                // just as a scene began.
                swallow_input
                    .after(InputSystems)
                    .after(SettingsSystems::Apply)
                    .in_set(InputCapture)
                    .run_if(playing())
                    .run_if(running()),
            ),
        )
        .add_systems(OnEnter(CutScene::Playing), begin_cutscene)
        .add_systems(OnExit(CutScene::Playing), end_cutscene)
        .add_systems(
            PostUpdate,
            (
                stop_on_respawn
                    .run_if(playing())
                    .before(CutsceneSystems::Control),
                (
                    let_picking_through,
                    film.run_if(running()).before(TransformSystems::Propagate),
                    end_on_message,
                    close_epilogue,
                )
                    .after(CutsceneSystems::Roll),
            ),
        );
    }
}

/// No part of the letterbox takes the pointer: its root and all under it, once
/// the roll has spawned them.
fn let_picking_through(
    mut commands: Commands,
    overlays: Query<Entity, Added<CutsceneOverlay>>,
    children: Query<&Children>,
) {
    for root in &overlays {
        for part in std::iter::once(root).chain(children.iter_descendants(root)) {
            commands.entity(part).try_insert(Pickable::IGNORE);
        }
    }
}

/// Hands the cued scene to the reel, the frame after its cue.
fn send_takes(takes: Option<ResMut<Takes>>, mut plays: MessageWriter<PlayCutscene>) {
    let Some(mut takes) = takes else {
        return;
    };
    let Some((name, shots)) = takes.pending.take() else {
        return;
    };
    let reel = shots.iter().map(|shot| shot.take.clone()).collect();
    takes.playing = shots;
    takes.drain = 0.0;
    plays.write(PlayCutscene(Cutscene { name, shots: reel }));
}

/// Takes the controls: drops the stalker's order and this frame's input
/// (the scene began after `swallow_input` ran) and readies the colour grading.
fn begin_cutscene(
    mut commands: Commands,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    bindings: Res<Bindings<GameAction>>,
    mut actions: ResMut<Actions<GameAction>>,
    mut orders: Query<&mut MoveOrder, With<Player>>,
    cameras: Query<Entity, With<PlayerCamera>>,
) {
    take_input(&mut keys, &mut mouse, bindings.binding(GameAction::Mute));
    // PreUpdate already sampled the raw input; drop its held and edge states
    // too, before any of the gameplay readers run in Update, but keep the
    // mute: a press on this frame is still heard (the scene keeps its key).
    actions.retain(|action| action == GameAction::Mute);
    for mut order in &mut orders {
        order.cancel();
    }
    for camera in &cameras {
        commands
            .entity(camera)
            .insert_if_new(ColorGrading::default());
    }
}

/// Gives the controls back: the colour returns and the camera snaps back to
/// the stalker.
fn end_cutscene(
    mut commands: Commands,
    mut stops: MessageWriter<StopCutscene>,
    mut cameras: Query<(
        Entity,
        &mut OrbitCamera,
        &mut ViewRoam,
        &mut OrbitView,
        Option<&mut ColorGrading>,
    )>,
) {
    // For a state left any other way than by the reel's end.
    stops.write(StopCutscene);
    commands.remove_resource::<Takes>();
    for (camera, mut orbit, mut roam, mut view, grading) in &mut cameras {
        commands.entity(camera).remove::<Indoors>();
        recall(&mut roam, &mut orbit.0, &mut view);
        if let Some(mut grading) = grading {
            grading.global.post_saturation = 1.0;
            grading.global.exposure = 0.0;
        }
    }
}

/// Swallows the stalker's keys and clicks for the scene; Esc or Enter skips it.
fn swallow_input(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    bindings: Res<Bindings<GameAction>>,
    mut skips: MessageWriter<SkipCutscene>,
) {
    if keys.any_just_pressed([KeyCode::Escape, KeyCode::Enter]) {
        skips.write(SkipCutscene);
    }
    take_input(&mut keys, &mut mouse, bindings.binding(GameAction::Mute));
}

/// Resets every input except the fixed exemptions and the bound mute action.
fn take_input(
    keys: &mut ButtonInput<KeyCode>,
    mouse: &mut ButtonInput<MouseButton>,
    mute: Binding,
) {
    let swallowed: Vec<KeyCode> = keys
        .get_pressed()
        .chain(keys.get_just_released())
        .filter(|key| !KEPT.contains(key) && mute != Binding::Key(**key))
        .copied()
        .collect();
    for key in swallowed {
        keys.reset(key);
    }
    let swallowed: Vec<MouseButton> = mouse
        .get_pressed()
        .chain(mouse.get_just_released())
        .filter(|button| mute != Binding::Mouse(**button))
        .copied()
        .collect();
    for button in swallowed {
        mouse.reset(button);
    }
}

/// The camera a shot moves, grades and takes indoors.
type FilmingCamera = (
    Entity,
    &'static mut Transform,
    Option<&'static mut ColorGrading>,
    Option<&'static Indoors>,
);

/// The drain's exponential approach to its shot's amount over `dt` seconds.
fn ease(drain: f32, target: f32, dt: f32) -> f32 {
    drain + (target - drain) * (1.0 - (-DRAIN_RATE * dt).exp())
}

/// Finishes the pose the reel has just placed: keeps the camera above the
/// ground, takes it in and out of interior sets, grades the colour and moves
/// the view's focus along the shot.
fn film(
    mut commands: Commands,
    (time, terrain): (Res<Time>, Res<Terrain>),
    playing: Option<Res<CutscenePlaying>>,
    takes: Option<ResMut<Takes>>,
    mut cameras: Query<FilmingCamera, With<PlayerCamera>>,
    mut focus: Query<&mut Transform, (With<ViewFocus>, Without<PlayerCamera>)>,
) {
    let (Some(playing), Some(mut takes)) = (playing, takes) else {
        return;
    };
    let Some(&Shot {
        drain: target,
        indoors,
        ..
    }) = takes.playing.get(playing.shot)
    else {
        return;
    };
    takes.drain = ease(takes.drain, target, time.delta_secs());
    let mut eye = playing.eye;
    if indoors.is_none() {
        eye.y = eye.y.max(terrain.mesh_height_at(eye.xz()) + CLEARANCE);
    }
    for (entity, mut camera, grading, inside) in &mut cameras {
        match indoors {
            Some(set) if inside != Some(&set) => {
                commands.entity(entity).insert(set);
            }
            None if inside.is_some() => {
                commands.entity(entity).remove::<Indoors>();
            }
            _ => {}
        }
        *camera = Transform::from_translation(eye).looking_at(playing.look, Vec3::Y);
        if let Some(mut grading) = grading {
            grading.global.post_saturation = 1.0 - takes.drain;
            grading.global.exposure = DIM * takes.drain;
        }
    }
    if indoors.is_none() {
        for mut focus in &mut focus {
            focus.translation = playing.look;
        }
    }
}

/// A death or a load during a scene ends it: the stalker wakes in the hangar,
/// not in it. The skip is for a scene handed to the reel this very frame,
/// which the stop, applied before it, would miss.
fn stop_on_respawn(
    mut respawns: MessageReader<Respawn>,
    mut stops: MessageWriter<StopCutscene>,
    mut skips: MessageWriter<SkipCutscene>,
) {
    if respawns.read().count() > 0 {
        stops.write(StopCutscene);
        skips.write(SkipCutscene);
    }
}

/// A scene over, however it ended, gives the view back, unless another has
/// taken its place or is cued to.
fn end_on_message(
    mut ended: MessageReader<CutsceneEnded>,
    takes: Option<Res<Takes>>,
    mut next: ResMut<NextState<CutScene>>,
) {
    let over = ended
        .read()
        .filter(|end| end.outcome != Outcome::Replaced)
        .count()
        > 0;
    if over && takes.is_none_or(|takes| takes.pending.is_none()) {
        next.set(CutScene::Off);
    }
}

/// The epilogue's reel ending, however it ends, settles it, unless another
/// showing of it takes over, as a load can cue.
fn close_epilogue(
    mut commands: Commands,
    mut ended: MessageReader<CutsceneEnded>,
    playing: Option<Res<CutscenePlaying>>,
    takes: Option<Res<Takes>>,
) {
    if ended.read().filter(|end| end.name == EPILOGUE).count() == 0 {
        return;
    }
    let again = playing.is_some_and(|playing| playing.name == EPILOGUE)
        || takes.is_some_and(|takes| {
            let pending = takes.pending.as_ref();
            pending.is_some_and(|(name, _)| name == EPILOGUE)
        });
    if !again {
        commands.remove_resource::<Epilogue>();
    }
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;
    use crate::player::controls::{TestActions, test_actions};
    use crate::states::AppState;
    use crate::ui::tests::{displayed, hud_app};

    fn still(seconds: f32) -> Shot {
        Shot::held(seconds, Mark::at(Vec3::Y), Mark::at(Vec3::ZERO))
    }

    /// Cues a minute's scene, as the story does.
    fn cue(app: &mut App) {
        app.world_mut()
            .run_system_cached(
                |mut commands: Commands, mut next: ResMut<NextState<CutScene>>| {
                    play(&mut commands, &mut next, "test", vec![still(60.0)]);
                },
            )
            .expect("the system runs");
    }

    /// The glue over the real reel, with one camera and no scene yet.
    fn scene_app() -> App {
        scene_app_with_actions(test_actions())
    }

    fn scene_app_with_actions(controls: TestActions) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .insert_resource(Terrain::new())
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_message::<Respawn>()
            .add_plugins((controls, ScenesPlugin));
        app.world_mut().spawn((PlayerCamera, Transform::default()));
        app.update();
        app
    }

    fn scene_state(app: &App) -> CutScene {
        app.world().resource::<State<CutScene>>().get().clone()
    }

    fn letterboxes(app: &mut App) -> usize {
        let world = app.world_mut();
        world
            .query_filtered::<(), With<CutsceneOverlay>>()
            .iter(world)
            .count()
    }

    fn skip_prompt(app: &mut App) -> Entity {
        let world = app.world_mut();
        world
            .query::<(Entity, &Text)>()
            .iter(world)
            .find_map(|(entity, line)| (line.0 == text::SCENE_SKIP).then_some(entity))
            .expect("scene skip prompt")
    }

    #[test]
    fn death_hides_scene_skip_until_running_again() {
        let mut app = hud_app();
        app.add_plugins(ScenesPlugin);
        cue(&mut app);
        app.update();
        app.update();
        let prompt = skip_prompt(&mut app);
        assert!(displayed(app.world(), prompt));

        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Dead);
        app.update();
        assert!(
            !displayed(app.world(), prompt),
            "the skip prompt is unavailable while dead"
        );
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Running);
        app.update();
        assert!(displayed(app.world(), prompt));

        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Off);
        app.update();
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Dead);
        app.update();
        cue(&mut app);
        app.update();
        app.update();
        let prompt = skip_prompt(&mut app);
        assert!(
            !displayed(app.world(), prompt),
            "a scene starting during death must also stay hidden"
        );
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Running);
        app.update();
        assert!(displayed(app.world(), prompt));
    }

    #[test]
    fn the_drain_eases_in_slowly() {
        let drain = (0..60).fold(0.0, |drain, _| ease(drain, 1.0, 1.0 / 30.0));
        assert!(drain > 0.85 && drain < 0.95, "draining slowly: {drain}");
    }

    #[test]
    fn esc_or_enter_skips_and_f5_stays() {
        let mut app = App::new();
        app.add_message::<SkipCutscene>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .add_plugins(test_actions())
            .add_systems(Update, swallow_input);
        for skip in [KeyCode::Escape, KeyCode::Enter] {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.press(skip);
            keys.press(KeyCode::F5);
            keys.press(KeyCode::KeyW);
            app.update();
            let keys = app.world().resource::<ButtonInput<KeyCode>>();
            assert!(keys.pressed(KeyCode::F5), "kept");
            assert!(!keys.pressed(KeyCode::KeyW) && !keys.pressed(skip));
            let mut skips = app.world_mut().resource_mut::<Messages<SkipCutscene>>();
            assert_eq!(skips.drain().count(), 1, "{skip:?}");
        }
    }

    #[test]
    fn cutscene_entry_clears_cached_gameplay_actions() {
        let mut app = scene_app();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyT);
        app.update();
        assert!(
            app.world()
                .resource::<Actions<GameAction>>()
                .pressed(GameAction::TimeLapse),
            "time lapse works before the scene"
        );

        cue(&mut app);
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear(); // T remains held, while F and G are new presses.
        keys.press(KeyCode::KeyF);
        keys.press(KeyCode::KeyG);
        app.update();
        assert_eq!(scene_state(&app), CutScene::Playing);
        let actions = app.world().resource::<Actions<GameAction>>();
        for action in [GameAction::TimeLapse, GameAction::Interact, GameAction::Nut] {
            assert!(!actions.pressed(action), "{action:?} leaked a hold");
            assert!(!actions.just_pressed(action), "{action:?} leaked a press");
            assert!(
                !actions.just_released(action),
                "{action:?} leaked a release"
            );
        }
    }

    #[test]
    fn a_mute_pressed_on_the_frame_a_scene_begins_is_still_heard() {
        use crate::audio::{AudioMode, toggle_mute};

        for (binding, press) in [
            (Binding::Key(KeyCode::KeyN), false),
            (Binding::Mouse(MouseButton::Back), true),
        ] {
            let controls = test_actions();
            let file = controls.file().to_owned();
            let mut app = scene_app_with_actions(controls);
            app.init_resource::<AudioMode>()
                .add_systems(Update, toggle_mute);
            if press {
                app.world_mut().write_message(gt_settings::Rebind {
                    action: GameAction::Mute,
                    binding,
                });
                app.update();
            }
            cue(&mut app);
            match binding {
                Binding::Key(key) => app
                    .world_mut()
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .press(key),
                Binding::Mouse(button) => app
                    .world_mut()
                    .resource_mut::<ButtonInput<MouseButton>>()
                    .press(button),
            }
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::KeyG);
            app.update();
            assert_eq!(scene_state(&app), CutScene::Playing);
            assert!(
                *app.world().resource::<AudioMode>() == AudioMode::Muted,
                "{binding:?} pressed on the entry frame was lost"
            );
            let actions = app.world().resource::<Actions<GameAction>>();
            assert!(
                !actions.just_pressed(GameAction::Nut),
                "other presses stay dropped"
            );
            let _ = std::fs::remove_file(file);
        }
    }

    #[test]
    fn cutscene_keeps_rebound_mute_not_the_old_key() {
        use gt_settings::Rebind;

        use crate::audio::{AudioMode, toggle_mute};

        let controls = test_actions();
        let file = controls.file().to_owned();
        let mut app = scene_app_with_actions(controls);
        app.init_resource::<AudioMode>()
            .add_systems(Update, toggle_mute);
        cue(&mut app);
        app.update();
        app.update();
        assert_eq!(scene_state(&app), CutScene::Playing);

        // The capture must use the current binding, even on the frame a
        // rebind is applied. The old mute key now means Throw Nut.
        for (action, binding) in [
            (GameAction::Mute, Binding::Key(KeyCode::KeyB)),
            (GameAction::Nut, Binding::Key(KeyCode::KeyN)),
        ] {
            app.world_mut().write_message(Rebind { action, binding });
        }
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.press(KeyCode::KeyB);
        keys.press(KeyCode::KeyN);
        app.update();
        assert!(*app.world().resource::<AudioMode>() == AudioMode::Muted);
        let actions = app.world().resource::<Actions<GameAction>>();
        assert!(actions.just_pressed(GameAction::Mute));
        assert!(!actions.just_pressed(GameAction::Nut));
        assert!(!actions.pressed(GameAction::Nut));

        // Mouse bindings are also supported; the spare mouse button can
        // unmute, but ordinary scene clicks are still swallowed.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut().write_message(Rebind {
            action: GameAction::Mute,
            binding: Binding::Mouse(MouseButton::Back),
        });
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.press(MouseButton::Back);
        mouse.press(MouseButton::Left);
        app.update();
        assert!(*app.world().resource::<AudioMode>() == AudioMode::Audible);
        let mouse = app.world().resource::<ButtonInput<MouseButton>>();
        assert!(!mouse.pressed(MouseButton::Left));
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn every_end_but_replace_turns_the_scene_off() {
        let mut app = scene_app();
        for outcome in [
            Outcome::Finished,
            Outcome::Skipped,
            Outcome::Stopped,
            Outcome::Replaced,
            Outcome::LostCamera,
            Outcome::Refused,
        ] {
            app.world_mut()
                .resource_mut::<NextState<CutScene>>()
                .set(CutScene::Playing);
            app.update();
            app.world_mut().write_message(CutsceneEnded {
                name: "test".into(),
                outcome,
            });
            app.update();
            app.update();
            let expected = if outcome == Outcome::Replaced {
                CutScene::Playing
            } else {
                CutScene::Off
            };
            assert_eq!(scene_state(&app), expected, "{outcome:?}");
        }
    }

    #[test]
    // A stage can cue its scene on the very frame the last one ends.
    fn a_scene_cued_as_another_ends_keeps_the_view() {
        #[derive(Resource)]
        struct Again;

        fn cue_again(
            again: Option<Res<Again>>,
            mut commands: Commands,
            mut next: ResMut<NextState<CutScene>>,
        ) {
            if again.is_some() {
                commands.remove_resource::<Again>();
                play(&mut commands, &mut next, "second", vec![still(60.0)]);
            }
        }

        let mut app = scene_app();
        app.add_systems(Update, cue_again);
        cue(&mut app);
        app.update();
        app.insert_resource(Again);
        app.world_mut().write_message(SkipCutscene);
        app.update();
        app.update();
        assert_eq!(scene_state(&app), CutScene::Playing);
        assert_eq!(app.world().resource::<CutscenePlaying>().name, "second");
        assert_eq!(letterboxes(&mut app), 1);
    }

    #[test]
    fn no_part_of_the_letterbox_takes_the_pointer() {
        let mut app = scene_app();
        cue(&mut app);
        app.update();
        app.update();
        let prompt = skip_prompt(&mut app);
        let world = app.world_mut();
        let parts: Vec<Option<Pickable>> = world
            .query_filtered::<Option<&Pickable>, With<Node>>()
            .iter(world)
            .map(|pickable| pickable.copied())
            .collect();
        assert!(parts.len() > 1, "the root and what is under it");
        assert!(parts.iter().all(|part| *part == Some(Pickable::IGNORE)));
        assert_eq!(
            world.get::<Pickable>(prompt),
            Some(&Pickable::IGNORE),
            "the words too"
        );
    }

    #[test]
    fn a_respawn_stops_the_scene_without_a_letterbox_frame() {
        let mut app = scene_app();
        cue(&mut app);
        app.update();
        app.update();
        assert_eq!(letterboxes(&mut app), 1);
        app.world_mut().write_message(Respawn);
        app.update();
        assert_eq!(letterboxes(&mut app), 0, "gone in the respawn's frame");
        app.update();
        assert_eq!(scene_state(&app), CutScene::Off);

        // And one that arrives as the scene is handed to the reel.
        cue(&mut app);
        app.world_mut().write_message(Respawn);
        app.update();
        assert_eq!(letterboxes(&mut app), 0);
        app.update();
        assert_eq!(scene_state(&app), CutScene::Off);
    }

    /// A press the scene took never switches the head lamp, and it does not
    /// act after the scene has gone either: the lamp's capture drains the
    /// frame's messages whether or not the frame allows a press, so only a
    /// press that arrives after the scene is left to judge — and a repeat of
    /// the held key is not a new press.
    #[test]
    fn a_swallowed_press_never_switches_the_head_lamp() {
        use bevy::input::ButtonState;
        use bevy::input::keyboard::{Key, KeyboardFocusLost, KeyboardInput, keyboard_input_system};

        use crate::player::lamps::{
            HeadLampMode, HeadLampPress, capture_head_lamp_press, head_lamp, toggle_head_lamp,
        };
        use crate::world::WorldClock;

        /// The scene's own reset, as `swallow_input` makes it in `PreUpdate`,
        /// only while the scene plays.
        fn scene_takes_input(
            mut keys: ResMut<ButtonInput<KeyCode>>,
            mut mouse: ResMut<ButtonInput<MouseButton>>,
        ) {
            take_input(&mut keys, &mut mouse, Binding::Key(KeyCode::KeyN));
        }

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(crate::player::controls::test_actions())
            .init_resource::<ButtonInput<Key>>()
            .init_resource::<HeadLampPress>()
            .add_message::<KeyboardInput>()
            .add_message::<KeyboardFocusLost>()
            .insert_resource(State::new(InGamePhase::Running))
            .insert_resource(State::new(CutScene::Playing))
            .init_resource::<gt_atmos::Atmos>()
            .insert_resource(WorldClock::at(0.0)) // midnight: automatic on
            .add_systems(
                PreUpdate,
                (
                    keyboard_input_system.in_set(InputSystems),
                    scene_takes_input
                        .run_if(in_state(CutScene::Playing))
                        .in_set(InputCapture),
                    capture_head_lamp_press.after(gt_settings::SettingsSystems::Actions),
                )
                    .chain(),
            )
            .add_systems(Update, toggle_head_lamp);
        fn lamp_mode(app: &App, lamp: Entity) -> HeadLampMode {
            *app.world()
                .get::<HeadLampMode>(lamp)
                .expect("the head lamp")
        }
        /// The message the window sends for the toggle key.
        fn press_o(repeat: bool) -> KeyboardInput {
            KeyboardInput {
                key_code: KeyCode::KeyO,
                logical_key: Key::Character("o".into()),
                state: ButtonState::Pressed,
                text: Some("o".into()),
                repeat,
                window: Entity::PLACEHOLDER,
            }
        }

        let player = app.world_mut().spawn(Player::default()).id();
        let lamp = app.world_mut().spawn((head_lamp(), ChildOf(player))).id();
        app.update();
        assert_eq!(
            lamp_mode(&app, lamp),
            HeadLampMode::Auto,
            "automatic at midnight"
        );

        app.world_mut().write_message(press_o(false));
        app.update();
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .pressed(KeyCode::KeyO),
            "the scene took the key"
        );
        assert_eq!(
            lamp_mode(&app, lamp),
            HeadLampMode::Auto,
            "a press the scene took never switches the lamp"
        );

        // The scene ends, and the key is still held: the OS repeats it, and
        // `ButtonInput` takes the repeat back as a fresh press (asserted), but
        // the message says it is a repeat, so the capture records nothing. A
        // reader that had not drained the scene's press would find that older
        // fresh message here and switch the lamp.
        app.insert_resource(State::new(CutScene::Off));
        app.world_mut().write_message(press_o(true));
        app.update();
        assert!(
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::KeyO),
            "the repeat really re-inserted just_pressed"
        );
        assert_eq!(
            lamp_mode(&app, lamp),
            HeadLampMode::Auto,
            "the ended scene left no press to act on"
        );
    }
}
