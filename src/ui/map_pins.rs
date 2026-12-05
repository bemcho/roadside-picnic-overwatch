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
    if draft.0.is_some() {
        // Only a key press touches the draft. Merely taking it mutably would
        // mark the resource changed, and `draw_pins` rebuilds every pin and
        // note when it changes, so an idle open map (up to 64 pins) would
        // despawn and respawn its labels every frame.
        if !presses.is_empty() {
            let stays = draft
                .0
                .as_mut()
                .is_some_and(|note| edit_note(note, &presses, &mut marks));
            if !stays {
                draft.0 = None;
            }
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
            Drag::Pin(index) => {
                let share = view.to_map(at).clamp(Vec2::ZERO, Vec2::ONE);
                marks.move_to(index, world_at(share));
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
            None if draft.0.is_none() && !marks.is_full() && on_sheet(share) => {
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
    use super::*;
    use crate::ui::map::{FOG_SMOKE, KEYLINE, NOTE_FILL, PIN_FILL, ink};
    use crate::world::{MARK_CAP, map};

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

    #[test]
    fn an_idle_frame_draws_the_same_pins_and_notes_again() {
        // `draw_pins` redraws when the marks or the open note box change, so a
        // frame with no input may not report either as changed: otherwise an
        // idle open map (up to 64 pins, 640 entities) despawns and respawns
        // every pin and note every frame.
        let mut app = app();
        app.add_systems(Update, draw_pins);
        app.world_mut().spawn(MapSheet(Handle::default()));
        app.world_mut().spawn((MapHint, Text::new("")));
        let mut marks = MapMarks::default();
        // Off the frame's middle, where the right click below drops its box.
        marks.place(world_at(Vec2::new(0.2, 0.2)), "camp");
        marks.place(world_at(Vec2::new(0.3, 0.7)), "the jelly");
        app.insert_resource(marks);
        app.update();
        let first = drawn(&mut app);
        assert_eq!(first.len(), 2 * (1 + 9), "two pins, each with its note");
        for frame in 0..5 {
            app.update();
            assert_eq!(drawn(&mut app), first, "idle frame {frame} redrew them");
        }
        // An open note box is drawn too, and idle frames leave it alone as well.
        right_click(&mut app);
        app.update();
        let open = drawn(&mut app);
        assert_eq!(open.len(), 3 * (1 + 9), "the box's pin and note too");
        for frame in 0..5 {
            app.update();
            assert_eq!(
                drawn(&mut app),
                open,
                "idle frame {frame} with the box open"
            );
        }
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
}
