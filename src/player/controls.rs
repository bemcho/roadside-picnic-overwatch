//! The core controls as `gt_settings` actions: the keys the stalker, the
//! vehicles and the view are played with, which the player may rebind in
//! Settings > Controls. [`declare`] puts them on the settings plugin; the
//! readers take `Actions<GameAction>` instead of a raw key.
//!
//! Stay raw, by ruling: the modifiers (Shift, Ctrl, Alt, on both sides), the
//! digits (the map's swatches and the rescue menu), a map note's typed keys,
//! the menus' keys (Esc, Enter, Tab, the arrows, Backspace, Delete) and the
//! keys of the dev aids and of Chapter 4's orders, as well as the main mouse
//! buttons. [`declare`] keeps actions off these fixed controls (except each
//! roll's own digit, 2 or 3).

use bevy::prelude::*;
use gt_settings::{Actions, Binding, Bindings, SettingsPlugin, SettingsSystems};

use crate::states::InputCapture;
use crate::ui::text;

/// What the player can do with a key. Each is read where it acts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum GameAction {
    Forward,
    Back,
    Left,
    Right,
    Jump,
    RollLeft,
    RollRight,
    RollForward,
    RollBack,
    /// Vehicles, the stash locker, the full empty: whichever is at hand.
    Interact,
    Rescue,
    Throw,
    Drop,
    Inventory,
    Nut,
    Prop,
    Lamp,
    Map,
    FreeCamera,
    Follow,
    Mute,
    TimeLapse,
    DriveForward,
    DriveBack,
    DriveLeft,
    DriveRight,
    Brake,
}

use GameAction::*;

/// One action as the settings file and screen have it. The display group
/// is a conflict scope; actions read alongside either movement mode also
/// belong to both movement scopes.
struct Row {
    group: &'static str,
    both_modes: bool,
    /// The key of the action in the settings file.
    name: &'static str,
    label: &'static str,
    action: GameAction,
    default: KeyCode,
}

const fn row(
    group: &'static str,
    name: &'static str,
    label: &'static str,
    action: GameAction,
    default: KeyCode,
) -> Row {
    Row {
        group,
        both_modes: false,
        name,
        label,
        action,
        default,
    }
}

/// An action that must not share a key with either movement mode.
const fn concurrent(
    group: &'static str,
    name: &'static str,
    label: &'static str,
    action: GameAction,
    default: KeyCode,
) -> Row {
    Row {
        both_modes: true,
        ..row(group, name, label, action, default)
    }
}

/// Every action with today's key.
#[rustfmt::skip]
const TABLE: [Row; 27] = [
    row(text::CONTROLS_FOOT, "forward", text::ACTION_FORWARD, Forward, KeyCode::KeyW),
    row(text::CONTROLS_FOOT, "back", text::ACTION_BACK, Back, KeyCode::KeyS),
    row(text::CONTROLS_FOOT, "left", text::ACTION_LEFT, Left, KeyCode::KeyA),
    row(text::CONTROLS_FOOT, "right", text::ACTION_RIGHT, Right, KeyCode::KeyD),
    row(text::CONTROLS_FOOT, "jump", text::ACTION_JUMP, Jump, KeyCode::Space),
    row(text::CONTROLS_FOOT, "roll_left", text::ACTION_ROLL_LEFT, RollLeft, KeyCode::KeyQ),
    row(text::CONTROLS_FOOT, "roll_right", text::ACTION_ROLL_RIGHT, RollRight, KeyCode::KeyE),
    row(text::CONTROLS_FOOT, "roll_forward", text::ACTION_ROLL_FORWARD, RollForward, KeyCode::Digit2),
    row(text::CONTROLS_FOOT, "roll_back", text::ACTION_ROLL_BACK, RollBack, KeyCode::Digit3),
    concurrent(text::CONTROLS_FOOT, "interact", text::ACTION_INTERACT, Interact, KeyCode::KeyF),
    concurrent(text::CONTROLS_FOOT, "rescue", text::ACTION_RESCUE, Rescue, KeyCode::KeyH),
    concurrent(text::CONTROLS_FOOT, "throw", text::ACTION_THROW, Throw, KeyCode::KeyJ),
    concurrent(text::CONTROLS_FOOT, "drop", text::ACTION_DROP, Drop, KeyCode::KeyU),
    concurrent(text::CONTROLS_FOOT, "inventory", text::ACTION_INVENTORY, Inventory, KeyCode::KeyI),
    concurrent(text::CONTROLS_FOOT, "nut", text::ACTION_NUT, Nut, KeyCode::KeyG),
    concurrent(text::CONTROLS_FOOT, "prop", text::ACTION_PROP, Prop, KeyCode::KeyR),
    concurrent(text::CONTROLS_FOOT, "lamp", text::ACTION_LAMP, Lamp, KeyCode::KeyO),
    concurrent(text::CONTROLS_VIEW, "map", text::ACTION_MAP, Map, KeyCode::KeyM),
    concurrent(text::CONTROLS_VIEW, "free_camera", text::ACTION_FREE_CAMERA, FreeCamera, KeyCode::KeyP),
    concurrent(text::CONTROLS_VIEW, "follow", text::ACTION_FOLLOW, Follow, KeyCode::KeyC),
    concurrent(text::CONTROLS_VIEW, "mute", text::ACTION_MUTE, Mute, KeyCode::KeyN),
    concurrent(text::CONTROLS_VIEW, "time_lapse", text::ACTION_TIME_LAPSE, TimeLapse, KeyCode::KeyT),
    row(text::CONTROLS_CAR, "drive_forward", text::ACTION_DRIVE_FORWARD, DriveForward, KeyCode::KeyW),
    row(text::CONTROLS_CAR, "drive_back", text::ACTION_DRIVE_BACK, DriveBack, KeyCode::KeyS),
    row(text::CONTROLS_CAR, "drive_left", text::ACTION_DRIVE_LEFT, DriveLeft, KeyCode::KeyA),
    row(text::CONTROLS_CAR, "drive_right", text::ACTION_DRIVE_RIGHT, DriveRight, KeyCode::KeyD),
    row(text::CONTROLS_CAR, "brake", text::ACTION_BRAKE, Brake, KeyCode::Space),
];

/// Unconditionally fixed keyboard controls. The roll digits 2 and 3 are
/// reserved separately, with an exemption for each respective roll.
const RESERVED: [KeyCode; 39] = [
    KeyCode::Escape,
    KeyCode::Enter,
    KeyCode::NumpadEnter,
    KeyCode::Tab,
    KeyCode::ArrowUp,
    KeyCode::ArrowDown,
    KeyCode::ArrowLeft,
    KeyCode::ArrowRight,
    KeyCode::Backspace,
    KeyCode::Delete,
    KeyCode::ShiftLeft,
    KeyCode::ShiftRight,
    KeyCode::ControlLeft,
    KeyCode::ControlRight,
    KeyCode::AltLeft,
    KeyCode::AltRight,
    KeyCode::KeyX,
    KeyCode::KeyZ,
    KeyCode::KeyV,
    KeyCode::KeyK,
    KeyCode::KeyL,
    KeyCode::F1,
    KeyCode::F2,
    KeyCode::F3,
    KeyCode::F5,
    KeyCode::F6,
    KeyCode::F7,
    KeyCode::F8,
    KeyCode::F9,
    KeyCode::F10,
    KeyCode::F11,
    KeyCode::F12,
    KeyCode::Digit1,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// Click orders, map drawing/editing, and camera drags use these directly.
const FIXED_MOUSE: [MouseButton; 3] = [MouseButton::Left, MouseButton::Right, MouseButton::Middle];

/// The core actions on the settings plugin, with today's keys.
pub(crate) fn declare(plugin: SettingsPlugin<GameAction>) -> SettingsPlugin<GameAction> {
    let plugin = TABLE.iter().fold(plugin, |plugin, row| {
        let plugin = plugin
            .action_in(row.group, row.name, row.action, Binding::Key(row.default))
            .label(row.name, row.label);
        if row.both_modes {
            plugin.also_conflicts_with(row.name, &[text::CONTROLS_FOOT, text::CONTROLS_CAR])
        } else {
            plugin
        }
    });
    plugin
        .reserve(&RESERVED.map(Binding::Key))
        .reserve(&FIXED_MOUSE.map(Binding::Mouse))
        .reserve_except(Binding::Key(KeyCode::Digit2), &[RollForward])
        .reserve_except(Binding::Key(KeyCode::Digit3), &[RollBack])
}

/// Whether a key that walks the stalker is held.
pub(crate) fn walk_held(actions: &Actions<GameAction>) -> bool {
    [Forward, Left, Back, Right]
        .into_iter()
        .any(|action| actions.pressed(action))
}

/// Hides this frame's press of `key` from the actions bound to it, as
/// `ButtonInput::clear_just_pressed` hid it from whoever read the raw key
/// after. For a system that takes a key the actions already hold (the rescue
/// menu's digits, which are also the rolls').
pub(crate) fn consume_key(
    actions: &mut Actions<GameAction>,
    bindings: &Bindings<GameAction>,
    key: KeyCode,
) {
    for bound in bindings
        .iter()
        .filter(|bound| bound.binding == Binding::Key(key))
    {
        actions.consume(bound.action);
    }
}

/// Orders the read of the actions after the systems that take the keyboard
/// from the game (a map note's keys, a cut scene), so an action sees the keys
/// as they left them.
pub(crate) struct ControlsPlugin;

impl Plugin for ControlsPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(PreUpdate, SettingsSystems::Actions.after(InputCapture));
    }
}

/// The default table on an app without a screen, for the tests of what reads
/// actions: `Actions` are read from the app's own `ButtonInput`s, which this
/// adds if the app has none, in a settings file of its own that nothing
/// writes unless the test rebinds.
#[cfg(test)]
pub(crate) struct TestActions {
    file: std::path::PathBuf,
}

#[cfg(test)]
impl TestActions {
    /// The settings file a test that rebinds leaves behind, to remove.
    pub(crate) fn file(&self) -> &std::path::Path {
        &self.file
    }
}

#[cfg(test)]
pub(crate) fn test_actions() -> TestActions {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let name = format!("roadside-picnic-controls-{}-{id}.txt", std::process::id());
    TestActions {
        file: std::env::temp_dir().join(name),
    }
}

#[cfg(test)]
impl Plugin for TestActions {
    fn build(&self, app: &mut App) {
        use crate::save::slots::GAME_ID;

        app.init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            // The crate's display countdown reads it; no `TimePlugin` here,
            // which would move the clock of an app that sets its own.
            .init_resource::<Time<Real>>()
            .add_plugins((
                ControlsPlugin,
                declare(SettingsPlugin::new(GAME_ID).file(&self.file).no_screen()),
            ))
            // The crate sizes the primary window to the stored display on its
            // first frame; layout tests set their own window size.
            .add_systems(
                PreUpdate,
                (
                    note_window_size.before(SettingsSystems::Apply),
                    restore_window_size.after(SettingsSystems::Apply),
                ),
            );
    }
}

#[cfg(test)]
#[derive(Resource, Default)]
struct KeptWindowSize(Option<(u32, u32)>);

#[cfg(test)]
fn note_window_size(
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut commands: Commands,
) {
    let size = windows.single().ok().map(|w| {
        (
            w.resolution.physical_width(),
            w.resolution.physical_height(),
        )
    });
    commands.insert_resource(KeptWindowSize(size));
}

#[cfg(test)]
fn restore_window_size(
    kept: Option<Res<KeptWindowSize>>,
    mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>,
) {
    let (Some(kept), Ok(mut window)) = (kept, windows.single_mut()) else {
        return;
    };
    let Some((width, height)) = kept.0 else {
        return;
    };
    let now = (
        window.resolution.physical_width(),
        window.resolution.physical_height(),
    );
    if now != (width, height) {
        window.resolution.set_physical_resolution(width, height);
    }
}

#[cfg(test)]
mod tests {
    use gt_settings::{Bindings, Rebind};

    use super::*;

    /// Today's keys, written from the controls list rather than from the table.
    const TODAYS: [(GameAction, KeyCode); 27] = [
        (Forward, KeyCode::KeyW),
        (Back, KeyCode::KeyS),
        (Left, KeyCode::KeyA),
        (Right, KeyCode::KeyD),
        (Jump, KeyCode::Space),
        (RollLeft, KeyCode::KeyQ),
        (RollRight, KeyCode::KeyE),
        (RollForward, KeyCode::Digit2),
        (RollBack, KeyCode::Digit3),
        (Interact, KeyCode::KeyF),
        (Rescue, KeyCode::KeyH),
        (Throw, KeyCode::KeyJ),
        (Drop, KeyCode::KeyU),
        (Inventory, KeyCode::KeyI),
        (Nut, KeyCode::KeyG),
        (Prop, KeyCode::KeyR),
        (Lamp, KeyCode::KeyO),
        (Map, KeyCode::KeyM),
        (FreeCamera, KeyCode::KeyP),
        (Follow, KeyCode::KeyC),
        (Mute, KeyCode::KeyN),
        (TimeLapse, KeyCode::KeyT),
        (DriveForward, KeyCode::KeyW),
        (DriveBack, KeyCode::KeyS),
        (DriveLeft, KeyCode::KeyA),
        (DriveRight, KeyCode::KeyD),
        (Brake, KeyCode::Space),
    ];

    /// An app with the table and its first frame run, and the file it would
    /// write.
    fn app() -> (App, std::path::PathBuf) {
        let plugin = test_actions();
        let file = plugin.file.clone();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, plugin));
        app.update();
        (app, file)
    }

    fn binding(app: &App, action: GameAction) -> Binding {
        app.world()
            .resource::<Bindings<GameAction>>()
            .binding(action)
    }

    fn snapshot(app: &App) -> [Binding; TODAYS.len()] {
        TODAYS.map(|(action, _)| binding(app, action))
    }

    fn actions(app: &App) -> &Actions<GameAction> {
        app.world().resource::<Actions<GameAction>>()
    }

    /// A frame in which `key` goes down, then the frame's edges are cleared as
    /// Bevy's input system would on the next.
    fn tap(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
    }

    fn release_all(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
    }

    fn rebind(app: &mut App, action: GameAction, key: KeyCode) {
        app.world_mut().write_message(Rebind {
            action,
            binding: Binding::Key(key),
        });
        app.update();
    }

    #[test]
    fn every_default_is_todays_key() {
        let (app, _) = app();
        for (action, key) in TODAYS {
            assert_eq!(binding(&app, action), Binding::Key(key), "{action:?}");
        }
        assert_eq!(TABLE.len(), TODAYS.len());
    }

    #[test]
    fn defaults_are_distinct_in_each_conflict_scope() {
        let (app, _) = app();
        let bindings = app.world().resource::<Bindings<GameAction>>();
        for scope in [text::CONTROLS_FOOT, text::CONTROLS_VIEW, text::CONTROLS_CAR] {
            let mut seen = Vec::new();
            for row in &TABLE {
                if row.group == scope || (row.both_modes && scope != text::CONTROLS_VIEW) {
                    let key = bindings.binding(row.action);
                    assert!(!seen.contains(&key), "{scope}: duplicate {key:?}");
                    seen.push(key);
                }
            }
        }
        // Extra scopes do not change the Controls tab's display headings.
        for (bound, row) in bindings.iter().zip(&TABLE) {
            assert_eq!(bound.group, row.group, "{}", row.name);
        }
        for (foot, car) in [
            (Forward, DriveForward),
            (Back, DriveBack),
            (Left, DriveLeft),
            (Right, DriveRight),
            (Jump, Brake),
        ] {
            assert_eq!(binding(&app, foot), binding(&app, car));
        }
    }

    #[test]
    fn the_reserved_keys_cannot_be_action_defaults() {
        // The plugin refuses a default among the reserved keys when it builds.
        let (app, _) = app();
        assert!(app.world().contains_resource::<Bindings<GameAction>>());
        for row in &TABLE {
            assert!(!RESERVED.contains(&row.default), "{}", row.name);
        }
    }

    #[test]
    fn fixed_keys_and_pointer_controls_refuse_rebinding() {
        let (mut app, file) = app();
        rebind(&mut app, Nut, KeyCode::KeyB);
        let before = Binding::Key(KeyCode::KeyB);
        assert_eq!(binding(&app, Nut), before);

        use KeyCode::*;
        let fixed = [
            KeyX,
            KeyZ,
            KeyV,
            KeyK,
            KeyL,
            F1,
            F2,
            F3,
            F5,
            F6,
            F7,
            F8,
            F9,
            F10,
            F11,
            F12,
            ShiftLeft,
            ShiftRight,
            ControlLeft,
            ControlRight,
            AltLeft,
            AltRight,
            Escape,
            Enter,
            NumpadEnter,
            Tab,
            ArrowUp,
            ArrowDown,
            ArrowLeft,
            ArrowRight,
            Backspace,
            Delete,
            Digit1,
            Digit2,
            Digit3,
            Digit4,
            Digit5,
            Digit6,
            Digit7,
            Digit8,
            Digit9,
        ];
        for fixed in fixed.into_iter().map(Binding::Key).chain([
            Binding::Mouse(MouseButton::Left),
            Binding::Mouse(MouseButton::Right),
            Binding::Mouse(MouseButton::Middle),
        ]) {
            app.world_mut().write_message(Rebind {
                action: Nut,
                binding: fixed,
            });
            app.update();
            assert_eq!(binding(&app, Nut), before, "{fixed:?}");
        }
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn only_the_respective_rolls_may_use_two_and_three() {
        let (mut app, file) = app();
        for (roll, digit) in [(RollForward, KeyCode::Digit2), (RollBack, KeyCode::Digit3)] {
            // A swap must not move the reserved digit to the other action.
            let defaults = snapshot(&app);
            rebind(&mut app, roll, KeyCode::Space);
            assert_eq!(snapshot(&app), defaults);
            for (action, _) in TODAYS {
                if action != roll {
                    rebind(&mut app, action, digit);
                    assert_eq!(snapshot(&app), defaults, "{action:?}, {digit:?}");
                }
            }

            // The digit remains reserved even when nobody holds it.
            rebind(&mut app, roll, KeyCode::KeyB);
            assert_eq!(binding(&app, roll), Binding::Key(KeyCode::KeyB));
            let with_roll_rebound = snapshot(&app);
            for (action, _) in TODAYS {
                if action != roll {
                    rebind(&mut app, action, digit);
                    assert_eq!(snapshot(&app), with_roll_rebound, "{action:?}, {digit:?}");
                }
            }
            rebind(&mut app, roll, digit);
            assert_eq!(snapshot(&app), defaults);
        }
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn stored_fixed_controls_fall_back_to_the_defaults() {
        let plugin = test_actions();
        let file = plugin.file().to_owned();
        std::fs::write(
            &file,
            "keys.nut = KeyX\nkeys.jump = ShiftLeft\nkeys.map = Mouse:Right\nkeys.mute = KeyB\n\
             keys.roll_forward = Digit2\nkeys.roll_back = Digit3\n\
             keys.drive_forward = Digit2\nkeys.roll_left = Digit3\n",
        )
        .expect("write stored bindings");
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, plugin));
        app.update();
        assert_eq!(binding(&app, Nut), Binding::Key(KeyCode::KeyG));
        assert_eq!(binding(&app, Jump), Binding::Key(KeyCode::Space));
        assert_eq!(binding(&app, Map), Binding::Key(KeyCode::KeyM));
        assert_eq!(binding(&app, Mute), Binding::Key(KeyCode::KeyB));
        assert_eq!(binding(&app, RollForward), Binding::Key(KeyCode::Digit2));
        assert_eq!(binding(&app, RollBack), Binding::Key(KeyCode::Digit3));
        assert_eq!(binding(&app, DriveForward), Binding::Key(KeyCode::KeyW));
        assert_eq!(binding(&app, RollLeft), Binding::Key(KeyCode::KeyQ));
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn stored_digits_stay_reserved_when_the_rolls_are_rebound() {
        let plugin = test_actions();
        let file = plugin.file().to_owned();
        std::fs::write(
            &file,
            "keys.roll_forward = KeyB\nkeys.roll_back = KeyY\n\
             keys.drive_forward = Digit2\nkeys.roll_left = Digit3\n",
        )
        .expect("write stored bindings");
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, plugin));
        app.update();
        for (action, key) in [
            (RollForward, KeyCode::KeyB),
            (RollBack, KeyCode::KeyY),
            (DriveForward, KeyCode::KeyW),
            (RollLeft, KeyCode::KeyQ),
        ] {
            assert_eq!(binding(&app, action), Binding::Key(key), "{action:?}");
        }
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn rebinding_jump_moves_the_jump_and_leaves_the_brake() {
        let (mut app, file) = app();
        rebind(&mut app, Jump, KeyCode::KeyB);
        tap(&mut app, KeyCode::KeyB);
        assert!(actions(&app).just_pressed(Jump));
        assert!(!actions(&app).just_pressed(Brake));
        release_all(&mut app);
        tap(&mut app, KeyCode::Space);
        assert!(!actions(&app).pressed(Jump));
        assert!(actions(&app).pressed(Brake));
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn independent_movement_groups_keep_their_own_swaps() {
        let (mut app, file) = app();
        rebind(&mut app, Forward, KeyCode::KeyS);
        assert_eq!(binding(&app, Forward), Binding::Key(KeyCode::KeyS));
        assert_eq!(binding(&app, Back), Binding::Key(KeyCode::KeyW));
        assert_eq!(binding(&app, DriveForward), Binding::Key(KeyCode::KeyW));
        assert_eq!(binding(&app, DriveBack), Binding::Key(KeyCode::KeyS));
        let foot: Vec<_> = TABLE[..17]
            .iter()
            .map(|row| binding(&app, row.action))
            .collect();
        // The brake takes W in the car's own group: the throttle takes Space,
        // and nothing on foot moves.
        rebind(&mut app, Brake, KeyCode::KeyW);
        assert_eq!(binding(&app, Brake), Binding::Key(KeyCode::KeyW));
        assert_eq!(binding(&app, DriveForward), Binding::Key(KeyCode::Space));
        let after: Vec<_> = TABLE[..17]
            .iter()
            .map(|row| binding(&app, row.action))
            .collect();
        assert_eq!(foot, after);
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn actions_that_can_accompany_movement_never_share_its_key() {
        let (mut app, file) = app();
        // The movement defaults each have two holders. Neither holder can
        // be swapped with a concurrent action without leaving a clash.
        let before = snapshot(&app);
        let concurrent = [
            Interact, Rescue, Throw, Drop, Inventory, Nut, Prop, Lamp, Map, FreeCamera, Follow,
            Mute, TimeLapse,
        ];
        for action in concurrent {
            for key in [
                KeyCode::KeyW,
                KeyCode::KeyS,
                KeyCode::KeyA,
                KeyCode::KeyD,
                KeyCode::Space,
            ] {
                rebind(&mut app, action, key);
                assert_eq!(snapshot(&app), before, "{action:?}, {key:?}");
            }
        }
        // Refuse the reverse swap, too, whichever movement mode requests it.
        for action in [Forward, DriveForward] {
            rebind(&mut app, action, KeyCode::KeyF);
            assert_eq!(snapshot(&app), before, "{action:?}");
        }
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn a_single_cross_scope_conflict_swaps_in_either_direction() {
        let (mut app, file) = app();
        rebind(&mut app, DriveForward, KeyCode::KeyB);
        rebind(&mut app, Map, KeyCode::KeyB);
        assert_eq!(binding(&app, DriveForward), Binding::Key(KeyCode::KeyM));
        assert_eq!(binding(&app, Map), Binding::Key(KeyCode::KeyB));
        rebind(&mut app, DriveForward, KeyCode::KeyB);
        assert_eq!(binding(&app, DriveForward), Binding::Key(KeyCode::KeyB));
        assert_eq!(binding(&app, Map), Binding::Key(KeyCode::KeyM));
        // The return to W would let a later swap put a view action on
        // a key that was still held by the other movement mode.
        rebind(&mut app, DriveForward, KeyCode::KeyW);
        let before = snapshot(&app);
        rebind(&mut app, DriveForward, KeyCode::KeyO);
        assert_eq!(snapshot(&app), before);
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn stored_bindings_cannot_share_a_key_with_concurrent_actions() {
        let plugin = test_actions();
        let file = plugin.file().to_owned();
        std::fs::write(
            &file,
            "keys.interact = KeyW\nkeys.map = Space\nkeys.mute = KeyG\n",
        )
        .expect("write stored bindings");
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, plugin));
        app.update();
        for (action, key) in [
            (Interact, KeyCode::KeyF),
            (Map, KeyCode::KeyM),
            (Mute, KeyCode::KeyN),
            (Forward, KeyCode::KeyW),
            (DriveForward, KeyCode::KeyW),
            (Jump, KeyCode::Space),
            (Brake, KeyCode::Space),
            (Nut, KeyCode::KeyG),
        ] {
            assert_eq!(binding(&app, action), Binding::Key(key), "{action:?}");
        }
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn stored_interact_clashes_even_with_just_one_movement_mode() {
        for (moved, stored) in [
            (Forward, "keys.forward = KeyB\nkeys.interact = KeyW\n"),
            (
                DriveForward,
                "keys.drive_forward = KeyB\nkeys.interact = KeyW\n",
            ),
        ] {
            let plugin = test_actions();
            let file = plugin.file().to_owned();
            std::fs::write(&file, stored).expect("write stored bindings");
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, plugin));
            app.update();
            // The invalid shared scope falls back; the other movement
            // scope keeps its independent, valid customization.
            for (action, default) in TODAYS {
                let expected = if action == moved {
                    KeyCode::KeyB
                } else {
                    default
                };
                assert_eq!(binding(&app, action), Binding::Key(expected), "{action:?}");
            }
            let _ = std::fs::remove_file(file);
        }
    }

    /// Reads `Interact` the way the stash locker does, then consumes it.
    fn take_interact(mut actions: ResMut<Actions<GameAction>>, mut taken: ResMut<Taken>) {
        taken.first = actions.just_pressed(Interact);
        actions.consume(Interact);
    }

    /// Reads it after, as the wreck lift and the story do.
    fn read_interact(actions: Res<Actions<GameAction>>, mut taken: ResMut<Taken>) {
        taken.second = actions.just_pressed(Interact);
        taken.held = actions.pressed(Interact);
    }

    #[derive(Resource, Default)]
    struct Taken {
        first: bool,
        second: bool,
        held: bool,
    }

    #[test]
    fn consume_hides_f_from_the_second_reader() {
        let (mut app, _) = app();
        app.init_resource::<Taken>()
            .add_systems(Update, (take_interact, read_interact).chain());
        tap(&mut app, KeyCode::KeyF);
        let taken = app.world().resource::<Taken>();
        assert!(taken.first);
        assert!(!taken.second);
        assert!(taken.held);
    }
}
