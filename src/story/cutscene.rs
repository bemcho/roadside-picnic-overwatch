//! Cut scenes: a reel of camera shots over the running Zone, letterboxed and
//! captioned. While one plays (`CutScene::Playing`) the follow camera stands
//! aside, the stalker's keys and clicks are swallowed (all but the playtest shortcut, mute and
//! save) and any click order is dropped, so the galosh settles and the stalker
//! stands; Esc or Enter skips. The world goes on: a shimmer still crawls,
//! Kirill still walks. A shot can be a black card, and can drain the colour.
//! The view's focus moves with the shot, so detail streams in where it looks.

use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::render::view::ColorGrading;

use crate::player::{MoveOrder, OrbitCamera, Player, PlayerCamera, Respawn};
use crate::states::{CutScene, InGamePhase, InputCapture};
use crate::ui::text;
use crate::world::{Indoors, Terrain, ViewFocus};

/// Keys a cut scene leaves to the player: playtest quit, mute, save.
const KEPT: [KeyCode; 3] = [KeyCode::F12, KeyCode::KeyN, KeyCode::F5];
/// How fast a card blacks out and the colour drains, per second.
const CARD_RATE: f32 = 4.0;
const DRAIN_RATE: f32 = 1.2;
/// How far the view dims once fully drained, in stops.
const DIM: f32 = -0.8;
/// A caption fades in over this, from its shot's start.
const CAPTION_FADE: f32 = 0.5;
/// The camera keeps this far above the ground.
const CLEARANCE: f32 = 0.4;

/// Where a shot's camera stands or looks: a point, or a spot kept beside
/// someone as they move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Mark {
    pub(super) on: Option<Entity>,
    pub(super) offset: Vec3,
}

impl Mark {
    pub(super) fn at(point: Vec3) -> Self {
        Self {
            on: None,
            offset: point,
        }
    }

    pub(super) fn on(entity: Entity, offset: Vec3) -> Self {
        Self {
            on: Some(entity),
            offset,
        }
    }
}

/// One shot: the camera eases from the first eye and look to the second.
#[derive(Clone, Debug)]
pub(super) struct Shot {
    pub seconds: f32,
    pub eye: [Mark; 2],
    pub look: [Mark; 2],
    pub caption: &'static str,
    /// A black card over the view, its caption in the middle.
    pub card: bool,
    /// How much of the colour drains out of the view, 0 to 1.
    pub drain: f32,
    /// Filmed in an interior set: the camera sees only the set, ignores the
    /// ground, and leaves the view's focus where the last outdoor shot put it.
    pub indoors: Option<Indoors>,
}

impl Shot {
    pub(super) fn moving(seconds: f32, eye: [Mark; 2], look: [Mark; 2]) -> Self {
        Self {
            seconds,
            eye,
            look,
            caption: "",
            card: false,
            drain: 0.0,
            indoors: None,
        }
    }

    pub(super) fn held(seconds: f32, eye: Mark, look: Mark) -> Self {
        Self::moving(seconds, [eye; 2], [look; 2])
    }

    /// A black card, the camera meanwhile over `over` so its detail streams in.
    pub(super) fn card(seconds: f32, caption: &'static str, over: Vec3) -> Self {
        Self {
            card: true,
            caption,
            ..Self::held(
                seconds,
                Mark::at(over + Vec3::new(0.0, 12.0, 12.0)),
                Mark::at(over),
            )
        }
    }

    pub(super) fn saying(self, caption: &'static str) -> Self {
        Self { caption, ..self }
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

/// The cut scene playing: its shots, where it is, and the card's and the
/// drain's eased amounts.
#[derive(Resource, Debug)]
pub(super) struct Reel {
    shots: Vec<Shot>,
    index: usize,
    age: f32,
    skipped: bool,
    card: f32,
    drain: f32,
}

impl Reel {
    fn new(shots: Vec<Shot>) -> Self {
        Self {
            shots,
            index: 0,
            age: 0.0,
            skipped: false,
            card: 0.0,
            drain: 0.0,
        }
    }

    fn shot(&self) -> Option<&Shot> {
        self.shots.get(self.index)
    }

    /// Seconds since the reel began.
    pub(super) fn elapsed(&self) -> f32 {
        self.shots[..self.index.min(self.shots.len())]
            .iter()
            .map(|shot| shot.seconds)
            .sum::<f32>()
            + self.age
    }

    /// Moves `dt` seconds on; false once the reel has run out or was skipped.
    fn advance(&mut self, dt: f32) -> bool {
        self.age += dt;
        while let Some(shot) = self.shot()
            && self.age >= shot.seconds
        {
            self.age -= shot.seconds;
            self.index += 1;
        }
        let Some(shot) = self.shot() else {
            return false;
        };
        let (card, drain) = (f32::from(u8::from(shot.card)), shot.drain);
        self.card += (card - self.card) * response(CARD_RATE, dt);
        self.drain += (drain - self.drain) * response(DRAIN_RATE, dt);
        !self.skipped
    }

    /// How far through its shot the camera has eased, 0 to 1.
    fn progress(&self) -> f32 {
        self.shot().map_or(1.0, |shot| {
            let t = (self.age / shot.seconds).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        })
    }
}

fn response(rate: f32, dt: f32) -> f32 {
    1.0 - (-rate * dt).exp()
}

/// Starts a cut scene (an empty one is none).
pub(super) fn play(commands: &mut Commands, next: &mut NextState<CutScene>, shots: Vec<Shot>) {
    if shots.is_empty() {
        return;
    }
    commands.insert_resource(Reel::new(shots));
    // Never re-entered: that would run OnExit, dropping the new reel.
    next.set_if_different(CutScene::Playing);
}

pub(super) struct CutscenePlugin;

impl Plugin for CutscenePlugin {
    fn build(&self, app: &mut App) {
        let playing = || in_state(CutScene::Playing);
        app.add_systems(
            PreUpdate,
            // Not while paused, so Esc can still resume a game paused
            // just as a scene began.
            swallow_input
                .after(InputSystems)
                .in_set(InputCapture)
                .run_if(playing())
                .run_if(in_state(InGamePhase::Running)),
        )
        .add_systems(OnEnter(CutScene::Playing), begin_cutscene)
        .add_systems(OnExit(CutScene::Playing), end_cutscene)
        .add_systems(
            Update,
            (roll_cutscene, show_letterbox)
                .chain()
                .run_if(playing())
                .run_if(in_state(InGamePhase::Running)),
        )
        .add_systems(Update, cut_on_respawn.run_if(playing()));
    }
}

#[derive(Component)]
struct Letterbox;

#[derive(Component)]
struct Subtitle;

#[derive(Component)]
struct Card;

#[derive(Component)]
struct CardText;

/// Takes the controls: drops the stalker's order and this frame's input
/// (the scene began after `swallow_input` ran), readies the colour grading
/// and draws the letterbox.
fn begin_cutscene(
    mut commands: Commands,
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut orders: Query<&mut MoveOrder, With<Player>>,
    cameras: Query<Entity, With<PlayerCamera>>,
) {
    take_input(&mut keys, &mut mouse);
    for mut order in &mut orders {
        order.cancel();
    }
    for camera in &cameras {
        commands
            .entity(camera)
            .insert_if_new(ColorGrading::default());
    }
    let bar = |height: f32| Node {
        width: Val::Percent(100.0),
        height: Val::Percent(height),
        justify_content: JustifyContent::Center,
        align_items: AlignItems::Center,
        padding: UiRect::horizontal(Val::Percent(12.0)),
        ..default()
    };
    let words = |text: &'static str, size: f32, color: Color| {
        (
            Text::new(text),
            TextFont {
                font_size: FontSize::VMin(size),
                ..default()
            },
            TextColor(color),
            TextLayout::justify(Justify::Center),
        )
    };
    commands
        .spawn((
            Letterbox,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                flex_direction: FlexDirection::Column,
                justify_content: JustifyContent::SpaceBetween,
                ..default()
            },
            GlobalZIndex(40),
            Pickable::IGNORE,
        ))
        .with_children(|frame| {
            frame
                .spawn((
                    Card,
                    Node {
                        position_type: PositionType::Absolute,
                        width: Val::Percent(100.0),
                        height: Val::Percent(100.0),
                        justify_content: JustifyContent::Center,
                        align_items: AlignItems::Center,
                        padding: UiRect::horizontal(Val::Percent(18.0)),
                        ..default()
                    },
                    BackgroundColor(Color::NONE),
                    ZIndex(1),
                ))
                .with_child((CardText, words("", 3.2, Color::NONE)));
            frame.spawn((bar(11.0), BackgroundColor(Color::BLACK)));
            frame
                .spawn((bar(15.0), BackgroundColor(Color::BLACK)))
                .with_children(|bottom| {
                    bottom.spawn((Subtitle, words("", 2.9, Color::NONE)));
                    bottom.spawn((
                        words(text::SCENE_SKIP, 1.6, Color::srgba(0.6, 0.6, 0.6, 0.7)),
                        Node {
                            position_type: PositionType::Absolute,
                            right: Val::Percent(2.0),
                            bottom: Val::Percent(12.0),
                            ..default()
                        },
                    ));
                });
        });
}

/// Gives the controls back: the letterbox goes, the colour returns and the
/// camera snaps back to the stalker.
fn end_cutscene(
    mut commands: Commands,
    boxes: Query<Entity, With<Letterbox>>,
    mut cameras: Query<(Entity, &mut OrbitCamera, Option<&mut ColorGrading>)>,
) {
    commands.remove_resource::<Reel>();
    for frame in &boxes {
        commands.entity(frame).despawn();
    }
    for (camera, mut orbit, grading) in &mut cameras {
        commands.entity(camera).remove::<Indoors>();
        orbit.recall();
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
    reel: Option<ResMut<Reel>>,
) {
    if keys.any_just_pressed([KeyCode::Escape, KeyCode::Enter])
        && let Some(mut reel) = reel
    {
        reel.skipped = true;
    }
    take_input(&mut keys, &mut mouse);
}

/// Resets every key but the kept ones, and every mouse button.
fn take_input(keys: &mut ButtonInput<KeyCode>, mouse: &mut ButtonInput<MouseButton>) {
    let swallowed: Vec<KeyCode> = keys
        .get_pressed()
        .chain(keys.get_just_released())
        .filter(|key| !KEPT.contains(key))
        .copied()
        .collect();
    for key in swallowed {
        keys.reset(key);
    }
    mouse.reset_all();
}

/// The camera a shot moves, grades and takes indoors.
type FilmingCamera = (
    Entity,
    &'static mut Transform,
    Option<&'static mut ColorGrading>,
    Option<&'static Indoors>,
);

/// Rolls the reel: moves the camera and the view's focus along the shot,
/// takes the camera in and out of interior sets and grades the colour; ends
/// the scene when it runs out.
pub(super) fn roll_cutscene(
    mut commands: Commands,
    (time, terrain): (Res<Time>, Res<Terrain>),
    mut reel: ResMut<Reel>,
    marks: Query<&GlobalTransform>,
    mut cameras: Query<FilmingCamera, With<PlayerCamera>>,
    mut focus: Query<&mut Transform, (With<ViewFocus>, Without<PlayerCamera>)>,
    mut next: ResMut<NextState<CutScene>>,
) {
    if !reel.advance(time.delta_secs()) {
        next.set(CutScene::Off);
        return;
    }
    let Some(shot) = reel.shot() else {
        return;
    };
    let place = |mark: Mark| {
        let base = mark
            .on
            .and_then(|entity| marks.get(entity).ok())
            .map_or(Vec3::ZERO, GlobalTransform::translation);
        base + mark.offset
    };
    let t = reel.progress();
    let mut eye = place(shot.eye[0]).lerp(place(shot.eye[1]), t);
    let look = place(shot.look[0]).lerp(place(shot.look[1]), t);
    if shot.indoors.is_none() {
        eye.y = eye.y.max(terrain.mesh_height_at(eye.xz()) + CLEARANCE);
    }
    for (entity, mut camera, grading, indoors) in &mut cameras {
        match shot.indoors {
            Some(set) if indoors != Some(&set) => {
                commands.entity(entity).insert(set);
            }
            None if indoors.is_some() => {
                commands.entity(entity).remove::<Indoors>();
            }
            _ => {}
        }
        *camera = Transform::from_translation(eye).looking_at(look, Vec3::Y);
        if let Some(mut grading) = grading {
            grading.global.post_saturation = 1.0 - reel.drain;
            grading.global.exposure = DIM * reel.drain;
        }
    }
    if shot.indoors.is_none() {
        for mut focus in &mut focus {
            focus.translation = look;
        }
    }
}

/// A caption's words and colour.
type Captions<'w, 's, A, B> = Query<'w, 's, (&'static mut Text, &'static mut TextColor), (A, B)>;

/// Shows the shot's caption, under the picture or on its card.
fn show_letterbox(
    reel: Res<Reel>,
    mut cards: Query<&mut BackgroundColor, With<Card>>,
    mut subtitles: Captions<With<Subtitle>, Without<CardText>>,
    mut card_texts: Captions<With<CardText>, Without<Subtitle>>,
) {
    let Some(shot) = reel.shot() else {
        return;
    };
    let shown = (reel.age / CAPTION_FADE).clamp(0.0, 1.0);
    for mut card in &mut cards {
        card.0 = Color::BLACK.with_alpha(reel.card);
    }
    let (on_card, under) = if shot.card {
        (shot.caption, "")
    } else {
        ("", shot.caption)
    };
    for (mut text, mut color) in &mut subtitles {
        set_caption(&mut text, under);
        color.0 = Color::srgb(0.93, 0.92, 0.86).with_alpha(shown);
    }
    for (mut text, mut color) in &mut card_texts {
        set_caption(&mut text, on_card);
        color.0 = Color::srgb(0.85, 0.84, 0.8).with_alpha(shown);
    }
}

fn set_caption(text: &mut Text, caption: &str) {
    if text.0 != caption {
        caption.clone_into(&mut text.0);
    }
}

/// A death during a scene ends it: the stalker wakes in the hangar, not in it.
fn cut_on_respawn(mut respawns: MessageReader<Respawn>, mut next: ResMut<NextState<CutScene>>) {
    if respawns.read().count() > 0 {
        next.set(CutScene::Off);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{displayed, hud_app};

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
        app.add_plugins(CutscenePlugin)
            .insert_resource(Reel::new(vec![still(60.0)]));
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Playing);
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
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Playing);
        app.update();
        let prompt = skip_prompt(&mut app);
        assert!(
            !displayed(app.world(), prompt),
            "a scene starting during death must also stay hidden"
        );
        app.insert_resource(Reel::new(vec![still(60.0)]));
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Running);
        app.update();
        assert!(displayed(app.world(), prompt));
    }

    fn still(seconds: f32) -> Shot {
        Shot::held(seconds, Mark::at(Vec3::Y), Mark::at(Vec3::ZERO))
    }

    #[test]
    fn a_reel_runs_its_shots_in_turn_and_then_ends() {
        let mut reel = Reel::new(vec![still(2.0), still(3.0).saying("second")]);
        assert!(reel.advance(1.0));
        assert_eq!(reel.index, 0);
        assert!((reel.progress() - 0.5).abs() < 1e-6, "eased halfway");
        assert!(reel.advance(1.5));
        assert_eq!(reel.shot().map(|shot| shot.caption), Some("second"));
        assert!(!reel.advance(3.0), "over");
    }

    #[test]
    fn a_skipped_reel_ends_and_a_card_and_drain_ease_in() {
        let card = Shot::card(4.0, "card", Vec3::ZERO).drained(1.0);
        let mut reel = Reel::new(vec![card]);
        for _ in 0..60 {
            reel.advance(1.0 / 30.0);
        }
        assert!(reel.card > 0.99, "black after two seconds: {}", reel.card);
        assert!(
            reel.drain > 0.85 && reel.drain < 0.95,
            "draining slowly: {}",
            reel.drain
        );
        reel.skipped = true;
        assert!(!reel.advance(0.0));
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
            take_input(&mut keys, &mut mouse);
        }

        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<Key>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<HeadLampPress>()
            .add_message::<KeyboardInput>()
            .add_message::<KeyboardFocusLost>()
            .insert_resource(State::new(InGamePhase::Running))
            .insert_resource(State::new(CutScene::Playing))
            .insert_resource(WorldClock::at(0.0)) // midnight: automatic on
            .add_systems(
                PreUpdate,
                (
                    keyboard_input_system,
                    scene_takes_input.run_if(in_state(CutScene::Playing)),
                    capture_head_lamp_press,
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
