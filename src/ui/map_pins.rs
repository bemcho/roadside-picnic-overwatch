//! The player's own pins on the M map: right click drops a pin and opens a
//! one-line note (Enter keeps it, Esc drops the pin), right click on a pin
//! rubs it out, and a left drag on one moves it. While the pointer is over the
//! map it belongs to the map: the wheel zooms it (not the camera), clicks and
//! drags never reach the stalker's orders or the camera. While a note is
//! typed the keyboard is the note's, so WASD, Q, N, M and Esc are letters and
//! a cancel, not game keys.

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{
    AccumulatedMouseMotion, AccumulatedMouseScroll, MouseButtonInput, MouseScrollUnit,
};
use bevy::prelude::*;
use bevy::ui::RelativeCursorPosition;

use super::map::{MapFrame, MapHint, MapOverlay, MapSheet, on_map};
use super::map_view::MapView;
use super::text;
use crate::world::{MAP_SIZE, METERS_PER_PIXEL, MapMarks, NOTE_CHARS, map};

/// A pin's size on screen, in pixels, and how close the pointer must be to
/// count as on it.
const PIN: f32 = 18.0;
const PIN_REACH: f32 = 11.0;
/// Near-black red pencil for the note, with a pale halo (a shadow) so it reads
/// over the paper and over the dark fog.
const INK: Color = Color::srgb(0.22, 0.02, 0.02);
const HALO: Color = Color::srgb(0.96, 0.93, 0.84);
const NOTE_SIZE: f32 = 15.0;
const HALO_OFFSET: f32 = 1.2;

/// A pin being placed: where, and the note typed so far.
#[derive(Resource, Default, Debug, PartialEq)]
pub(super) struct MapDraft(Option<Draft>);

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
#[derive(Component)]
pub(super) struct PinStroke;

/// The world position (x, z) of a point of the map, a share of it.
fn world_at(map_share: Vec2) -> Vec2 {
    map(map_share.x * MAP_SIZE.x, map_share.y * MAP_SIZE.y)
}

/// How many metres a pin's reach covers at this zoom, for a frame `width`
/// pixels wide.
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
/// map, or a note is being typed, takes the wheel, the clicks and the keys.
#[allow(clippy::too_many_arguments)]
pub(super) fn map_input(
    (mut mouse, mut keys): (
        ResMut<ButtonInput<MouseButton>>,
        ResMut<ButtonInput<KeyCode>>,
    ),
    (mut scroll, motion): (ResMut<AccumulatedMouseScroll>, Res<AccumulatedMouseMotion>),
    (mut typed, mut buttons): (
        MessageReader<KeyboardInput>,
        MessageReader<MouseButtonInput>,
    ),
    maps: Query<&Visibility, With<MapOverlay>>,
    frames: Pointer,
    (mut view, mut marks, mut draft): (ResMut<MapView>, ResMut<MapMarks>, ResMut<MapDraft>),
    mut drag: Local<Option<Drag>>,
) {
    let presses: Vec<KeyboardInput> = typed.read().cloned().collect();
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
    if let Some(note) = draft.0.as_mut() {
        if !edit_note(note, &presses, &mut marks) {
            draft.0 = None;
        }
        keys.reset_all();
    }
    let Ok((cursor, node)) = frames.single() else {
        return;
    };
    let size = node.size() * node.inverse_scale_factor;
    let over = cursor.cursor_over;
    let at = cursor.normalized.map(|n| n + 0.5);
    if let (Some(grab), Some(at), false) = (*drag, at, let_go) {
        match grab {
            Drag::Sheet if size.min_element() > 0.0 => {
                *view = view.dragged(motion.delta / size);
            }
            Drag::Pin(index) => marks.move_to(index, world_at(view.to_map(at))),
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
    let spot = world_at(view.to_map(at));
    let pin = marks.nearest(spot, reach_metres(&view, size.x));
    if mouse.just_pressed(MouseButton::Left) {
        *drag = match (pin, let_go) {
            (_, true) => None,
            (Some(index), _) => Some(Drag::Pin(index)),
            (None, _) => Some(Drag::Sheet),
        };
        mouse.reset(MouseButton::Left);
    }
    if mouse.just_pressed(MouseButton::Right) {
        match pin {
            Some(index) => marks.remove(index),
            None if draft.0.is_none() && !marks.is_full() => {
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
    let pin = |at: Vec2, note: String| {
        let spot = on_map(at) * 100.0;
        let glyph = (
            PinStroke,
            ImageNode::new(image.clone()),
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
        );
        let label = (
            PinStroke,
            Text::new(note),
            TextFont {
                font_size: FontSize::Px(NOTE_SIZE),
                ..default()
            },
            TextColor(INK),
            TextShadow {
                offset: Vec2::splat(HALO_OFFSET),
                color: HALO,
            },
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(spot.x),
                top: Val::Percent(spot.y),
                margin: UiRect::new(
                    Val::Px(PIN * 0.6),
                    Val::ZERO,
                    Val::Px(-NOTE_SIZE * 0.6),
                    Val::ZERO,
                ),
                ..default()
            },
            ChildOf(sheet),
        );
        (glyph, label)
    };
    for mark in marks.marks() {
        let (glyph, label) = pin(mark.at, mark.note.clone());
        commands.spawn(glyph);
        commands.spawn(label);
    }
    if let Some(Draft { at, note }) = &draft.0 {
        let (glyph, label) = pin(*at, format!("{note}{}", text::MAP_NOTE_CARET));
        commands.spawn(glyph);
        commands.spawn(label);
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
    use super::*;
    use crate::world::MARK_CAP;

    fn app() -> App {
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
            .init_resource::<MapDraft>()
            .add_systems(Update, map_input);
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
        assert!(marks.marks()[0].at.distance(world_at(Vec2::splat(0.5))) < 1e-3);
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

    /// WCAG relative luminance and contrast ratio of two sRGB colours.
    fn luminance(c: Color) -> f32 {
        let c = c.to_linear();
        0.2126 * c.red + 0.7152 * c.green + 0.0722 * c.blue
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn a_note_reads_on_its_halo_over_the_paper_and_over_the_fog() {
        // The map's paper is a mid-pale tan; the fog is `map::FOG`.
        let paper = Color::srgb(0.72, 0.66, 0.54);
        let fog = Color::srgb_u8(22, 24, 28);
        assert!(contrast(INK, HALO) >= 7.0, "ink on its halo");
        assert!(contrast(INK, paper) >= 4.5, "ink on the paper");
        assert!(contrast(HALO, fog) >= 7.0, "halo against the fog");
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
}
