//! A golden trace of the tactical camera, recorded on today's code before the
//! `gt_camera` swap and compared frame by frame after it.
//!
//! [`recording`] drives the game's real camera — `add_camera`'s rig, its roam
//! and its ground clearance, registered exactly as `PlayerPlugin` registers
//! them — through a scripted session and
//! records one [`Row`] per frame: the orbit's yaw, pitch and distance, the roam
//! point, the cursor (grab mode and visibility, exactly as the code leaves
//! them), the placed camera and the ears. The script covers every input the
//! camera has: the wheel's lines and pixels, a right drag with its press frame,
//! a middle drag, both buttons at once, Shift on a right drag, arrows with the
//! pointer in the window's edge, the map open and closed, a cut scene, a pause,
//! the roam (P) and the recall (C), a seated turn (the vehicle assist) and a
//! reset. Red walks a fixed line throughout, so the follow lag and the ground
//! clearance show.
//!
//! The controller records the fixture (see the report for the commands):
//!
//! ```text
//! pwq test --single "golden baseline" --nocapture --ignored record_camera_trace
//! grep -h '^TRACE camera ' <job log> | cut -d' ' -f3- > tests/fixtures/camera_trace.csv
//! ```
//!
//! and compares it with `pwq test camera_trace_matches_the_fixture`. Nothing
//! outside this file and that fixture changes: the script, [`Row`], the CSV
//! form and the comparison stay put when Task 5 rewires the camera, and only
//! [`camera_app`] and [`act`] are ported.

use std::f32::consts::PI;
use std::time::Duration;

use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use bevy::window::{CursorOptions, PrimaryWindow, WindowResolution};

use super::Player;
use super::camera::{
    Ears, LOOK_HEIGHT, OrbitCamera, OrbitView, ViewRoam, add_camera, reset_heading,
    stalker_controls, stalker_orbit, stalker_view,
};
use super::vehicle::Driving;
use crate::states::{AppState, CutScene, InGamePhase};
use crate::ui::MapOverlay;
use crate::world::{BASE, Terrain};

/// The frame the script runs at, the game's 1/60 s.
const FRAME: Duration = Duration::from_nanos(16_666_667);
/// Metres a second Red walks under the camera, so the follow lag shows.
const RED_SPEED: f32 = 1.5;
/// The reset's teleport, in metres.
const RESET_JUMP: f32 = 30.0;
/// Where the pointer rests while the script does not move it: the window's
/// middle, out of the edge's reach.
const POINTER: Vec2 = Vec2::new(640.0, 360.0);

/// One frame of the trace, one CSV line: the orbit, the roam, the cursor, the
/// camera and the ears after that frame.
#[derive(Clone, Debug, PartialEq)]
struct Row {
    frame: usize,
    yaw: f32,
    pitch: f32,
    distance: f32,
    /// The roam's ground point, empty while the view follows the stalker.
    roam: Option<Vec2>,
    /// The window's grab mode by name.
    grab: String,
    visible: bool,
    eye: Vec3,
    rotation: Quat,
    ears: Vec3,
}

/// The fixture's first line.
const HEADER: &str = "frame,yaw,pitch,distance,roam_x,roam_z,grab,visible,eye_x,eye_y,eye_z,rot_x,rot_y,rot_z,rot_w,ears_x,ears_y,ears_z";

impl Row {
    /// The row as its CSV line; floats with `{}`, which round-trips.
    fn csv(&self) -> String {
        let (roam_x, roam_z) = match self.roam {
            Some(at) => (at.x.to_string(), at.y.to_string()),
            None => (String::new(), String::new()),
        };
        [
            self.frame.to_string(),
            self.yaw.to_string(),
            self.pitch.to_string(),
            self.distance.to_string(),
            roam_x,
            roam_z,
            self.grab.clone(),
            self.visible.to_string(),
            self.eye.x.to_string(),
            self.eye.y.to_string(),
            self.eye.z.to_string(),
            self.rotation.x.to_string(),
            self.rotation.y.to_string(),
            self.rotation.z.to_string(),
            self.rotation.w.to_string(),
            self.ears.x.to_string(),
            self.ears.y.to_string(),
            self.ears.z.to_string(),
        ]
        .join(",")
    }

    /// The row a CSV line names, or `None` for a malformed one.
    fn from_csv(line: &str) -> Option<Row> {
        let cells: Vec<&str> = line.split(',').collect();
        if cells.len() != 18 {
            return None;
        }
        let number = |at: usize| -> Option<f32> { cells[at].parse().ok() };
        let roam = match (cells[4], cells[5]) {
            ("", "") => None,
            (x, z) => Some(Vec2::new(x.parse().ok()?, z.parse().ok()?)),
        };
        Some(Row {
            frame: cells[0].parse().ok()?,
            yaw: number(1)?,
            pitch: number(2)?,
            distance: number(3)?,
            roam,
            grab: cells[6].to_string(),
            visible: cells[7].parse().ok()?,
            eye: Vec3::new(number(8)?, number(9)?, number(10)?),
            rotation: Quat::from_xyzw(number(11)?, number(12)?, number(13)?, number(14)?),
            ears: Vec3::new(number(15)?, number(16)?, number(17)?),
        })
    }
}

/// One frame of the script: the input the game reads before its update, and
/// the states the frame runs in.
#[derive(Clone, Default)]
struct Plan {
    /// Keys held through the frame.
    keys: Vec<KeyCode>,
    /// Keys pressed for this frame only.
    taps: Vec<KeyCode>,
    /// Mouse buttons held through the frame.
    buttons: Vec<MouseButton>,
    /// The frame's accumulated mouse motion.
    motion: Vec2,
    /// The frame's accumulated wheel, if any.
    scroll: Option<(MouseScrollUnit, f32)>,
    /// Where the pointer rests, in logical pixels.
    cursor: Option<Vec2>,
    /// Whether the map is open.
    map: bool,
    /// The cut scene state the frame runs in.
    scene: CutScene,
    /// The game phase the frame runs in.
    phase: InGamePhase,
    /// Whether the reset's teleport has happened.
    teleported: bool,
}

/// What the script does to the world before a frame: the game's own half of
/// the camera, which Task 5 rewires.
#[derive(Clone, Copy, Debug)]
enum Action {
    /// Red boards the car: the seated follow rates and look height.
    Seat,
    /// Red steps out again.
    Unseat,
    /// The vehicle assist's target, through `face_vehicle`.
    FaceVehicle(Vec3),
    /// One frame of the assist, through `record_turn`.
    RecordTurn(f32),
    /// The reset: snap the view behind the stalker, who is teleported.
    ResetHeading(f32),
}

/// The scripted frames, the actions that precede some of them, and where each
/// phase begins (for the report and the fixture's reader).
#[derive(Default)]
struct Script {
    frames: Vec<Plan>,
    actions: Vec<(usize, Action)>,
    phases: Vec<(&'static str, usize)>,
}

impl Script {
    /// Adds `frames` frames of `plan`.
    fn hold(&mut self, plan: &Plan, frames: usize) {
        let end = self.frames.len() + frames;
        self.frames.resize(end, plan.clone());
    }

    /// Adds one frame of `plan` with `key` tapped on it.
    fn tap(&mut self, plan: &Plan, key: KeyCode) {
        let mut plan = plan.clone();
        plan.taps.push(key);
        self.frames.push(plan);
    }

    /// Runs `action` before the next frame added.
    fn act(&mut self, action: Action) {
        self.actions.push((self.frames.len(), action));
    }

    /// Names the phase that begins with the next frame added.
    fn phase(&mut self, name: &'static str) {
        self.phases.push((name, self.frames.len()));
    }
}

/// The scripted session, 413 frames long: the phases the fixture's reader is
/// given in the recording's output.
fn script() -> Script {
    let mut script = Script::default();
    let mut plan = Plan {
        cursor: Some(POINTER),
        ..default()
    };

    script.phase("idle");
    script.hold(&plan, 30);

    // The wheel: one line a frame up three times, two lines down once, then a
    // pixel unit, which the game divides by 40.
    script.phase("wheel");
    plan.scroll = Some((MouseScrollUnit::Line, 1.0));
    script.hold(&plan, 3);
    plan.scroll = Some((MouseScrollUnit::Line, -2.0));
    script.hold(&plan, 1);
    plan.scroll = Some((MouseScrollUnit::Pixel, 120.0));
    script.hold(&plan, 1);
    plan.scroll = None;

    // A right drag: the press frame's motion is skipped, then it rotates; the
    // release frame is recorded as it is.
    script.phase("right drag");
    plan.buttons = vec![MouseButton::Right];
    plan.motion = Vec2::new(20.0, 10.0);
    script.hold(&plan, 1);
    plan.motion = Vec2::new(6.0, -3.0);
    script.hold(&plan, 30);
    plan.buttons.clear();
    plan.motion = Vec2::ZERO;
    script.hold(&plan, 1);

    // A middle drag moves the ground with the pointer, level.
    script.phase("middle drag");
    plan.buttons = vec![MouseButton::Middle];
    plan.motion = Vec2::new(-5.0, 8.0);
    script.hold(&plan, 30);
    plan.buttons.clear();
    plan.motion = Vec2::ZERO;

    // Both buttons: rotate and pan in the same frames, then Shift on a right
    // drag, which must not turn it into a pan.
    script.phase("both buttons");
    plan.buttons = vec![MouseButton::Right, MouseButton::Middle];
    plan.motion = Vec2::new(4.0, 4.0);
    script.hold(&plan, 20);
    plan.buttons = vec![MouseButton::Right];
    plan.keys = vec![KeyCode::ShiftLeft];
    plan.motion = Vec2::new(5.0, 0.0);
    script.hold(&plan, 10);
    plan.buttons.clear();
    plan.keys.clear();
    plan.motion = Vec2::ZERO;

    // Arrows and the left edge together, then the edge alone: keys and edge are
    // summed and capped, so the diagonal is no faster than one rate.
    script.phase("arrows and edge");
    plan.keys = vec![KeyCode::ArrowUp, KeyCode::ArrowRight];
    plan.cursor = Some(Vec2::new(2.0, 360.0));
    script.hold(&plan, 60);
    plan.keys.clear();
    script.hold(&plan, 30);
    plan.cursor = Some(POINTER);

    // The map open owns the arrows: the roam stands down whole.
    script.phase("map open");
    plan.map = true;
    plan.keys = vec![KeyCode::ArrowUp];
    script.hold(&plan, 20);
    plan.map = false;
    plan.keys.clear();

    // A cut scene holds the rig: the drag and the wheel wait. The cursor stays
    // locked while the right button is held (the old code's rule; the crate
    // frees it there, the one difference the swap is allowed).
    script.phase("cut scene");
    plan.scene = CutScene::Playing;
    plan.buttons = vec![MouseButton::Right];
    plan.motion = Vec2::new(5.0, 5.0);
    plan.scroll = Some((MouseScrollUnit::Line, 1.0));
    script.hold(&plan, 30);
    plan.scene = CutScene::Off;
    script.hold(&plan, 1);
    plan.buttons.clear();
    plan.motion = Vec2::ZERO;
    plan.scroll = None;
    script.hold(&plan, 1);

    // A pause stands the whole chain down (the cursor is freed with it), then
    // the held inputs act again on the resumed frame.
    script.phase("pause");
    plan.phase = InGamePhase::Paused;
    plan.buttons = vec![MouseButton::Right];
    plan.keys = vec![KeyCode::ArrowUp];
    script.hold(&plan, 20);
    plan.phase = InGamePhase::Running;
    script.hold(&plan, 1);
    plan.buttons.clear();
    plan.keys.clear();
    script.hold(&plan, 1);

    // P roams off the stalker and the left arrow moves the view; C brings it
    // back to them.
    script.phase("roam and recall");
    script.tap(&plan, KeyCode::KeyP);
    plan.keys = vec![KeyCode::ArrowLeft];
    script.hold(&plan, 20);
    plan.keys.clear();
    script.tap(&plan, KeyCode::KeyC);
    script.hold(&plan, 20);

    // Seated: the driving rates and the higher look point, then the vehicle
    // assist's short-arc turn, one `record_turn` a frame.
    script.phase("seated");
    script.act(Action::Seat);
    script.hold(&plan, 30);
    script.act(Action::FaceVehicle(
        Quat::from_rotation_y(1.0) * Vec3::NEG_Z,
    ));
    for _ in 0..20 {
        script.act(Action::RecordTurn(0.02));
        script.hold(&plan, 1);
    }
    script.act(Action::Unseat);

    // The reset snaps the view behind the stalker, teleported 30 m on.
    script.phase("reset");
    script.act(Action::ResetHeading(PI));
    plan.teleported = true;
    script.hold(&plan, 30);

    script
}

/// The entities a row reads.
#[derive(Clone, Copy)]
struct Cast {
    red: Entity,
    camera: Entity,
    ears: Entity,
    window: Entity,
    map: Entity,
}

/// An app with the camera's real systems and the world they run in.
fn camera_app() -> App {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin))
        .insert_state(AppState::InGame)
        .add_sub_state::<InGamePhase>()
        .add_sub_state::<CutScene>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .init_resource::<AccumulatedMouseMotion>()
        .init_resource::<AccumulatedMouseScroll>()
        .insert_resource(Terrain::new())
        .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME));
    // The set the camera's pans are ordered after; the map's own key systems
    // are not part of this app.
    app.configure_sets(Update, crate::ui::MapArrows);
    // Exactly as `PlayerPlugin` wires the camera.
    add_camera(&mut app);

    let start = {
        let terrain = app.world().resource::<Terrain>();
        let at = red_at(0, false);
        at.extend(terrain.mesh_height_at(at)).xzy()
    };
    app.world_mut()
        .spawn((Player::default(), Transform::from_translation(start)));
    app.world_mut().spawn((
        stalker_orbit(PI, start + Vec3::Y * LOOK_HEIGHT),
        stalker_controls(),
        stalker_view(),
        ViewRoam::default(),
        Transform::IDENTITY,
    ));
    app.world_mut().spawn((Ears, Transform::IDENTITY));
    app.world_mut().spawn((
        Window {
            resolution: WindowResolution::new(1280, 720).with_scale_factor_override(1.0),
            focused: true,
            ..default()
        },
        PrimaryWindow,
        CursorOptions::default(),
    ));
    app.world_mut().spawn((MapOverlay, Visibility::Hidden));
    app
}

/// The app's entities, found once: nothing in the script despawns them.
fn cast(world: &mut World) -> Cast {
    Cast {
        red: single_entity::<Player>(world, "Red"),
        camera: single_entity::<OrbitCamera>(world, "the orbit camera"),
        ears: single_entity::<Ears>(world, "the ears"),
        window: single_entity::<PrimaryWindow>(world, "the primary window"),
        map: single_entity::<MapOverlay>(world, "the map"),
    }
}

/// The one entity carrying `T`.
fn single_entity<T: Component>(world: &mut World, what: &str) -> Entity {
    let mut query = world.query_filtered::<Entity, With<T>>();
    query
        .single(world)
        .unwrap_or_else(|_| panic!("one entity for {what}"))
}

/// Red's spot `frame` frames in: the fixed line at [`RED_SPEED`] m/s, plus the
/// reset's jump once it has happened.
fn red_at(frame: usize, teleported: bool) -> Vec2 {
    let walked = RED_SPEED * frame as f32 / 60.0;
    let jump = if teleported { RESET_JUMP } else { 0.0 };
    Vec2::new(BASE.0, BASE.1) + Vec2::X * (walked + jump)
}

/// Moves Red along his line before the frame that reads it.
fn place_red(app: &mut App, red: Entity, frame: usize, teleported: bool) {
    let at = red_at(frame, teleported);
    let height = app.world().resource::<Terrain>().mesh_height_at(at);
    if let Some(mut pose) = app.world_mut().get_mut::<Transform>(red) {
        pose.translation = at.extend(height).xzy();
    }
}

/// Sets the frame's input as the input plugin would leave it: the last frame's
/// edges forgotten, the held set settled, the motion and the wheel
/// accumulated, and the pointer where the script put it.
fn apply_input(world: &mut World, cast: &Cast, plan: &Plan) {
    let mut keys = world.resource_mut::<ButtonInput<KeyCode>>();
    keys.clear();
    let held: Vec<KeyCode> = keys.get_pressed().copied().collect();
    for key in held {
        if !plan.keys.contains(&key) {
            keys.release(key);
        }
    }
    for &key in plan.keys.iter().chain(&plan.taps) {
        keys.press(key);
    }
    drop(keys);

    let mut buttons = world.resource_mut::<ButtonInput<MouseButton>>();
    buttons.clear();
    let held: Vec<MouseButton> = buttons.get_pressed().copied().collect();
    for button in held {
        if !plan.buttons.contains(&button) {
            buttons.release(button);
        }
    }
    for &button in &plan.buttons {
        buttons.press(button);
    }
    drop(buttons);

    world.resource_mut::<AccumulatedMouseMotion>().delta = plan.motion;
    *world.resource_mut::<AccumulatedMouseScroll>() = match plan.scroll {
        Some((unit, delta)) => AccumulatedMouseScroll {
            unit,
            delta: Vec2::new(0.0, delta),
        },
        None => AccumulatedMouseScroll::default(),
    };
    if let Some(at) = plan.cursor
        && let Some(mut window) = world.get_mut::<Window>(cast.window)
    {
        window.set_cursor_position(Some(at));
    }
    if let Some(mut visibility) = world.get_mut::<Visibility>(cast.map) {
        *visibility = if plan.map {
            Visibility::Visible
        } else {
            Visibility::Hidden
        };
    }
}

/// Turns the states for a frame before it runs: the script's own transitions,
/// not the game's (a system's `NextState` would apply a frame later).
fn set_states(world: &mut World, plan: &Plan, before: Option<&Plan>) {
    let scene = before.map_or(CutScene::Off, |plan| plan.scene.clone());
    if plan.scene != scene {
        world
            .resource_mut::<NextState<CutScene>>()
            .set(plan.scene.clone());
    }
    let phase = before.map_or(InGamePhase::Running, |plan| plan.phase.clone());
    if plan.phase != phase {
        world
            .resource_mut::<NextState<InGamePhase>>()
            .set(plan.phase.clone());
    }
}

/// What the script does to the world before a frame.
fn act(world: &mut World, cast: &Cast, action: Action) {
    match action {
        Action::Seat => {
            world
                .entity_mut(cast.red)
                .insert(Driving(Entity::PLACEHOLDER));
        }
        Action::Unseat => {
            world.entity_mut(cast.red).remove::<Driving>();
        }
        Action::FaceVehicle(forward) => {
            if let Some(mut orbit) = world.get_mut::<OrbitCamera>(cast.camera) {
                orbit.0.turn_to((-forward.x).atan2(-forward.z));
            }
        }
        Action::RecordTurn(turn) => {
            if let Some(mut orbit) = world.get_mut::<OrbitCamera>(cast.camera) {
                orbit.0.add_turn(turn);
            }
        }
        Action::ResetHeading(yaw) => {
            let mut cameras = world.query::<(&mut OrbitCamera, &mut ViewRoam, &mut OrbitView)>();
            let (mut orbit, mut roam, mut view) = cameras
                .single_mut(world)
                .expect("the camera's orbit, roam and view");
            reset_heading(&mut roam, &mut orbit.0, &mut view, yaw);
        }
    }
}

/// One row: the state after `frame` ran.
fn row(app: &App, cast: &Cast, frame: usize) -> Row {
    let world = app.world();
    let orbit = world
        .get::<OrbitCamera>(cast.camera)
        .expect("the orbit camera");
    let roam = world
        .get::<ViewRoam>(cast.camera)
        .expect("the camera's roam");
    let pose = world
        .get::<Transform>(cast.camera)
        .expect("the camera's pose");
    let ears = world.get::<Transform>(cast.ears).expect("the ears' pose");
    let cursor = world
        .get::<CursorOptions>(cast.window)
        .expect("the window's cursor");
    Row {
        frame,
        yaw: orbit.0.yaw,
        pitch: orbit.0.pitch,
        distance: orbit.0.distance,
        roam: roam.free_focus,
        grab: format!("{:?}", cursor.grab_mode),
        visible: cursor.visible,
        eye: pose.translation,
        rotation: pose.rotation,
        ears: ears.translation,
    }
}

/// Runs the script and returns its rows and the phase boundaries.
fn recording() -> (Vec<Row>, Vec<(&'static str, usize)>) {
    let mut app = camera_app();
    let cast = cast(app.world_mut());
    let script = script();
    let mut rows = Vec::with_capacity(script.frames.len());
    let mut before: Option<Plan> = None;
    for (frame, plan) in script.frames.iter().enumerate() {
        for (at, action) in &script.actions {
            if *at == frame {
                act(app.world_mut(), &cast, *action);
            }
        }
        set_states(app.world_mut(), plan, before.as_ref());
        place_red(&mut app, cast.red, frame, plan.teleported);
        apply_input(app.world_mut(), &cast, plan);
        app.update();
        rows.push(row(&app, &cast, frame));
        before = Some(plan.clone());
    }
    (rows, script.phases)
}

/// The trace: one row a frame.
fn trace() -> Vec<Row> {
    recording().0
}

/// The frames of the `cut scene` phase, 237 to 266, in which the design
/// accepts a difference ("Behaviour at risk"): the old `grab_cursor_while_orbiting`
/// checked only `InGamePhase`, so it kept the right button's grab through the
/// scene (`Locked`, hidden), while `gt_camera` frees the cursor whenever its
/// rig is held. The scene's last two frames (the `Off` frame with the button
/// still held, and the release) agree again, and nothing else in the comparison
/// changes.
const CURSOR_FREED_FRAMES: std::ops::RangeInclusive<usize> = 237..=266;

/// Compares a replayed row with the recording.
///
/// The tolerance the swap must hold to: angles within 1e-5 rad, the roam
/// point within 1e-4 m, the length columns (the orbit distance, the eye and
/// the ears) within `1e-4 × max(1, distance)` m, the rotation's dot at least
/// `1 - 1e-6`, and the cursor exactly. Recorded against its own recording the
/// old code is exact, so a difference inside these bounds is the swap's.
fn compare(golden: &Row, replayed: &Row) -> Result<(), String> {
    let frame = replayed.frame;
    if golden.frame != replayed.frame {
        return Err(format!(
            "frame {} where the recording has {}",
            replayed.frame, golden.frame
        ));
    }
    let length = 1e-4 * replayed.distance.max(1.0);
    near("yaw", frame, golden.yaw, replayed.yaw, 1e-5)?;
    near("pitch", frame, golden.pitch, replayed.pitch, 1e-5)?;
    near(
        "distance",
        frame,
        golden.distance,
        replayed.distance,
        length,
    )?;
    match (golden.roam, replayed.roam) {
        (None, None) => {}
        (Some(old), Some(new)) => {
            near("roam x", frame, old.x, new.x, 1e-4)?;
            near("roam z", frame, old.y, new.y, 1e-4)?;
        }
        (old, new) => {
            return Err(format!(
                "frame {frame}: the roam is {new:?} where the recording has {old:?}"
            ));
        }
    }
    if golden.grab != replayed.grab {
        return Err(format!(
            "frame {frame}: the cursor's grab mode is {} where the recording has {}",
            replayed.grab, golden.grab
        ));
    }
    if golden.visible != replayed.visible {
        return Err(format!(
            "frame {frame}: the cursor's visibility is {} where the recording has {}",
            replayed.visible, golden.visible
        ));
    }
    for (name, old, new) in [
        ("eye x", golden.eye.x, replayed.eye.x),
        ("eye y", golden.eye.y, replayed.eye.y),
        ("eye z", golden.eye.z, replayed.eye.z),
        ("ears x", golden.ears.x, replayed.ears.x),
        ("ears y", golden.ears.y, replayed.ears.y),
        ("ears z", golden.ears.z, replayed.ears.z),
    ] {
        near(name, frame, old, new, length)?;
    }
    let dot = golden.rotation.dot(replayed.rotation).abs();
    if dot < 1.0 - 1e-6 {
        return Err(format!(
            "frame {frame}: the rotation is {} where the recording has {} (dot {dot})",
            replayed.rotation, golden.rotation
        ));
    }
    Ok(())
}

/// Whether `old` and `new` differ by no more than `tolerance`, naming the
/// column and the frame when they do.
fn near(what: &str, frame: usize, old: f32, new: f32, tolerance: f32) -> Result<(), String> {
    if (old - new).abs() > tolerance {
        return Err(format!(
            "frame {frame}: {what} is {new} where the recording has {old} (tolerance {tolerance})"
        ));
    }
    Ok(())
}

/// Prints the fixture: the header and every row, each on a `TRACE camera`
/// line for the controller's `grep` and `cut`, then the phase boundaries.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_camera_trace() {
    let (rows, phases) = recording();
    println!("TRACE camera {HEADER}");
    for row in &rows {
        println!("TRACE camera {}", row.csv());
    }
    println!("TRACE camera-frames {}", rows.len());
    for (name, first) in phases {
        println!("TRACE camera-step {first} {name}");
    }
}

/// Today's camera against the committed recording: a second run of the same
/// code must match it (the baseline's determinism), and the `gt_camera` swap
/// must stay within [`compare`]'s tolerances.
#[test]
fn camera_trace_matches_the_fixture() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/camera_trace.csv"
    );
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no camera trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_camera swap\" --nocapture --ignored \
             record_camera_trace\n\
             grep -h '^TRACE camera ' <job log> | cut -d' ' -f3- > tests/fixtures/camera_trace.csv"
        )
    });
    let mut lines = text.lines().filter(|line| !line.trim().is_empty());
    assert_eq!(
        lines.next(),
        Some(HEADER),
        "the fixture's header line, at {path}"
    );
    let recorded: Vec<Row> = lines
        .map(|line| {
            Row::from_csv(line).unwrap_or_else(|| panic!("a malformed camera trace row: {line:?}"))
        })
        .collect();
    let replayed = trace();
    assert_eq!(
        recorded.len(),
        replayed.len(),
        "frames replayed against the recording at {path}"
    );
    for (golden, replayed) in recorded.iter().zip(&replayed) {
        // The one accepted difference: the cursor is free while the cut scene
        // holds the rig (see [`CURSOR_FREED_FRAMES`]).
        let mut golden = golden.clone();
        if CURSOR_FREED_FRAMES.contains(&golden.frame) {
            golden.grab = "None".to_string();
            golden.visible = true;
        }
        if let Err(difference) = compare(&golden, replayed) {
            panic!("camera trace differs from {path}: {difference}");
        }
    }
}
