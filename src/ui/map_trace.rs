//! A golden trace of the M map, recorded on today's code before the `gt_map`
//! swap and compared frame by frame after it.
//!
//! [`recording`] drives the game's real UI (`hud_app`: `UiPlugin` with the
//! map's wiring) through a scripted session of inputs and records one [`Row`]
//! per frame: whether the map is open and a note typed, the view, the sheet's
//! and the marker's places, a hash of the fog's bytes, the pins and the
//! strokes. The script covers the closed map's arrows, the toggle, the wheel,
//! the slide, pins and notes, a pin drag, the pen, rubbing out and undo, the
//! survey growing, closing and reopening, a cut scene and a pause.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline" --nocapture --ignored record_map_trace
//! grep -h '^TRACE map ' <job log> | cut -d' ' -f3- > tests/fixtures/map_trace.csv
//! ```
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
use gt_map::{FullMapFrame, FullMapOpen, FullMapView, MapFogLayer, SheetLayer};

use super::map::MapStalker;
use super::map_pins::MapDraft;
use crate::player::Player;
use crate::states::{CutScene, InGamePhase};
use crate::world::{
    Explored, MAP_SIZE, MapMarks, MapStrokes, SHEET_SIZE, SURVEY_RANGE, SitesFound, new_survey,
    sheet_pixel,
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
fn open_state(world: &mut World) -> bool {
    world.contains_resource::<FullMapOpen>()
}

/// The view: the zoom, and the sheet's share at the frame's middle.
fn view_of(world: &mut World) -> (f32, Vec2) {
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
        let mut plan = plan.clone();
        plan.buttons.push(MouseButton::Right);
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

/// The scripted session, 315 frames long.
fn script() -> Script {
    let mut script = Script::default();
    opening(&mut script);
    marking(&mut script);
    closing(&mut script);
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

/// What the keyboard says for the script's typing keys: the key and its text.
fn typed(code: KeyCode) -> (Key, Option<&'static str>) {
    let letter = match code {
        KeyCode::KeyA => "a",
        KeyCode::KeyB => "b",
        KeyCode::KeyM => "m",
        KeyCode::KeyX => "x",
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
    let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
    keys.clear();
    for &key in before.keys.iter().filter(|key| !plan.keys.contains(key)) {
        keys.release(key);
    }
    for &key in new_keys.clone() {
        keys.press(key);
    }
    for &key_code in new_keys {
        let (logical_key, text) = typed(key_code);
        world.write_message(KeyboardInput {
            key_code,
            logical_key,
            state: ButtonState::Pressed,
            text: text.map(Into::into),
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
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

/// Where the view shows the middle of the first stroke, as a share of the
/// frame; off it if there is none.
fn on_first_stroke(world: &mut World) -> Option<Vec2> {
    let (zoom, centre) = view_of(world);
    let points = &world.resource::<MapStrokes>().strokes().first()?.points;
    let middle = points.first()?.midpoint(*points.last()?);
    let share = sheet_pixel(middle) / SHEET_SIZE;
    Some((share - centre) * zoom / (MAP_SIZE / SHEET_SIZE) + 0.5)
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
    let share = match plan.pointer {
        Pointer::Off => None,
        Pointer::At(share) => Some(share),
        Pointer::OnFirstStroke => on_first_stroke(world),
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
}

/// The fixture's first line.
const HEADER: &str = "frame,open,typing,zoom,centre_x,centre_y,sheet_left,sheet_top,sheet_width,sheet_height,marker_left,marker_top,fog,pins,strokes";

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

impl Row {
    /// The row as its CSV line; floats with `{}`, which round-trips.
    fn csv(&self) -> String {
        let pins: Vec<String> = self
            .pins
            .iter()
            .map(|(at, note)| format!("{} {} {note}", at.x, at.y))
            .collect();
        let strokes: Vec<String> = self
            .strokes
            .iter()
            .map(|(colour, points)| {
                let points: String = points
                    .iter()
                    .map(|at| format!(" {} {}", at.x, at.y))
                    .collect();
                format!("{colour}{points}")
            })
            .collect();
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
        line.join(",")
    }

    /// The row a CSV line names, or `None` for a malformed one.
    fn from_csv(line: &str) -> Option<Row> {
        let cells: Vec<&str> = line.split(',').collect();
        if cells.len() != 15 {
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
        })
    }
}

/// FNV-1a, 64 bit.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

/// A node's length that the map writes in percent.
fn percent(value: Val) -> f32 {
    match value {
        Val::Percent(percent) => percent,
        other => panic!("the open map places in percent, not {other:?}"),
    }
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
    Row {
        frame,
        open,
        typing: world.resource::<MapDraft>().typing(),
        zoom,
        centre,
        sheet,
        marker,
        fog,
        pins: world
            .resource::<MapMarks>()
            .marks()
            .iter()
            .map(|mark| (mark.at, mark.note.clone()))
            .collect(),
        strokes: world
            .resource::<MapStrokes>()
            .strokes()
            .iter()
            .map(|stroke| (stroke.colour, stroke.points.clone()))
            .collect(),
    }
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
    assert_eq!(rows.len(), 315);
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
    assert!(rows[first("pause")..].iter().all(|row| row.open));
    for row in &rows {
        assert_eq!(Row::from_csv(&row.csv()).as_ref(), Some(row));
    }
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
