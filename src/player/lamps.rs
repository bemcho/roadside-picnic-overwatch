//! Lamps for the dark: the stalker's head lamp and the galosh's bow lamp,
//! lit once the daylight goes (`WorldClock::daylight`). The head lamp shines
//! wherever the stalker faces, on foot (aboard a vehicle the stalker is hidden
//! and the lamp with them); the galosh's only while someone flies it or its
//! course recorder brings it home. The O key toggles the head lamp: automatic
//! night lighting is the default, and a real key-down the game still owns
//! flips it to a manual on or off that holds until the next one. The key is
//! read in its own `PreUpdate` system ([`toggle_head_lamp`]), so the phase it
//! reads is the one the input gates read, before `StateTransition` resumes
//! the game; [`light_night_lamps`] only shows the choice.

use bevy::input::ButtonState;
use bevy::input::keyboard::KeyboardInput;
use bevy::prelude::*;

use super::Player;
use super::vehicle::{Driving, Galosh};
use crate::states::{CutScene, InGamePhase};
use crate::ui::MapDraft;
use crate::world::WorldClock;

/// Below this daylight the lamps come on.
const DUSK: f32 = 0.3;
const LAMP_COLOR: Color = Color::srgb(1.0, 0.95, 0.86);

/// Which lamp it is, and so when it shines.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum NightLamp {
    Head,
    Bow,
}

/// How the stalker's head lamp is switched. `Auto` (the default) follows the
/// dark; a press of the toggle key flips it to a manual `On` or `Off`, which
/// holds through day and night until the next press. Nothing about it is
/// saved: a new game or a load from the splash spawns the lamp fresh at
/// `Auto` (a load in place keeps the running stalker, and its choice).
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum HeadLampMode {
    /// Follows the dark: lit at night, dark by day.
    #[default]
    Auto,
    /// Lit whatever the light.
    On,
    /// Dark whatever the light.
    Off,
}

impl HeadLampMode {
    /// The lamp's effective state: automatic follows the dark, a manual
    /// choice overrides it.
    fn lit(self, dark: bool) -> bool {
        match self {
            HeadLampMode::Auto => dark,
            HeadLampMode::On => true,
            HeadLampMode::Off => false,
        }
    }

    /// One press of the toggle: from automatic the lamp turns to the opposite
    /// of what it shows now; a manual choice flips to the other.
    fn flipped(self, dark: bool) -> Self {
        match self {
            HeadLampMode::Auto => {
                if dark {
                    HeadLampMode::Off
                } else {
                    HeadLampMode::On
                }
            }
            HeadLampMode::On => HeadLampMode::Off,
            HeadLampMode::Off => HeadLampMode::On,
        }
    }
}

/// Whether an input message is a genuine press of the toggle key: a fresh
/// key-down, never the keyboard repeating a key that is already held. A
/// repeat is not a new press, so a held O stays one toggle however long it is
/// held: across a note or a cut scene that had taken the first press, and
/// after either has ended.
fn toggles_lamp(input: &KeyboardInput) -> bool {
    input.state == ButtonState::Pressed && !input.repeat && input.key_code == KeyCode::KeyO
}

/// Whether a genuine press of the toggle acts: not while a map note is being
/// typed, a cut scene is playing, or the stalker drives. `fresh_press` is both
/// halves of one real press (the game-owned `just_pressed` and a non-repeat
/// message, see [`toggle_head_lamp`]). The note is also refused by name rather
/// than only by its cleared keys, so the rule stands even if the lamp were
/// ever ordered before `capture_note_keys`.
fn toggle_allowed(
    fresh_press: bool,
    typing_note: bool,
    in_scene: bool,
    at_the_wheel: bool,
) -> bool {
    fresh_press && !typing_note && !in_scene && !at_the_wheel
}

/// The galosh's searchlight shines only in the dark, and only while it is
/// flown or flies itself home.
fn bow_shines(dark: bool, flown: bool) -> bool {
    dark && flown
}

/// The head lamp, at brow height a little ahead of the face, looking down
/// the way the stalker faces (+Z) to the ground a few meters on.
pub(crate) fn head_lamp() -> impl Bundle {
    (
        NightLamp::Head,
        HeadLampMode::Auto,
        SpotLight {
            color: LAMP_COLOR,
            intensity: 2.0e6,
            range: 28.0,
            radius: 0.03,
            inner_angle: 0.25,
            outer_angle: 0.55,
            shadow_maps_enabled: true,
            ..default()
        },
        Visibility::Hidden,
        Transform::from_xyz(0.0, 1.72, 0.18).looking_to(Vec3::Z - Vec3::Y * 0.3, Vec3::Y),
    )
}

/// The galosh's searchlight, over the bow (+Z), throwing a long spot ahead.
pub(super) fn bow_lamp(deck: f32, bow: f32) -> impl Bundle {
    (
        NightLamp::Bow,
        SpotLight {
            color: LAMP_COLOR,
            intensity: 4.0e7,
            range: 90.0,
            radius: 0.15,
            inner_angle: 0.18,
            outer_angle: 0.42,
            shadow_maps_enabled: true,
            ..default()
        },
        Visibility::Hidden,
        Transform::from_xyz(0.0, deck + 0.7, bow).looking_to(Vec3::Z - Vec3::Y * 0.12, Vec3::Y),
    )
}

/// Switches the stalker's head lamp: one genuine press of the toggle key flips
/// it, and [`light_night_lamps`] shows the choice on the same frame.
///
/// It runs in `PreUpdate`, after `InputSystems` and after the two systems that
/// take the keyboard first (the map note's `capture_note_keys` and the cut
/// scene's `swallow_input`), so it reads the keys and the phase exactly as
/// they left them. `StateTransition` runs after `PreUpdate`, so a press made
/// on the frame a pause, a death or a load ends is still that phase's and is
/// refused; a system in `Update` would already see the resumed game.
///
/// The press needs both halves of one real key-down. The `KeyboardInput`
/// messages say the window sent a fresh one (never its repeat of a held key),
/// and `ButtonInput::just_pressed` says the game still owned it: a note or a
/// cut scene clears the key while it has the keyboard. The messages are read
/// to the end every frame, in every phase, so a press refused here cannot wait
/// and act after the pause, scene or note that refused it ended, and `.any()`
/// would stop at the first match and leave the rest.
#[allow(clippy::too_many_arguments)] // every guard is read here, in one place
pub(crate) fn toggle_head_lamp(
    mut typed: MessageReader<KeyboardInput>,
    keys: Res<ButtonInput<KeyCode>>,
    phase: Option<Res<State<InGamePhase>>>,
    clock: Option<Res<WorldClock>>,
    scene: Option<Res<State<CutScene>>>,
    draft: Option<Res<MapDraft>>,
    driver: Query<&Driving, With<Player>>,
    mut modes: Query<&mut HeadLampMode>,
) {
    // Drain the frame's messages first, whatever comes next.
    let mut fresh_down = false;
    for input in typed.read() {
        fresh_down |= toggles_lamp(input);
    }
    // A toggle needs a running game, and the clock says what the automatic
    // lamp shows now: in the loading splash neither is there.
    if !phase.is_some_and(|phase| *phase.get() == InGamePhase::Running) {
        return;
    }
    let Some(clock) = clock else {
        return;
    };
    let typing_note = draft.is_some_and(|draft| draft.typing());
    let in_scene = scene.is_some_and(|scene| *scene.get() == CutScene::Playing);
    // Every seat counts, the galosh's open deck too: boarding hides the
    // stalker, and the head lamp with them, so a press there would switch
    // something nobody can see.
    let at_the_wheel = driver.single().is_ok();
    if !toggle_allowed(
        keys.just_pressed(KeyCode::KeyO) && fresh_down,
        typing_note,
        in_scene,
        at_the_wheel,
    ) {
        return;
    }
    let dark = clock.daylight() < DUSK;
    for mut mode in &mut modes {
        *mode = mode.flipped(dark);
    }
}

/// Shows the lamps: the stalker's head lamp by the dark or their own choice
/// ([`HeadLampMode`], which [`toggle_head_lamp`] sets), the galosh's bow lamp
/// by the dark alone, and only while someone flies it or it flies itself home.
pub(super) fn light_night_lamps(
    clock: Res<WorldClock>,
    driver: Query<&Driving, With<Player>>,
    galoshes: Query<&Galosh>,
    mut lamps: Query<(&NightLamp, &ChildOf, &mut Visibility, Option<&HeadLampMode>)>,
) {
    let dark = clock.daylight() < DUSK;
    let driven = driver.single().ok().map(|driving| driving.0);
    for (&lamp, parent, mut visibility, mode) in &mut lamps {
        let owner = parent.parent();
        let flown = Some(owner) == driven || galoshes.get(owner).is_ok_and(Galosh::homing);
        let lit = match (lamp, mode) {
            (NightLamp::Head, Some(mode)) => mode.lit(dark),
            // A head lamp spawned without a mode keeps the old rule.
            (NightLamp::Head, None) => dark,
            (NightLamp::Bow, _) => bow_shines(dark, flown),
        };
        visibility.set_if_neq(if lit {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::keyboard::{Key, KeyboardFocusLost, keyboard_input_system};
    use bevy::state::app::StatesPlugin;

    use crate::states::AppState;

    #[test]
    fn automatic_lamp_follows_the_dark() {
        assert!(HeadLampMode::Auto.lit(true), "lit at night");
        assert!(!HeadLampMode::Auto.lit(false), "dark by day");
    }

    #[test]
    fn a_press_flips_the_lamp() {
        // At night the automatic lamp is on, so a press turns it off.
        assert_eq!(HeadLampMode::Auto.flipped(true), HeadLampMode::Off);
        // By day the automatic lamp is off, so a press turns it on.
        assert_eq!(HeadLampMode::Auto.flipped(false), HeadLampMode::On);
        // A manual choice flips to the other.
        assert_eq!(HeadLampMode::On.flipped(true), HeadLampMode::Off);
        assert_eq!(HeadLampMode::Off.flipped(false), HeadLampMode::On);
    }

    #[test]
    fn a_manual_choice_holds_across_dusk_and_dawn() {
        // Night, automatic on: one press turns it off.
        let mut mode = HeadLampMode::Auto;
        mode = mode.flipped(true);
        assert!(!mode.lit(true), "off at night after a press");
        // Dawn: the choice holds, still off by day.
        assert!(!mode.lit(false), "off holds through dawn");
        // One more press turns it on by day, and that holds through dusk.
        mode = mode.flipped(false);
        assert!(mode.lit(false), "on by day after a press");
        assert!(mode.lit(true), "on holds through dusk");
    }

    #[test]
    fn no_toggle_while_a_note_a_scene_or_the_wheel_has_the_keys() {
        // A note or a scene clears the key before this runs, and the head lamp
        // needs the cleared `ButtonInput` as well as the message, so the note
        // is also refused by name for the frame `map_input` could not run.
        assert!(
            !toggle_allowed(true, true, false, false),
            "note being typed"
        );
        assert!(!toggle_allowed(true, false, true, false), "cut scene");
        assert!(!toggle_allowed(true, false, false, true), "at the wheel");
        assert!(toggle_allowed(true, false, false, false), "ordinary press");
        assert!(!toggle_allowed(false, false, false, false), "no press");
    }

    /// The message the keyboard would send for `state` of a key.
    fn input(key_code: KeyCode, state: ButtonState, repeat: bool) -> KeyboardInput {
        KeyboardInput {
            key_code,
            logical_key: Key::Character("o".into()),
            state,
            text: None,
            repeat,
            window: Entity::PLACEHOLDER,
        }
    }

    #[test]
    fn only_a_fresh_key_down_is_a_toggle() {
        assert!(
            toggles_lamp(&input(KeyCode::KeyO, ButtonState::Pressed, false)),
            "a fresh key-down toggles"
        );
        assert!(
            !toggles_lamp(&input(KeyCode::KeyO, ButtonState::Pressed, true)),
            "the keyboard repeating a held key is not a new press"
        );
        assert!(
            !toggles_lamp(&input(KeyCode::KeyO, ButtonState::Released, false)),
            "letting go is not a press"
        );
        assert!(
            !toggles_lamp(&input(KeyCode::KeyN, ButtonState::Pressed, false)),
            "another key is not the toggle"
        );
    }

    #[test]
    fn the_bow_lamp_shines_only_in_the_dark_and_in_flight() {
        assert!(bow_shines(true, true));
        assert!(!bow_shines(true, false));
        assert!(!bow_shines(false, true));
    }

    /// The window's messages for a tap of O: the key-down (fresh or repeated)
    /// and, in the same frame, letting go, so the next tap starts unpressed.
    fn press_o(app: &mut App, repeat: bool) {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::KeyO,
            logical_key: Key::Character("o".into()),
            state: ButtonState::Pressed,
            text: Some("o".into()),
            repeat,
            window: Entity::PLACEHOLDER,
        });
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::KeyO,
            logical_key: Key::Character("o".into()),
            state: ButtonState::Released,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }

    /// What `ButtonInput` held for the toggle key on the frame: the lamp wants
    /// a press the game still owns, and a test must show one was there rather
    /// than an absent key passing for a refused repeat.
    #[derive(Resource, Default)]
    struct OwnedPress(bool);

    fn mark_owned_press(keys: Res<ButtonInput<KeyCode>>, mut seen: ResMut<OwnedPress>) {
        seen.0 = keys.just_pressed(KeyCode::KeyO);
    }

    /// The head lamp at midnight (automatic on), read through the real
    /// keyboard path in the game's own schedules: the window's messages become
    /// `ButtonInput` in `PreUpdate`, the toggle reads both there, and `Update`
    /// shows the mode.
    fn lamp_app() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<Key>>()
            .init_resource::<OwnedPress>()
            .add_message::<KeyboardInput>()
            .add_message::<KeyboardFocusLost>()
            .insert_resource(State::new(InGamePhase::Running))
            .insert_resource(WorldClock::at(0.0)) // midnight: dark
            .add_systems(
                PreUpdate,
                (keyboard_input_system, mark_owned_press, toggle_head_lamp).chain(),
            )
            .add_systems(Update, light_night_lamps);
        let player = app.world_mut().spawn(Player::default()).id();
        let lamp = app.world_mut().spawn((head_lamp(), ChildOf(player))).id();
        (app, player, lamp)
    }

    fn lamp_mode(app: &App, lamp: Entity) -> HeadLampMode {
        *app.world()
            .get::<HeadLampMode>(lamp)
            .expect("the head lamp")
    }

    #[test]
    fn the_toggle_press_flips_the_head_lamp_in_the_world() {
        let (mut app, _, lamp) = lamp_app();
        let lit =
            |app: &App| *app.world().get::<Visibility>(lamp).expect("lamp") != Visibility::Hidden;
        app.update();
        assert!(lit(&app), "automatic on at night");

        // One press turns it off, and the choice holds through dawn.
        press_o(&mut app, false);
        app.update();
        assert!(
            app.world().resource::<OwnedPress>().0,
            "the game owned the press"
        );
        assert!(!lit(&app), "press turned it off at night");
        app.world_mut().resource_mut::<WorldClock>().skip_to(12.0); // noon: light
        app.update();
        assert!(!lit(&app), "off held through dawn");

        // Another press turns it on by day, and that holds through dusk.
        press_o(&mut app, false);
        app.update();
        assert!(lit(&app), "press turned it on by day");
        app.world_mut().resource_mut::<WorldClock>().skip_to(0.0); // midnight again
        app.update();
        assert!(lit(&app), "on held through dusk");
    }

    #[test]
    fn the_toggle_does_nothing_at_the_wheel() {
        let (mut app, player, lamp) = lamp_app();
        let vehicle = app.world_mut().spawn_empty().id();
        app.world_mut().entity_mut(player).insert(Driving(vehicle));
        app.update();
        press_o(&mut app, false);
        app.update();
        assert!(app.world().resource::<OwnedPress>().0, "the press was real");
        assert_eq!(
            lamp_mode(&app, lamp),
            HeadLampMode::Auto,
            "the wheel keeps the automatic choice"
        );
    }

    /// The same lamp through the real `Main` schedule, with `StateTransition`
    /// between `PreUpdate` and `Update` as in the game: a test can stage a
    /// press on the very frame the game resumes.
    fn resume_app() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<Key>>()
            .init_resource::<OwnedPress>()
            .add_message::<KeyboardInput>()
            .add_message::<KeyboardFocusLost>()
            .init_state::<AppState>()
            .add_sub_state::<InGamePhase>()
            .insert_resource(WorldClock::at(0.0)) // midnight: dark
            .add_systems(
                PreUpdate,
                (keyboard_input_system, mark_owned_press, toggle_head_lamp).chain(),
            )
            .add_systems(Update, light_night_lamps);
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::InGame);
        let player = app.world_mut().spawn(Player::default()).id();
        let lamp = app.world_mut().spawn((head_lamp(), ChildOf(player))).id();
        (app, player, lamp)
    }

    #[test]
    fn a_press_on_the_resume_frame_is_refused() {
        for stopped in [InGamePhase::Paused, InGamePhase::Dead] {
            let (mut app, _, lamp) = resume_app();
            app.update(); // the first frame enters the game: Running
            app.world_mut()
                .resource_mut::<NextState<InGamePhase>>()
                .set(stopped.clone());
            app.update();
            assert_eq!(
                *app.world().resource::<State<InGamePhase>>().get(),
                stopped,
                "the phase is the stopped one"
            );

            // The frame that resumes: `PreUpdate` still runs in the old phase
            // (the transition is after it), and the game comes back in
            // `Update` with the lamp in it.
            press_o(&mut app, false);
            app.world_mut()
                .resource_mut::<NextState<InGamePhase>>()
                .set(InGamePhase::Running);
            app.update();
            assert!(app.world().resource::<OwnedPress>().0, "the press was real");
            assert_eq!(
                *app.world().resource::<State<InGamePhase>>().get(),
                InGamePhase::Running,
                "the transition landed in that same frame"
            );
            assert_eq!(
                lamp_mode(&app, lamp),
                HeadLampMode::Auto,
                "a press on the frame the game resumes is refused"
            );

            // A fresh press on a frame that is already running flips it once.
            press_o(&mut app, false);
            app.update();
            assert_eq!(
                lamp_mode(&app, lamp),
                HeadLampMode::Off,
                "one press in a running frame, one flip"
            );
        }
    }

    #[test]
    fn two_genuine_presses_in_one_frame_toggle_once() {
        let (mut app, _, lamp) = lamp_app();
        app.update();
        press_o(&mut app, false);
        press_o(&mut app, false);
        app.update();
        assert_eq!(
            lamp_mode(&app, lamp),
            HeadLampMode::Off,
            "one frame, one toggle"
        );
    }

    #[test]
    fn a_repeat_alone_does_not_toggle_the_lamp() {
        let (mut app, _, lamp) = lamp_app();
        app.update();
        // What the keyboard sends for a held O that a note or a scene cleared:
        // the OS repeats it, and `ButtonInput` takes the repeat back as a
        // fresh press. The message says it is a repeat, so it is not one.
        press_o(&mut app, true);
        app.update();
        assert!(
            app.world().resource::<OwnedPress>().0,
            "the repeat re-inserted just_pressed"
        );
        assert_eq!(
            lamp_mode(&app, lamp),
            HeadLampMode::Auto,
            "a repeat is not a press"
        );
    }

    #[test]
    fn a_refused_frame_leaves_no_press_for_a_later_one() {
        let (mut app, player, lamp) = lamp_app();
        let vehicle = app.world_mut().spawn_empty().id();
        app.world_mut().entity_mut(player).insert(Driving(vehicle));
        app.update();
        // Two real presses while the wheel refuses both.
        press_o(&mut app, false);
        press_o(&mut app, false);
        app.update();
        assert_eq!(
            lamp_mode(&app, lamp),
            HeadLampMode::Auto,
            "the wheel refused both"
        );
        // On foot, a repeat re-inserts the key: a press left in the reader
        // from the refused frame would act now.
        app.world_mut().entity_mut(player).remove::<Driving>();
        press_o(&mut app, true);
        app.update();
        assert!(
            app.world().resource::<OwnedPress>().0,
            "the repeat re-inserted just_pressed"
        );
        assert_eq!(
            lamp_mode(&app, lamp),
            HeadLampMode::Auto,
            "no press was left over"
        );
    }
}
