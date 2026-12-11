//! The open map's input policy: what the game hides from itself while the
//! player works the map, and the keys the map takes. The pins, the notes and
//! the pen are `gt_map`'s (`MapPlugin::marks`): it reads the presses, the wheel
//! and the window's messages and clears none, and draws what they make.
//!
//! While the pointer is over the open map it belongs to the map: the wheel
//! zooms it (not the camera), and clicks and drags never reach the stalker's
//! orders or the camera ([`hide_map_press`], after `MapSystems::Input`). While a
//! note is typed the keyboard is the note's: every key (WASD, Q, N, M, I, U, J,
//! G) is a letter and Esc a cancel, none a game key, even in the frame the click
//! opens the note ([`capture_note_keys`], which also takes the digits, 1-5
//! choosing the pen's ink). The crate ends a drag or stroke already in flight
//! when a note opens over it, in the opening click's own frame, so a note kept
//! or dropped in that same frame leaves none behind.

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::AccumulatedMouseScroll;
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;
use gt_map::{
    FullMapFrame, FullMapOpen, FullMapView, MapDraft, MapPen, MapPins, MapStrokes, MapSwatch,
    NoteKey, PEN_COLOURS,
};
use gt_settings::{HoverItem, Hoverable, MenuMove, MenuMoved};

use super::map::{MAP_AREA, MapHint, NOTE_FILL, map_is_open};
use super::text;
use crate::states::InGamePhase;

const MAP_DIGITS: [KeyCode; 9] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];

/// Runs after `gt_map`'s `MapSystems::Input` and before the game reads its
/// input: while the pointer is over the open map, hides the wheel and the
/// clicks the map has just read (`gt_map` reads them and clears none), so the
/// camera's zoom, the stalker's orders and the camera's drag never see them.
/// Even a press with no gesture behind it is the map's.
pub(super) fn hide_map_press(
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
    open: Option<Res<FullMapOpen>>,
    frames: Query<&RelativeCursorPosition, With<FullMapFrame>>,
) {
    if open.is_none() {
        return;
    }
    let Ok(cursor) = frames.single() else {
        return;
    };
    if !cursor.cursor_over || cursor.normalized.is_none() {
        return;
    }
    // The map has zoomed by the wheel: the camera sees none of it.
    if scroll.delta.y != 0.0 {
        scroll.delta = Vec2::ZERO;
    }
    if mouse.just_pressed(MouseButton::Left) {
        mouse.reset(MouseButton::Left);
    }
    if mouse.just_pressed(MouseButton::Right) {
        mouse.reset(MouseButton::Right);
    }
}

/// A stroke is simplified on release to within this many screen pixels: the
/// crate's own number (`gt_map`'s `PEN_SIMPLIFY`, which it does not export).
const PEN_SIMPLIFY: f32 = 1.5;

/// Ends the stroke in flight where it stands, for the screen taken from the map
/// (the pause menu, the death splash, a cut scene) while it may still show
/// underneath. This is `gt_map::end_pen_stroke` written out: that system takes
/// a crate-private parameter, which rustc refuses to let a game name when it
/// adds it (queued in `todo-issues.md`).
pub(super) fn end_pen_stroke(
    frames: Query<&ComputedNode, With<FullMapFrame>>,
    view: Res<FullMapView>,
    (mut pen, mut strokes): (ResMut<MapPen>, ResMut<MapStrokes>),
) {
    if !pen.drawing() {
        return;
    }
    // The release's tolerance in metres at this view and frame, as the crate
    // has it; a frame not laid out keeps the stroke's points as they are.
    let tolerance = frames
        .single()
        .ok()
        .map(|frame| frame.size() * frame.inverse_scale_factor)
        .filter(|size| size.min_element() > 0.0)
        .map_or(0.0, |size| {
            let across = view.0.span()[0] * MAP_AREA.size;
            across / (size.x * view.0.zoom) * PEN_SIMPLIFY
        });
    pen.finish(&mut strokes, tolerance);
}

/// Physical digit holds cannot be inferred from ButtonInput: the map clears
/// that resource itself. Keep the hold and its capture until a release.
#[derive(Default)]
pub(super) struct CapturedDigits {
    held: [bool; MAP_DIGITS.len()],
    owned: [bool; MAP_DIGITS.len()],
}

/// A key press as the note takes it.
fn note_key(press: &KeyboardInput) -> NoteKey<'_> {
    match &press.logical_key {
        Key::Enter => NoteKey::Keep,
        Key::Escape => NoteKey::Drop,
        Key::Backspace => NoteKey::Erase,
        _ => NoteKey::Text(press.text.as_deref().unwrap_or("")),
    }
}

/// Runs right after `hide_map_press`, before the game reads its keys: while a
/// note is open (the click that opened it counts, so its own frame's keys are
/// already the note's) every key press goes to the note and is hidden from the
/// game, so I, U, J, G, M and Esc are letters and a cancel, not game keys.
/// Otherwise the open map captures the digits, with 1-5 selecting ink.
pub(super) fn capture_note_keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut typed: MessageReader<KeyboardInput>,
    (mut draft, mut pins): (ResMut<MapDraft>, ResMut<MapPins>),
    map: Option<Res<FullMapOpen>>,
    mut pen: ResMut<MapPen>,
    mut digits: Local<CapturedDigits>,
    phase: Option<Res<State<InGamePhase>>>,
) {
    // Always drained, including when paused or closed, so a physical release
    // cannot be missed and old keys aren't typed into a newly opened note.
    let presses: Vec<KeyboardInput> = typed.read().cloned().collect();
    let open = phase
        .as_ref()
        .is_none_or(|phase| *phase.get() == InGamePhase::Running)
        && map_is_open(map);
    let typing = open && draft.typing();
    let mut suppress = digits.owned;
    for event in &presses {
        let Some(index) = MAP_DIGITS.iter().position(|digit| *digit == event.key_code) else {
            continue;
        };
        match event.state {
            ButtonState::Pressed => {
                digits.held[index] = true;
                // A press that is not the OS repeat starts a new hold, so a
                // release the window lost (Bevy skips its synthesized ones when
                // focus returns in the same batch) cannot leave the old hold's
                // ownership swallowing this press.
                digits.owned[index] = if event.repeat {
                    digits.owned[index] || open
                } else {
                    open
                };
                // A fresh press after a release in the same closed-map frame
                // belongs to the game, not the previous captured hold.
                suppress[index] = digits.owned[index];
            }
            ButtonState::Released => {
                digits.held[index] = false;
                digits.owned[index] = false;
                // Do not leak a repeat followed by a release in this frame:
                // ButtonInput can still have just_pressed set.
            }
        }
    }
    for (index, digit) in MAP_DIGITS.into_iter().enumerate() {
        if open {
            if digits.held[index] {
                digits.owned[index] = true;
            }
            if !typing
                && index < PEN_COLOURS
                && keys.just_pressed(digit)
                && pen.colour() != index as u8
            {
                pen.choose(index as u8);
            }
        }
        if (open || suppress[index] || digits.owned[index])
            && (keys.pressed(digit) || keys.just_pressed(digit) || keys.just_released(digit))
        {
            keys.reset(digit);
        }
    }
    if !typing {
        return;
    }
    // Only a key press touches the draft. Merely taking it mutably marks the
    // resource changed, and `gt_map` redraws every pin and note when it
    // changes, so an idle open map (up to 64 pins) would despawn and respawn
    // its labels every frame.
    if presses
        .iter()
        .any(|event| event.state == ButtonState::Pressed)
    {
        let notes = presses
            .iter()
            .filter(|event| event.state == ButtonState::Pressed)
            .map(note_key);
        draft.edit(notes, &mut pins);
    }
    keys.reset_all();
}

/// A swatch chosen on the open map ticks like a row of any list: the keys 1-5
/// and a click both end in `Pen::choose`, which changes the colour only for
/// another swatch, so the colour itself is the move. It is followed on every
/// frame it runs (while `InGamePhase::Running`; the colour changes only then,
/// so a load or a close cannot be heard later) and said only while the map is
/// open.
pub(super) fn tick_pen_colour(
    pen: Res<MapPen>,
    open: Option<Res<FullMapOpen>>,
    mut moved: MessageWriter<MenuMoved>,
    mut seen: Local<Option<u8>>,
) {
    let colour = pen.colour();
    let before = seen.replace(colour);
    if before.is_some_and(|before| before != colour) && map_is_open(open) {
        moved.write(MenuMoved {
            kind: MenuMove::Step,
        });
    }
}

/// A colour swatch is a button: the shared hover ticks it (`Hover`, once per
/// swatch the pointer moves onto) and `light_swatches` rings it. The swatches
/// are the map frame's, built again whenever the map opens, so each is marked
/// as it appears; they are one set, so no menu owns them.
pub(super) fn make_swatch_hoverable(
    added: On<Add<MapSwatch>>,
    swatches: Query<&MapSwatch>,
    mut commands: Commands,
) {
    if let Ok(swatch) = swatches.get(added.entity) {
        let item = Hoverable::new(Entity::PLACEHOLDER, u32::from(swatch.0));
        commands.entity(added.entity).insert(item);
    }
}

/// The pointer over a swatch that is not the pen's colour rings it in the note's
/// bright fill. The chosen swatch wears the crate's own ring, which hover leaves
/// alone: it is not live, so it neither rings nor ticks under the pointer (its
/// light is already on). Every frame, after the hover is read: the crate redraws
/// the rings only when the pen changes, and a swatch it just let go of takes
/// hover's ring at once if the pointer is there.
pub(super) fn light_swatches(
    hover: Res<HoverItem>,
    pen: Res<MapPen>,
    mut swatches: Query<(&MapSwatch, &mut Hoverable, &mut Outline)>,
) {
    for (swatch, mut item, mut outline) in &mut swatches {
        let chosen = swatch.0 == pen.colour();
        let live = Hoverable {
            live: !chosen,
            ..*item
        };
        item.set_if_neq(live);
        if chosen {
            continue;
        }
        let ring = if hover.is_over(*item) {
            Outline::new(px(2), Val::ZERO, super::map::ink(NOTE_FILL))
        } else {
            Outline::new(Val::ZERO, Val::ZERO, Color::NONE)
        };
        outline.set_if_neq(ring);
    }
}

/// Sets the hint under the map to match the note being typed and the pins held,
/// when the map opens or either changes.
pub(super) fn show_map_hint(
    open: Option<Res<FullMapOpen>>,
    pins: Res<MapPins>,
    draft: Res<MapDraft>,
    mut hint: Query<&mut Text, With<MapHint>>,
) {
    let Some(open) = open else {
        return;
    };
    if !(open.is_added() || pins.is_changed() || draft.is_changed()) {
        return;
    }
    let words = if draft.typing() {
        text::MAP_HINT_NOTE
    } else if pins.is_full() {
        text::MAP_HINT_FULL
    } else {
        text::MAP_HINT
    };
    for mut line in &mut hint {
        if line.0 != words {
            line.0 = words.to_string();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use bevy::input::keyboard::{KeyboardFocusLost, keyboard_input_system};
    use bevy::input::mouse::{AccumulatedMouseMotion, MouseButtonInput};
    use bevy::time::TimeUpdateStrategy;
    use bevy::window::{CursorLeft, WindowFocused};
    use gt_map::{FullMapView, MapStrokes, MapSystems, MapView, OpenFullMap, Pins};

    use crate::player::Player;
    use crate::player::lamps::{
        HeadLampMode, HeadLampPress, capture_head_lamp_press, head_lamp, toggle_head_lamp,
    };
    use crate::states::{CutScene, InventoryView};
    use crate::ui::map::{
        FOG_SMOKE, KEYLINE, NOTE_FILL, PIN_FILL, SPAN, add_map_needs, hold_slide, ink, map_plugin,
    };
    use crate::ui::tests::hud_app;
    use crate::world::{MAP_SIZE, WorldClock, map};
    use crate::zone::collect::{Collectible, Hoard};
    use crate::zone::dropped::DropItem;
    use crate::zone::inventory::Inventory;
    use crate::zone::thrown::ThrowItem;

    /// The crate's map, open, with the pointer over its frame: its marks are
    /// on, so it holds the pins, the note and the pen and handles the pointer.
    fn map_world() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<AccumulatedMouseMotion>()
            .add_message::<KeyboardInput>()
            .add_message::<MouseButtonInput>()
            // The window's own messages: the map ends a stroke or a drag on a
            // focus loss or a cursor leaving the window (`bevy_window`).
            .add_message::<WindowFocused>()
            .add_message::<CursorLeft>();
        add_map_needs(&mut app);
        app.add_plugins(map_plugin());
        app.update();
        over_the_frame(&mut app);
        app.world_mut().write_message(OpenFullMap);
        app.update();
        app
    }

    /// Lays the map's frame out at 1000x600 with the pointer at its middle.
    fn over_the_frame(app: &mut App) {
        let world = app.world_mut();
        let frame = world
            .query_filtered::<Entity, With<FullMapFrame>>()
            .single(world)
            .expect("the map's frame");
        world.entity_mut(frame).insert((
            RelativeCursorPosition {
                cursor_over: true,
                normalized: Some(Vec2::ZERO),
            },
            ComputedNode {
                size: Vec2::new(1000.0, 600.0),
                inverse_scale_factor: 1.0,
                ..default()
            },
        ));
    }

    /// The game's two halves round the crate's input: the press hidden after
    /// `MapSystems::Input`, then the note's keys.
    fn add_pointer(app: &mut App) {
        app.add_systems(
            PreUpdate,
            (
                hide_map_press.after(MapSystems::Input),
                capture_note_keys.after(hide_map_press),
            ),
        );
    }

    fn app() -> App {
        let mut app = map_world();
        add_pointer(&mut app);
        app
    }

    /// The view at `zoom`, the sheet centred.
    fn view_at(zoom: f32) -> FullMapView {
        FullMapView(MapView::new(SPAN, zoom, [0.5; 2]))
    }

    /// The world point under a share of the frame at a view.
    fn world_under(view: MapView, at: Vec2) -> [f32; 2] {
        MAP_AREA.to_world(view.to_map(at.to_array()))
    }

    /// The pins held, as a place's pins resource.
    fn pins_of(pins: Pins) -> MapPins {
        MapPins(pins)
    }

    fn type_key(app: &mut App, key: Key, text: Option<&str>) {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::KeyA,
            logical_key: key,
            state: ButtonState::Pressed,
            text: text.map(Into::into),
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }

    fn right_click(app: &mut App) {
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.release(MouseButton::Right);
        mouse.clear();
        mouse.press(MouseButton::Right);
        app.update();
    }

    /// One frame with the pointer still: a right click and Enter arrive
    /// together, as they can after a hitch (`capture_note_keys` runs right
    /// after `hide_map_press`, so Enter closes in the frame the click opened).
    fn right_click_and_enter(app: &mut App) {
        app.world_mut()
            .resource_mut::<AccumulatedMouseMotion>()
            .delta = Vec2::ZERO;
        type_key(app, Key::Enter, Some("\r"));
        let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
        mouse.release(MouseButton::Right);
        mouse.clear();
        mouse.press(MouseButton::Right);
        app.update();
    }

    fn write_pin(app: &mut App, note: &str) {
        right_click(app);
        for c in note.chars() {
            type_key(
                app,
                Key::Character(c.to_string().into()),
                Some(&c.to_string()),
            );
        }
        type_key(app, Key::Enter, Some("\r"));
        app.update();
    }

    /// The message the window sends for a key-down, fresh or repeated.
    fn key_down(app: &mut App, key_code: KeyCode, key: Key, text: Option<&str>, repeat: bool) {
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key: key,
            state: ButtonState::Pressed,
            text: text.map(Into::into),
            repeat,
            window: Entity::PLACEHOLDER,
        });
    }

    /// The map's real note path with the stalker's head lamp listening to the
    /// same keys, in the game's own schedule: `PreUpdate` turns the messages
    /// into `ButtonInput`, the click opens the note, the note takes the keys,
    /// and only then the lamp's capture reads what is left of them; `Update`
    /// takes the recorded press and applies it.
    fn lamp_app() -> (App, Entity) {
        let mut app = app();
        app.add_plugins(crate::player::controls::test_actions())
            .configure_sets(
                PreUpdate,
                gt_settings::SettingsSystems::Actions.after(capture_note_keys),
            )
            .init_resource::<ButtonInput<Key>>()
            .init_resource::<HeadLampPress>()
            .add_message::<KeyboardFocusLost>()
            .insert_resource(State::new(InGamePhase::Running))
            .init_resource::<gt_atmos::Atmos>()
            .insert_resource(WorldClock::at(0.0)) // midnight: the lamp is on
            .add_systems(
                PreUpdate,
                (
                    keyboard_input_system.before(MapSystems::Input),
                    capture_head_lamp_press
                        .after(capture_note_keys)
                        .after(gt_settings::SettingsSystems::Actions),
                ),
            )
            .add_systems(Update, toggle_head_lamp);
        let player = app.world_mut().spawn(Player::default()).id();
        let lamp = app.world_mut().spawn((head_lamp(), ChildOf(player))).id();
        (app, lamp)
    }

    fn lamp_mode(app: &App, lamp: Entity) -> HeadLampMode {
        *app.world()
            .get::<HeadLampMode>(lamp)
            .expect("the head lamp")
    }

    #[test]
    fn a_genuine_key_down_switches_the_head_lamp() {
        let (mut app, lamp) = lamp_app();
        app.update();
        assert_eq!(lamp_mode(&app, lamp), HeadLampMode::Auto);
        key_down(
            &mut app,
            KeyCode::KeyO,
            Key::Character("o".into()),
            Some("o"),
            false,
        );
        app.update();
        assert_eq!(lamp_mode(&app, lamp), HeadLampMode::Off, "O turned it off");
        // The keyboard repeating the held key is not a second press.
        key_down(
            &mut app,
            KeyCode::KeyO,
            Key::Character("o".into()),
            Some("o"),
            true,
        );
        app.update();
        assert_eq!(
            lamp_mode(&app, lamp),
            HeadLampMode::Off,
            "the held key did not toggle again"
        );
    }

    #[test]
    fn typing_o_into_a_note_leaves_the_head_lamp_alone() {
        let (mut app, lamp) = lamp_app();
        right_click(&mut app); // the real click opens the note
        assert!(app.world().resource::<MapDraft>().typing());
        key_down(
            &mut app,
            KeyCode::KeyO,
            Key::Character("o".into()),
            Some("o"),
            false,
        );
        app.update();
        assert_eq!(
            lamp_mode(&app, lamp),
            HeadLampMode::Auto,
            "a key pressed while a note is typed is the note's"
        );
        assert_eq!(
            app.world()
                .resource::<MapDraft>()
                .draft()
                .expect("the note")
                .note(),
            "o",
            "the letter went into the note"
        );
    }

    #[test]
    fn a_held_o_repeating_after_the_note_closes_does_not_switch_the_lamp() {
        let (mut app, lamp) = lamp_app();
        right_click(&mut app);
        // A held O: its first press belongs to the note, and the keyboard goes
        // on repeating the key while it is held.
        key_down(
            &mut app,
            KeyCode::KeyO,
            Key::Character("o".into()),
            Some("o"),
            false,
        );
        app.update();
        key_down(
            &mut app,
            KeyCode::KeyO,
            Key::Character("o".into()),
            Some("o"),
            true,
        );
        app.update();
        // Enter keeps the note and closes it; the key is still held.
        key_down(&mut app, KeyCode::Enter, Key::Enter, Some("\r"), false);
        app.update();
        assert!(
            !app.world().resource::<MapDraft>().typing(),
            "the note closed"
        );
        assert!(
            app.world().resource::<MapPins>().pins()[0]
                .note
                .contains('o'),
            "the keys pressed while it was open went into the note"
        );
        // The next repeat arrives with no note to take it: it is still the one
        // press, not a new one.
        key_down(
            &mut app,
            KeyCode::KeyO,
            Key::Character("o".into()),
            Some("o"),
            true,
        );
        app.update();
        assert_eq!(
            lamp_mode(&app, lamp),
            HeadLampMode::Auto,
            "a repeat of a held key is not a new press"
        );
    }

    #[test]
    fn o_and_enter_in_one_frame_leave_the_head_lamp_alone() {
        let (mut app, lamp) = lamp_app();
        right_click(&mut app); // the real click opens the note
        assert!(app.world().resource::<MapDraft>().typing());
        // O goes into the note and Enter keeps it, both on one frame: by the
        // time the lamp runs the note has closed, so `typing()` alone would
        // not refuse it.
        key_down(
            &mut app,
            KeyCode::KeyO,
            Key::Character("o".into()),
            Some("o"),
            false,
        );
        key_down(&mut app, KeyCode::Enter, Key::Enter, Some("\r"), false);
        app.update();
        assert!(
            !app.world().resource::<MapDraft>().typing(),
            "Enter kept the note and closed it"
        );
        assert_eq!(
            lamp_mode(&app, lamp),
            HeadLampMode::Auto,
            "the note took the O"
        );
    }

    #[test]
    fn a_right_click_drops_a_pin_and_enter_keeps_its_note() {
        let mut app = app();
        right_click(&mut app);
        let draft = app.world().resource::<MapDraft>();
        assert!(draft.typing(), "the text box is open");
        assert!(
            !app.world()
                .resource::<ButtonInput<MouseButton>>()
                .pressed(MouseButton::Right),
            "the click never reaches the camera"
        );
        for c in ["c", "a", "m", "p"] {
            type_key(&mut app, Key::Character(c.into()), Some(c));
        }
        let movement = [
            KeyCode::KeyW,
            KeyCode::KeyQ,
            KeyCode::KeyE,
            KeyCode::Digit2,
            KeyCode::Digit3,
        ];
        for key in movement {
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(key);
        }
        app.update();
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(
            !keys.any_pressed(movement) && !keys.any_just_pressed(movement),
            "typing a note consumes movement and roll keys"
        );
        type_key(&mut app, Key::Enter, Some("\r"));
        app.update();
        let pins = app.world().resource::<MapPins>();
        assert_eq!(pins.pins().len(), 1);
        assert_eq!(pins.pins()[0].note, "camp");
        // The frame's middle at the default view is the painted map's middle.
        let middle = map(MAP_SIZE.x / 2.0, MAP_SIZE.y / 2.0);
        assert!(Vec2::from_array(pins.pins()[0].at).distance(middle) < 1e-3);
        assert!(!app.world().resource::<MapDraft>().typing());
    }

    #[test]
    fn escape_drops_the_pin_and_a_second_click_rubs_one_out() {
        let mut app = app();
        right_click(&mut app);
        type_key(&mut app, Key::Character("x".into()), Some("x"));
        type_key(&mut app, Key::Escape, None);
        app.update();
        assert!(app.world().resource::<MapPins>().pins().is_empty());
        assert!(!app.world().resource::<MapDraft>().typing());
        write_pin(&mut app, "gone");
        assert_eq!(app.world().resource::<MapPins>().pins().len(), 1);
        right_click(&mut app);
        assert!(
            app.world().resource::<MapPins>().pins().is_empty(),
            "clicking the pin again removes it"
        );
        assert!(!app.world().resource::<MapDraft>().typing());
    }

    #[test]
    fn the_map_stops_at_its_cap_and_a_note_at_its_length() {
        let mut app = app();
        let mut pins = Pins::default();
        for i in 0..gt_map::PIN_CAP {
            pins.place([5000.0 + i as f32 * 100.0, 0.0], "p");
        }
        app.insert_resource(pins_of(pins));
        right_click(&mut app);
        assert!(
            !app.world().resource::<MapDraft>().typing(),
            "no box when full"
        );
        // Rubbing one out leaves room for a note, which stops at its length.
        app.world_mut().resource_mut::<MapPins>().remove(0);
        right_click(&mut app);
        assert!(app.world().resource::<MapDraft>().typing());
        for _ in 0..100 {
            type_key(&mut app, Key::Character("w".into()), Some("w"));
        }
        type_key(&mut app, Key::Character("\n".into()), Some("\n\t"));
        app.update();
        assert_eq!(
            note_so_far(&app).map(|note| note.chars().count()),
            Some(gt_map::NOTE_CHARS)
        );
    }

    #[test]
    fn the_wheel_zooms_the_map_only_while_the_pointer_is_over_it() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::new(0.0, 2.0);
        app.update();
        assert!(app.world().resource::<FullMapView>().0.zoom > 1.0);
        assert_eq!(
            app.world().resource::<AccumulatedMouseScroll>().delta,
            Vec2::ZERO,
            "the camera does not zoom as well"
        );
        let mut cursors = app.world_mut().query::<&mut RelativeCursorPosition>();
        for mut cursor in cursors.iter_mut(app.world_mut()) {
            cursor.cursor_over = false;
        }
        let zoom = app.world().resource::<FullMapView>().0.zoom;
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::new(0.0, 2.0);
        app.update();
        assert_eq!(app.world().resource::<FullMapView>().0.zoom, zoom);
    }

    /// The contrast a mark or a label must reach against whatever it lies on.
    const READABLE: f32 = 7.0;

    /// The tones the outline design leans on: the fill is the bright one (no
    /// dimmer than mid grey, whose linear luminance is 0.214) and the keyline
    /// the dark one. The old note (near-black ink, 0.010) over its pale halo
    /// (0.849) fails both.
    const BRIGHT: f32 = 0.2;
    const DARK: f32 = 0.05;

    /// A pale stretch of the painted paper: what a note usually sits on, and
    /// what this test samples. It is not the palest painted tone (white is):
    /// the contrast test's comment says what the samples promise and what a
    /// painted tone between the mark's own two tones reads at.
    const PAPER: [u8; 3] = [184, 168, 138];

    /// A colour as linear RGB: the space the dichromacy matrices work in.
    fn linear(c: Color) -> Vec3 {
        let c = c.to_linear();
        Vec3::new(c.red, c.green, c.blue)
    }

    /// WCAG relative luminance of a colour given as linear RGB.
    fn luminance(lin: Vec3) -> f32 {
        0.2126 * lin.x + 0.7152 * lin.y + 0.0722 * lin.z
    }

    /// A colour as a dichromacy sees it, by one of the matrices below.
    fn seen(c: Color, vision: [[f32; 3]; 3]) -> Vec3 {
        let c = linear(c);
        let row = |r: [f32; 3]| (r[0] * c.x + r[1] * c.y + r[2] * c.z).clamp(0.0, 1.0);
        Vec3::new(row(vision[0]), row(vision[1]), row(vision[2]))
    }

    /// The WCAG contrast ratio of two colours as one colour vision sees them.
    fn contrast(a: Color, b: Color, vision: [[f32; 3]; 3]) -> f32 {
        let (a, b) = (luminance(seen(a, vision)), luminance(seen(b, vision)));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    /// The ordinary eye, and the three dichromacies as Machado, Oliveira and
    /// Fernandes (2009) give them at full severity: a linear-RGB matrix each.
    const VISION: [(&str, [[f32; 3]; 3]); 4] = [
        (
            "ordinary",
            [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
        ),
        (
            "protanopia",
            [
                [0.152_286, 1.052_583, -0.204_868],
                [0.114_503, 0.786_281, 0.099_216],
                [-0.003_882, -0.048_116, 1.051_998],
            ],
        ),
        (
            "deuteranopia",
            [
                [0.367_322, 0.860_646, -0.227_968],
                [0.280_085, 0.672_501, 0.047_413],
                [-0.011_820, 0.042_940, 0.968_881],
            ],
        ),
        (
            "tritanopia",
            [
                [1.255_528, -0.076_749, -0.178_779],
                [-0.078_411, 0.930_809, 0.147_602],
                [0.004_733, 0.691_367, 0.303_900],
            ],
        ),
    ];

    /// A mark in the map's palette: the bright fill that carries it over the
    /// black fog, and the near-black keyline that carries it over the pale
    /// paper.
    #[derive(Clone, Copy)]
    struct Mark {
        fill: Color,
        keyline: Color,
    }

    impl Mark {
        fn new(fill: [u8; 3]) -> Mark {
            Mark {
                fill: ink(fill),
                keyline: ink(KEYLINE),
            }
        }

        /// How plainly the mark reads on `background` to `vision`: its stronger
        /// tone against the background, and the gap between its own two tones
        /// (a mark whose fill and keyline match is only a smudge of one).
        fn reading(&self, background: Color, vision: [[f32; 3]; 3]) -> (f32, f32) {
            let fill = contrast(self.fill, background, vision);
            let keyline = contrast(self.keyline, background, vision);
            (fill.max(keyline), contrast(self.fill, self.keyline, vision))
        }
    }

    /// The palette's promise, measured two ways. On the sampled pale paper and
    /// on the fog one of a mark's two tones stands at least 7:1 off the
    /// background (the tightest cell is the pin on the fog under deuteranopia,
    /// 7.21:1), and the fill is at least 7:1 off its own keyline. Those two
    /// samples are not every painted tone: a painted tone lying between the
    /// mark's two tones reads at the geometric mean of the fill/keyline
    /// contrast at worst, so the weakest painted paper the review measured
    /// reads 4.21-4.22:1 for a note and 2.83-3.07:1 for a pin (the internal
    /// fill/keyline contrast is 17.7-17.9 and 8.0-9.5). The polarity is
    /// asserted too: the old dark note ink over a pale halo would otherwise
    /// pass on the halo's brightness alone.
    #[test]
    fn a_note_and_a_pin_read_on_the_paper_and_the_fog_for_every_colour_vision() {
        let paper = ink(PAPER);
        let fog = ink(FOG_SMOKE);
        for (vision_name, vision) in VISION {
            for (behind, background) in [("paper", paper), ("fog", fog)] {
                for (what, mark) in [
                    ("the note and a pencilled name", Mark::new(NOTE_FILL)),
                    ("the pin", Mark::new(PIN_FILL)),
                ] {
                    let (stands, pair) = mark.reading(background, vision);
                    assert!(
                        stands >= READABLE,
                        "{what} on the {behind}: {stands:.2}:1 under {vision_name}"
                    );
                    assert!(
                        pair >= READABLE,
                        "{what}'s fill against its keyline: {pair:.2}:1 under {vision_name}"
                    );
                    let (fill, keyline) = (
                        luminance(seen(mark.fill, vision)),
                        luminance(seen(mark.keyline, vision)),
                    );
                    assert!(
                        fill >= BRIGHT,
                        "{what}'s fill is not the bright tone: {fill:.3} under {vision_name}"
                    );
                    assert!(
                        keyline <= DARK,
                        "{what}'s keyline is not the dark tone: {keyline:.3} under {vision_name}"
                    );
                }
            }
        }
    }

    #[test]
    fn one_tone_cannot_read_over_both_so_a_mark_wears_a_fill_and_a_keyline() {
        // Why the pair: a tone reaching READABLE against the pale paper must be
        // darker than the palest one that reaches it against the near-black fog,
        // so no tone does both and the map's marks lean on brightness, not hue.
        let paper = luminance(linear(ink(PAPER)));
        let fog = luminance(linear(ink(FOG_SMOKE)));
        let brightest_on_paper = (paper + 0.05) / READABLE - 0.05;
        let darkest_on_fog = READABLE * (fog + 0.05) - 0.05;
        assert!(
            brightest_on_paper < darkest_on_fog,
            "a tone in {brightest_on_paper:.3}..{darkest_on_fog:.3} would do both"
        );
        for level in 0..=255u8 {
            let grey = Color::srgb_u8(level, level, level);
            let on_paper = contrast(grey, ink(PAPER), VISION[0].1);
            let on_fog = contrast(grey, ink(FOG_SMOKE), VISION[0].1);
            assert!(
                on_paper < READABLE || on_fog < READABLE,
                "grey {level} clears both: {on_paper:.2} and {on_fog:.2}"
            );
        }
    }

    fn release_left(app: &mut App) {
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Released,
            window: Entity::PLACEHOLDER,
        });
    }

    fn slide(app: &mut App, by: Vec2) {
        app.world_mut()
            .resource_mut::<AccumulatedMouseMotion>()
            .delta = by;
        app.update();
    }

    fn press_left(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
    }

    fn zoom_in(app: &mut App) {
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::new(0.0, 5.0);
        app.update();
    }

    fn point_at(app: &mut App, normalized: Vec2) {
        let mut cursors = app.world_mut().query::<&mut RelativeCursorPosition>();
        for mut cursor in cursors.iter_mut(app.world_mut()) {
            cursor.normalized = Some(normalized);
        }
    }

    /// The map's own arrow slide in the schedules the game puts it in: the
    /// pointer and the note's keys in `PreUpdate`, the slide in `Update` after
    /// the M toggle. A fixed clock, a tenth of a second a frame, so one held
    /// frame of a slide is measurable.
    fn arrow_app() -> App {
        let mut app = app();
        app.insert_resource(State::new(InGamePhase::Running))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )));
        hold_slide(&mut app);
        app.update();
        app
    }

    fn show_map(app: &mut App, shown: bool) {
        if shown {
            app.world_mut().insert_resource(FullMapOpen);
        } else {
            app.world_mut().remove_resource::<FullMapOpen>();
        }
    }

    /// Holds the key down, as the OS does, and runs one frame.
    fn hold_arrow(app: &mut App, key: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(key);
        app.update();
    }

    #[test]
    fn the_arrows_slide_the_open_map_and_do_nothing_while_a_note_is_typed() {
        let mut app = arrow_app();
        app.insert_resource(view_at(2.0));
        let start = app.world().resource::<FullMapView>().0;
        hold_arrow(&mut app, KeyCode::ArrowRight);
        let slid = app.world().resource::<FullMapView>().0;
        let step = start.slide_step([1.0, 0.0], 0.5, 0.1, 0.1);
        assert!(
            (slid.centre[0] - start.centre[0] - step[0]).abs() < 1e-5,
            "east by a frame's tenth: {slid:?} from {start:?}"
        );
        assert_eq!(slid.centre[1], start.centre[1], "the other axis stays");
        // The map takes no press at all: nothing reads an arrow's `just_pressed`
        // while it is open (`capture_note_keys` reads the messages, not the
        // keys), so the save and load menus keep every press they are given --
        // and they open only outside `Running`.
        assert!(
            app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::ArrowRight),
            "the slide leaves the press alone"
        );
        // Let go: the view stops where it is.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset(KeyCode::ArrowRight);
        app.update();
        assert_eq!(app.world().resource::<FullMapView>().0, slid);
        // A note being typed owns the keyboard, the arrows with it.
        right_click(&mut app);
        assert!(
            app.world().resource::<MapDraft>().typing(),
            "the note is open"
        );
        hold_arrow(&mut app, KeyCode::ArrowRight);
        assert_eq!(
            app.world().resource::<FullMapView>().0,
            slid,
            "no slide into a note"
        );
        // The note closes: the arrows slide again.
        type_key(&mut app, Key::Escape, None);
        app.update();
        assert!(!app.world().resource::<MapDraft>().typing());
        hold_arrow(&mut app, KeyCode::ArrowRight);
        assert!(
            app.world().resource::<FullMapView>().0.centre[0] > slid.centre[0],
            "and slide again after it"
        );
    }

    #[test]
    fn a_closed_map_slides_nowhere() {
        let mut app = arrow_app();
        app.insert_resource(view_at(2.0));
        let view = app.world().resource::<FullMapView>().0;
        show_map(&mut app, false);
        // Checked after every frame, not at the end: the four arrows are held
        // together by the last frame and their displacements cancel there even
        // without the open-map gate.
        for key in [
            KeyCode::ArrowRight,
            KeyCode::ArrowLeft,
            KeyCode::ArrowUp,
            KeyCode::ArrowDown,
        ] {
            hold_arrow(&mut app, key);
            assert_eq!(
                app.world().resource::<FullMapView>().0,
                view,
                "{key:?} moved a hidden map"
            );
        }
    }

    #[test]
    fn a_note_being_typed_holds_the_pins_and_the_pen_still() {
        let mut app = app();
        zoom_in(&mut app);
        let view = app.world().resource::<FullMapView>().0;
        right_click(&mut app);
        assert!(
            app.world().resource::<MapDraft>().typing(),
            "the note is open"
        );
        // A press on the paper starts no stroke while the note is typed, and
        // the pointer's move adds nothing.
        point_at(&mut app, Vec2::new(0.2, 0.1));
        press_left(&mut app);
        assert!(!app.world().resource::<MapPen>().drawing());
        point_at(&mut app, Vec2::new(0.4, 0.2));
        slide(&mut app, Vec2::new(-120.0, 80.0));
        assert!(!app.world().resource::<MapPen>().drawing());
        assert_eq!(
            app.world().resource::<FullMapView>().0,
            view,
            "no drawing into a note"
        );
        release_left(&mut app);
        app.update();
        // Nor does a press that lands on a pin move it: the pointer leaves the
        // pin's spot and the pin stays where it was.
        let mut pins = Pins::default();
        let pinned = world_under(view, Vec2::splat(0.5));
        pins.place(pinned, "p");
        app.insert_resource(pins_of(pins));
        point_at(&mut app, Vec2::ZERO);
        press_left(&mut app);
        point_at(&mut app, Vec2::new(0.3, 0.2));
        slide(&mut app, Vec2::new(60.0, 40.0));
        assert_eq!(
            app.world().resource::<FullMapView>().0,
            view,
            "no drag from a pin either"
        );
        assert_eq!(
            app.world().resource::<MapPins>().pins()[0].at,
            pinned,
            "the pin stays put"
        );
        release_left(&mut app);
        app.update();
        // The note is dropped: the pointer is the map's again.
        type_key(&mut app, Key::Escape, None);
        app.update();
        assert!(!app.world().resource::<MapDraft>().typing());
        // A stroke already in flight stops the moment a note opens over it,
        // rather than waiting under the note to be handed back.
        point_at(&mut app, Vec2::new(0.1, 0.1));
        press_left(&mut app);
        assert!(app.world().resource::<MapPen>().drawing());
        point_at(&mut app, Vec2::new(0.2, 0.1));
        slide(&mut app, Vec2::ZERO);
        assert_eq!(
            app.world()
                .resource::<MapPen>()
                .stroke()
                .map(|stroke| stroke.points.len()),
            Some(2),
            "the stroke is live before the note"
        );
        right_click(&mut app);
        assert!(
            app.world().resource::<MapDraft>().typing(),
            "the right click opened a note over the stroke"
        );
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "the stroke ended with the note"
        );
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes().len(),
            1,
            "what was drawn is kept"
        );
        let kept = app.world().resource::<MapStrokes>().strokes()[0]
            .points
            .len();
        // Keeping it with the button still down hands the stroke back to
        // nothing: it stopped when the note opened, it was not paused.
        point_at(&mut app, Vec2::new(0.3, 0.1));
        slide(&mut app, Vec2::new(-200.0, 120.0));
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes().len(),
            1,
            "no second stroke under the note"
        );
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes()[0]
                .points
                .len(),
            kept,
            "and no point joins the first"
        );
        type_key(&mut app, Key::Escape, None);
        app.update();
        assert!(!app.world().resource::<MapDraft>().typing());
        point_at(&mut app, Vec2::new(0.4, 0.1));
        slide(&mut app, Vec2::new(-200.0, 120.0));
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "the stroke did not come back when the note closed"
        );
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes()[0]
                .points
                .len(),
            kept
        );
        release_left(&mut app);
        app.update();
        // A fresh press is a fresh stroke.
        point_at(&mut app, Vec2::new(-0.4, -0.3));
        press_left(&mut app);
        assert!(
            app.world().resource::<MapPen>().drawing(),
            "a new press draws again"
        );
        release_left(&mut app);
        app.update();
    }

    #[test]
    fn a_note_kept_in_the_frame_it_opens_ends_the_stroke_in_flight() {
        // A stroke is live and a right click opens a note with Enter in the
        // same frame: the note is kept before any later frame can see it open.
        // Ending the stroke only on a frame that finds `typing()` would let it
        // outlive the note and go on drawing from the very next frame, as if
        // the note had never taken the pointer.
        let mut app = app();
        let view = app.world().resource::<FullMapView>().0;
        point_at(&mut app, Vec2::new(0.2, 0.2));
        press_left(&mut app);
        point_at(&mut app, Vec2::new(0.3, 0.2));
        slide(&mut app, Vec2::ZERO);
        assert_eq!(
            app.world()
                .resource::<MapPen>()
                .stroke()
                .map(|stroke| stroke.points.len()),
            Some(2),
            "the stroke is live"
        );
        // The chord frame itself has a still pointer, so it adds nothing on its
        // own; the frames after it are where a surviving stroke would show.
        right_click_and_enter(&mut app);
        assert!(!app.world().resource::<MapDraft>().typing());
        assert_eq!(
            app.world().resource::<MapPins>().pins().len(),
            1,
            "Enter kept the pin in the frame the click opened it"
        );
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "the stroke ended with the note"
        );
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes().len(),
            1,
            "the stroke the note interrupted is kept"
        );
        let kept = app.world().resource::<MapStrokes>().strokes()[0]
            .points
            .len();
        assert_eq!(app.world().resource::<FullMapView>().0, view);
        // No release is sent: the button is still held. The stroke the note
        // ended must not come back now that the note is gone.
        point_at(&mut app, Vec2::new(0.4, 0.2));
        slide(&mut app, Vec2::ZERO);
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "the stroke is gone with the note it opened"
        );
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes().len(),
            1,
            "and it stays gone while the button is held"
        );
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes()[0]
                .points
                .len(),
            kept
        );
        // A fresh press draws again: let go, press again away from the pin the
        // kept note left behind (its spot is where the pointer was).
        release_left(&mut app);
        app.update();
        point_at(&mut app, Vec2::new(-0.3, 0.3));
        press_left(&mut app);
        assert!(
            app.world().resource::<MapPen>().drawing(),
            "a new press starts a new stroke"
        );
        release_left(&mut app);
        app.update();
    }

    const THING: Collectible = Collectible {
        hoard: Hoard::Artifact,
        id: 0,
    };

    /// The game's own UI (`UiPlugin`: the carried list's `toggle_list` and
    /// `put_down_or_throw_thing`, the map's `toggle_map`, the pins' two
    /// `PreUpdate` systems) with the map open, the pointer over it and one
    /// thing carried.
    fn ui_app() -> App {
        let mut app = hud_app();
        over_the_frame(&mut app);
        let world = app.world_mut();
        world
            .resource_mut::<Inventory>()
            .take(THING, true)
            .expect("it fits");
        play(&mut app, false, &key(KeyCode::KeyM, "m"));
        play(&mut app, false, &[]);
        assert!(map_shown(&mut app), "M opened the map");
        app
    }

    fn key(code: KeyCode, letter: &str) -> [(KeyCode, Key); 1] {
        [(code, Key::Character(letter.into()))]
    }

    /// I, U, J, G and M: open the list, put down, throw, throw a nut, close
    /// the map.
    fn game_keys() -> Vec<(KeyCode, Key)> {
        [
            (KeyCode::KeyI, "i"),
            (KeyCode::KeyU, "u"),
            (KeyCode::KeyJ, "j"),
            (KeyCode::KeyG, "g"),
            (KeyCode::KeyM, "m"),
        ]
        .into_iter()
        .map(|(code, letter)| (code, Key::Character(letter.into())))
        .collect()
    }

    /// One frame of the real game: the keyboard system forgets last frame's
    /// keys and takes this frame's (a right click, these presses), then the
    /// schedules run. Returns how many things the game was asked to put down
    /// and to throw.
    fn play(app: &mut App, click: bool, presses: &[(KeyCode, Key)]) -> (usize, usize) {
        let world = app.world_mut();
        let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
        keys.reset_all();
        for (code, _) in presses {
            keys.press(*code);
        }
        let mut mouse = world.resource_mut::<ButtonInput<MouseButton>>();
        mouse.reset_all();
        if click {
            mouse.press(MouseButton::Right);
        }
        for (code, key) in presses {
            let text = match key {
                Key::Character(letter) => Some(letter.clone()),
                _ => None,
            };
            world.write_message(KeyboardInput {
                key_code: *code,
                logical_key: key.clone(),
                state: ButtonState::Pressed,
                text,
                repeat: false,
                window: Entity::PLACEHOLDER,
            });
        }
        app.update();
        let world = app.world_mut();
        (
            world.resource_mut::<Messages<DropItem>>().drain().count(),
            world.resource_mut::<Messages<ThrowItem>>().drain().count(),
        )
    }

    fn map_shown(app: &mut App) -> bool {
        app.world().contains_resource::<FullMapOpen>()
    }

    fn list_open(app: &App) -> bool {
        *app.world().resource::<State<InventoryView>>().get() == InventoryView::Open
    }

    fn note_so_far(app: &App) -> Option<String> {
        let draft = app.world().resource::<MapDraft>();
        draft.draft().map(|draft| draft.note().to_string())
    }

    #[test]
    fn map_digits_choose_swatches_and_never_reach_game_input() {
        let mut app = ui_app();
        for (index, (digit, letter)) in [
            (KeyCode::Digit1, "1"),
            (KeyCode::Digit2, "2"),
            (KeyCode::Digit3, "3"),
            (KeyCode::Digit4, "4"),
            (KeyCode::Digit5, "5"),
        ]
        .into_iter()
        .enumerate()
        {
            play(&mut app, false, &key(digit, letter));
            assert_eq!(app.world().resource::<MapPen>().colour(), index as u8);
            let keys = app.world().resource::<ButtonInput<KeyCode>>();
            assert!(!keys.pressed(digit) && !keys.just_pressed(digit));
        }
        for digit in [
            KeyCode::Digit6,
            KeyCode::Digit7,
            KeyCode::Digit8,
            KeyCode::Digit9,
        ] {
            play(&mut app, false, &key(digit, "6"));
            assert_eq!(app.world().resource::<MapPen>().colour(), 4);
            let keys = app.world().resource::<ButtonInput<KeyCode>>();
            assert!(!keys.pressed(digit) && !keys.just_pressed(digit));
        }
        play(&mut app, false, &key(KeyCode::KeyM, "m"));
        assert!(!map_shown(&mut app));
        release_digit_two(&mut app);
        app.update();
        play(&mut app, false, &key(KeyCode::Digit2, "2"));
        assert_eq!(app.world().resource::<MapPen>().colour(), 4);
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(keys.pressed(KeyCode::Digit2) && keys.just_pressed(KeyCode::Digit2));
    }

    /// The focus moves said since the last call.
    fn swatch_moves(app: &mut App) -> Vec<MenuMove> {
        app.world_mut()
            .resource_mut::<Messages<MenuMoved>>()
            .drain()
            .map(|moved| moved.kind)
            .collect()
    }

    #[test]
    // One `Step` for a swatch the pen did not wear; the same swatch again, a
    // digit that is no swatch (6-9) and the pen's own colour at the start say
    // nothing.
    fn a_new_swatch_ticks_once_and_the_same_one_or_no_swatch_does_not() {
        let mut app = ui_app();
        swatch_moves(&mut app);
        play(&mut app, false, &key(KeyCode::Digit1, "1"));
        assert!(
            swatch_moves(&mut app).is_empty(),
            "orange is already chosen"
        );
        play(&mut app, false, &key(KeyCode::Digit3, "3"));
        assert_eq!(swatch_moves(&mut app), [MenuMove::Step]);
        assert_eq!(app.world().resource::<MapPen>().colour(), 2);
        play(&mut app, false, &key(KeyCode::Digit3, "3"));
        assert!(swatch_moves(&mut app).is_empty(), "the same swatch again");
        play(&mut app, false, &key(KeyCode::Digit9, "9"));
        assert!(swatch_moves(&mut app).is_empty(), "9 is no swatch");
        play(&mut app, false, &key(KeyCode::Digit1, "1"));
        assert_eq!(swatch_moves(&mut app), [MenuMove::Step]);
    }

    #[test]
    // A click on a swatch ends in the same `Pen::choose`: its colour moving
    // ticks too, and a colour that moves while the map is shut (nothing does
    // it, but a load might) is not heard.
    fn the_pen_colour_ticks_only_while_the_map_is_open() {
        let mut app = ui_app();
        swatch_moves(&mut app);
        assert!(app.world_mut().resource_mut::<MapPen>().choose(3));
        app.update();
        assert_eq!(swatch_moves(&mut app), [MenuMove::Step], "a click's choice");
        play(&mut app, false, &key(KeyCode::KeyM, "m"));
        assert!(!map_shown(&mut app), "M closed the map");
        // This app has no input plugin to clear the frame's presses, so M would
        // still read as just pressed and the next update would open the map again.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        swatch_moves(&mut app);
        assert!(app.world_mut().resource_mut::<MapPen>().choose(1));
        app.update();
        assert!(!map_shown(&mut app), "the map stays shut");
        assert!(swatch_moves(&mut app).is_empty(), "the map is shut");
    }

    fn release_digit_two(app: &mut App) {
        // The game's `PreUpdate` clears the one-frame states; this app has no input
        // plugin, so a latched `just_pressed(M)` would toggle the map again on the
        // update that follows.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::Digit2,
            logical_key: Key::Character("2".into()),
            state: ButtonState::Released,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }

    #[test]
    fn a_captured_digit_stays_hidden_across_map_closure_until_released() {
        let mut app = ui_app();
        // Unlike play(), use Bevy's actual KeyboardInput -> ButtonInput
        // system; the OS repeat is a fresh just_pressed after reset().
        app.init_resource::<ButtonInput<Key>>()
            .add_message::<KeyboardFocusLost>()
            .add_systems(
                PreUpdate,
                keyboard_input_system.in_set(bevy::input::InputSystems),
            );
        key_down(
            &mut app,
            KeyCode::Digit2,
            Key::Character("2".into()),
            Some("2"),
            false,
        );
        app.update();
        assert_eq!(app.world().resource::<MapPen>().colour(), 1);
        key_down(
            &mut app,
            KeyCode::KeyM,
            Key::Character("m".into()),
            Some("m"),
            false,
        );
        app.update();
        assert!(!map_shown(&mut app));
        key_down(
            &mut app,
            KeyCode::Digit2,
            Key::Character("2".into()),
            Some("2"),
            true,
        );
        app.update();
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(!keys.just_pressed(KeyCode::Digit2) && !keys.pressed(KeyCode::Digit2));
        release_digit_two(&mut app);
        app.update();
        key_down(
            &mut app,
            KeyCode::Digit2,
            Key::Character("2".into()),
            Some("2"),
            false,
        );
        app.update();
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(keys.just_pressed(KeyCode::Digit2) && keys.pressed(KeyCode::Digit2));
    }

    #[test]
    fn a_release_lost_with_the_window_does_not_swallow_the_next_press() {
        let mut app = ui_app();
        app.init_resource::<ButtonInput<Key>>()
            .add_message::<KeyboardFocusLost>()
            .add_systems(
                PreUpdate,
                keyboard_input_system.in_set(bevy::input::InputSystems),
            );
        let two = |app: &mut App, repeat| {
            key_down(
                app,
                KeyCode::Digit2,
                Key::Character("2".into()),
                Some("2"),
                repeat,
            );
            app.update();
        };
        two(&mut app, false);
        assert_eq!(app.world().resource::<MapPen>().colour(), 1);
        key_down(
            &mut app,
            KeyCode::KeyM,
            Key::Character("m".into()),
            Some("m"),
            false,
        );
        app.update();
        assert!(!map_shown(&mut app));
        // The release never arrives: the hold is still the map's while it repeats.
        two(&mut app, true);
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(!keys.just_pressed(KeyCode::Digit2) && !keys.pressed(KeyCode::Digit2));
        // A genuine new press belongs to the game again.
        two(&mut app, false);
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(keys.just_pressed(KeyCode::Digit2) && keys.pressed(KeyCode::Digit2));
        assert_eq!(app.world().resource::<MapPen>().colour(), 1);
    }

    #[test]
    fn digits_in_a_note_are_text_even_in_the_opening_frame() {
        let mut app = ui_app();
        play(&mut app, false, &key(KeyCode::Digit5, "5"));
        play(&mut app, true, &key(KeyCode::Digit2, "2"));
        play(&mut app, false, &key(KeyCode::Digit3, "3"));
        assert_eq!(note_so_far(&app).as_deref(), Some("23"));
        assert_eq!(app.world().resource::<MapPen>().colour(), 4);
        let keys = app.world().resource::<ButtonInput<KeyCode>>();
        assert!(!keys.pressed(KeyCode::Digit3) && !keys.just_pressed(KeyCode::Digit3));
    }

    #[test]
    fn a_note_is_typed_without_the_game_hearing_i_u_j_g_or_m() {
        let mut app = ui_app();
        assert_eq!(play(&mut app, true, &[]), (0, 0));
        assert_eq!(note_so_far(&app).as_deref(), Some(""), "the note is open");
        assert_eq!(play(&mut app, false, &game_keys()), (0, 0));
        // A state change the keys asked for would land one frame later.
        assert_eq!(play(&mut app, false, &[]), (0, 0));
        assert!(!list_open(&app), "I did not open the list");
        assert!(map_shown(&mut app), "M did not close the map");
        assert_eq!(note_so_far(&app).as_deref(), Some("iujgm"));
        play(&mut app, false, &[(KeyCode::Enter, Key::Enter)]);
        let pins = app.world().resource::<MapPins>();
        assert_eq!(pins.pins().len(), 1);
        assert_eq!(pins.pins()[0].note, "iujgm");
    }

    #[test]
    fn the_keys_of_the_frame_the_click_opens_the_note_are_the_notes_too() {
        let mut app = ui_app();
        // The click and the keys land in one frame, as after a hitch.
        assert_eq!(play(&mut app, true, &game_keys()), (0, 0));
        assert_eq!(play(&mut app, false, &[]), (0, 0));
        assert!(!list_open(&app), "I did not open the list");
        assert!(map_shown(&mut app), "M did not close the map");
        assert_eq!(note_so_far(&app).as_deref(), Some("iujgm"));
    }

    #[test]
    fn escape_and_backspace_belong_to_the_note_and_never_reach_the_game() {
        let mut app = ui_app();
        let letter = key(KeyCode::KeyA, "a");
        play(&mut app, true, &letter);
        play(&mut app, false, &[(KeyCode::Backspace, Key::Backspace)]);
        assert_eq!(note_so_far(&app).as_deref(), Some(""), "Backspace popped");
        // Esc drops the pin and is hidden from the pause.
        play(&mut app, false, &[(KeyCode::Escape, Key::Escape)]);
        assert_eq!(note_so_far(&app), None, "Esc dropped the pin");
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::Escape),
            "the game never sees that Esc"
        );
        assert!(app.world().resource::<MapPins>().pins().is_empty());
        play(&mut app, true, &[(KeyCode::Escape, Key::Escape)]);
        assert_eq!(note_so_far(&app), None);
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::Escape)
        );
        assert!(app.world().resource::<MapPins>().pins().is_empty());
    }

    #[test]
    fn the_same_keys_reach_the_game_when_no_note_is_open() {
        let mut app = ui_app();
        play(&mut app, false, &key(KeyCode::KeyI, "i"));
        play(&mut app, false, &[]);
        assert!(list_open(&app), "I opens the list");
        play(&mut app, false, &key(KeyCode::KeyI, "i"));
        play(&mut app, false, &[]);
        assert!(!list_open(&app), "I closes it");
        assert_eq!(play(&mut app, false, &key(KeyCode::KeyU, "u")), (1, 0));
        assert_eq!(play(&mut app, false, &key(KeyCode::KeyJ, "j")), (0, 1));
        play(&mut app, false, &key(KeyCode::KeyM, "m"));
        assert!(!map_shown(&mut app), "M closes the map");
        assert_eq!(note_so_far(&app), None);
    }

    /// Presses at `from` and moves to `to` (normalized frame positions, 0 the
    /// middle), leaving the button down: a stroke in flight.
    fn start_stroke(app: &mut App, from: Vec2, to: Vec2) {
        point_at(app, from);
        press_left(app);
        point_at(app, to);
        app.update();
    }

    /// A whole stroke: press, move, release, a frame at each.
    fn draw_stroke(app: &mut App, from: Vec2, to: Vec2) {
        start_stroke(app, from, to);
        release_left(app);
        app.update();
    }

    #[test]
    fn the_pause_the_death_splash_and_a_cut_scene_end_the_stroke_in_flight() {
        for phase in [InGamePhase::Paused, InGamePhase::Dead] {
            let mut app = ui_app();
            start_stroke(&mut app, Vec2::splat(0.0), Vec2::new(0.1, 0.0));
            assert!(app.world().resource::<MapPen>().drawing(), "drawing");
            app.world_mut()
                .resource_mut::<NextState<InGamePhase>>()
                .set(phase.clone());
            app.update();
            assert!(
                !app.world().resource::<MapPen>().drawing(),
                "{phase:?} ended the stroke"
            );
            assert_eq!(
                app.world().resource::<MapStrokes>().strokes().len(),
                1,
                "{phase:?} kept what was drawn"
            );
        }
        // A cut scene takes the screen the same way (`OnEnter`, before its
        // first `Update`). This leg does not prove the copy: `close_map` ends
        // the stroke through the crate's `end_pen_on_close` in the same
        // update. Only the Paused and Dead legs above need `end_pen_stroke`.
        let mut app = ui_app();
        start_stroke(&mut app, Vec2::splat(0.0), Vec2::new(0.1, 0.0));
        assert!(app.world().resource::<MapPen>().drawing(), "drawing");
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Playing);
        app.update();
        assert!(!app.world().resource::<MapPen>().drawing());
        assert_eq!(app.world().resource::<MapStrokes>().strokes().len(), 1);
    }

    #[test]
    fn backspace_takes_back_the_last_stroke_and_a_note_owns_it() {
        let mut app = ui_app();
        draw_stroke(&mut app, Vec2::splat(0.0), Vec2::new(0.1, 0.0));
        draw_stroke(&mut app, Vec2::new(-0.2, -0.2), Vec2::new(-0.1, -0.2));
        assert_eq!(app.world().resource::<MapStrokes>().strokes().len(), 2);
        let last = app.world().resource::<MapStrokes>().strokes()[1].clone();
        // A note's Backspace pops its letter and takes no stroke back, even in
        // the frame the key arrives with the key in `ButtonInput` as well. The
        // click lands on clear paper, away from both strokes.
        point_at(&mut app, Vec2::new(-0.3, 0.3));
        play(&mut app, true, &[]);
        assert!(app.world().resource::<MapDraft>().typing());
        play(&mut app, false, &key(KeyCode::KeyA, "a"));
        play(&mut app, false, &[(KeyCode::Backspace, Key::Backspace)]);
        assert_eq!(note_so_far(&app).as_deref(), Some(""), "Backspace popped");
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes().len(),
            2,
            "the note owns the key"
        );
        play(&mut app, false, &[(KeyCode::Escape, Key::Escape)]);
        assert!(!app.world().resource::<MapDraft>().typing());
        // With no note open, Backspace undoes the last stroke.
        play(&mut app, false, &[(KeyCode::Backspace, Key::Backspace)]);
        let strokes = app.world().resource::<MapStrokes>();
        assert_eq!(strokes.strokes().len(), 1);
        assert_eq!(strokes.strokes()[0].points.len(), 2);
        assert_ne!(strokes.strokes()[0], last, "the newest went, not the first");
        // The frame M closes the map with Backspace: nothing is taken back.
        play(
            &mut app,
            false,
            &[
                (KeyCode::KeyM, Key::Character("m".into())),
                (KeyCode::Backspace, Key::Backspace),
            ],
        );
        assert!(!map_shown(&mut app), "M closed the map");
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes().len(),
            1,
            "the closing frame takes nothing back"
        );
        // Closed, Backspace reaches no stroke either.
        play(&mut app, false, &[(KeyCode::Backspace, Key::Backspace)]);
        assert_eq!(app.world().resource::<MapStrokes>().strokes().len(), 1);
    }

    /// The pin as the game drew it before `gt_map` did: a sky-blue cross on a
    /// near-black diamond plate, 32 texels across.
    fn old_pin_bytes() -> Vec<u8> {
        const SIZE: usize = 32;
        const HALF: f32 = 14.0;
        const RADIUS: f32 = 1.4;
        const STEPS: usize = 200;

        fn blend(data: &mut [u8], size: usize, (x, y): (usize, usize), cover: f32, rgb: [u8; 3]) {
            let texel = &mut data[(y * size + x) * 4..][..4];
            if texel[3] == 0 {
                return;
            }
            for (channel, &over) in rgb.iter().enumerate() {
                let under = texel[channel] as f32;
                texel[channel] = (over as f32 * cover + under * (1.0 - cover)) as u8;
            }
            texel[3] = texel[3].max((cover * 255.0) as u8);
        }

        let mut data = vec![0u8; SIZE * SIZE * 4];
        let middle = SIZE as f32 / 2.0;
        for spot in 0..SIZE * SIZE {
            let (px, py) = ((spot % SIZE) as f32 + 0.5, (spot / SIZE) as f32 + 0.5);
            let cover = (HALF + 0.5 - ((px - middle).abs() + (py - middle).abs())).clamp(0.0, 1.0);
            if cover == 0.0 {
                continue;
            }
            let texel = &mut data[spot * 4..][..4];
            texel[..3].copy_from_slice(&KEYLINE);
            texel[3] = (cover * 255.0) as u8;
        }
        let span = RADIUS.ceil() as usize + 1;
        for (from, to) in [((10.0, 11.0), (22.0, 21.0)), ((22.0, 11.0), (10.0, 21.0))] {
            for step in 0..STEPS {
                let t = step as f32 / STEPS as f32 * 1.04 - 0.02;
                let wobble = (t * 11.0).sin() * 0.5;
                let at = (
                    from.0 + (to.0 - from.0) * t + wobble,
                    from.1 + (to.1 - from.1) * t - wobble,
                );
                for py in (at.1 as usize).saturating_sub(span)..SIZE.min(at.1 as usize + span + 1) {
                    for px in
                        (at.0 as usize).saturating_sub(span)..SIZE.min(at.0 as usize + span + 1)
                    {
                        let near =
                            Vec2::new(px as f32 + 0.5 - at.0, py as f32 + 0.5 - at.1).length();
                        let cover = (RADIUS + 0.5 - near).clamp(0.0, 1.0);
                        if cover > 0.0 {
                            blend(&mut data, SIZE, (px, py), cover, PIN_FILL);
                        }
                    }
                }
            }
        }
        data
    }

    #[test]
    fn the_crates_pin_is_the_old_pin() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<MapPins>()
            .place([0.0, 0.0], "p");
        app.update();
        let world = app.world_mut();
        let image = world
            .query_filtered::<&ImageNode, With<gt_map::MapPin>>()
            .single(world)
            .expect("the drawn pin")
            .image
            .clone();
        let data = world
            .resource::<Assets<Image>>()
            .get(&image)
            .and_then(|image| image.data.clone())
            .expect("the pin's pixels");
        assert_eq!(data, old_pin_bytes());
    }

    /// The swatch with this colour index.
    fn swatch(app: &mut App, colour: u8) -> Entity {
        let world = app.world_mut();
        let mut swatches = world.query::<(Entity, &MapSwatch)>();
        swatches
            .iter(world)
            .find_map(|(entity, swatch)| (swatch.0 == colour).then_some(entity))
            .expect("a swatch")
    }

    /// The hover map says the pointer rests on `entity`, or on nothing.
    fn rest_on(app: &mut App, entity: Option<Entity>) {
        use bevy::picking::backend::HitData;
        use bevy::picking::pointer::PointerId;
        let mut map = app
            .world_mut()
            .resource_mut::<bevy::picking::hover::HoverMap>();
        map.clear();
        if let Some(entity) = entity {
            let hit = HitData::new(Entity::PLACEHOLDER, 0.0, None, None);
            map.entry(PointerId::Mouse).or_default().insert(entity, hit);
        }
        app.update();
    }

    fn ring(app: &App, swatch: Entity) -> Outline {
        *app.world().get::<Outline>(swatch).expect("an outline")
    }

    // Fails without the change: a swatch carried no `Hoverable`.
    #[test]
    fn every_swatch_is_hoverable_by_its_colour() {
        let mut app = ui_app();
        let mut slots: Vec<u32> = {
            let world = app.world_mut();
            let mut swatches = world.query::<(&MapSwatch, &Hoverable)>();
            swatches
                .iter(world)
                .map(|(swatch, item)| {
                    assert_eq!(item.slot, u32::from(swatch.0));
                    item.slot
                })
                .collect()
        };
        slots.sort_unstable();
        assert_eq!(slots, [0, 1, 2, 3, 4]);
    }

    // Fails without the change: nothing rang a swatch the pointer rested on.
    #[test]
    fn the_pointer_over_a_swatch_rings_it_unless_it_is_the_pens_colour() {
        let mut app = ui_app();
        let (chosen, other) = (swatch(&mut app, 0), swatch(&mut app, 3));
        let own = ring(&app, chosen);
        let lit = Outline::new(px(2), Val::ZERO, crate::ui::map::ink(NOTE_FILL));
        let plain = Outline::new(Val::ZERO, Val::ZERO, Color::NONE);
        assert_eq!(ring(&app, other), plain);
        rest_on(&mut app, Some(other));
        assert_eq!(ring(&app, other), lit);
        // The pen's own swatch keeps the crate's ring, hovered or not.
        rest_on(&mut app, Some(chosen));
        assert_eq!(ring(&app, chosen), own);
        assert_eq!(ring(&app, other), plain, "one lit swatch at a time");
        rest_on(&mut app, None);
        assert_eq!(ring(&app, other), plain);
        assert_eq!(ring(&app, chosen), own);
    }

    // Fails without the change: the pen's own swatch, lit already, ticked.
    #[test]
    fn the_pens_own_swatch_neither_rings_nor_ticks_and_follows_the_pen() {
        let mut app = ui_app();
        swatch_moves(&mut app);
        let (chosen, other) = (swatch(&mut app, 0), swatch(&mut app, 3));
        crate::ui::pointer_test::hover(app.world_mut(), chosen);
        rest_on(&mut app, Some(chosen));
        assert!(swatch_moves(&mut app).is_empty(), "already lit");
        // Choosing another colour hands it over: the old one is live again.
        app.world_mut().resource_mut::<MapPen>().choose(3);
        rest_on(&mut app, None);
        // (The new colour's own `Step`, from the pen's tick, is not the hover.)
        swatch_moves(&mut app);
        crate::ui::pointer_test::hover(app.world_mut(), chosen);
        rest_on(&mut app, Some(chosen));
        assert_eq!(swatch_moves(&mut app), [MenuMove::Hover]);
        crate::ui::pointer_test::hover(app.world_mut(), other);
        rest_on(&mut app, Some(other));
        assert!(swatch_moves(&mut app).is_empty(), "the pen's own now");
    }

    // Fails without the change: a swatch the pointer moved onto said nothing.
    #[test]
    fn the_pointer_moving_onto_a_swatch_ticks_hover_once_per_swatch() {
        let mut app = ui_app();
        swatch_moves(&mut app);
        let (one, two) = (swatch(&mut app, 1), swatch(&mut app, 2));
        // Picking moves the pointer in `PreUpdate`, before the frame's tracking.
        crate::ui::pointer_test::hover(app.world_mut(), one);
        crate::ui::pointer_test::hover(app.world_mut(), one);
        rest_on(&mut app, Some(one));
        assert_eq!(swatch_moves(&mut app), [MenuMove::Hover]);
        crate::ui::pointer_test::hover(app.world_mut(), two);
        rest_on(&mut app, Some(two));
        assert_eq!(swatch_moves(&mut app), [MenuMove::Hover]);
        // Resting on it, and the map drawn under a resting pointer, say nothing.
        rest_on(&mut app, Some(two));
        assert!(swatch_moves(&mut app).is_empty());
    }
}
