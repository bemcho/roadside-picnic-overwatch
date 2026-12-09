//! A golden trace of the M map, recorded on today's code before the `gt_map`
//! swap and compared frame by frame after it.
//!
//! [`recording`] drives the game's real UI (`hud_app`: `UiPlugin` with the
//! map's wiring) through a scripted session of inputs and records one [`Row`]
//! per frame: whether the map is open and a note typed, the view, the sheet's
//! and the marker's places, a hash of the fog's bytes, the pins and the
//! strokes, and what the pins, notes, pen and swatches look like (the pen's
//! colour and stroke in flight, the note being typed, the hint, the ink, the
//! pin and note nodes, the ringed swatch) and what the game still sees of the
//! mouse and the keys after the map has taken its share. The script covers the
//! closed map's arrows, the toggle, the wheel, the slide, pins and notes, a
//! pin drag, the pen, rubbing out and undo, the survey growing, closing and
//! reopening, a cut scene and a pause, then the swatches and digit keys, the
//! note's keys, a note opened over a stroke, the window taking the pointer,
//! the sheet's edge, the caps and the undo on the frame the map closes.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline" --nocapture --ignored record_map_trace
//! grep -h '^TRACE map ' <job log> | cut -d' ' -f3- > tests/fixtures/map_trace.csv
//! ```
//!
//! (a header line and 474 rows of 27 columns)
//!
//! The first [`FIRST_FRAMES`] rows equal the fixture of the swap's first
//! recording in their first 15 columns, except the marker's `left` and `top`,
//! which differ in the last digit (64.46759 then, 64.46758 now): the marker
//! was placed by `on_map` (`sheet_pixel / SHEET_SIZE`) before the swap and is
//! now `gt_map`'s `MAP_AREA.to_share`, and the two round differently. The
//! script's inputs have nothing to do with it (the stalker's place and
//! `MAP_AREA` alone fix the marker); `compare` holds percents to 1e-4.
//!
//! and compares it with `pwq test map_trace_matches_the_fixture`. The script,
//! [`Row`], the CSV form and the comparison stay put through the swap: only the
//! functions in the "adapters" section are ported.

use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{AccumulatedMouseScroll, MouseButtonInput, MouseScrollUnit};
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use bevy::ui::RelativeCursorPosition;
use bevy::window::{CursorLeft, WindowFocused};
use gt_map::{
    FullMapFrame, FullMapOpen, FullMapView, LabelOffset, MapAnchor, MapDraft, MapFogLayer,
    MapInkLayer, MapPen, MapPin, MapPinLayer, MapPinNote, MapPins, MapStrokes, MapSwatch, Pins,
    SheetLayer, Strokes,
};

use super::map::{MapHint, MapStalker, ZOOM_MAX, ZOOM_MIN};
use super::text;
use crate::player::Player;
use crate::states::{CutScene, InGamePhase};
use crate::world::{
    Explored, MAP_SIZE, SHEET_SIZE, SURVEY_RANGE, SitesFound, new_survey, sheet_pixel,
};

/// The frame the script runs at, the game's 1/60 s.
const FRAME: Duration = Duration::from_nanos(16_666_667);

// --- adapters: everything the gt_map swap rewrites ---

/// The game's UI with the map spawned and closed, its frame laid out by hand at
/// 1100 × 600 px (the app runs no layout), on the script's clock.
fn map_app() -> App {
    let mut app = super::tests::hud_app();
    app.insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
        .insert_resource(SitesFound::default());
    let world = app.world_mut();
    start_survey(world);
    let frame = world
        .query_filtered::<Entity, With<FullMapFrame>>()
        .single(world)
        .expect("the map's frame");
    world.entity_mut(frame).insert((
        RelativeCursorPosition::default(),
        ComputedNode {
            size: Vec2::new(1100.0, 600.0),
            inverse_scale_factor: 1.0,
            ..default()
        },
    ));
    app
}

/// Puts the pointer on the map's frame at `share` of it (0..1 across and
/// down), or off it.
fn point(world: &mut World, share: Option<Vec2>) {
    let mut cursors = world.query_filtered::<&mut RelativeCursorPosition, With<FullMapFrame>>();
    let mut cursor = cursors.single_mut(world).expect("the map's pointer");
    cursor.cursor_over = share.is_some();
    // Bevy measures it from the node's middle.
    cursor.normalized = share.map(|share| share - 0.5);
}

/// Whether the map is open.
fn open_state(world: &World) -> bool {
    world.contains_resource::<FullMapOpen>()
}

/// The view: the zoom, and the sheet's share at the frame's middle.
fn view_of(world: &World) -> (f32, Vec2) {
    let view = world.resource::<FullMapView>().0;
    (view.zoom, Vec2::from_array(view.centre))
}

/// The sheet's node, scaled and slid inside the frame.
fn sheet_node(world: &mut World) -> Node {
    // The crate's sheet is the parent of the layers the game draws on.
    let sheet = world
        .query::<(&ChildOf, &SheetLayer)>()
        .iter(world)
        .find(|(_, layer)| **layer == SheetLayer::OverFog)
        .map(|(sheet, _)| sheet.parent())
        .expect("the sheet's layers");
    world.get::<Node>(sheet).expect("the map's sheet").clone()
}

/// The fog image's bytes.
fn fog_bytes(world: &mut World) -> Option<Vec<u8>> {
    let mut fogs = world.query_filtered::<&ImageNode, With<MapFogLayer>>();
    let fog = fogs.single(world).ok()?.image.clone();
    world.resource::<Assets<Image>>().get(&fog)?.data.clone()
}

/// The survey as a new game starts it.
fn start_survey(world: &mut World) {
    world.insert_resource(new_survey());
}

/// The stalker at `at`, who surveys around there (the world plugin's own
/// system is not part of this app).
fn reveal(world: &mut World, at: Vec2) {
    let mut stalkers = world.query_filtered::<&mut Transform, With<Player>>();
    let mut stalker = stalkers.single_mut(world).expect("the stalker");
    stalker.translation = Vec3::new(at.x, 0.0, at.y);
    world
        .resource_mut::<Explored>()
        .reveal_around(at.to_array(), SURVEY_RANGE);
}

/// The pins as (world point, note).
fn pins_of(world: &World) -> Vec<(Vec2, String)> {
    world
        .resource::<MapPins>()
        .pins()
        .iter()
        .map(|pin| (Vec2::from_array(pin.at), pin.note.clone()))
        .collect()
}

/// The strokes as (colour, world points).
fn strokes_of(world: &World) -> Vec<(u8, Vec<Vec2>)> {
    world
        .resource::<MapStrokes>()
        .strokes()
        .iter()
        .map(|stroke| (stroke.colour, points_of(&stroke.points)))
        .collect()
}

/// World points as vectors.
fn points_of(points: &[[f32; 2]]) -> Vec<Vec2> {
    points.iter().copied().map(Vec2::from_array).collect()
}

/// Whether a note is open and takes the keyboard.
fn typing_of(world: &World) -> bool {
    world.resource::<MapDraft>().typing()
}

/// The note being typed, if one is open.
fn draft_of(world: &World) -> Option<String> {
    let draft = world.resource::<MapDraft>();
    draft.draft().map(|draft| draft.note().to_string())
}

/// The pen's colour and the stroke in flight, as (colour, world points).
fn pen_of(world: &World) -> (u8, Option<(u8, Vec<Vec2>)>) {
    let pen = world.resource::<MapPen>();
    (
        pen.colour(),
        pen.stroke()
            .map(|stroke| (stroke.colour, points_of(&stroke.points))),
    )
}

/// Replaces the pins with the save's `mark` lines.
fn load_pins(world: &mut World, lines: &[&str]) {
    world.insert_resource(MapPins(Pins::from_lines("mark", lines)));
}

/// Replaces the strokes with the save's `stroke` lines.
fn load_strokes(world: &mut World, lines: &[&str]) {
    world.insert_resource(MapStrokes(Strokes::from_lines("stroke", lines).0));
}

/// A node's length that the map writes in pixels.
fn px(value: Val) -> f32 {
    match value {
        Val::Px(px) => px,
        other => panic!("the map's pins, notes and ink are placed in px, not {other:?}"),
    }
}

/// A node's length that the map writes in percent.
fn percent(value: Val) -> f32 {
    match value {
        Val::Percent(percent) => percent,
        other => panic!("the open map places in percent, not {other:?}"),
    }
}

/// The map's frame.
fn frame_of(world: &mut World) -> Entity {
    world
        .query_filtered::<Entity, With<FullMapFrame>>()
        .single(world)
        .expect("the map's frame")
}

/// The segments of the player's ink, in child order: `[left %, top %, width px,
/// height px, angle rad]`.
fn ink_nodes(world: &mut World) -> Vec<[f32; 5]> {
    let layer = world
        .query_filtered::<Entity, With<MapInkLayer>>()
        .single(world)
        .expect("the ink layer");
    let Some(children) = world.get::<Children>(layer) else {
        return Vec::new();
    };
    children
        .iter()
        .map(|child| {
            let node = world.get::<Node>(child).expect("an ink segment's node");
            let transform = world
                .get::<UiTransform>(child)
                .expect("an ink segment's transform");
            [
                percent(node.left),
                percent(node.top),
                px(node.width),
                px(node.height),
                transform.rotation.as_radians(),
            ]
        })
        .collect()
}

/// The pins drawn on the sheet, in child order: where they are anchored and
/// their width.
fn pin_nodes(world: &mut World) -> Vec<(Vec2, f32)> {
    let layer = world
        .query_filtered::<Entity, With<MapPinLayer>>()
        .single(world)
        .expect("the pin layer");
    let Some(children) = world.get::<Children>(layer) else {
        return Vec::new();
    };
    children
        .iter()
        .filter_map(|child| {
            world.get::<MapPin>(child)?;
            world.get::<ImageNode>(child)?;
            let anchor = world.get::<MapAnchor>(child)?;
            Some((anchor.0, px(world.get::<Node>(child)?.width)))
        })
        .collect()
}

/// A note's fill as the frame holds it: its text, its translation in px,
/// whether it shows and the width it wraps at.
type NoteFill = (String, Vec2, bool, f32);

/// The notes' fills (the copy with no keyline offset), in the frame's child
/// order.
fn note_fills(world: &mut World) -> Vec<NoteFill> {
    let frame = frame_of(world);
    let Some(children) = world.get::<Children>(frame) else {
        return Vec::new();
    };
    children
        .iter()
        .filter_map(|child| {
            world.get::<MapPinNote>(child)?;
            let text = world.get::<Text>(child)?;
            if world.get::<LabelOffset>(child)?.0 != Vec2::ZERO {
                return None;
            }
            let translation = world.get::<UiTransform>(child)?.translation;
            let shown = *world.get::<Visibility>(child)? != Visibility::Hidden;
            Some((
                text.0.clone(),
                Vec2::new(px(translation.x), px(translation.y)),
                shown,
                px(world.get::<Node>(child)?.max_width),
            ))
        })
        .collect()
}

/// How many label copies the notes are drawn with (nine to a note).
fn note_parts(world: &mut World) -> usize {
    world
        .query_filtered::<(), (With<MapPinNote>, With<Text>)>()
        .iter(world)
        .count()
}

/// The place, among the frame's swatches, of the one with a 2 px border.
fn ringed_swatch(world: &mut World) -> Option<usize> {
    let frame = frame_of(world);
    let children = world.get::<Children>(frame)?;
    children
        .iter()
        .filter(|&child| world.get::<MapSwatch>(child).is_some())
        .position(|child| {
            world
                .get::<Node>(child)
                .is_some_and(|node| node.border == UiRect::all(Val::Px(2.0)))
        })
}

/// What the line under the map says.
fn hint_of(world: &mut World) -> Hint {
    let mut hints = world.query_filtered::<&Text, With<MapHint>>();
    let hint = hints.single(world).expect("the map's hint");
    match hint.0.as_str() {
        text::MAP_HINT => Hint::Map,
        text::MAP_HINT_NOTE => Hint::Note,
        text::MAP_HINT_FULL => Hint::Full,
        other => panic!("the map's hint says {other:?}"),
    }
}

/// Where the view shows a world point, as a share of the frame.
fn frame_share(world: &World, at: Vec2) -> Vec2 {
    let (zoom, centre) = view_of(world);
    let share = sheet_pixel(at) / SHEET_SIZE;
    (share - centre) * zoom / (MAP_SIZE / SHEET_SIZE) + 0.5
}

// --- the script ---

/// Where a frame's pointer is.
#[derive(Clone, Copy, Default)]
enum Pointer {
    /// Off the map's frame.
    #[default]
    Off,
    /// At a share of the frame's outer box.
    At(Vec2),
    /// On the middle of the first stroke, where the view shows it.
    OnFirstStroke,
    /// Where the view shows pin `index` as the frame begins, moved by `by`
    /// (a share of the frame): a pin that follows the pointer is followed
    /// again each frame, so a drag steps by `by` a frame.
    OnPin { index: usize, by: Vec2 },
}

/// What the window tells the game in a frame.
#[derive(Clone, Copy)]
enum WindowEvent {
    /// The cursor left the window.
    CursorLeft,
    /// The window lost the focus.
    Unfocused,
}

/// One frame of the script.
#[derive(Clone, Default)]
struct Plan {
    /// Keys held through the frame.
    keys: Vec<KeyCode>,
    /// Mouse buttons held through the frame.
    buttons: Vec<MouseButton>,
    /// The frame's wheel, if any.
    scroll: Option<(MouseScrollUnit, f32)>,
    pointer: Pointer,
    /// A clock step other than [`FRAME`].
    clock: Option<Duration>,
    /// Where the stalker surveys from, before the frame.
    reveal: Option<Vec2>,
    scene: CutScene,
    phase: InGamePhase,
    /// Keys held from the frame before that the keyboard sends again, as the
    /// operating system repeats a held key.
    repeats: Vec<KeyCode>,
    /// The window's message, if any.
    window: Option<WindowEvent>,
    /// Save lines that replace the pins / the strokes before the frame.
    load_pins: Option<Vec<String>>,
    load_strokes: Option<Vec<String>>,
}

#[derive(Default)]
struct Script {
    frames: Vec<Plan>,
    phases: Vec<(&'static str, usize)>,
}

impl Script {
    /// Names the phase that begins with the next frame added.
    fn phase(&mut self, name: &'static str) {
        self.phases.push((name, self.frames.len()));
    }

    /// Adds `frames` frames of `plan`.
    fn hold(&mut self, plan: &Plan, frames: usize) {
        let end = self.frames.len() + frames;
        self.frames.resize(end, plan.clone());
    }

    /// Adds one frame of `plan` with `key` held on it too.
    fn tap(&mut self, plan: &Plan, key: KeyCode) {
        let mut plan = plan.clone();
        plan.keys.push(key);
        self.frames.push(plan);
    }

    /// Adds one frame of `plan` with the right button pressed.
    fn right_click(&mut self, plan: &Plan) {
        self.click(plan, MouseButton::Right);
    }

    /// Adds one frame of `plan` with `button` pressed; the next frame lets it
    /// go unless it holds it too.
    fn click(&mut self, plan: &Plan, button: MouseButton) {
        let mut plan = plan.clone();
        plan.buttons.push(button);
        self.frames.push(plan);
    }

    /// A left drag: the press at `from`, ten frames to `to`, the release.
    /// `notch` turns the wheel one line on the fifth moving frame, there.
    fn drag(&mut self, plan: &Plan, from: Vec2, to: Vec2, notch: Option<Vec2>) {
        let mut held = plan.clone();
        held.buttons = vec![MouseButton::Left];
        held.pointer = Pointer::At(from);
        self.frames.push(held.clone());
        for step in 1..=10 {
            let mut moved = held.clone();
            moved.pointer = Pointer::At(from.lerp(to, step as f32 / 10.0));
            if let Some(at) = notch
                && step == 5
            {
                moved.pointer = Pointer::At(at);
                moved.scroll = Some((MouseScrollUnit::Line, 1.0));
            }
            self.frames.push(moved);
        }
        let mut released = plan.clone();
        released.pointer = Pointer::At(to);
        self.frames.push(released);
    }
}

/// The frames of the first three parts of the script, whose inputs the later
/// parts must leave as they were.
const FIRST_FRAMES: usize = 315;

/// The frames of the whole script.
const FRAMES: usize = 474;

/// The scripted session, [`FRAMES`] frames long.
fn script() -> Script {
    let mut script = Script::default();
    opening(&mut script);
    marking(&mut script);
    closing(&mut script);
    colours(&mut script);
    writing(&mut script);
    edges(&mut script);
    limits(&mut script);
    script
}

/// The closed map, the toggle, the wheel and the slide.
fn opening(script: &mut Script) {
    let mut plan = Plan::default();

    script.phase("closed");
    script.hold(&plan, 5);
    plan.keys = vec![KeyCode::ArrowRight];
    script.hold(&plan, 5);

    script.phase("open");
    script.tap(&plan, KeyCode::KeyM);
    script.hold(&plan, 19);
    plan.keys.clear();

    script.phase("wheel");
    let middle = Pointer::At(Vec2::splat(0.5));
    for (pointer, unit, delta) in [
        (Pointer::At(Vec2::new(0.3, 0.6)), MouseScrollUnit::Line, 1.0),
        (Pointer::At(Vec2::new(0.8, 0.2)), MouseScrollUnit::Line, 2.0),
        (middle, MouseScrollUnit::Pixel, 120.0),
        // Out to the whole world.
        (
            Pointer::At(Vec2::new(0.9, 0.2)),
            MouseScrollUnit::Line,
            -50.0,
        ),
        (middle, MouseScrollUnit::Line, 3.0),
        (Pointer::Off, MouseScrollUnit::Line, 1.0),
    ] {
        plan.pointer = pointer;
        plan.scroll = Some((unit, delta));
        script.hold(&plan, 1);
        plan.scroll = None;
        script.hold(&plan, 5);
    }

    script.phase("slide");
    plan.keys = vec![KeyCode::ArrowUp, KeyCode::ArrowLeft];
    script.hold(&plan, 30);
    plan.keys = vec![KeyCode::ShiftLeft, KeyCode::ArrowDown];
    script.hold(&plan, 30);
    // A hitch: the slide takes no more than a tenth of a second of it.
    plan.keys = vec![KeyCode::ArrowRight];
    plan.clock = Some(Duration::from_secs(1));
    script.hold(&plan, 1);
}

/// Pins and notes, a pin drag, the pen, rubbing out and undo.
fn marking(script: &mut Script) {
    let at = |x: f32, y: f32| Plan {
        pointer: Pointer::At(Vec2::new(x, y)),
        ..default()
    };

    script.phase("pin");
    let first = at(0.4, 0.45);
    script.right_click(&first);
    for key in [KeyCode::KeyA, KeyCode::KeyB, KeyCode::Enter] {
        script.tap(&first, key);
    }
    let mut second = at(0.55, 0.4);
    script.right_click(&second);
    script.tap(&second, KeyCode::KeyX);
    // The note has the keys: no slide.
    second.keys = vec![KeyCode::ArrowLeft];
    script.hold(&second, 10);
    second.keys.clear();
    script.tap(&second, KeyCode::Enter);

    script.phase("drag");
    let plan = Plan::default();
    script.drag(&plan, Vec2::new(0.4, 0.45), Vec2::new(0.45, 0.5), None);

    script.phase("pen");
    script.drag(&plan, Vec2::new(0.6, 0.5), Vec2::new(0.7, 0.55), None);
    // A wheel notch under the second stroke.
    script.drag(
        &plan,
        Vec2::new(0.6, 0.3),
        Vec2::new(0.7, 0.35),
        Some(Vec2::new(0.65, 0.32)),
    );

    // A right click on the first stroke rubs it out; Backspace undoes the
    // other.
    script.phase("rub");
    let on_stroke = Plan {
        pointer: Pointer::OnFirstStroke,
        ..default()
    };
    script.right_click(&on_stroke);
    script.tap(&on_stroke, KeyCode::Backspace);
}

/// The survey growing, closing and reopening, a cut scene and a pause.
fn closing(script: &mut Script) {
    let mut plan = Plan {
        pointer: Pointer::At(Vec2::splat(0.5)),
        ..default()
    };

    script.phase("survey");
    for at in [
        Vec2::new(-500.0, 0.0),
        Vec2::new(-900.0, 300.0),
        Vec2::new(-1300.0, -200.0),
    ] {
        plan.reveal = Some(at);
        script.hold(&plan, 1);
        plan.reveal = None;
        script.hold(&plan, 19);
    }

    script.phase("reopen");
    plan.keys = vec![KeyCode::ArrowRight];
    script.tap(&plan, KeyCode::KeyM);
    script.hold(&plan, 10);
    plan.keys.clear();
    script.tap(&plan, KeyCode::KeyM);
    script.hold(&plan, 10);

    // The scene closes the open map, and M does not reopen it.
    script.phase("scene");
    plan.scene = CutScene::Playing;
    script.hold(&plan, 4);
    script.tap(&plan, KeyCode::KeyM);
    script.hold(&plan, 15);
    plan.scene = CutScene::Off;
    script.hold(&plan, 10);

    // A pause holds the open map: M does nothing.
    script.phase("pause");
    script.tap(&plan, KeyCode::KeyM);
    plan.phase = InGamePhase::Paused;
    script.hold(&plan, 2);
    script.tap(&plan, KeyCode::KeyM);
    script.hold(&plan, 7);
    plan.phase = InGamePhase::Running;
    script.hold(&plan, 10);
}

/// A plan with the pointer at a share of the frame.
fn at(x: f32, y: f32) -> Plan {
    Plan {
        pointer: Pointer::At(Vec2::new(x, y)),
        ..default()
    }
}

/// A plan with the left button held, the pointer at a share of the frame.
fn held_at(x: f32, y: f32) -> Plan {
    Plan {
        buttons: vec![MouseButton::Left],
        ..at(x, y)
    }
}

/// The swatches, the pen's colours and the digit keys, which the open map
/// takes: the colours 3, then 1, then 4.
fn colours(script: &mut Script) {
    let rest = at(0.5, 0.5);

    // Swatch 3's middle, in the frame's pixels: the frame's border, the
    // swatches' margin, three swatches and gaps and half a swatch across;
    // the border, the margin and half a swatch up from the bottom.
    script.phase("swatch");
    let swatch = at(
        (2.0 + 8.0 + 3.0 * 30.0 + 12.0) / 1100.0,
        (600.0 - 2.0 - 8.0 - 12.0) / 600.0,
    );
    script.click(&swatch, MouseButton::Left);
    script.hold(&swatch, 1);
    script.drag(&rest, Vec2::new(0.3, 0.6), Vec2::new(0.35, 0.62), None);
    // Digit2 takes colour 1; the game sees no Digit2.
    script.tap(&rest, KeyCode::Digit2);
    script.hold(&rest, 1);
    script.drag(&rest, Vec2::new(0.3, 0.65), Vec2::new(0.35, 0.67), None);
    script.hold(&rest, 2);

    // Digit5 takes colour 4 and stays the map's while it is held, the map
    // closing under it and the keyboard sending it again; once it is let go,
    // the same key on the closed map is the game's.
    script.phase("digits");
    let mut digit = rest.clone();
    digit.keys = vec![KeyCode::Digit5];
    script.hold(&digit, 1);
    digit.repeats = vec![KeyCode::Digit5];
    let mut toggling = digit.clone();
    toggling.keys.push(KeyCode::KeyM);
    script.hold(&toggling, 1);
    script.hold(&digit, 5);
    script.hold(&rest, 1);
    script.tap(&rest, KeyCode::Digit5);
    script.hold(&rest, 1);
    script.tap(&rest, KeyCode::KeyM);
    script.hold(&rest, 2);
}

/// The note's keys, and a note opened over a stroke in flight.
fn writing(script: &mut Script) {
    // None of the keys typed into a note reaches the game, the digits and
    // Backspace and Escape included.
    script.phase("note-keys");
    let first = at(0.3, 0.3);
    script.right_click(&first);
    for key in [
        KeyCode::KeyW,
        KeyCode::KeyG,
        KeyCode::KeyM,
        KeyCode::KeyI,
        KeyCode::Digit1,
        KeyCode::Backspace,
        KeyCode::Escape,
    ] {
        script.tap(&first, key);
    }
    let second = at(0.32, 0.3);
    script.right_click(&second);
    script.tap(&second, KeyCode::KeyQ);
    script.tap(&second, KeyCode::Enter);
    script.hold(&second, 2);

    // A right click while the left button draws commits the stroke and opens
    // the note; the button, held on, draws nothing and moves nothing after.
    script.phase("note-over-stroke");
    let mut drawing = held_at(0.5, 0.7);
    script.hold(&drawing, 1);
    let place = |script: &mut Script, plan: &mut Plan, from: f32, frames: usize| {
        for step in 1..=frames {
            let x = from + 0.01 * step as f32;
            plan.pointer = Pointer::At(Vec2::new(x, 0.7 + (x - 0.5) * 0.5));
            script.hold(plan, 1);
        }
    };
    place(script, &mut drawing, 0.5, 3);
    script.right_click(&drawing);
    place(script, &mut drawing, 0.53, 3);
    script.tap(&drawing, KeyCode::Enter);
    place(script, &mut drawing, 0.56, 3);
    drawing.buttons.clear();
    script.hold(&drawing, 1);
}

/// The window taking the pointer away, and the sheet's edge.
fn edges(script: &mut Script) {
    // The cursor leaving the window ends a stroke, the window losing the
    // focus ends a pin's drag, and the button still held draws and moves
    // nothing after.
    script.phase("window");
    let mut stroke = held_at(0.2, 0.8);
    script.hold(&stroke, 1);
    for step in 1..=3 {
        stroke.pointer = Pointer::At(Vec2::new(0.2 + 0.03 * step as f32, 0.8));
        script.hold(&stroke, 1);
    }
    let mut gone = stroke.clone();
    gone.window = Some(WindowEvent::CursorLeft);
    script.hold(&gone, 1);
    for step in 4..=6 {
        stroke.pointer = Pointer::At(Vec2::new(0.2 + 0.03 * step as f32, 0.8));
        script.hold(&stroke, 1);
    }
    stroke.buttons.clear();
    script.hold(&stroke, 1);
    // Pin 2 (`q`) follows the pointer, and keeps its place once the window
    // loses the focus.
    let on_q = |by: Vec2| Plan {
        buttons: vec![MouseButton::Left],
        pointer: Pointer::OnPin { index: 2, by },
        ..default()
    };
    let step = Vec2::new(0.02, 0.01);
    script.hold(&on_q(Vec2::ZERO), 1);
    script.hold(&on_q(step), 3);
    let mut lost = on_q(Vec2::ZERO);
    lost.window = Some(WindowEvent::Unfocused);
    script.hold(&lost, 1);
    for count in 1..=3 {
        script.hold(&on_q(step * count as f32), 1);
    }
    let mut released = on_q(step * 4.0);
    released.buttons.clear();
    script.hold(&released, 1);

    // The whole world fits the frame with black bars beside the sheet: a
    // stroke ends where the pointer leaves the sheet, a pin dragged into the
    // bars stays on the sheet's edge, and the wheel zooms back in.
    script.phase("edge");
    let middle = at(0.5, 0.5);
    let mut wheel = middle.clone();
    wheel.scroll = Some((MouseScrollUnit::Line, -50.0));
    script.hold(&wheel, 1);
    script.hold(&middle, 3);
    script.drag(&middle, Vec2::new(0.5, 0.5), Vec2::new(0.02, 0.5), None);
    let into_bars = |by: Vec2| Plan {
        buttons: vec![MouseButton::Left],
        pointer: Pointer::OnPin { index: 2, by },
        ..default()
    };
    script.hold(&into_bars(Vec2::ZERO), 1);
    script.hold(&into_bars(Vec2::new(-0.1, 0.0)), 4);
    script.hold(&at(0.1, 0.5), 1);
    wheel.scroll = Some((MouseScrollUnit::Line, 50.0));
    script.hold(&wheel, 1);
    script.hold(&middle, 3);
}

/// The caps: the pins, the strokes' points, and the undo on the frame the map
/// closes.
fn limits(script: &mut Script) {
    let rest = at(0.5, 0.5);

    // 63 pins and 16 strokes of 4,094 points all told, loaded in one frame;
    // all of them lie off the zoomed-in view, along the sheet's south edge,
    // and the strokes' points lie half a metre apart, which draws nothing at
    // this zoom: a segment under a pixel is skipped.
    script.phase("full");
    let pins: Vec<String> = (0..63)
        .map(|index| format!("mark {} -1500 p{index}", -1500 + 40 * index))
        .collect();
    let strokes: Vec<String> = (0..16)
        .map(|index| {
            let count = if index == 15 { 254 } else { 256 };
            let points: String = (0..count)
                .map(|point| {
                    format!(
                        " {} -1400",
                        -1700.0 + 0.5 * point as f32 + 100.0 * index as f32
                    )
                })
                .collect();
            format!("stroke {}{points}", index % 5)
        })
        .collect();
    let mut load = rest.clone();
    load.load_pins = Some(pins);
    load.load_strokes = Some(strokes);
    script.frames.push(load);
    script.hold(&rest, 3);
    // The 64th pin fills the map; the 65th opens no note.
    let sixty_fourth = at(0.6, 0.2);
    script.right_click(&sixty_fourth);
    script.tap(&sixty_fourth, KeyCode::Enter);
    script.hold(&sixty_fourth, 2);
    let sixty_fifth = at(0.62, 0.2);
    script.right_click(&sixty_fifth);
    script.hold(&sixty_fifth, 2);
    // The stroke ends at the point budget, 4,096 in all and kept; a second
    // press begins none; Backspace takes the stroke back.
    script.drag(&rest, Vec2::new(0.4, 0.2), Vec2::new(0.45, 0.25), None);
    script.drag(&rest, Vec2::new(0.4, 0.3), Vec2::new(0.45, 0.35), None);
    script.tap(&rest, KeyCode::Backspace);
    script.hold(&rest, 2);

    // M and Backspace in one frame: the map closes and no stroke is undone.
    script.phase("undo-close");
    let mut both = rest.clone();
    both.keys = vec![KeyCode::KeyM, KeyCode::Backspace];
    script.hold(&both, 1);
    script.hold(&rest, 1);
    script.tap(&rest, KeyCode::KeyM);
    script.hold(&rest, 5);
}

/// What the keyboard says for the script's typing keys: the key and its text.
fn typed(code: KeyCode) -> (Key, Option<&'static str>) {
    let letter = match code {
        KeyCode::KeyA => "a",
        KeyCode::KeyB => "b",
        KeyCode::KeyG => "g",
        KeyCode::KeyI => "i",
        KeyCode::KeyM => "m",
        KeyCode::KeyQ => "q",
        KeyCode::KeyW => "w",
        KeyCode::KeyX => "x",
        KeyCode::Digit1 => "1",
        KeyCode::Digit2 => "2",
        KeyCode::Digit3 => "3",
        KeyCode::Digit4 => "4",
        KeyCode::Digit5 => "5",
        KeyCode::Escape => return (Key::Escape, None),
        KeyCode::Enter => return (Key::Enter, None),
        KeyCode::Backspace => return (Key::Backspace, None),
        KeyCode::ShiftLeft => return (Key::Shift, None),
        KeyCode::ArrowUp => return (Key::ArrowUp, None),
        KeyCode::ArrowDown => return (Key::ArrowDown, None),
        KeyCode::ArrowLeft => return (Key::ArrowLeft, None),
        KeyCode::ArrowRight => return (Key::ArrowRight, None),
        other => panic!("the script has no {other:?}"),
    };
    (Key::Character(letter.into()), Some(letter))
}

/// Sets a frame's input as the input plugin would leave it: only what changes
/// since the frame before is pressed or released, so a press the map has taken
/// (`ButtonInput::reset`) does not come back while the button stays down.
fn apply_input(world: &mut World, plan: &Plan, before: &Plan) {
    let new_keys = plan.keys.iter().filter(|key| !before.keys.contains(key));
    // The map follows a digit key's hold through its release message; the
    // script sends the releases of digits only, so the first frames' messages
    // stay as they were.
    let let_go: Vec<KeyCode> = before
        .keys
        .iter()
        .copied()
        .filter(|key| !plan.keys.contains(key) && is_digit(*key))
        .collect();
    let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
    keys.clear();
    for &key in before.keys.iter().filter(|key| !plan.keys.contains(key)) {
        keys.release(key);
    }
    for &key in new_keys.clone() {
        keys.press(key);
    }
    for &key in &plan.repeats {
        keys.press(key);
    }
    let sent = new_keys
        .map(|&key| (key, ButtonState::Pressed, false))
        .chain(
            plan.repeats
                .iter()
                .map(|&key| (key, ButtonState::Pressed, true)),
        )
        .chain(
            let_go
                .into_iter()
                .map(|key| (key, ButtonState::Released, false)),
        );
    for (key_code, state, repeat) in sent {
        let (logical_key, text) = typed(key_code);
        world.write_message(KeyboardInput {
            key_code,
            logical_key,
            state,
            text: text
                .filter(|_| state == ButtonState::Pressed)
                .map(Into::into),
            repeat,
            window: Entity::PLACEHOLDER,
        });
    }
    match plan.window {
        Some(WindowEvent::CursorLeft) => {
            world.write_message(CursorLeft {
                window: Entity::PLACEHOLDER,
            });
        }
        Some(WindowEvent::Unfocused) => {
            world.write_message(WindowFocused {
                window: Entity::PLACEHOLDER,
                focused: false,
            });
        }
        None => {}
    }

    let released = before
        .buttons
        .iter()
        .filter(|button| !plan.buttons.contains(button))
        .map(|&button| (button, ButtonState::Released));
    let pressed = plan
        .buttons
        .iter()
        .filter(|button| !before.buttons.contains(button))
        .map(|&button| (button, ButtonState::Pressed));
    let changes: Vec<_> = released.chain(pressed).collect();
    let mut buttons = world.resource_mut::<ButtonInput<MouseButton>>();
    buttons.clear();
    for &(button, state) in &changes {
        match state {
            ButtonState::Pressed => buttons.press(button),
            ButtonState::Released => buttons.release(button),
        }
    }
    for (button, state) in changes {
        world.write_message(MouseButtonInput {
            button,
            state,
            window: Entity::PLACEHOLDER,
        });
    }

    *world.resource_mut::<AccumulatedMouseScroll>() = match plan.scroll {
        Some((unit, delta)) => AccumulatedMouseScroll {
            unit,
            delta: Vec2::new(0.0, delta),
        },
        None => AccumulatedMouseScroll::default(),
    };
}

/// Whether a key is one of the digits the map takes while it is open.
fn is_digit(key: KeyCode) -> bool {
    matches!(
        key,
        KeyCode::Digit1 | KeyCode::Digit2 | KeyCode::Digit3 | KeyCode::Digit4 | KeyCode::Digit5
    )
}

/// Where the view shows the middle of the first stroke, as a share of the
/// frame; off it if there is none.
fn on_first_stroke(world: &World) -> Option<Vec2> {
    let strokes = strokes_of(world);
    let points = &strokes.first()?.1;
    let middle = points.first()?.midpoint(*points.last()?);
    Some(frame_share(world, middle))
}

/// Runs one scripted frame.
fn play(app: &mut App, plan: &Plan, before: &Plan) {
    let world = app.world_mut();
    if plan.scene != before.scene {
        world
            .resource_mut::<NextState<CutScene>>()
            .set(plan.scene.clone());
    }
    if plan.phase != before.phase {
        world
            .resource_mut::<NextState<InGamePhase>>()
            .set(plan.phase.clone());
    }
    if let Some(at) = plan.reveal {
        reveal(world, at);
    }
    if let Some(lines) = &plan.load_pins {
        load_pins(world, &lines.iter().map(String::as_str).collect::<Vec<_>>());
    }
    if let Some(lines) = &plan.load_strokes {
        load_strokes(world, &lines.iter().map(String::as_str).collect::<Vec<_>>());
    }
    let share = match plan.pointer {
        Pointer::Off => None,
        Pointer::At(share) => Some(share),
        Pointer::OnFirstStroke => on_first_stroke(world),
        Pointer::OnPin { index, by } => pins_of(world)
            .get(index)
            .map(|pin| frame_share(world, pin.0) + by),
    };
    point(world, share);
    apply_input(world, plan, before);
    world.insert_resource(TimeUpdateStrategy::ManualDuration(
        plan.clock.unwrap_or(FRAME),
    ));
    app.update();
}

// --- the rows ---

/// One frame of the trace, one CSV line.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    frame: usize,
    open: bool,
    typing: bool,
    zoom: f32,
    centre: Vec2,
    /// The sheet's left, top, width and height in percent, while open.
    sheet: Option<[f32; 4]>,
    /// The marker's left and top in percent, while open.
    marker: Option<[f32; 2]>,
    /// The fog image's hash, while open.
    fog: Option<u64>,
    pins: Vec<(Vec2, String)>,
    strokes: Vec<(u8, Vec<Vec2>)>,
    /// The pen's colour.
    pen: u8,
    /// The stroke in flight: its colour and world points.
    flight: Option<(u8, Vec<Vec2>)>,
    /// The note being typed.
    draft: Option<String>,
    /// What the line under the map says.
    hint: Hint,
    /// The ink's segments `[left %, top %, width px, height px, angle]`, while
    /// open.
    ink: Option<Vec<[f32; 5]>>,
    /// The pin nodes' anchors and widths, while open.
    pin_nodes: Option<Vec<(Vec2, f32)>>,
    /// The notes' fills, while open.
    notes: Option<Vec<NoteFill>>,
    /// The note label copies, while open.
    note_parts: Option<usize>,
    /// The ringed swatch.
    swatch: Option<usize>,
    /// What the game sees of the mouse buttons after the frame: `L`, `l`, `R`,
    /// `r` for pressed and just pressed, left then right.
    seen_mouse: String,
    /// What the game sees of the wheel after the frame.
    seen_scroll: f32,
    /// The keys the game sees pressed after the frame, sorted.
    seen_keys: String,
}

/// The line under the map.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hint {
    Map,
    Note,
    Full,
}

impl Hint {
    fn name(self) -> &'static str {
        match self {
            Hint::Map => "map",
            Hint::Note => "note",
            Hint::Full => "full",
        }
    }

    fn from_name(name: &str) -> Option<Hint> {
        [Hint::Map, Hint::Note, Hint::Full]
            .into_iter()
            .find(|hint| hint.name() == name)
    }
}

/// The fixture's first line.
const HEADER: &str = "frame,open,typing,zoom,centre_x,centre_y,sheet_left,sheet_top,sheet_width,sheet_height,marker_left,marker_top,fog,pins,strokes,pen,flight,draft,hint,ink,pin_nodes,notes,note_parts,swatch,seen_mouse,seen_scroll,seen_keys";

/// How many cells a line of the fixture has.
const COLUMNS: usize = 27;

/// A cell that has no value while the map is closed.
const NONE: &str = "-";

/// `N` numbers as cells, or `N` empty marks.
fn cells<const N: usize>(values: Option<[f32; N]>) -> impl Iterator<Item = String> {
    (0..N).map(move |at| values.map_or_else(|| NONE.into(), |values| values[at].to_string()))
}

/// The numbers in `cells`, or `None` where they are marked empty.
fn numbers<const N: usize>(cells: &[&str]) -> Option<Option<[f32; N]>> {
    if cells.iter().all(|cell| *cell == NONE) {
        return Some(None);
    }
    let parsed: Vec<f32> = cells
        .iter()
        .map(|cell| cell.parse().ok())
        .collect::<Option<_>>()?;
    parsed.try_into().ok().map(Some)
}

/// A pin as its cell writes it: `x z note`.
fn parse_pin(text: &str) -> Option<(Vec2, String)> {
    let mut parts = text.splitn(3, ' ');
    let at = Vec2::new(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    Some((at, parts.next()?.to_string()))
}

/// A stroke as its cell writes it: `colour x z x z ...`.
fn stroke_cell((colour, points): &(u8, Vec<Vec2>)) -> String {
    let points: String = points
        .iter()
        .map(|at| format!(" {} {}", at.x, at.y))
        .collect();
    format!("{colour}{points}")
}

/// The stroke a cell writes: `colour x z x z ...`.
fn parse_stroke(text: &str) -> Option<(u8, Vec<Vec2>)> {
    let mut parts = text.split(' ');
    let colour = parts.next()?.parse().ok()?;
    let values: Vec<f32> = parts.map(|part| part.parse().ok()).collect::<Option<_>>()?;
    let (points, rest) = values.as_chunks::<2>();
    rest.is_empty().then(|| {
        (
            colour,
            points.iter().map(|&p| Vec2::from_array(p)).collect(),
        )
    })
}

/// The items of a `;`-joined cell.
fn items<T>(cell: &str, parse: fn(&str) -> Option<T>) -> Option<Vec<T>> {
    cell.split(';')
        .filter(|item| !item.is_empty())
        .map(parse)
        .collect()
}

/// The items of a `;`-joined cell that has no value while the map is closed.
fn open_items<T>(cell: &str, parse: fn(&str) -> Option<T>) -> Option<Option<Vec<T>>> {
    if cell == NONE {
        return Some(None);
    }
    items(cell, parse).map(Some)
}

/// The cell of a list that has no value while the map is closed.
fn open_cell<T>(list: &Option<Vec<T>>, write: impl Fn(&T) -> String) -> String {
    list.as_ref().map_or_else(
        || NONE.into(),
        |list| list.iter().map(write).collect::<Vec<_>>().join(";"),
    )
}

/// A cell that is `-` for no text.
fn text_cell(text: &str) -> String {
    if text.is_empty() {
        NONE.into()
    } else {
        text.into()
    }
}

/// The text of a cell written by [`text_cell`].
fn untext(cell: &str) -> String {
    if cell == NONE {
        String::new()
    } else {
        cell.into()
    }
}

/// An ink segment as its cell reads it: `left top width height angle`.
fn parse_ink(text: &str) -> Option<[f32; 5]> {
    let values: Vec<f32> = text
        .split(' ')
        .map(|part| part.parse().ok())
        .collect::<Option<_>>()?;
    values.try_into().ok()
}

/// A pin node as its cell writes it: `x z width`.
fn parse_pin_node(text: &str) -> Option<(Vec2, f32)> {
    let mut parts = text.split(' ');
    let at = Vec2::new(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    let size = parts.next()?.parse().ok()?;
    parts.next().is_none().then_some((at, size))
}

/// A note's fill as its cell writes it: `x y shown width text`.
fn parse_note(text: &str) -> Option<NoteFill> {
    let mut parts = text.splitn(5, ' ');
    let at = Vec2::new(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?);
    let shown = parts.next()? == "1";
    let width = parts.next()?.parse().ok()?;
    Some((parts.next()?.to_string(), at, shown, width))
}

impl Row {
    /// The row as its CSV line; floats with `{}`, which round-trips.
    fn csv(&self) -> String {
        let pins: Vec<String> = self
            .pins
            .iter()
            .map(|(at, note)| format!("{} {} {note}", at.x, at.y))
            .collect();
        let strokes: Vec<String> = self.strokes.iter().map(stroke_cell).collect();
        let mut line = vec![
            self.frame.to_string(),
            u8::from(self.open).to_string(),
            u8::from(self.typing).to_string(),
            self.zoom.to_string(),
            self.centre.x.to_string(),
            self.centre.y.to_string(),
        ];
        line.extend(cells(self.sheet));
        line.extend(cells(self.marker));
        line.push(
            self.fog
                .map_or_else(|| NONE.into(), |hash| format!("{hash:016x}")),
        );
        line.push(pins.join(";"));
        line.push(strokes.join(";"));
        line.push(self.pen.to_string());
        line.push(
            self.flight
                .as_ref()
                .map_or_else(|| NONE.into(), stroke_cell),
        );
        line.push(self.draft.clone().unwrap_or_else(|| NONE.into()));
        line.push(self.hint.name().into());
        line.push(open_cell(&self.ink, |ink| {
            ink.map(|value| value.to_string()).join(" ")
        }));
        line.push(open_cell(&self.pin_nodes, |(at, size)| {
            format!("{} {} {size}", at.x, at.y)
        }));
        line.push(open_cell(&self.notes, |(text, at, shown, width)| {
            format!("{} {} {} {width} {text}", at.x, at.y, u8::from(*shown))
        }));
        line.push(
            self.note_parts
                .map_or_else(|| NONE.into(), |parts| parts.to_string()),
        );
        line.push(
            self.swatch
                .map_or_else(|| NONE.into(), |swatch| swatch.to_string()),
        );
        line.push(text_cell(&self.seen_mouse));
        line.push(self.seen_scroll.to_string());
        line.push(text_cell(&self.seen_keys));
        line.join(",")
    }

    /// The row a CSV line names, or `None` for a malformed one.
    fn from_csv(line: &str) -> Option<Row> {
        let cells: Vec<&str> = line.split(',').collect();
        if cells.len() != COLUMNS {
            return None;
        }
        let fog = match cells[12] {
            NONE => None,
            hex => Some(u64::from_str_radix(hex, 16).ok()?),
        };
        Some(Row {
            frame: cells[0].parse().ok()?,
            open: cells[1] == "1",
            typing: cells[2] == "1",
            zoom: cells[3].parse().ok()?,
            centre: Vec2::new(cells[4].parse().ok()?, cells[5].parse().ok()?),
            sheet: numbers(&cells[6..10])?,
            marker: numbers(&cells[10..12])?,
            fog,
            pins: items(cells[13], parse_pin)?,
            strokes: items(cells[14], parse_stroke)?,
            pen: cells[15].parse().ok()?,
            flight: match cells[16] {
                NONE => None,
                cell => Some(parse_stroke(cell)?),
            },
            draft: (cells[17] != NONE).then(|| cells[17].to_string()),
            hint: Hint::from_name(cells[18])?,
            ink: open_items(cells[19], parse_ink)?,
            pin_nodes: open_items(cells[20], parse_pin_node)?,
            notes: open_items(cells[21], parse_note)?,
            note_parts: match cells[22] {
                NONE => None,
                cell => Some(cell.parse().ok()?),
            },
            swatch: match cells[23] {
                NONE => None,
                cell => Some(cell.parse().ok()?),
            },
            seen_mouse: untext(cells[24]),
            seen_scroll: cells[25].parse().ok()?,
            seen_keys: untext(cells[26]),
        })
    }
}

/// FNV-1a, 64 bit.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// The state after `frame` ran.
fn row(world: &mut World, frame: usize) -> Row {
    let open = open_state(world);
    let (zoom, centre) = view_of(world);
    let sheet = open.then(|| {
        let node = sheet_node(world);
        [node.left, node.top, node.width, node.height].map(percent)
    });
    let marker = open.then(|| {
        let mut markers = world.query_filtered::<&Node, With<MapStalker>>();
        let node = markers.single(world).expect("the map's marker");
        [node.left, node.top].map(percent)
    });
    let fog = open
        .then(|| fog_bytes(world))
        .flatten()
        .map(|data| fnv1a(&data));
    let (pen, flight) = pen_of(world);
    let (seen_mouse, seen_scroll, seen_keys) = seen_by_the_game(world);
    Row {
        frame,
        open,
        typing: typing_of(world),
        zoom,
        centre,
        sheet,
        marker,
        fog,
        pins: pins_of(world),
        strokes: strokes_of(world),
        pen,
        flight,
        draft: draft_of(world),
        hint: hint_of(world),
        ink: open.then(|| ink_nodes(world)),
        pin_nodes: open.then(|| pin_nodes(world)),
        notes: open.then(|| note_fills(world)),
        note_parts: open.then(|| note_parts(world)),
        swatch: ringed_swatch(world),
        seen_mouse,
        seen_scroll,
        seen_keys,
    }
}

/// What the game's own systems would see of the mouse and the keys after the
/// frame: the buttons (`L`, `l`, `R`, `r`), the wheel and the keys pressed.
fn seen_by_the_game(world: &World) -> (String, f32, String) {
    let mouse = world.resource::<ButtonInput<MouseButton>>();
    let seen_mouse = [
        ('L', mouse.pressed(MouseButton::Left)),
        ('l', mouse.just_pressed(MouseButton::Left)),
        ('R', mouse.pressed(MouseButton::Right)),
        ('r', mouse.just_pressed(MouseButton::Right)),
    ]
    .into_iter()
    .filter_map(|(letter, seen)| seen.then_some(letter))
    .collect();
    let keys = world.resource::<ButtonInput<KeyCode>>();
    let mut names: Vec<String> = keys
        .get_pressed()
        .chain(keys.get_just_pressed())
        .map(|key| format!("{key:?}"))
        .collect();
    names.sort();
    names.dedup();
    (
        seen_mouse,
        world.resource::<AccumulatedMouseScroll>().delta.y,
        names.join(" "),
    )
}

/// Runs the script and returns its rows and the phase boundaries.
fn recording() -> (Vec<Row>, Vec<(&'static str, usize)>) {
    let mut app = map_app();
    let script = script();
    let mut rows = Vec::with_capacity(script.frames.len());
    let mut before = Plan::default();
    for (frame, plan) in script.frames.iter().enumerate() {
        play(&mut app, plan, &before);
        rows.push(row(app.world_mut(), frame));
        before = plan.clone();
    }
    (rows, script.phases)
}

/// The trace: one row a frame.
fn trace() -> Vec<Row> {
    recording().0
}

/// Compares a replayed row with the recording: `open`, `typing`, the fog and
/// the notes exactly, the view to 1e-6, the percents to 1e-4 and the pins' and
/// strokes' coordinates to 1e-3 m.
fn compare(golden: &Row, replayed: &Row) -> Result<(), String> {
    let frame = replayed.frame;
    same(frame, "frame", &golden.frame, &replayed.frame)?;
    same(frame, "open", &golden.open, &replayed.open)?;
    same(frame, "typing", &golden.typing, &replayed.typing)?;
    same(frame, "fog", &golden.fog, &replayed.fog)?;
    near(
        frame,
        "view",
        &[golden.zoom, golden.centre.x, golden.centre.y],
        &[replayed.zoom, replayed.centre.x, replayed.centre.y],
        1e-6,
    )?;
    for (name, old, new) in [
        (
            "sheet",
            golden.sheet.map(Vec::from),
            replayed.sheet.map(Vec::from),
        ),
        (
            "marker",
            golden.marker.map(Vec::from),
            replayed.marker.map(Vec::from),
        ),
    ] {
        same(frame, name, &old.is_some(), &new.is_some())?;
        near(
            frame,
            name,
            &old.unwrap_or_default(),
            &new.unwrap_or_default(),
            1e-4,
        )?;
    }
    let notes = |row: &Row| -> Vec<String> { row.pins.iter().map(|pin| pin.1.clone()).collect() };
    same(frame, "notes", &notes(golden), &notes(replayed))?;
    let pins =
        |row: &Row| -> Vec<f32> { row.pins.iter().flat_map(|pin| pin.0.to_array()).collect() };
    near(frame, "pins", &pins(golden), &pins(replayed), 1e-3)?;
    let inks = |row: &Row| -> Vec<(u8, usize)> {
        row.strokes
            .iter()
            .map(|(colour, points)| (*colour, points.len()))
            .collect()
    };
    same(frame, "strokes", &inks(golden), &inks(replayed))?;
    let points = |row: &Row| -> Vec<f32> {
        row.strokes
            .iter()
            .flat_map(|(_, points)| points.iter().flat_map(|at| at.to_array()))
            .collect()
    };
    near(
        frame,
        "stroke points",
        &points(golden),
        &points(replayed),
        1e-3,
    )?;
    compare_drawn(golden, replayed)
}

/// Compares what the pins, notes, pen and swatches look like and what the game
/// sees: the colour, the note, the hint, the counts, the notes' texts and
/// shown flags and the seen input exactly; the stroke in flight and the pins'
/// places to 1e-3 m, the ink's left and top to 1e-4 percent, its sizes and the
/// notes' places and widths to 1e-3 px and the ink's angles to 1e-3 rad.
fn compare_drawn(golden: &Row, replayed: &Row) -> Result<(), String> {
    let frame = replayed.frame;
    same(frame, "pen", &golden.pen, &replayed.pen)?;
    same(frame, "draft", &golden.draft, &replayed.draft)?;
    same(frame, "hint", &golden.hint, &replayed.hint)?;
    same(
        frame,
        "note parts",
        &golden.note_parts,
        &replayed.note_parts,
    )?;
    same(frame, "swatch", &golden.swatch, &replayed.swatch)?;
    same(
        frame,
        "seen mouse",
        &golden.seen_mouse,
        &replayed.seen_mouse,
    )?;
    same(
        frame,
        "seen scroll",
        &golden.seen_scroll,
        &replayed.seen_scroll,
    )?;
    same(frame, "seen keys", &golden.seen_keys, &replayed.seen_keys)?;
    let flight = |row: &Row| {
        row.flight
            .as_ref()
            .map(|(colour, points)| (*colour, points.len()))
    };
    same(frame, "flight", &flight(golden), &flight(replayed))?;
    let flown = |row: &Row| -> Vec<f32> {
        row.flight
            .iter()
            .flat_map(|(_, points)| points.iter().flat_map(|at| at.to_array()))
            .collect()
    };
    near(
        frame,
        "flight points",
        &flown(golden),
        &flown(replayed),
        1e-3,
    )?;
    compare_nodes(golden, replayed)
}

/// Compares the ink, the pin nodes and the notes' fills: their counts exactly
/// and their numbers to the tolerances of [`compare_drawn`].
fn compare_nodes(golden: &Row, replayed: &Row) -> Result<(), String> {
    let frame = replayed.frame;
    let (old, new) = (golden.ink.as_deref(), replayed.ink.as_deref());
    same(frame, "ink", &old.map(<[_]>::len), &new.map(<[_]>::len))?;
    for (old, new) in old.unwrap_or_default().iter().zip(new.unwrap_or_default()) {
        near(frame, "ink place", &old[..2], &new[..2], 1e-4)?;
        near(frame, "ink size", &old[2..4], &new[2..4], 1e-3)?;
        let turn = (old[4] - new[4]).rem_euclid(std::f32::consts::TAU);
        // A leftward segment may read pi or -pi.
        let turn = if turn > std::f32::consts::PI {
            turn - std::f32::consts::TAU
        } else {
            turn
        };
        near(frame, "ink angle", &[turn], &[0.0], 1e-3)?;
    }
    same(
        frame,
        "pin nodes",
        &golden.pin_nodes.as_ref().map(Vec::len),
        &replayed.pin_nodes.as_ref().map(Vec::len),
    )?;
    let sheet = |row: &Row| -> Vec<f32> {
        row.pin_nodes
            .iter()
            .flatten()
            .flat_map(|(at, size)| [at.x, at.y, *size])
            .collect()
    };
    near(frame, "pin nodes", &sheet(golden), &sheet(replayed), 1e-3)?;
    let notes = |row: &Row| -> Vec<(String, bool)> {
        row.notes
            .iter()
            .flatten()
            .map(|(text, _, shown, _)| (text.clone(), *shown))
            .collect()
    };
    same(frame, "note fills", &notes(golden), &notes(replayed))?;
    let places = |row: &Row| -> Vec<f32> {
        row.notes
            .iter()
            .flatten()
            .flat_map(|(_, at, _, width)| [at.x, at.y, *width])
            .collect()
    };
    near(
        frame,
        "note places",
        &places(golden),
        &places(replayed),
        1e-3,
    )
}

/// Whether a column is the recording's, naming it and the frame if not.
fn same<T: PartialEq + std::fmt::Debug>(
    frame: usize,
    what: &str,
    old: &T,
    new: &T,
) -> Result<(), String> {
    if old != new {
        return Err(format!(
            "frame {frame}: {what} is {new:?} where the recording has {old:?}"
        ));
    }
    Ok(())
}

/// As [`same`], for numbers that may differ by `tolerance`.
fn near(frame: usize, what: &str, old: &[f32], new: &[f32], tolerance: f32) -> Result<(), String> {
    let close = old.len() == new.len()
        && old
            .iter()
            .zip(new)
            .all(|(old, new)| (old - new).abs() <= tolerance);
    if !close {
        return Err(format!(
            "frame {frame}: {what} is {new:?} where the recording has {old:?} \
             (tolerance {tolerance})"
        ));
    }
    Ok(())
}

// --- the tests ---

/// Prints the fixture: the header and every row, each on a `TRACE map` line
/// for the controller's `grep` and `cut`, then the phase boundaries.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_map_trace() {
    let (rows, phases) = recording();
    // The harness may have left its own words on the line.
    println!();
    println!("TRACE map {HEADER}");
    for row in &rows {
        println!("TRACE map {}", row.csv());
    }
    println!("TRACE map-frames {}", rows.len());
    for (name, first) in phases {
        println!("TRACE map-steps {name} {first}");
    }
}

/// The script does what it says: a trace in which a click missed would compare
/// equal and prove nothing.
#[test]
fn the_map_script_reaches_what_it_scripts() {
    let (rows, phases) = recording();
    let first = |name: &str| {
        phases
            .iter()
            .find(|phase| phase.0 == name)
            .expect("a phase of the script")
            .1
    };
    let last_of = |next: &str| &rows[first(next) - 1];
    assert_eq!(rows.len(), FRAMES);
    assert_eq!(first("swatch"), FIRST_FRAMES);
    assert!(!last_of("open").open && last_of("wheel").open);
    let pinned = last_of("drag");
    assert!(!pinned.typing);
    let notes: Vec<&str> = pinned.pins.iter().map(|pin| pin.1.as_str()).collect();
    assert_eq!(notes, ["ab", "x"]);
    assert_ne!(last_of("pen").pins[0].0, pinned.pins[0].0, "the pin moved");
    assert_eq!(last_of("rub").strokes.len(), 2);
    assert_eq!(rows[first("rub")].strokes.len(), 1, "rubbed out");
    assert!(!rows[first("rub")].typing, "no note over the stroke");
    assert!(last_of("survey").strokes.is_empty(), "undone");
    assert_ne!(
        last_of("survey").fog,
        last_of("reopen").fog,
        "the fog lifts"
    );
    assert!(!rows[first("reopen")].open && last_of("scene").open);
    assert!(
        rows[first("scene")..first("pause")]
            .iter()
            .all(|row| !row.open)
    );
    assert!(
        rows[first("pause")..first("swatch")]
            .iter()
            .all(|row| row.open)
    );
    let begins = first("swatch");
    assert!(rows[begins - 1].pins.len() == 2 && rows[begins - 1].strokes.is_empty());
    new_phases_reach_what_they_script(&rows, first);
    for row in &rows {
        assert_eq!(Row::from_csv(&row.csv()).as_ref(), Some(row));
    }
}

/// The strokes' points all told.
fn points_kept(row: &Row) -> usize {
    row.strokes.iter().map(|(_, points)| points.len()).sum()
}

/// Whether the game sees `key` pressed after the frame.
fn sees(row: &Row, key: &str) -> bool {
    row.seen_keys.split(' ').any(|seen| seen == key)
}

/// The colours, the keys, the window, the edge and the caps, each as the
/// script says it goes. The offsets count the frames of each phase's script.
fn new_phases_reach_what_they_script(rows: &[Row], first: impl Fn(&str) -> usize) {
    // What the drawing says is what the state holds: a pin node and nine
    // label copies for each pin and the note being typed.
    for row in rows.iter().filter(|row| row.open) {
        let shown = row.pins.len() + usize::from(row.draft.is_some());
        assert_eq!(
            row.pin_nodes.as_ref().map(Vec::len),
            Some(shown),
            "{}",
            row.frame
        );
        assert_eq!(row.note_parts, Some(9 * shown), "{}", row.frame);
    }

    // The swatch click and Digit2 pick the colours 3 and 1; the game sees no Digit2.
    let colours = &rows[first("swatch")..first("digits")];
    assert!(colours.iter().any(|row| row.swatch == Some(3)));
    assert!(
        colours
            .iter()
            .any(|row| row.pen == 3 && row.flight.as_ref().is_some_and(|f| f.0 == 3))
    );
    assert!(colours.iter().all(|row| !sees(row, "Digit2")));
    let strokes = &rows[first("digits") - 1].strokes;
    assert_eq!(
        strokes.iter().map(|stroke| stroke.0).collect::<Vec<_>>(),
        [3, 1]
    );
    assert!(strokes.iter().all(|stroke| stroke.1.len() >= 2));
    assert_eq!(rows[first("digits") - 1].pen, 1);

    // Digit5 takes colour 4 and is hidden while it is held (the press, the
    // map closing, five repeats and the release: eight frames); the same key
    // on the closed map is the game's.
    let digits = first("digits");
    assert_eq!((rows[digits].pen, rows[digits].swatch), (4, Some(4)));
    assert!(rows[digits + 1..digits + 8].iter().any(|row| !row.open));
    assert!(
        rows[digits..digits + 8]
            .iter()
            .all(|row| !sees(row, "Digit5"))
    );
    assert!(!rows[digits + 8].open && sees(&rows[digits + 8], "Digit5"));
    assert!(rows[first("note-keys") - 1].open && rows[first("note-keys") - 1].pen == 4);

    // The note's keys are the note's: wgmi1, then wgmi, no pin for Escape, no
    // undo, and the game sees none of them.
    let notes = &rows[first("note-keys")..first("note-over-stroke")];
    assert!(
        notes
            .iter()
            .any(|row| row.draft.as_deref() == Some("wgmi1"))
    );
    assert!(notes.iter().any(|row| row.draft.as_deref() == Some("wgmi")));
    assert!(
        notes
            .iter()
            .all(|row| row.seen_keys.is_empty() && row.strokes.len() == 2)
    );
    assert!(
        rows[first("note-keys") + 1..]
            .iter()
            .all(|row| !row.typing || row.seen_keys.is_empty())
    );
    let kept: Vec<&str> = notes[notes.len() - 1]
        .pins
        .iter()
        .map(|pin| pin.1.as_str())
        .collect();
    assert_eq!(kept, ["ab", "x", "q"]);

    // A note opened over the stroke in flight keeps it and holds the pen: the
    // button, held on, draws nothing, and Enter keeps an empty note.
    let over = &rows[first("note-over-stroke")..first("window")];
    assert!(over.iter().any(|row| row.flight.is_some()));
    let opened = over
        .iter()
        .position(|row| row.typing)
        .expect("a note opens");
    assert!(over[opened].flight.is_none() && over[opened].strokes.len() == 3);
    assert_eq!(
        (over[opened].draft.as_deref(), over[opened].hint),
        (Some(""), Hint::Note)
    );
    assert!(
        over[opened..]
            .iter()
            .all(|row| row.flight.is_none() && row.strokes.len() == 3)
    );
    let last = &over[over.len() - 1];
    assert!(!last.typing && last.hint == Hint::Map);
    let kept: Vec<&str> = last.pins.iter().map(|pin| pin.1.as_str()).collect();
    assert_eq!(kept, ["ab", "x", "q", ""]);

    // The cursor leaving the window ends the stroke (a 4th, kept) and the lost
    // focus ends the pin's drag; the held button does neither again.
    let window = first("window");
    assert!(rows[window + 3].flight.is_some() && rows[window + 3].strokes.len() == 3);
    assert!(rows[window + 4].flight.is_none() && rows[window + 4].strokes.len() == 4);
    assert!(
        rows[window..first("edge")]
            .iter()
            .all(|row| (3..=4).contains(&row.strokes.len()))
    );
    assert_eq!(rows[window + 8].strokes.len(), 4);
    assert_ne!(
        rows[window + 9].pins[2].0,
        rows[window + 12].pins[2].0,
        "the pin follows"
    );
    assert_eq!(
        rows[window + 12].pins[2].0,
        rows[window + 17].pins[2].0,
        "and stops"
    );

    // The whole world: the stroke ends where the pointer leaves the sheet (at
    // the sixth step), the pin dragged into the bars rests on the sheet's
    // east-most edge, and the wheel zooms back in.
    let edge = first("edge");
    assert!((rows[edge].zoom - ZOOM_MIN).abs() < 1e-6);
    assert!(rows[edge + 9].flight.is_some() && rows[edge + 10].flight.is_none());
    assert_eq!(rows[edge + 15].strokes.len(), 5);
    assert!((rows[edge + 21].pins[2].0.x - 1728.0).abs() < 1e-2);
    assert!((rows[edge + 25].zoom - ZOOM_MAX).abs() < 1e-6);

    // The caps: 63 pins and 4,094 points loaded, the 64th pin and the hint
    // that says so, no note for a 65th, the stroke ended at 4,096 points, no
    // second stroke, the undo.
    let full = first("full");
    assert_eq!(
        (rows[full].pins.len(), points_kept(&rows[full])),
        (63, 4094)
    );
    assert_eq!(rows[full + 3].hint, Hint::Map);
    assert!(rows[full + 4].typing && rows[full + 4].hint == Hint::Note);
    assert_eq!(
        (rows[full + 5].pins.len(), rows[full + 5].hint),
        (64, Hint::Full)
    );
    assert!(
        rows[full + 5..full + 11]
            .iter()
            .all(|row| !row.typing && row.pins.len() == 64)
    );
    assert_eq!(
        (rows[full + 12].strokes.len(), points_kept(&rows[full + 12])),
        (17, 4096)
    );
    assert!(rows[full + 12].flight.is_none());
    assert!(
        rows[full + 12..full + 35]
            .iter()
            .all(|row| row.flight.is_none() && points_kept(row) == 4096)
    );
    assert_eq!(rows[full + 35].strokes.len(), 16);

    // M and Backspace in one frame: the map closes and no stroke is undone.
    let close = first("undo-close");
    assert!(!rows[close].open && rows[close].strokes.len() == 16);
    assert!(rows[close + 2].open && rows[rows.len() - 1].open);
    assert!(rows[close..].iter().all(|row| row.strokes.len() == 16));
}

/// Today's map against the committed recording: a second run of the same code
/// must match it, and the `gt_map` swap must stay within [`compare`]'s
/// tolerances.
#[test]
fn map_trace_matches_the_fixture() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/map_trace.csv");
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no map trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_map swap\" --nocapture --ignored \
             record_map_trace\n\
             grep -h '^TRACE map ' <job log> | cut -d' ' -f3- > tests/fixtures/map_trace.csv"
        )
    });
    let mut lines = text.lines().filter(|line| !line.is_empty());
    assert_eq!(lines.next(), Some(HEADER), "the header line, at {path}");
    let recorded: Vec<Row> = lines
        .map(|line| {
            Row::from_csv(line).unwrap_or_else(|| panic!("a malformed map trace row: {line:?}"))
        })
        .collect();
    let replayed = trace();
    assert_eq!(
        recorded.len(),
        replayed.len(),
        "frames replayed against the recording at {path}"
    );
    for (golden, replayed) in recorded.iter().zip(&replayed) {
        if let Err(difference) = compare(golden, replayed) {
            panic!("map trace differs from {path}: {difference}");
        }
    }
}
