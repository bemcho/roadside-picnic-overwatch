//! The player's own pins on the M map: right click drops a pin and opens a
//! one-line note (Enter keeps it, Esc drops the pin), right click on a pin
//! rubs it out, and a left drag on one moves it. While the pointer is over the
//! map it belongs to the map: the wheel zooms it (not the camera), clicks and
//! drags never reach the stalker's orders or the camera. While a note is
//! typed the keyboard and the pointer are the note's: every key (WASD, Q, N,
//! M, I, U, J, G) is a letter and Esc a cancel, none a game key, even in the
//! frame the click opens the note, and a left drag already in flight stops when
//! a note opens over it (dropped, not paused: keeping the note with the button
//! still down hands back no drag), so it slides neither the sheet nor a pin
//! until the note is kept or dropped. The drop belongs to the opening click
//! itself, so a note kept or dropped in that same frame (`capture_note_keys`
//! reads Enter or Esc after this system) leaves no drag behind either.

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{
    AccumulatedMouseMotion, AccumulatedMouseScroll, MouseButtonInput, MouseScrollUnit,
};
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

use super::map::{MapFrame, MapHint, MapOverlay, MapSheet, on_map, spawn_bright_label};
use super::map_view::MapView;
use super::text;
use crate::world::{MAP_SIZE, METERS_PER_PIXEL, MapMarks, NOTE_CHARS, SHEET_SIZE, sheet_world};

/// A pin's size on screen, in pixels, and how close the pointer must be to
/// count as on it.
const PIN: f32 = 22.0;
const PIN_REACH: f32 = 11.0;
/// The note's type, in pixels, and its fill: bright, with a thick near-black
/// keyline (`map::KEYLINE`), so it reads over the pale paper and over the
/// black fog alike.
const NOTE_SIZE: f32 = 17.0;

/// A pin being placed: where, and the note typed so far. While it is open
/// [`capture_note_keys`] takes the keyboard and clears `ButtonInput`; the
/// `KeyboardInput` messages stay in their stream, so a system that reads them
/// itself (the head lamp's O) asks [`MapDraft::typing`] by name as well, not
/// only the cleared keys.
#[derive(Resource, Default, Debug, PartialEq)]
pub(crate) struct MapDraft(Option<Draft>);

impl MapDraft {
    /// Whether a note is open and takes the keyboard.
    pub(crate) fn typing(&self) -> bool {
        self.0.is_some()
    }
}

#[derive(Debug, PartialEq)]
struct Draft {
    at: Vec2,
    note: String,
}

/// What a left drag moves.
#[derive(Clone, Copy)]
pub(super) enum Drag {
    Sheet,
    Pin(usize),
}

/// A pin or the note being drawn, rubbed out together when they change.
#[derive(Component, Clone)]
pub(super) struct PinStroke;

/// The world position (x, z) of a point of the sheet, a share of it.
fn world_at(map_share: Vec2) -> Vec2 {
    sheet_world(map_share * SHEET_SIZE)
}

/// Whether a point of the map (a share of the sheet) lies on the sheet: zoomed
/// out, the frame's black bars beside it are not map.
fn on_sheet(share: Vec2) -> bool {
    share.cmpge(Vec2::ZERO).all() && share.cmple(Vec2::ONE).all()
}

/// How many metres a pin's reach covers at this zoom, for a frame `width`
/// pixels wide (at zoom 1 the frame spans the painted map's width).
fn reach_metres(view: &MapView, width: f32) -> f32 {
    PIN_REACH / (width * view.zoom) * MAP_SIZE.x * METERS_PER_PIXEL
}

/// Types into a note: printable characters only, up to the longest note.
fn type_into(note: &mut String, text: &str) {
    for c in text.chars().filter(|c| !c.is_control()) {
        if note.chars().count() < NOTE_CHARS {
            note.push(c);
        }
    }
}

/// Feeds the key presses to the note being typed. Returns true while it stays
/// open.
fn edit_note(draft: &mut Draft, presses: &[KeyboardInput], marks: &mut MapMarks) -> bool {
    for press in presses.iter().filter(|p| p.state == ButtonState::Pressed) {
        match &press.logical_key {
            Key::Enter => {
                marks.place(draft.at, &draft.note);
                return false;
            }
            Key::Escape => return false,
            Key::Backspace => {
                draft.note.pop();
            }
            _ => {
                if let Some(typed) = &press.text {
                    type_into(&mut draft.note, typed);
                }
            }
        }
    }
    true
}

type Pointer<'w, 's> =
    Query<'w, 's, (&'static RelativeCursorPosition, &'static ComputedNode), With<MapFrame>>;

/// Runs before the game reads its input: while the pointer is over the open
/// map, takes the wheel and the clicks (`capture_note_keys` takes the keys).
/// It runs BEFORE `capture_note_keys`: a key action added here would act while
/// a note is open, so gate it on `draft.0.is_none()`; a drag is gated the same
/// way.
pub(super) fn map_input(
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    (mut scroll, motion): (ResMut<AccumulatedMouseScroll>, Res<AccumulatedMouseMotion>),
    mut buttons: MessageReader<MouseButtonInput>,
    maps: Query<&Visibility, With<MapOverlay>>,
    frames: Pointer,
    (mut view, mut marks, mut draft): (ResMut<MapView>, ResMut<MapMarks>, ResMut<MapDraft>),
    mut drag: Local<Option<Drag>>,
) {
    // The press is hidden from the game below (`reset`), which also clears
    // `pressed`, so the release is read from the button events instead.
    let let_go = buttons
        .read()
        .any(|b| b.button == MouseButton::Left && b.state == ButtonState::Released);
    let open = maps
        .single()
        .is_ok_and(|shown| *shown != Visibility::Hidden);
    if !open {
        *drag = None;
        if draft.0.is_some() {
            draft.0 = None;
        }
        return;
    }
    let Ok((cursor, node)) = frames.single() else {
        return;
    };
    let size = node.size() * node.inverse_scale_factor;
    let over = cursor.cursor_over;
    let at = cursor.normalized.map(|n| n + 0.5);
    // A note being typed has the pointer as it has the keys: neither the sheet
    // nor a pin follows a drag, and a press starts none, until the note is kept
    // or dropped. A drag already in flight is dropped with it, not paused: a
    // note kept while the button is still down hands back no half-finished
    // drag to slide the sheet or shove the pin wherever the pointer went. The
    // click is still the map's (`reset` below).
    let typing = draft.0.is_some();
    if typing {
        *drag = None;
    }
    if let (Some(grab), Some(at), false) = (*drag, at, let_go) {
        // A held but still pointer moves nothing: writing the same value would
        // mark the view or the pin changed and redraw the whole map for an
        // unchanged picture.
        match grab {
            Drag::Sheet if size.min_element() > 0.0 => {
                let slid = view.dragged(motion.delta / size);
                if slid != *view {
                    *view = slid;
                }
            }
            Drag::Pin(index) => {
                let share = view.to_map(at).clamp(Vec2::ZERO, Vec2::ONE);
                let spot = world_at(share);
                if marks.marks().get(index).map(|mark| mark.at) != Some(spot) {
                    marks.move_to(index, spot);
                }
            }
            Drag::Sheet => {}
        }
    }
    if let_go {
        *drag = None;
    }
    let (true, Some(at)) = (over, at) else {
        return;
    };
    let notches = match scroll.unit {
        MouseScrollUnit::Line => scroll.delta.y,
        MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
    };
    if notches != 0.0 {
        *view = view.zoomed(notches, at);
        scroll.delta = Vec2::ZERO;
    }
    let share = view.to_map(at);
    let spot = world_at(share);
    let pin = if on_sheet(share) {
        marks.nearest(spot, reach_metres(&view, size.x))
    } else {
        None
    };
    if mouse.just_pressed(MouseButton::Left) {
        if !typing {
            *drag = match (pin, let_go) {
                (_, true) => None,
                (Some(index), _) => Some(Drag::Pin(index)),
                (None, _) => Some(Drag::Sheet),
            };
        }
        mouse.reset(MouseButton::Left);
    }
    if mouse.just_pressed(MouseButton::Right) {
        match pin {
            // The pin goes, and the drag on it with it: a stale index would
            // shove whichever pin is later placed at it.
            Some(index) => {
                marks.remove(index);
                *drag = None;
            }
            None if draft.0.is_none() && !marks.is_full() && on_sheet(share) => {
                // The note takes the pointer from this click on, so a drag in
                // flight ends here, not when a later frame notices the note:
                // `capture_note_keys` runs next and Enter or Esc can close the
                // note again in this same frame, after which no frame ever sees
                // `typing` and the drag would slide the sheet or shove the pin
                // as if the note had never opened.
                *drag = None;
                draft.0 = Some(Draft {
                    at: spot,
                    note: String::new(),
                });
            }
            None => {}
        }
        mouse.reset(MouseButton::Right);
    }
}

/// Spawns the player's pin at `spot`, a share of the sheet's width and height:
/// the palette's cross on its diamond plate.
fn spawn_pin(commands: &mut Commands, sheet: Entity, image: Handle<Image>, spot: Vec2) {
    commands.spawn((
        PinStroke,
        ImageNode::new(image),
        Node {
            position_type: PositionType::Absolute,
            left: Val::Percent(spot.x),
            top: Val::Percent(spot.y),
            width: Val::Px(PIN),
            height: Val::Px(PIN),
            ..default()
        },
        UiTransform {
            translation: Val2::px(-PIN / 2.0, -PIN / 2.0),
            ..UiTransform::IDENTITY
        },
        ChildOf(sheet),
    ));
}

/// Spawns one note beside its pin: the bright fill over a thick dark keyline,
/// a little larger than the pencilled names so the player's own hand reads at
/// a glance.
fn spawn_note(commands: &mut Commands, sheet: Entity, spot: Vec2, note: &str) {
    spawn_bright_label(
        commands,
        sheet,
        spot,
        Vec2::new(PIN * 0.6, -NOTE_SIZE * 0.6),
        note,
        NOTE_SIZE,
        PinStroke,
    );
}

/// Runs right after `map_input`, before the game reads its keys: while a note
/// is open (the click that opened it counts, so its own frame's keys are
/// already the note's) every key press goes to the note and is hidden from the
/// game, so I, U, J, G, M and Esc are letters and a cancel, not game keys.
pub(super) fn capture_note_keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut typed: MessageReader<KeyboardInput>,
    (mut draft, mut marks): (ResMut<MapDraft>, ResMut<MapMarks>),
) {
    // Always drained, so keys pressed before a note opens are not typed into it.
    let presses: Vec<KeyboardInput> = typed.read().cloned().collect();
    // Checked through `is_none` so `MapDraft` is touched only while a note is open.
    if draft.0.is_none() {
        return;
    }
    // Only a key press touches the draft. Merely taking it mutably marks the
    // resource changed, and `draw_pins` rebuilds every pin and note when it
    // changes, so an idle open map (up to 64 pins) would despawn and respawn
    // its labels every frame.
    if !presses.is_empty() {
        let kept = draft
            .0
            .as_mut()
            .is_some_and(|note| edit_note(note, &presses, &mut marks));
        if !kept {
            draft.0 = None;
        }
    }
    keys.reset_all();
}

/// Draws the pins and the note being typed whenever they change or the map
/// opens, and sets the hint under the map to match.
pub(super) fn draw_pins(
    mut commands: Commands,
    maps: Query<Ref<Visibility>, With<MapOverlay>>,
    sheet: Query<(Entity, &MapSheet)>,
    drawn: Query<Entity, With<PinStroke>>,
    (marks, draft): (Res<MapMarks>, Res<MapDraft>),
    mut hint: Query<&mut Text, With<MapHint>>,
) {
    let (Ok(shown), Ok((sheet, MapSheet(image)))) = (maps.single(), sheet.single()) else {
        return;
    };
    if *shown == Visibility::Hidden
        || !(shown.is_changed() || marks.is_changed() || draft.is_changed())
    {
        return;
    }
    for stroke in &drawn {
        commands.entity(stroke).despawn();
    }
    for mark in marks.marks() {
        let spot = on_map(mark.at) * 100.0;
        spawn_pin(&mut commands, sheet, image.clone(), spot);
        spawn_note(&mut commands, sheet, spot, &mark.note);
    }
    if let Some(Draft { at, note }) = &draft.0 {
        let spot = on_map(*at) * 100.0;
        spawn_pin(&mut commands, sheet, image.clone(), spot);
        spawn_note(
            &mut commands,
            sheet,
            spot,
            &format!("{note}{}", text::MAP_NOTE_CARET),
        );
    }
    let words = if draft.0.is_some() {
        text::MAP_HINT_NOTE
    } else if marks.is_full() {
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
    use bevy::time::TimeUpdateStrategy;

    use crate::player::Player;
    use crate::player::lamps::{
        HeadLampMode, HeadLampPress, capture_head_lamp_press, head_lamp, toggle_head_lamp,
    };
    use crate::states::InGamePhase;
    use crate::states::InventoryView;
    use crate::ui::map::{FOG_SMOKE, KEYLINE, NOTE_FILL, PIN_FILL, ink};
    use crate::ui::map_view::{arrow_slide, scroll_map};
    use crate::ui::tests::hud_app;
    use crate::world::{MARK_CAP, WorldClock, map};
    use crate::zone::collect::{Collectible, Hoard};
    use crate::zone::dropped::DropItem;
    use crate::zone::inventory::Inventory;
    use crate::zone::thrown::ThrowItem;

    /// The map's resources, the overlay and the frame it covers, without its
    /// systems: a rig puts them in the schedule the game uses.
    fn map_world() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<MouseButton>>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<AccumulatedMouseScroll>()
            .init_resource::<AccumulatedMouseMotion>()
            .add_message::<KeyboardInput>()
            .add_message::<MouseButtonInput>()
            .init_resource::<MapView>()
            .init_resource::<MapMarks>()
            .init_resource::<MapDraft>();
        let world = app.world_mut();
        world.spawn((MapOverlay, Visibility::Inherited));
        world.spawn((
            MapFrame,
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
        app
    }

    fn app() -> App {
        let mut app = map_world();
        app.add_systems(Update, (map_input, capture_note_keys).chain());
        app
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
    /// after `map_input`, so Enter closes in the frame the click opened).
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
        let mut app = map_world();
        app.init_resource::<ButtonInput<Key>>()
            .init_resource::<HeadLampPress>()
            .add_message::<KeyboardFocusLost>()
            .insert_resource(State::new(InGamePhase::Running))
            .insert_resource(WorldClock::at(0.0)) // midnight: the lamp is on
            .add_systems(
                PreUpdate,
                (
                    keyboard_input_system,
                    map_input,
                    capture_note_keys,
                    capture_head_lamp_press,
                )
                    .chain(),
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
                .0
                .as_ref()
                .expect("the note")
                .note,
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
            app.world().resource::<MapMarks>().marks()[0]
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
        assert!(draft.0.is_some(), "the text box is open");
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
        let marks = app.world().resource::<MapMarks>();
        assert_eq!(marks.marks().len(), 1);
        assert_eq!(marks.marks()[0].note, "camp");
        // The frame's middle at the default view is the painted map's middle.
        let middle = map(MAP_SIZE.x / 2.0, MAP_SIZE.y / 2.0);
        assert!(marks.marks()[0].at.distance(middle) < 1e-3);
        assert_eq!(app.world().resource::<MapDraft>().0, None);
    }

    #[test]
    fn escape_drops_the_pin_and_a_second_click_rubs_one_out() {
        let mut app = app();
        right_click(&mut app);
        type_key(&mut app, Key::Character("x".into()), Some("x"));
        type_key(&mut app, Key::Escape, None);
        app.update();
        assert!(app.world().resource::<MapMarks>().marks().is_empty());
        assert_eq!(app.world().resource::<MapDraft>().0, None);
        write_pin(&mut app, "gone");
        assert_eq!(app.world().resource::<MapMarks>().marks().len(), 1);
        right_click(&mut app);
        assert!(
            app.world().resource::<MapMarks>().marks().is_empty(),
            "clicking the pin again removes it"
        );
        assert_eq!(app.world().resource::<MapDraft>().0, None);
    }

    #[test]
    fn a_note_stops_at_its_length_and_the_map_stops_at_its_cap() {
        let mut note = String::new();
        type_into(&mut note, &"w".repeat(100));
        type_into(&mut note, "\n\t");
        assert_eq!(note.chars().count(), NOTE_CHARS);
        let mut app = app();
        let mut marks = MapMarks::default();
        for i in 0..MARK_CAP {
            marks.place(Vec2::new(5000.0 + i as f32 * 100.0, 0.0), "p");
        }
        app.insert_resource(marks);
        right_click(&mut app);
        assert_eq!(
            app.world().resource::<MapDraft>().0,
            None,
            "no box when full"
        );
    }

    /// What the map has drawn: a pin and the nine parts of its note, per
    /// label, in a stable order.
    fn drawn(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        let mut strokes = world
            .query_filtered::<Entity, With<PinStroke>>()
            .iter(world)
            .collect::<Vec<_>>();
        strokes.sort_unstable();
        strokes
    }

    /// Five frames with no input, each of which must hand back the very same
    /// entities.
    fn idle_frames(app: &mut App, expected: &[Entity], what: &str) {
        for frame in 0..5 {
            app.update();
            assert_eq!(drawn(app), expected, "idle frame {frame}: {what}");
        }
    }

    #[test]
    fn an_idle_frame_draws_the_same_pins_and_notes_again() {
        // `draw_pins` redraws when the marks or the open note box change, so a
        // frame with no input may not report either as changed: otherwise an
        // idle open map (up to 64 pins, 640 entities) despawns and respawns
        // every pin and note every frame.
        //
        // This is the game's own UI, so the chain is the integrated one:
        // `map_input` then `capture_note_keys` in `PreUpdate`, `draw_pins` in
        // `Update`. `capture_note_keys` took the draft mutably every frame a
        // note is open; that alone marks `MapDraft` changed, so the open-note
        // and typed-letter assertions below are the regression.
        let mut app = ui_app();
        let mut marks = MapMarks::default();
        // Off the frame's middle, where the right click below drops its box.
        marks.place(world_at(Vec2::new(0.2, 0.2)), "camp");
        marks.place(world_at(Vec2::new(0.3, 0.7)), "the jelly");
        app.insert_resource(marks);
        app.update();
        let first = drawn(&mut app);
        assert_eq!(first.len(), 2 * (1 + 9), "two pins, each with its note");
        idle_frames(&mut app, &first, "an idle open map");
        // An open note box is drawn too, and idle frames leave it alone as well.
        assert_eq!(play(&mut app, true, &[]), (0, 0));
        let open = drawn(&mut app);
        assert_eq!(open.len(), 3 * (1 + 9), "the box's pin and note too");
        idle_frames(&mut app, &open, "an idle open note");
        // A typed letter is input, so one redraw is right; the frames after it
        // are idle again and must not rebuild the note a second time.
        play(&mut app, false, &key(KeyCode::KeyA, "a"));
        assert_eq!(note_so_far(&app).as_deref(), Some("a"));
        let typed = drawn(&mut app);
        assert_eq!(typed.len(), 3 * (1 + 9));
        idle_frames(&mut app, &typed, "after a typed letter");
    }

    /// Counts the frames on which anything the open map draws from changed.
    #[derive(Resource, Default)]
    struct Touched(usize);

    fn touch_map_resources(
        mut touched: ResMut<Touched>,
        (view, marks, draft): (Res<MapView>, Res<MapMarks>, Res<MapDraft>),
    ) {
        if view.is_changed() || marks.is_changed() || draft.is_changed() {
            touched.0 += 1;
        }
    }

    #[test]
    fn a_held_still_drag_marks_nothing_changed() {
        // Holding the button without moving the pointer must not report the
        // view or the pin changed: there is nothing new to draw.
        let mut app = app();
        app.init_resource::<Touched>();
        app.add_systems(Update, touch_map_resources.after(capture_note_keys));
        app.update();
        zoom_in(&mut app);
        // The press lands on the map with no pin under it: a sheet drag.
        press_left(&mut app);
        app.world_mut().resource_mut::<Touched>().0 = 0;
        for frame in 0..3 {
            slide(&mut app, Vec2::ZERO);
            assert_eq!(
                app.world().resource::<Touched>().0,
                0,
                "the map was reported changed on held-still frame {frame}"
            );
        }
        release_left(&mut app);
        app.update();
        // The same for a pin held under the pointer: it stays where it is.
        let view = *app.world().resource::<MapView>();
        let mut marks = MapMarks::default();
        marks.place(world_at(view.to_map(Vec2::splat(0.5))), "p");
        app.insert_resource(marks);
        press_left(&mut app);
        app.world_mut().resource_mut::<Touched>().0 = 0;
        for frame in 0..3 {
            slide(&mut app, Vec2::ZERO);
            assert_eq!(
                app.world().resource::<Touched>().0,
                0,
                "a held pin was reported changed on frame {frame}"
            );
        }
        let at = app.world().resource::<MapMarks>().marks()[0].at;
        assert_eq!(at, world_at(view.to_map(Vec2::splat(0.5))));
    }

    #[test]
    fn the_wheel_zooms_the_map_only_while_the_pointer_is_over_it() {
        let mut app = app();
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::new(0.0, 2.0);
        app.update();
        assert!(app.world().resource::<MapView>().zoom > 1.0);
        assert_eq!(
            app.world().resource::<AccumulatedMouseScroll>().delta,
            Vec2::ZERO,
            "the camera does not zoom as well"
        );
        let mut cursors = app.world_mut().query::<&mut RelativeCursorPosition>();
        for mut cursor in cursors.iter_mut(app.world_mut()) {
            cursor.cursor_over = false;
        }
        let zoom = app.world().resource::<MapView>().zoom;
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::new(0.0, 2.0);
        app.update();
        assert_eq!(app.world().resource::<MapView>().zoom, zoom);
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

    #[test]
    fn a_left_drag_slides_the_zoomed_map_until_the_button_is_let_go() {
        let mut app = app();
        zoom_in(&mut app);
        let start = *app.world().resource::<MapView>();
        press_left(&mut app);
        assert!(
            !app.world()
                .resource::<ButtonInput<MouseButton>>()
                .just_pressed(MouseButton::Left),
            "the press never reaches the stalker's orders"
        );
        // Frames of holding the button: no new press event arrives.
        slide(&mut app, Vec2::new(-100.0, 0.0));
        slide(&mut app, Vec2::new(-100.0, 60.0));
        let held = *app.world().resource::<MapView>();
        let expected = start.dragged(Vec2::new(-0.2, 0.1));
        assert!((held.center - expected.center).length() < 1e-5, "{held:?}");
        assert!(
            held.center.x > start.center.x,
            "the map follows the pointer"
        );
        release_left(&mut app);
        slide(&mut app, Vec2::new(-100.0, 0.0));
        assert_eq!(*app.world().resource::<MapView>(), held, "let go");
        slide(&mut app, Vec2::new(-100.0, 0.0));
        assert_eq!(*app.world().resource::<MapView>(), held, "stays let go");
    }

    /// The map's own arrow slide in the schedules the game puts it in: the
    /// pointer and the note's keys in `PreUpdate`, the slide in `Update` after
    /// the M toggle. A fixed clock, a tenth of a second a frame, so one held
    /// frame of a slide is measurable.
    fn arrow_app() -> App {
        let mut app = map_world();
        app.add_systems(PreUpdate, (map_input, capture_note_keys).chain())
            .add_systems(Update, scroll_map)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )));
        app.update();
        app
    }

    fn show_map(app: &mut App, shown: bool) {
        let visibility = if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        let mut maps = app
            .world_mut()
            .query_filtered::<&mut Visibility, With<MapOverlay>>();
        for mut map in maps.iter_mut(app.world_mut()) {
            *map = visibility;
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
        app.insert_resource(MapView {
            zoom: 2.0,
            center: Vec2::splat(0.5),
        });
        let start = *app.world().resource::<MapView>();
        hold_arrow(&mut app, KeyCode::ArrowRight);
        let slid = *app.world().resource::<MapView>();
        let step = arrow_slide(&start, Vec2::X, false, 0.1);
        assert!(
            (slid.center.x - start.center.x - step.x).abs() < 1e-5,
            "east by a frame's tenth: {slid:?} from {start:?}"
        );
        assert_eq!(slid.center.y, start.center.y, "the other axis stays");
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
        assert_eq!(*app.world().resource::<MapView>(), slid);
        // A note being typed owns the keyboard, the arrows with it.
        right_click(&mut app);
        assert!(
            app.world().resource::<MapDraft>().typing(),
            "the note is open"
        );
        hold_arrow(&mut app, KeyCode::ArrowRight);
        assert_eq!(
            *app.world().resource::<MapView>(),
            slid,
            "no slide into a note"
        );
        // The note closes: the arrows slide again.
        type_key(&mut app, Key::Escape, None);
        app.update();
        assert!(!app.world().resource::<MapDraft>().typing());
        hold_arrow(&mut app, KeyCode::ArrowRight);
        assert!(
            app.world().resource::<MapView>().center.x > slid.center.x,
            "and slide again after it"
        );
    }

    #[test]
    fn a_closed_map_slides_nowhere() {
        let mut app = arrow_app();
        app.insert_resource(MapView {
            zoom: 2.0,
            center: Vec2::splat(0.5),
        });
        let view = *app.world().resource::<MapView>();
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
                *app.world().resource::<MapView>(),
                view,
                "{key:?} moved a hidden map"
            );
        }
    }

    #[test]
    fn a_note_being_typed_holds_the_sheet_and_the_pins_still() {
        let mut app = app();
        zoom_in(&mut app);
        let view = *app.world().resource::<MapView>();
        right_click(&mut app);
        assert!(
            app.world().resource::<MapDraft>().typing(),
            "the note is open"
        );
        // A drag over empty paper slides nothing while the note is typed. The
        // pointer really moves, and the sheet would follow it if the press were
        // taken for a drag.
        press_left(&mut app);
        point_at(&mut app, Vec2::new(0.2, 0.1));
        slide(&mut app, Vec2::new(-120.0, 80.0));
        assert_eq!(
            *app.world().resource::<MapView>(),
            view,
            "no drag into a note"
        );
        release_left(&mut app);
        app.update();
        // Nor does a drag that starts on a pin move it (or slide the sheet):
        // the pointer leaves the pin's spot and the pin stays where it was.
        let mut marks = MapMarks::default();
        let pinned = world_at(view.to_map(Vec2::splat(0.5)));
        marks.place(pinned, "p");
        app.insert_resource(marks);
        point_at(&mut app, Vec2::ZERO);
        press_left(&mut app);
        point_at(&mut app, Vec2::new(0.3, 0.2));
        slide(&mut app, Vec2::new(60.0, 40.0));
        assert_eq!(
            *app.world().resource::<MapView>(),
            view,
            "no slide from a pin either"
        );
        let marks = app.world().resource::<MapMarks>();
        assert_eq!(marks.marks()[0].at, pinned, "the pin stays put");
        release_left(&mut app);
        app.update();
        // The note is dropped: the pointer is the map's again.
        type_key(&mut app, Key::Escape, None);
        app.update();
        assert!(!app.world().resource::<MapDraft>().typing());
        // A sheet drag already moving stops the moment a note opens over it,
        // rather than waiting under the note to be handed back.
        point_at(&mut app, Vec2::new(0.1, 0.1));
        press_left(&mut app);
        slide(&mut app, Vec2::new(-40.0, 0.0));
        let dragging = *app.world().resource::<MapView>();
        assert_ne!(dragging, view, "the drag moves the sheet");
        right_click(&mut app);
        assert!(
            app.world().resource::<MapDraft>().typing(),
            "the right click opened a note over the drag"
        );
        let rested = *app.world().resource::<MapView>();
        slide(&mut app, Vec2::new(-200.0, 120.0));
        assert_eq!(
            *app.world().resource::<MapView>(),
            rested,
            "no slide once the note opens over the drag"
        );
        // Keeping it with the button still down hands the drag back to
        // nothing: it stopped when the note opened, it was not paused.
        type_key(&mut app, Key::Escape, None);
        app.update();
        assert!(!app.world().resource::<MapDraft>().typing());
        let closed = *app.world().resource::<MapView>();
        slide(&mut app, Vec2::new(-200.0, 120.0));
        assert_eq!(
            *app.world().resource::<MapView>(),
            closed,
            "the drag did not come back when the note closed"
        );
        release_left(&mut app);
        app.update();
        // The same for a pin drag. A real right click over the dragged pin
        // rubs it out instead (the pin follows the pointer), so the note is put
        // on the draft directly: what is tested is the drag, not the click.
        let live = *app.world().resource::<MapView>();
        let mut marks = MapMarks::default();
        let pinned = world_at(live.to_map(Vec2::splat(0.5)));
        marks.place(pinned, "p");
        app.insert_resource(marks);
        point_at(&mut app, Vec2::ZERO);
        press_left(&mut app);
        point_at(&mut app, Vec2::new(-0.1, -0.1));
        slide(&mut app, Vec2::new(10.0, 10.0));
        let dragged = app.world().resource::<MapMarks>().marks()[0].at;
        assert!(
            dragged.distance(pinned) > 10.0,
            "the pin drag moves the pin, from {pinned:?} to {dragged:?}"
        );
        app.world_mut().resource_mut::<MapDraft>().0 = Some(Draft {
            at: dragged,
            note: String::new(),
        });
        let before = app.world().resource::<MapMarks>().marks()[0].at;
        point_at(&mut app, Vec2::new(-0.3, -0.2));
        slide(&mut app, Vec2::new(-10.0, -10.0));
        assert_eq!(
            app.world().resource::<MapMarks>().marks()[0].at,
            before,
            "no pin move while the note is typed"
        );
        type_key(&mut app, Key::Escape, None);
        app.update();
        assert!(!app.world().resource::<MapDraft>().typing());
        let after_note = app.world().resource::<MapMarks>().marks()[0].at;
        point_at(&mut app, Vec2::new(-0.4, -0.3));
        slide(&mut app, Vec2::new(-10.0, -10.0));
        assert_eq!(
            app.world().resource::<MapMarks>().marks()[0].at,
            after_note,
            "the pin drag did not come back when the note closed"
        );
        release_left(&mut app);
        app.update();
    }

    #[test]
    fn a_note_kept_in_the_frame_it_opens_ends_the_drag_in_flight() {
        // A sheet drag is live and a right click opens a note with Enter in the
        // same frame: the note is kept before any later frame can see it open.
        // Ending the drag only on a frame that finds `typing()` would let it
        // outlive the note and slide the sheet from the very next frame, as if
        // the note had never taken the pointer.
        let mut app = app();
        zoom_in(&mut app);
        let start = *app.world().resource::<MapView>();
        point_at(&mut app, Vec2::new(0.2, 0.2));
        press_left(&mut app);
        slide(&mut app, Vec2::new(-100.0, 0.0));
        let dragging = *app.world().resource::<MapView>();
        assert_ne!(dragging, start, "the drag slides the sheet");
        // The chord frame itself has a still pointer, so it moves nothing on
        // its own; the frames after it are where a surviving drag would show.
        right_click_and_enter(&mut app);
        assert!(!app.world().resource::<MapDraft>().typing());
        assert_eq!(
            app.world().resource::<MapMarks>().marks().len(),
            1,
            "Enter kept the pin in the frame the click opened it"
        );
        assert_eq!(
            *app.world().resource::<MapView>(),
            dragging,
            "a still pointer moves nothing on the chord frame"
        );
        // No release is sent: the button is still held. The drag the note ended
        // must not come back now that the note is gone.
        slide(&mut app, Vec2::new(-100.0, 0.0));
        assert_eq!(
            *app.world().resource::<MapView>(),
            dragging,
            "the drag is gone with the note it opened"
        );
        slide(&mut app, Vec2::new(-100.0, 0.0));
        assert_eq!(
            *app.world().resource::<MapView>(),
            dragging,
            "and it stays gone while the button is held"
        );
        // A fresh press is a fresh drag: let go, press again away from the pin
        // the kept note left behind (its spot is where the pointer was).
        release_left(&mut app);
        app.update();
        point_at(&mut app, Vec2::new(0.15, 0.15));
        press_left(&mut app);
        slide(&mut app, Vec2::new(-100.0, 0.0));
        assert_ne!(
            *app.world().resource::<MapView>(),
            dragging,
            "a new press starts a new drag"
        );
    }

    #[test]
    fn rubbing_out_the_pin_a_drag_holds_ends_the_drag_with_it() {
        // Right-clicking a dragged pin removes it; the drag's index must not
        // outlive it, or the button still held shoves whichever pin is placed
        // at that index next.
        let mut app = app();
        zoom_in(&mut app);
        let view = *app.world().resource::<MapView>();
        let mut marks = MapMarks::default();
        marks.place(world_at(view.to_map(Vec2::splat(0.5))), "held");
        app.insert_resource(marks);
        press_left(&mut app);
        // The pin follows the pointer: move it off the frame's middle and then
        // give the drag a frame's motion, as a real drag does.
        point_at(&mut app, Vec2::new(-0.1, -0.1));
        slide(&mut app, Vec2::new(10.0, 10.0));
        let dragged = app.world().resource::<MapMarks>().marks()[0].at;
        assert!(dragged.distance(world_at(view.to_map(Vec2::splat(0.5)))) > 0.0);
        right_click(&mut app);
        assert!(
            app.world().resource::<MapMarks>().marks().is_empty(),
            "the click rubbed the dragged pin out"
        );
        // The next pin takes the removed one's index. It is far from the
        // pointer, so a drag still holding that index would pull it there.
        let view = *app.world().resource::<MapView>();
        let fresh = world_at(view.to_map(Vec2::new(0.1, 0.1)));
        app.world_mut()
            .resource_mut::<MapMarks>()
            .place(fresh, "fresh");
        slide(&mut app, Vec2::new(-30.0, -20.0));
        assert_eq!(
            app.world().resource::<MapMarks>().marks()[0].at,
            fresh,
            "the removed pin's drag took no new pin with it"
        );
    }

    #[test]
    fn a_drag_stays_inside_the_map_and_a_pin_drag_moves_only_the_pin() {
        let mut app = app();
        zoom_in(&mut app);
        press_left(&mut app);
        slide(&mut app, Vec2::new(-1.0e6, 1.0e6));
        let view = *app.world().resource::<MapView>();
        let (low, high) = (view.to_map(Vec2::ZERO), view.to_map(Vec2::ONE));
        assert!(low.min_element() >= -1e-5 && high.max_element() <= 1.0 + 1e-5);
        release_left(&mut app);
        app.update();
        // A pin under the pointer (the frame's middle): the drag takes it.
        let mut marks = MapMarks::default();
        marks.place(world_at(view.to_map(Vec2::splat(0.5))), "p");
        app.insert_resource(marks);
        press_left(&mut app);
        let mut cursors = app.world_mut().query::<&mut RelativeCursorPosition>();
        for mut cursor in cursors.iter_mut(app.world_mut()) {
            cursor.normalized = Some(Vec2::new(0.2, 0.1));
        }
        slide(&mut app, Vec2::new(50.0, 50.0));
        assert_eq!(*app.world().resource::<MapView>(), view, "the map stays");
        let moved = app.world().resource::<MapMarks>().marks()[0].at;
        let target = world_at(view.to_map(Vec2::new(0.7, 0.6)));
        assert!(moved.distance(target) < 1e-2, "the pin follows the pointer");
    }

    fn point_at(app: &mut App, normalized: Vec2) {
        let mut cursors = app.world_mut().query::<&mut RelativeCursorPosition>();
        for mut cursor in cursors.iter_mut(app.world_mut()) {
            cursor.normalized = Some(normalized);
        }
    }

    #[test]
    fn zoomed_out_the_black_bars_beside_the_sheet_take_no_pin() {
        let mut app = app();
        let out = MapView::default().zoomed(-50.0, Vec2::splat(0.5));
        app.insert_resource(out);
        // Left of the sheet (it spans about 0.23..0.77 of the frame's width).
        point_at(&mut app, Vec2::new(-0.45, 0.0));
        assert!(!on_sheet(out.to_map(Vec2::new(0.05, 0.5))));
        right_click(&mut app);
        assert_eq!(
            app.world().resource::<MapDraft>().0,
            None,
            "no pin in the bar"
        );
        point_at(&mut app, Vec2::ZERO);
        right_click(&mut app);
        assert!(
            app.world().resource::<MapDraft>().0.is_some(),
            "on the sheet it does"
        );
    }

    #[test]
    fn a_pin_dragged_into_the_bars_stays_on_the_world() {
        let mut app = app();
        let out = MapView::default().zoomed(-50.0, Vec2::splat(0.5));
        app.insert_resource(out);
        let mut marks = MapMarks::default();
        marks.place(world_at(out.to_map(Vec2::splat(0.5))), "p");
        app.insert_resource(marks);
        press_left(&mut app);
        point_at(&mut app, Vec2::new(-0.45, 0.0));
        slide(&mut app, Vec2::new(1.0, 0.0));
        let at = app.world().resource::<MapMarks>().marks()[0].at;
        // The clamp lands on the sheet's edge, which lies a few metres beyond the terrain's.
        let half = SHEET_SIZE.x * METERS_PER_PIXEL / 2.0;
        assert!(
            at.abs().max_element() <= half + 1e-2,
            "{at} is off the sheet"
        );
        assert!(on_sheet(crate::ui::map::on_map(at)));
    }

    #[test]
    fn a_pin_leaves_what_the_stalker_has_surveyed_alone() {
        use crate::world::Explored;
        let mut explored = Explored::default();
        let far = Vec2::new(-1400.0, 500.0);
        assert!(!explored.contains(far));
        let mut marks = MapMarks::default();
        marks.place(far, "unsurveyed");
        assert!(!explored.contains(far), "a pin reveals nothing");
        explored.survey(Vec2::new(840.0, -113.0));
        assert_eq!(marks.marks().len(), 1);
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
        let world = app.world_mut();
        let frame = world
            .query_filtered::<Entity, With<MapFrame>>()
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
        let world = app.world_mut();
        world
            .query_filtered::<&Visibility, With<MapOverlay>>()
            .single(world)
            .is_ok_and(|shown| *shown != Visibility::Hidden)
    }

    fn list_open(app: &App) -> bool {
        *app.world().resource::<State<InventoryView>>().get() == InventoryView::Open
    }

    fn note_so_far(app: &App) -> Option<String> {
        let draft = &app.world().resource::<MapDraft>().0;
        draft.as_ref().map(|draft| draft.note.clone())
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
        let marks = app.world().resource::<MapMarks>();
        assert_eq!(marks.marks().len(), 1);
        assert_eq!(marks.marks()[0].note, "iujgm");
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
        assert!(app.world().resource::<MapMarks>().marks().is_empty());
        play(&mut app, true, &[(KeyCode::Escape, Key::Escape)]);
        assert_eq!(note_so_far(&app), None);
        assert!(
            !app.world()
                .resource::<ButtonInput<KeyCode>>()
                .just_pressed(KeyCode::Escape)
        );
        assert!(app.world().resource::<MapMarks>().marks().is_empty());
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
}
