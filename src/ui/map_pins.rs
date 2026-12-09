//! The player's own pins on the M map: right click drops a pin and opens a
//! one-line note (Enter keeps it, Esc drops the pin), right click on a pin
//! rubs it out, and a left drag on one moves it. A left press anywhere else on
//! the sheet draws with the pen (`map_pen`), not the sheet: the arrows slide
//! the map now. While the pointer is over the map it belongs to the map: the
//! wheel zooms it (not the camera), and clicks and drags never reach the
//! stalker's orders or the camera. While a note is typed the keyboard and the
//! pointer are the note's: every key (WASD, Q, N, M, I, U, J, G) is a letter
//! and Esc a cancel, none a game key, even in the frame the click opens the
//! note, and a drag or stroke already in flight stops when a note opens over
//! it (dropped, not paused: keeping the note with the button still down hands
//! back neither), so neither moves a pin nor draws until the note is kept or
//! dropped. The drop belongs to the opening click itself, so a note kept or
//! dropped in that same frame (`capture_note_keys` reads Enter or Esc after
//! this system) leaves no drag or stroke behind either.

use bevy::ecs::system::SystemParam;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{AccumulatedMouseScroll, MouseButtonInput};
use bevy::prelude::*;
use bevy::text::LineBreak;
use bevy::ui::RelativeCursorPosition;
use bevy::window::{CursorLeft, WindowFocused};
use gt_map::{FullMapFrame, FullMapOpen, FullMapView, MapAnchor, MapView, SheetLayer};

use super::map::{
    LabelOffset, MAP_LAYER, MapHint, MapMarkImages, map_is_open, on_map, spawn_bright_label_layout,
    to_frame, to_map, world_at,
};
use super::map_pen::{self, MapPen, PenStep, STROKE_REACH};
use super::text;
use crate::states::InGamePhase;
use crate::world::{MAP_SIZE, METERS_PER_PIXEL, MapMarks, MapStrokes, NOTE_CHARS, STROKE_COLOURS};

/// A pin's size on screen, in pixels, and how close the pointer must be to
/// count as on it.
const PIN: f32 = 22.0;
const PIN_REACH: f32 = 11.0;
/// The note's type, in pixels, and its fill: bright, with a thick near-black
/// keyline (`map::KEYLINE`), so it reads over the pale paper and over the
/// black fog alike.
const NOTE_SIZE: f32 = 17.0;
/// Room for the keyline and rounding at the frame's edges.
const NOTE_EDGE: f32 = 4.0;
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
/// A note's layer in the UI's global z order: one above the map overlay's own
/// (`map::MAP_LAYER`), so the palette's swatches at the frame's bottom-left,
/// which are chrome at that layer, can never hide a note. The swatches stay
/// usable: a left press on one is taken by `swatch_at` before a pin or the pen,
/// and a note is glyphs with a keyline, not an opaque plate, so a swatch under
/// one is still seen and clicked. Everything that may cover the map (`ui/mod.rs`:
/// the pause menu 16, the carried list 15, the save list 20) stays above it.
const NOTE_LAYER: i32 = MAP_LAYER + 1;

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

/// A pin or the note being drawn, rubbed out together when they change.
#[derive(Component, Clone)]
pub(super) struct PinStroke;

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
    Query<'w, 's, (&'static RelativeCursorPosition, &'static ComputedNode), With<FullMapFrame>>;

/// The input messages [`map_follow`] reads: the left button's press and release
/// (the press is hidden from the game, so the release is only here) and the
/// window taking the pointer away - losing focus, or the cursor leaving it.
/// No release is sent when the button is let go outside the window, so those
/// two are the only sign a stroke's or a drag's button is no longer held.
///
/// Every reader is taken whole, every frame, even with the map closed: a
/// `MessageReader` hands out only what is read, and a reader that stops at its
/// first match leaves the rest of the frame's messages for the next frame,
/// where a stale release or leave ends the gesture that frame has begun.
#[derive(SystemParam)]
pub(super) struct MapInputEvents<'w, 's> {
    buttons: MessageReader<'w, 's, MouseButtonInput>,
    focus: MessageReader<'w, 's, WindowFocused>,
    leaving: MessageReader<'w, 's, CursorLeft>,
}

impl MapInputEvents<'_, '_> {
    /// Whether the left button was released this frame, over every release the
    /// frame carries: a hitch's backlog can hold more than one.
    fn let_go(&mut self) -> bool {
        let mut let_go = false;
        for button in self.buttons.read() {
            let_go |= button.button == MouseButton::Left && button.state == ButtonState::Released;
        }
        let_go
    }

    /// Whether the window took the pointer away this frame, both ways and both
    /// read to the end: `||` would leave the second stream unread once the
    /// first matched.
    fn lost(&mut self) -> bool {
        let mut lost = false;
        for event in self.focus.read() {
            lost |= !event.focused;
        }
        for _ in self.leaving.read() {
            lost = true;
        }
        lost
    }
}

/// What the map's pointer writes: the player's pins, the note being typed, the
/// pen and its strokes.
type MapState<'w> = (
    ResMut<'w, MapMarks>,
    ResMut<'w, MapDraft>,
    ResMut<'w, MapPen>,
    ResMut<'w, MapStrokes>,
);

/// What [`map_follow`] leaves for [`map_press`], which runs after `gt_map`'s
/// wheel.
#[derive(Resource, Default)]
pub(super) struct MapHand {
    /// The pin a left drag is moving.
    drag: Option<usize>,
    /// Whether the window took the pointer away this frame.
    lost: bool,
}

/// The frame's size in logical pixels, for the pen's spacing and release and
/// for the swatches' own boxes; none before it is laid out.
fn frame_size(frames: &Pointer) -> Option<Vec2> {
    frames
        .single()
        .ok()
        .map(|(_, node)| node.size() * node.inverse_scale_factor)
        .filter(|size| size.min_element() > 0.0)
}

/// Runs before `gt_map`'s wheel, on the view as the pointer last saw it: the
/// drag of a pin and the stroke in flight follow the pointer, or end. A stroke
/// or a pin drag ends on the button's release, and in the frame the window
/// loses focus or the cursor leaves it: the release of a button let go outside
/// the window never arrives.
pub(super) fn map_follow(
    mut events: MapInputEvents,
    open: Option<Res<FullMapOpen>>,
    frames: Pointer,
    view: Res<FullMapView>,
    (mut marks, mut draft, mut pen, mut strokes): MapState,
    mut hand: ResMut<MapHand>,
) {
    let view = view.0;
    // The press is hidden from the game by `map_press` (`reset`), which also
    // clears `pressed`, so the release is read from the button events instead.
    let let_go = events.let_go();
    // Alt-Tab while drawing, or letting go outside the window, sends the game
    // no release (Bevy does not synthesize one), so a stroke or a pin drag in
    // flight must end on the frame's own message or it would follow a pointer
    // whose button is up, on and on. Both are `bevy_window` messages, sent
    // before the frame's systems run.
    hand.lost = events.lost();
    if open.is_none() {
        // A stroke never outlives the map it was drawn on: one still in flight
        // when the map closes is committed where it stands (see also
        // `map_pen::end_pen`, which runs in the frame the M toggle closes it).
        // Only a stroke in flight is ended: an idle closed map must not report
        // the pen or the strokes changed by a no-op end.
        if pen.drawing() {
            map_pen::end_stroke(&mut pen, &mut strokes, &view, frame_size(&frames));
        }
        hand.drag = None;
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
    // A note being typed has the pointer as it has the keys: neither a pin nor
    // the sheet follows a drag, and no stroke goes on. A stroke already in
    // flight is committed here, where the note is found open, not on a later
    // frame: a note kept with the button still down - or opened and closed in
    // the same frame - hands back no half-drawn stroke. The click is still the
    // map's (`map_press` resets it).
    let typing = draft.0.is_some();
    if typing || let_go || hand.lost {
        // Guarded: `end_stroke` takes both resources mutably, and taking them
        // for nothing marks them changed, which rebuilds every stroke segment
        // (`draw_strokes`) on a frame with nothing to end - the idle frames of
        // an open note would redraw all the ink.
        if pen.drawing() {
            map_pen::end_stroke(&mut pen, &mut strokes, &view, frame_size(&frames));
        }
        hand.drag = None;
    }
    if let (Some(index), Some(at), false) = (hand.drag, at, let_go) {
        // A held but still pointer moves nothing: writing the same value would
        // mark the pin changed and redraw the map for an unchanged picture.
        let share = to_map(view, at).clamp(Vec2::ZERO, Vec2::ONE);
        let spot = world_at(share);
        if marks.marks().get(index).map(|mark| mark.at) != Some(spot) {
            marks.move_to(index, spot);
        }
    }
    // The pen follows the pointer while the button is down. A pointer that
    // leaves the sheet ends the stroke where it was drawn: a stroke never
    // reaches past the sheet's edge.
    if pen.drawing() && !typing && !let_go {
        let share = over.then_some(at).flatten().map(|at| to_map(view, at));
        match share {
            Some(share) if on_sheet(share) => {
                let spot = world_at(share);
                let spacing = map_pen::pen_spacing(&view, size.x);
                if pen.needs_point(spot, spacing)
                    && pen.extend(spot, strokes.points()) == PenStep::Ended
                {
                    map_pen::end_stroke(&mut pen, &mut strokes, &view, frame_size(&frames));
                }
            }
            _ => map_pen::end_stroke(&mut pen, &mut strokes, &view, frame_size(&frames)),
        }
    }
}

/// Runs after `gt_map`'s wheel and before the game reads its input: while the
/// pointer is over the open map, takes the wheel and the clicks
/// (`capture_note_keys` takes the keys). A left press on a pin takes that pin
/// for a drag; anywhere else on the sheet it starts a stroke in the pen's
/// colour (`map_pen`), and the press never reaches the stalker's orders or the
/// camera either way. The right click drops a pin and opens its note, rubs out
/// a pin or a stroke, and ends a stroke in flight. A press in the frame the
/// window takes the pointer away starts nothing, since the pointer it would
/// follow is gone with the window. It runs BEFORE `capture_note_keys`: a key
/// action added here would act while a note is open, so gate it on
/// `draft.0.is_none()`; a stroke or a pin drag is gated the same way.
pub(super) fn map_press(
    mut mouse: ResMut<ButtonInput<MouseButton>>,
    mut scroll: ResMut<AccumulatedMouseScroll>,
    open: Option<Res<FullMapOpen>>,
    frames: Pointer,
    view: Res<FullMapView>,
    (mut marks, mut draft, mut pen, mut strokes): MapState,
    mut hand: ResMut<MapHand>,
) {
    if open.is_none() {
        return;
    }
    let Ok((cursor, node)) = frames.single() else {
        return;
    };
    let (true, Some(at)) = (cursor.cursor_over, cursor.normalized.map(|n| n + 0.5)) else {
        return;
    };
    let size = node.size() * node.inverse_scale_factor;
    let view = view.0;
    let typing = draft.0.is_some();
    // The map has zoomed by the wheel: the camera sees none of it.
    if scroll.delta.y != 0.0 {
        scroll.delta = Vec2::ZERO;
    }
    let share = to_map(view, at);
    let spot = world_at(share);
    let pin = if on_sheet(share) {
        marks.nearest(spot, reach_metres(&view, size.x))
    } else {
        None
    };
    if mouse.just_pressed(MouseButton::Left) {
        // A press and a release delivered in the same frame (a click shorter
        // than a frame, or a hitch's backlog) leave `just_pressed` set after
        // the release has cleared `pressed`. Such a click may pick a swatch,
        // but must start neither a stroke nor a pin drag: both would then
        // follow the pointer with the button already up. The same goes for a
        // press in the frame the window takes the pointer away: Bevy keeps the
        // pointer where it was, so a gesture begun here would run on with no
        // release and no further window message ever coming to end it.
        let held = mouse.pressed(MouseButton::Left);
        if !typing {
            if let Some(colour) = map_pen::swatch_at(at * size, size) {
                // A swatch is the map's chrome, not its paper: it takes the
                // click and starts no stroke. A stroke already in flight (a
                // chord put it down) keeps the colour it began in.
                if pen.colour() != colour {
                    pen.choose(colour);
                }
            } else if held && !hand.lost {
                if let Some(index) = pin {
                    hand.drag = Some(index);
                } else if on_sheet(share) && map_pen::on_paper(at * size, size) {
                    pen.begin(spot, &strokes);
                }
            }
        }
        // Even a press with no gesture behind it is the map's: it never
        // reaches the stalker's orders or the camera.
        mouse.reset(MouseButton::Left);
    }
    if mouse.just_pressed(MouseButton::Right) {
        // The stroke under the pointer, for the right click: a pin wins when
        // both are there. Read before the stroke in flight ends, so a right
        // click while drawing rubs out a stroke already on the map, never the
        // one it is about to commit.
        let stroke = if pin.is_none() && on_sheet(share) {
            map_pen::stroke_near(&strokes, &view, size, at * size, STROKE_REACH)
        } else {
            None
        };
        // Any right click ends the stroke in flight: a note that may open takes
        // the pointer, and a rub-out is the map's act too. The pin goes, with
        // the drag on it (a stale index would shove whichever pin is later
        // placed at it); with no pin under the pointer, a stroke goes; with
        // neither, the click opens a note.
        if pen.drawing() {
            map_pen::end_stroke(&mut pen, &mut strokes, &view, frame_size(&frames));
        }
        if let Some(index) = pin {
            marks.remove(index);
            hand.drag = None;
        } else if let Some(index) = stroke {
            strokes.remove(index);
        } else if draft.0.is_none() && !marks.is_full() && on_sheet(share) {
            // The note takes the pointer from this click on, so a drag in
            // flight ends here, not when a later frame notices the note:
            // `capture_note_keys` runs next and Enter or Esc can close the note
            // again in this same frame, after which no frame ever sees
            // `typing` and the pointer would go back to the map as if the note
            // had never opened.
            hand.drag = None;
            draft.0 = Some(Draft {
                at: spot,
                note: String::new(),
            });
        }
        mouse.reset(MouseButton::Right);
    }
}

/// Spawns the player's pin at the world point `at`: the palette's cross on its
/// diamond plate.
fn spawn_pin(commands: &mut Commands, sheet: Entity, image: Handle<Image>, at: Vec2) {
    commands.spawn((
        PinStroke,
        ImageNode::new(image),
        MapAnchor(at),
        Node {
            position_type: PositionType::Absolute,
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

/// A note's anchor, as a share of the sheet. The nine copies carry the
/// same anchor and layout; only their keyline translations differ.
#[derive(Component, Clone, Copy)]
pub(super) struct PinNote(Vec2);

/// Lay out the note against the visible frame, not the zoomed sheet. The
/// width limit gives even a long unbroken word room to wrap within the frame.
fn spawn_note(commands: &mut Commands, frame: Entity, spot: Vec2, note: &str) {
    spawn_bright_label_layout(
        commands,
        frame,
        Node {
            position_type: PositionType::Absolute,
            left: Val::ZERO,
            top: Val::ZERO,
            ..default()
        },
        note,
        NOTE_SIZE,
        (
            PinStroke,
            PinNote(spot),
            GlobalZIndex(NOTE_LAYER),
            TextLayout::linebreak(LineBreak::WordOrCharacter),
        ),
    );
}

/// Keep both keyline margins when there is room, but never ask the text
/// engine to wrap at less than one em (about one wide glyph).
fn note_width(frame_width: f32) -> f32 {
    (frame_width - 2.0 * NOTE_EDGE).max(NOTE_SIZE)
}

/// Where the top-left of a measured label goes, in logical frame pixels.
/// Prefer the right, then the left, and as a last resort clamp to the frame.
/// Keep the usual baseline beside the pin, or lift the label above it.
fn note_origin(pin: Vec2, size: Vec2, frame: Vec2) -> Vec2 {
    let gap = PIN * 0.6;
    let right = pin.x + gap;
    let left = pin.x - gap - size.x;
    // If the measured box fits but the margins do not, reduce the margins.
    // An over-tall wrapped note cannot fit: top-align it instead. The same
    // fallback on x covers a transient old measurement or a sub-glyph frame.
    let edge = ((frame - size) / 2.0).clamp(Vec2::ZERO, Vec2::splat(NOTE_EDGE));
    let limit = (frame - size - edge).max(edge);
    let x = if right <= limit.x || left < edge.x {
        right
    } else {
        left
    };
    let top = pin.y - NOTE_SIZE * 0.6;
    let y = if top <= limit.y { top } else { pin.y - size.y };
    Vec2::new(x, y).clamp(edge, limit)
}

/// The note labels `place_notes` moves.
type PlacedNotes<'w, 's> = Query<
    'w,
    's,
    (
        &'static PinNote,
        &'static LabelOffset,
        &'static ComputedNode,
        &'static mut Node,
        &'static mut UiTransform,
        &'static mut Visibility,
    ),
>;

/// Before Bevy's layout, persist each leaf's placement in UiTransform. Layout
/// folds that translation into UiGlobalTransform itself; writing the global
/// transform afterward would invalidate all nine copies again every frame.
/// Measurements are from the previous layout, so a new label or a resize
/// (including any resulting rewrap) settles one frame after measurement.
pub(super) fn place_notes(
    open: Option<Res<FullMapOpen>>,
    frame: Query<&ComputedNode, With<FullMapFrame>>,
    view: Res<FullMapView>,
    mut notes: PlacedNotes,
) {
    if !map_is_open(open) {
        return;
    }
    let Ok(frame) = frame.single() else {
        return;
    };
    let scale = frame.inverse_scale_factor;
    let extent = (frame.size() - frame.border.min_inset - frame.border.max_inset) * scale;
    if extent.min_element() <= 0.0 || scale <= 0.0 {
        return;
    }
    let width = Val::Px(note_width(extent.x));
    for (note, offset, measured, mut node, mut transform, mut visibility) in &mut notes {
        if node.max_width != width {
            node.max_width = width;
        }
        let share = to_frame(view.0, note.0);
        // A pin that has slid out of sight must take its note with it.
        // Visibility hides even an unmeasured or newly rewrapped box.
        if !on_sheet(share) {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        }
        visibility.set_if_neq(Visibility::Inherited);
        let origin = note_origin(share * extent, measured.size() * scale, extent);
        let translation = origin + offset.0;
        transform.set_if_neq(UiTransform::from_translation(Val2::px(
            translation.x,
            translation.y,
        )));
    }
}

/// Physical digit holds cannot be inferred from ButtonInput: the map clears
/// that resource itself. Keep the hold and its capture until a release.
#[derive(Default)]
pub(super) struct CapturedDigits {
    held: [bool; MAP_DIGITS.len()],
    owned: [bool; MAP_DIGITS.len()],
}

/// Runs right after `map_press`, before the game reads its keys: while a note
/// is open (the click that opened it counts, so its own frame's keys are
/// already the note's) every key press goes to the note and is hidden from the
/// game, so I, U, J, G, M and Esc are letters and a cancel, not game keys.
/// Otherwise the open map captures the digits, with 1-5 selecting ink.
pub(super) fn capture_note_keys(
    mut keys: ResMut<ButtonInput<KeyCode>>,
    mut typed: MessageReader<KeyboardInput>,
    (mut draft, mut marks): (ResMut<MapDraft>, ResMut<MapMarks>),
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
                && index < STROKE_COLOURS.len()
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
    // resource changed, and `draw_pins` rebuilds every pin and note when it
    // changes, so an idle open map (up to 64 pins) would despawn and respawn
    // its labels every frame.
    if presses
        .iter()
        .any(|event| event.state == ButtonState::Pressed)
    {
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

/// The crate's nodes the pins and notes hang on: the sheet's layers and the
/// frame.
type PinParents<'w, 's> = (
    Query<'w, 's, (Entity, &'static SheetLayer)>,
    Query<'w, 's, Entity, With<FullMapFrame>>,
);

/// Draws the pins and the note being typed whenever they change or the map
/// opens, and sets the hint under the map to match.
pub(super) fn draw_pins(
    mut commands: Commands,
    open: Option<Res<FullMapOpen>>,
    (layers, frames): PinParents,
    images: Option<Res<MapMarkImages>>,
    drawn: Query<Entity, With<PinStroke>>,
    (marks, draft): (Res<MapMarks>, Res<MapDraft>),
    mut hint: Query<&mut Text, With<MapHint>>,
) {
    let sheet = layers
        .iter()
        .find(|(_, layer)| **layer == SheetLayer::OverFog);
    let (Some(open), Some(images), Some((sheet, _)), Ok(frame)) =
        (open, images, sheet, frames.single())
    else {
        return;
    };
    if !(open.is_added() || marks.is_changed() || draft.is_changed()) {
        return;
    }
    for stroke in &drawn {
        commands.entity(stroke).despawn();
    }
    for mark in marks.marks() {
        spawn_pin(&mut commands, sheet, images.pin.clone(), mark.at);
        spawn_note(&mut commands, frame, on_map(mark.at), &mark.note);
    }
    if let Some(Draft { at, note }) = &draft.0 {
        spawn_pin(&mut commands, sheet, images.pin.clone(), *at);
        spawn_note(
            &mut commands,
            frame,
            on_map(*at),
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
    use crate::states::{CutScene, InventoryView};
    use crate::ui::map::{
        FOG_SMOKE, KEYLINE, NOTE_FILL, PIN_FILL, SPAN, ZOOM_MAX, add_map_needs, hold_slide, ink,
        map_plugin,
    };
    use crate::ui::tests::hud_app;
    use bevy::input::mouse::AccumulatedMouseMotion;
    use gt_map::{MapSystems, OpenFullMap};

    use crate::world::{MARK_CAP, SHEET_SIZE, STROKE_POINTS, STROKE_TOTAL_POINTS, WorldClock, map};
    use crate::zone::collect::{Collectible, Hoard};
    use crate::zone::dropped::DropItem;
    use crate::zone::inventory::Inventory;
    use crate::zone::thrown::ThrowItem;

    /// The crate's map, open, with the pointer over its frame, and the game's
    /// map resources without its systems: a rig puts them in the schedule the
    /// game uses.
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
        app.add_plugins(map_plugin())
            .init_resource::<MapMarks>()
            .init_resource::<MapDraft>()
            .init_resource::<MapHand>()
            .init_resource::<MapPen>()
            .init_resource::<MapStrokes>();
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

    /// The pointer's two halves round the crate's wheel, and the note's keys,
    /// as the game orders them.
    fn add_pointer(app: &mut App) {
        app.add_systems(
            PreUpdate,
            (
                map_follow.before(MapSystems::Input),
                map_press.after(MapSystems::Input),
                capture_note_keys.after(map_press),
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
    /// after `map_press`, so Enter closes in the frame the click opened).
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
        app.init_resource::<ButtonInput<Key>>()
            .init_resource::<HeadLampPress>()
            .add_message::<KeyboardFocusLost>()
            .insert_resource(State::new(InGamePhase::Running))
            .insert_resource(WorldClock::at(0.0)) // midnight: the lamp is on
            .add_systems(
                PreUpdate,
                (
                    keyboard_input_system.before(map_follow),
                    capture_head_lamp_press.after(capture_note_keys),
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
        // `map_follow`, `map_press` then `capture_note_keys` in `PreUpdate`, `draw_pins` in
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
        (view, marks, draft, pen, strokes): (
            Res<FullMapView>,
            Res<MapMarks>,
            Res<MapDraft>,
            Res<MapPen>,
            Res<MapStrokes>,
        ),
    ) {
        if view.is_changed()
            || marks.is_changed()
            || draft.is_changed()
            || pen.is_changed()
            || strokes.is_changed()
        {
            touched.0 += 1;
        }
    }

    #[test]
    fn a_held_still_drag_marks_nothing_changed() {
        // Holding the button without moving the pointer must not report the
        // view, the pin, the pen or the strokes changed: there is nothing new
        // to draw.
        let mut app = app();
        app.init_resource::<Touched>();
        app.add_systems(Update, touch_map_resources);
        app.update();
        zoom_in(&mut app);
        // The press lands on the map with no pin under it: a stroke.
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
        let view = app.world().resource::<FullMapView>().0;
        let mut marks = MapMarks::default();
        marks.place(world_at(to_map(view, Vec2::splat(0.5))), "p");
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
        assert_eq!(at, world_at(to_map(view, Vec2::splat(0.5))));
    }

    #[test]
    fn an_idle_frame_with_a_note_open_and_a_stroke_marks_and_spawns_nothing() {
        // The map ended the stroke on every frame a note was open, by taking
        // the pen and the strokes mutably for nothing: with ink on the map, an
        // idle frame with a note open rebuilt every segment and every pin.
        let mut app = ui_app();
        app.init_resource::<Touched>();
        app.add_systems(Update, touch_map_resources);
        let mut strokes = MapStrokes::default();
        strokes.place(
            0,
            &[world_at(Vec2::new(0.2, 0.4)), world_at(Vec2::new(0.3, 0.4))],
        );
        app.insert_resource(strokes);
        // A note on clear paper, away from the stroke.
        point_at(&mut app, Vec2::new(-0.3, 0.3));
        play(&mut app, true, &[]);
        assert!(
            app.world().resource::<MapDraft>().typing(),
            "the note is open"
        );
        let ink = ink_segments(&mut app);
        assert_eq!(ink.len(), 1, "the stroke's one segment");
        let pins = drawn(&mut app);
        assert_eq!(pins.len(), 1 + 9, "the open note's pin and note");
        app.world_mut().resource_mut::<Touched>().0 = 0;
        for frame in 0..5 {
            app.update();
            assert_eq!(
                app.world().resource::<Touched>().0,
                0,
                "idle frame {frame} reported the map changed"
            );
            assert_eq!(
                ink_segments(&mut app),
                ink,
                "idle frame {frame} rebuilt the ink"
            );
            assert_eq!(drawn(&mut app), pins, "idle frame {frame} rebuilt the pins");
        }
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

    /// The left button's press as `bevy_input`'s own system forwards it: the
    /// `ButtonInput` state the press branch reads, and the message, so the
    /// frame's backlog holds what a real one would.
    fn press_message(app: &mut App) {
        app.world_mut().write_message(MouseButtonInput {
            button: MouseButton::Left,
            state: ButtonState::Pressed,
            window: Entity::PLACEHOLDER,
        });
    }

    fn press_left(app: &mut App) {
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        app.update();
    }

    /// A left press and the window taking the pointer away in the same frame:
    /// `ButtonInput` reads down and the window's message is written before the
    /// frame runs, as after a hitch or an Alt-Tab mid-click.
    fn press_and_lose_in_one_frame(app: &mut App, lose: impl FnOnce(&mut App)) {
        app.world_mut()
            .resource_mut::<ButtonInput<MouseButton>>()
            .press(MouseButton::Left);
        lose(app);
        app.update();
    }

    /// A press and its release delivered together, as a click shorter than a
    /// frame (or a hitch's backlog) arrives: `ButtonInput` keeps `just_pressed`
    /// after the release has cleared `pressed`, and the release event is in the
    /// same frame's messages. Runs that frame.
    fn click_in_one_frame(app: &mut App) {
        {
            let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            mouse.clear();
            mouse.press(MouseButton::Left);
            mouse.release(MouseButton::Left);
        }
        release_left(app);
        app.update();
    }

    /// The window gained or lost focus (`bevy_window`'s own message).
    fn window_focus(app: &mut App, focused: bool) {
        app.world_mut().write_message(WindowFocused {
            window: Entity::PLACEHOLDER,
            focused,
        });
    }

    /// The pointer left the window (`bevy_window`'s own message).
    fn cursor_leaves(app: &mut App) {
        app.world_mut().write_message(CursorLeft {
            window: Entity::PLACEHOLDER,
        });
    }

    /// The sheet's own node as the crate places it: where and how large the
    /// map is drawn in the frame.
    fn sheet_node(app: &mut App) -> (Val, Val, Val, Val) {
        let world = app.world_mut();
        let sheet = world
            .query::<(&ChildOf, &SheetLayer)>()
            .iter(world)
            .find(|(_, layer)| **layer == SheetLayer::OverFog)
            .map(|(sheet, _)| sheet.parent())
            .expect("the sheet's layers");
        let node = world.get::<Node>(sheet).expect("the sheet");
        (node.left, node.top, node.width, node.height)
    }

    fn zoom_in(app: &mut App) {
        app.world_mut()
            .resource_mut::<AccumulatedMouseScroll>()
            .delta = Vec2::new(0.0, 5.0);
        app.update();
    }

    #[test]
    fn a_left_drag_on_the_sheet_draws_and_no_longer_slides_it() {
        // The sheet's left drag is gone: the arrows slide it now, and a press
        // on the sheet is the pen's. The press is still hidden from the
        // stalker's orders, and the drag moves neither the view nor a pin.
        let mut app = app();
        zoom_in(&mut app);
        let start = app.world().resource::<FullMapView>().0;
        point_at(&mut app, Vec2::splat(0.0));
        press_left(&mut app);
        assert!(
            !app.world()
                .resource::<ButtonInput<MouseButton>>()
                .just_pressed(MouseButton::Left),
            "the press never reaches the stalker's orders"
        );
        assert!(
            app.world().resource::<MapPen>().drawing(),
            "a press on the paper starts a stroke"
        );
        // The pointer moves across the frame: a live point joins the stroke.
        point_at(&mut app, Vec2::new(0.1, 0.0));
        slide(&mut app, Vec2::ZERO);
        assert_eq!(
            app.world()
                .resource::<MapPen>()
                .stroke()
                .map(|stroke| stroke.points.len()),
            Some(2),
            "the stroke follows the pointer"
        );
        assert_eq!(
            app.world().resource::<FullMapView>().0,
            start,
            "drawing leaves the view where it was"
        );
        release_left(&mut app);
        slide(&mut app, Vec2::new(-100.0, 0.0));
        let strokes = app.world().resource::<MapStrokes>().strokes().len();
        assert_eq!(strokes, 1, "the release kept the stroke");
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "and ended the pen"
        );
        assert_eq!(
            app.world().resource::<FullMapView>().0,
            start,
            "not even a late motion slides it"
        );
    }

    #[test]
    fn a_left_drag_across_the_paper_moves_the_sheet_by_nothing() {
        // The user's rule (2026-12-06): only the arrows slide the map; a left
        // drag draws and must move no part of the sheet. The real UI chain: the
        // sheet's own node (what the crate's `place_sheet` writes) and the view stay exactly
        // as they were through the drag and its release, while the pen takes
        // the pointer's points. Each move carries the motion a real one
        // accumulates, the input a slide-on-drag path would read: the removed
        // `Drag::Sheet` fed `AccumulatedMouseMotion` to the view's drag
        // arithmetic (now `MapView::slid`, for the arrows), and the sheet's
        // placing moved its node with the new view - so a slide
        // that came back would go unexercised without it.
        let mut app = ui_app();
        zoom_in(&mut app);
        app.update();
        let view = app.world().resource::<FullMapView>().0;
        assert!(view.zoom > 1.0, "a zoomed sheet, where a slide would show");
        let sheet = sheet_node(&mut app);
        let size = Vec2::new(1000.0, 600.0);
        let mut from = Vec2::new(-0.2, -0.1);
        point_at(&mut app, from);
        press_left(&mut app);
        assert!(
            app.world().resource::<MapPen>().drawing(),
            "the press on the paper draws"
        );
        for at in [Vec2::new(0.0, 0.0), Vec2::new(0.2, 0.1)] {
            point_at(&mut app, at);
            slide(&mut app, (at - from) * size);
            from = at;
            assert_eq!(sheet_node(&mut app), sheet, "the drag moved the sheet");
            assert_eq!(
                app.world().resource::<FullMapView>().0,
                view,
                "the drag moved the view"
            );
        }
        assert_eq!(
            app.world()
                .resource::<MapPen>()
                .stroke()
                .map(|stroke| stroke.points.len()),
            Some(3),
            "the pointer's moves are the stroke's points"
        );
        // The release frame brings no motion of its own.
        app.world_mut()
            .resource_mut::<AccumulatedMouseMotion>()
            .delta = Vec2::ZERO;
        release_left(&mut app);
        app.update();
        assert_eq!(app.world().resource::<MapStrokes>().strokes().len(), 1);
        assert_eq!(sheet_node(&mut app), sheet, "the release moved the sheet");
        assert_eq!(
            app.world().resource::<FullMapView>().0,
            view,
            "the release moved the view"
        );
    }

    #[test]
    fn a_press_and_release_in_one_frame_starts_no_stroke_and_takes_no_pin() {
        // A click shorter than a frame (or a hitch's backlog) arrives as a
        // press and a release together: `ButtonInput` keeps `just_pressed` set
        // after the release cleared `pressed`, so a gesture started on
        // `just_pressed` alone would then follow a pointer whose button is up.
        // Two rigs, built together before the local `app` shadows the helper:
        // the click's own, and the control's at the end.
        let (mut app, mut held) = (app(), app());
        click_in_one_frame(&mut app);
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "no stroke starts with the button already up"
        );
        point_at(&mut app, Vec2::new(0.2, 0.0));
        app.update();
        assert!(!app.world().resource::<MapPen>().drawing());
        assert!(app.world().resource::<MapStrokes>().is_empty());
        // The same for a pin under the pointer: such a click takes no pin, so
        // the move after it drags nothing. The click is judged at the pointer
        // the frame reads, so the move onto the pin settles in a frame of its
        // own first.
        let view = app.world().resource::<FullMapView>().0;
        let at = world_at(to_map(view, Vec2::splat(0.5)));
        let mut marks = MapMarks::default();
        marks.place(at, "p");
        app.insert_resource(marks);
        point_at(&mut app, Vec2::splat(0.0));
        app.update();
        click_in_one_frame(&mut app);
        point_at(&mut app, Vec2::new(0.2, 0.0));
        app.update();
        assert_eq!(
            app.world().resource::<MapMarks>().marks()[0].at,
            at,
            "a press and release in one frame takes no pin"
        );
        assert!(!app.world().resource::<MapPen>().drawing());
        // The control: the same setup with the button held does take the pin
        // and drag it, so the check above could fail.
        let view = held.world().resource::<FullMapView>().0;
        let at = world_at(to_map(view, Vec2::splat(0.5)));
        let mut marks = MapMarks::default();
        marks.place(at, "p");
        held.insert_resource(marks);
        point_at(&mut held, Vec2::splat(0.0));
        held.update();
        press_left(&mut held);
        assert!(
            !held.world().resource::<MapPen>().drawing(),
            "the held press is the pin's, not the pen's"
        );
        point_at(&mut held, Vec2::new(0.2, 0.0));
        held.update();
        assert_ne!(
            held.world().resource::<MapMarks>().marks()[0].at,
            at,
            "a held press does take the pin, so the check above can fail"
        );
    }

    #[test]
    fn losing_the_window_ends_the_stroke_and_the_button_it_left_held_draws_nothing() {
        // Alt-Tab while drawing, or letting go outside the window: the game gets
        // no release (Bevy does not synthesize one), so only the window's own
        // `WindowFocused` message can end the stroke; without it the pen would
        // follow the pointer with no button down, on and on.
        let mut app = app();
        start_stroke(&mut app, Vec2::splat(0.0), Vec2::new(0.1, 0.0));
        assert!(app.world().resource::<MapPen>().drawing(), "drawing");
        window_focus(&mut app, false);
        app.update();
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "the focus loss ended the stroke"
        );
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes().len(),
            1,
            "what was drawn is kept"
        );
        let kept = app.world().resource::<MapStrokes>().points();
        // Focus returns with a left button that still reads down but has no
        // fresh press behind it: moving the pointer starts nothing.
        window_focus(&mut app, true);
        app.update();
        {
            let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            mouse.press(MouseButton::Left);
            mouse.clear_just_pressed(MouseButton::Left);
        }
        point_at(&mut app, Vec2::new(0.3, 0.2));
        app.update();
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "a button state left held starts no stroke"
        );
        assert_eq!(app.world().resource::<MapStrokes>().points(), kept);
    }

    #[test]
    fn the_cursor_leaving_the_window_ends_the_stroke() {
        // A pointer that leaves the window (to another monitor, or out of the
        // game) has no sheet position and no release: the stroke ends where it
        // was drawn.
        let mut app = app();
        start_stroke(&mut app, Vec2::splat(0.0), Vec2::new(0.1, 0.0));
        assert!(app.world().resource::<MapPen>().drawing(), "drawing");
        cursor_leaves(&mut app);
        app.update();
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "the cursor's leaving ended the stroke"
        );
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes().len(),
            1,
            "what was drawn is kept"
        );
    }

    #[test]
    fn losing_the_window_takes_a_pin_drag_with_it() {
        // The same missed release would leave a pin following the pointer with
        // no button down once the window is focused again.
        let mut app = app();
        let start = world_at(to_map(map_plugin().home_view(), Vec2::splat(0.5)));
        let mut marks = MapMarks::default();
        marks.place(start, "p");
        app.insert_resource(marks);
        point_at(&mut app, Vec2::splat(0.0));
        press_left(&mut app);
        point_at(&mut app, Vec2::new(0.1, 0.0));
        app.update();
        assert_ne!(
            app.world().resource::<MapMarks>().marks()[0].at,
            start,
            "the drag moves the pin"
        );
        window_focus(&mut app, false);
        app.update();
        let moved = app.world().resource::<MapMarks>().marks()[0].at;
        window_focus(&mut app, true);
        app.update();
        point_at(&mut app, Vec2::new(0.3, 0.2));
        app.update();
        assert_eq!(
            app.world().resource::<MapMarks>().marks()[0].at,
            moved,
            "the drag ended with the focus"
        );
    }

    #[test]
    fn a_press_and_a_window_loss_in_one_frame_start_no_gesture() {
        // Alt-Tab (or the pointer leaving the window) in the very frame of a
        // left press: the window's message ends the gesture in flight and the
        // press must not start a new one in its place. Bevy keeps the pointer
        // where it was when the window loses focus, so a stroke or a drag
        // begun here would follow a pointer whose button is gone, with no
        // release and no further window message ever coming to end it.
        let losers: [fn(&mut App); 2] = [|app| window_focus(app, false), cursor_leaves];
        for lose in losers {
            // Over the paper: no stroke, on that frame or after the move.
            let mut app = app();
            point_at(&mut app, Vec2::splat(0.0));
            app.update();
            press_and_lose_in_one_frame(&mut app, lose);
            assert!(
                !app.world().resource::<MapPen>().drawing(),
                "no stroke starts with the window gone"
            );
            assert!(app.world().resource::<MapStrokes>().is_empty());
            point_at(&mut app, Vec2::new(0.2, 0.0));
            app.update();
            assert!(
                !app.world().resource::<MapPen>().drawing(),
                "no stroke after the move either"
            );
            assert!(app.world().resource::<MapStrokes>().is_empty());
            // Over a pin: no drag, so the move takes nothing with it.
            let view = app.world().resource::<FullMapView>().0;
            let at = world_at(to_map(view, Vec2::splat(0.5)));
            let mut marks = MapMarks::default();
            marks.place(at, "p");
            app.insert_resource(marks);
            point_at(&mut app, Vec2::splat(0.0));
            app.update();
            press_and_lose_in_one_frame(&mut app, lose);
            assert!(!app.world().resource::<MapPen>().drawing());
            point_at(&mut app, Vec2::new(0.2, 0.0));
            app.update();
            assert_eq!(
                app.world().resource::<MapMarks>().marks()[0].at,
                at,
                "the press lost with the window takes no pin"
            );
        }
    }

    #[test]
    fn a_backlog_of_button_messages_is_drained_in_one_frame() {
        // A hitch's backlog can deliver two releases and a fresh press in one
        // frame. A reader that stops at its first match leaves the second
        // release unread, and the next frame reads it and ends the stroke the
        // press had just begun.
        let mut app = app();
        start_stroke(&mut app, Vec2::splat(0.0), Vec2::new(0.1, 0.0));
        assert!(app.world().resource::<MapPen>().drawing(), "drawing");
        {
            let mut mouse = app.world_mut().resource_mut::<ButtonInput<MouseButton>>();
            mouse.clear();
            mouse.press(MouseButton::Left);
        }
        release_left(&mut app);
        release_left(&mut app);
        press_message(&mut app);
        app.update();
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes().len(),
            1,
            "the first release kept the stroke it ended"
        );
        assert!(
            app.world().resource::<MapPen>().drawing(),
            "the press began the next stroke"
        );
        app.update();
        assert!(
            app.world().resource::<MapPen>().drawing(),
            "no release is left over to end it a frame late"
        );
        assert_eq!(app.world().resource::<MapStrokes>().strokes().len(), 1);
    }

    #[test]
    fn both_window_messages_are_taken_in_the_frame_they_arrive() {
        // A focus loss and the cursor leaving in the same frame: a reader that
        // stops at the focus message leaves the leave unread, and the press
        // after it draws nothing - the press's own frame reads the leftover,
        // and a press in a frame that lost the window starts no stroke (B5).
        // The fresh press is the frame right after the one that took both
        // messages, with no idle frame between: an idle frame would read the
        // leftover before the press's frame could.
        let mut app = app();
        // Time pinned still, so no fixed update ever runs: that is what clears
        // the messages (`TimePlugin` holds their update until one), and this
        // leg needs an unread leave to stay in the buffer for the next frame.
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        start_stroke(&mut app, Vec2::splat(0.0), Vec2::new(0.1, 0.0));
        assert!(app.world().resource::<MapPen>().drawing(), "drawing");
        window_focus(&mut app, false);
        cursor_leaves(&mut app);
        app.update();
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "the window ended the stroke"
        );
        assert_eq!(app.world().resource::<MapStrokes>().strokes().len(), 1);
        // A fresh press draws again, and no leftover message ends it.
        point_at(&mut app, Vec2::new(0.1, 0.0));
        press_left(&mut app);
        assert!(
            app.world().resource::<MapPen>().drawing(),
            "the new stroke draws"
        );
        app.update();
        assert!(
            app.world().resource::<MapPen>().drawing(),
            "the cursor's leave was read with the focus loss"
        );
        assert_eq!(app.world().resource::<MapStrokes>().strokes().len(), 1);
    }

    #[test]
    fn the_window_streams_are_empty_after_the_frame_has_read_them() {
        // The belt to the braces above: the reader itself, with no map in the
        // way. `lost` runs twice in the one frame, as the map runs it in two: a
        // second look can only find a message if the first left one unread.
        // No frame runs here at all, so no message update can empty these
        // buffers: only the reader in the test can, and this is the same on a
        // slow machine and a fast one.
        use bevy::ecs::system::SystemState;
        let mut app = map_world();
        let mut state = SystemState::<(MapInputEvents,)>::new(app.world_mut());
        window_focus(&mut app, false);
        cursor_leaves(&mut app);
        let (mut events,) = state
            .get_mut(app.world_mut())
            .expect("the map's input params");
        assert!(!events.focus.is_empty(), "the frame's focus loss");
        assert!(!events.leaving.is_empty(), "the frame's cursor leave");
        assert!(events.lost(), "the frame lost the window");
        assert!(events.focus.is_empty(), "the focus stream is read whole");
        assert!(
            events.leaving.is_empty(),
            "the leave is not left for a later frame"
        );
        assert!(!events.lost(), "a second look finds nothing");
    }

    #[test]
    fn window_messages_while_the_map_is_closed_do_not_end_a_later_stroke() {
        // The window's messages are the frame's, not the map's: they are read
        // before the map's open state is known, so a shut map sees them too. A
        // tail left unread there would make the frame that opens the map look
        // like one that lost the window, and the press would start nothing.
        // This leg needs B5's `held && !lost` gate as well as the whole-stream
        // read: on `8fced00`, without the gate, the leftover leaves the press
        // there free to begin a stroke, so the test tells the two apart only
        // with both in place.
        let mut app = app();
        point_at(&mut app, Vec2::splat(0.0));
        show_map(&mut app, false);
        window_focus(&mut app, false);
        cursor_leaves(&mut app);
        app.update();
        show_map(&mut app, true);
        // The frame the map opens is the one that would read a leftover.
        press_left(&mut app);
        assert!(
            app.world().resource::<MapPen>().drawing(),
            "a press on the newly opened map draws"
        );
        app.update();
        assert!(
            app.world().resource::<MapPen>().drawing(),
            "nothing from the closed map's frames ended it"
        );
        assert!(app.world().resource::<MapStrokes>().is_empty());
    }

    #[test]
    fn a_note_lies_above_the_swatches() {
        // The palette sits over the sheet's bottom-left corner, so a pin there
        // would put its note under a swatch. The notes are lifted one layer
        // above the whole map overlay instead; a left press on a swatch is
        // still the swatch's (`swatch_at` runs before a pin or the pen), and a
        // note is glyphs with a keyline, not an opaque plate.
        let mut app = ui_app();
        play(&mut app, true, &[]);
        assert!(
            app.world().resource::<MapDraft>().typing(),
            "the note is open"
        );
        let world = app.world_mut();
        let lifted: Vec<i32> = world
            .query_filtered::<&GlobalZIndex, With<PinStroke>>()
            .iter(world)
            .map(|layer| layer.0)
            .collect();
        assert_eq!(lifted.len(), 9, "the note's nine text parts are drawn");
        assert!(
            lifted.iter().all(|layer| *layer > MAP_LAYER),
            "the notes lie above the map overlay and its swatches: {lifted:?}"
        );
    }

    #[test]
    fn a_swatch_click_picks_the_colour_and_starts_no_stroke() {
        let mut app = app();
        // Swatch 2's middle, from the frame's outer bottom-left corner (the
        // frame is 1000 x 600 in this rig; see `map_pen::swatch_at`).
        let size = Vec2::new(1000.0, 600.0);
        let at = Vec2::new(2.0 + 8.0 + 2.0 * 30.0 + 12.0, 600.0 - 2.0 - 8.0 - 12.0);
        point_at(&mut app, at / size - Vec2::splat(0.5));
        press_left(&mut app);
        assert_eq!(app.world().resource::<MapPen>().colour(), 2);
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "a swatch is chrome, not paper"
        );
        release_left(&mut app);
        app.update();
        assert!(
            app.world().resource::<MapStrokes>().is_empty(),
            "no stroke from a swatch"
        );
    }

    #[test]
    fn a_left_press_on_a_pin_takes_the_pin_not_the_pen() {
        let mut app = app();
        zoom_in(&mut app);
        let view = app.world().resource::<FullMapView>().0;
        let pinned = world_at(to_map(view, Vec2::splat(0.5)));
        let mut marks = MapMarks::default();
        marks.place(pinned, "p");
        app.insert_resource(marks);
        point_at(&mut app, Vec2::ZERO);
        press_left(&mut app);
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "the pin took the press"
        );
        point_at(&mut app, Vec2::new(0.05, 0.0));
        slide(&mut app, Vec2::ZERO);
        assert!(
            app.world().resource::<MapMarks>().marks()[0].at != pinned,
            "the pin follows the pointer"
        );
        assert!(
            app.world().resource::<MapStrokes>().is_empty(),
            "and no stroke is drawn under it"
        );
        release_left(&mut app);
        app.update();
    }

    #[test]
    fn a_right_click_rubs_out_a_stroke_and_a_pin_under_the_pointer_wins() {
        let mut app = app();
        let view = app.world().resource::<FullMapView>().0;
        // Draw a stroke across the frame's middle, then release it.
        point_at(&mut app, Vec2::splat(0.0));
        press_left(&mut app);
        point_at(&mut app, Vec2::new(0.1, 0.0));
        slide(&mut app, Vec2::ZERO);
        release_left(&mut app);
        app.update();
        assert_eq!(app.world().resource::<MapStrokes>().strokes().len(), 1);
        // A right click on the stroke's first point rubs it out, and drops no
        // note there either.
        point_at(&mut app, Vec2::splat(0.0));
        right_click(&mut app);
        assert!(
            app.world().resource::<MapStrokes>().is_empty(),
            "the stroke under the pointer goes"
        );
        assert_eq!(app.world().resource::<MapDraft>().0, None, "no note");
        // A fresh stroke across the same spot, then a pin right on it: the
        // pin wins the right click, so it goes and the stroke stays.
        point_at(&mut app, Vec2::splat(0.0));
        press_left(&mut app);
        point_at(&mut app, Vec2::new(0.1, 0.0));
        slide(&mut app, Vec2::ZERO);
        release_left(&mut app);
        app.update();
        assert_eq!(app.world().resource::<MapStrokes>().strokes().len(), 1);
        let pinned = world_at(to_map(view, Vec2::splat(0.5)));
        let mut marks = MapMarks::default();
        marks.place(pinned, "p");
        app.insert_resource(marks);
        point_at(&mut app, Vec2::splat(0.0));
        right_click(&mut app);
        assert!(
            app.world().resource::<MapMarks>().marks().is_empty(),
            "the pin goes first"
        );
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes().len(),
            1,
            "and the stroke under it stays"
        );
        assert_eq!(app.world().resource::<MapDraft>().0, None, "no note");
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
        let mut marks = MapMarks::default();
        let pinned = world_at(to_map(view, Vec2::splat(0.5)));
        marks.place(pinned, "p");
        app.insert_resource(marks);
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
            app.world().resource::<MapMarks>().marks()[0].at,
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
            app.world().resource::<MapMarks>().marks().len(),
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

    /// Leaves the pointer over the frame or off it, where a test needs it.
    fn hover(app: &mut App, over: bool, normalized: Vec2) {
        let mut cursors = app.world_mut().query::<&mut RelativeCursorPosition>();
        for mut cursor in cursors.iter_mut(app.world_mut()) {
            cursor.cursor_over = over;
            cursor.normalized = Some(normalized);
        }
    }

    #[test]
    fn a_stroke_ends_where_the_pointer_leaves_the_sheet() {
        let mut app = app();
        point_at(&mut app, Vec2::splat(0.0));
        press_left(&mut app);
        point_at(&mut app, Vec2::new(0.1, 0.0));
        slide(&mut app, Vec2::ZERO);
        assert_eq!(
            app.world()
                .resource::<MapPen>()
                .stroke()
                .map(|stroke| stroke.points.len()),
            Some(2)
        );
        // The pointer leaves the frame: the stroke is kept where it was drawn.
        hover(&mut app, false, Vec2::new(0.4, 0.0));
        app.update();
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "a stroke never reaches outside the sheet"
        );
        assert_eq!(app.world().resource::<MapStrokes>().strokes().len(), 1);
        let kept = app.world().resource::<MapStrokes>().strokes()[0]
            .points
            .len();
        // Back over the sheet with the button still down: nothing extends.
        hover(&mut app, true, Vec2::new(0.3, 0.0));
        app.update();
        assert!(!app.world().resource::<MapPen>().drawing());
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes()[0]
                .points
                .len(),
            kept
        );
    }

    #[test]
    fn rubbing_out_the_pin_a_drag_holds_ends_the_drag_with_it() {
        // Right-clicking a dragged pin removes it; the drag's index must not
        // outlive it, or the button still held shoves whichever pin is placed
        // at that index next.
        let mut app = app();
        zoom_in(&mut app);
        let view = app.world().resource::<FullMapView>().0;
        let mut marks = MapMarks::default();
        marks.place(world_at(to_map(view, Vec2::splat(0.5))), "held");
        app.insert_resource(marks);
        press_left(&mut app);
        // The pin follows the pointer: move it off the frame's middle and then
        // give the drag a frame's motion, as a real drag does.
        point_at(&mut app, Vec2::new(-0.1, -0.1));
        slide(&mut app, Vec2::new(10.0, 10.0));
        let dragged = app.world().resource::<MapMarks>().marks()[0].at;
        assert!(dragged.distance(world_at(to_map(view, Vec2::splat(0.5)))) > 0.0);
        right_click(&mut app);
        assert!(
            app.world().resource::<MapMarks>().marks().is_empty(),
            "the click rubbed the dragged pin out"
        );
        // The next pin takes the removed one's index. It is far from the
        // pointer, so a drag still holding that index would pull it there.
        let view = app.world().resource::<FullMapView>().0;
        let fresh = world_at(to_map(view, Vec2::new(0.1, 0.1)));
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
    fn a_pin_drag_moves_only_the_pin() {
        let mut app = app();
        zoom_in(&mut app);
        let view = app.world().resource::<FullMapView>().0;
        // A pin under the pointer (the frame's middle): the press takes it.
        let mut marks = MapMarks::default();
        marks.place(world_at(to_map(view, Vec2::splat(0.5))), "p");
        app.insert_resource(marks);
        press_left(&mut app);
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "the pin took the press, not the pen"
        );
        hover(&mut app, true, Vec2::new(0.2, 0.1));
        slide(&mut app, Vec2::new(50.0, 50.0));
        assert_eq!(
            app.world().resource::<FullMapView>().0,
            view,
            "the map stays"
        );
        let moved = app.world().resource::<MapMarks>().marks()[0].at;
        let target = world_at(to_map(view, Vec2::new(0.7, 0.6)));
        assert!(moved.distance(target) < 1e-2, "the pin follows the pointer");
        assert!(app.world().resource::<MapStrokes>().is_empty());
        release_left(&mut app);
        app.update();
        // The pin drag clamps to the sheet: dragged into the black bars it
        // stops on the sheet's edge.
        press_left(&mut app);
        hover(&mut app, true, Vec2::new(-0.45, 0.0));
        slide(&mut app, Vec2::new(1.0, 0.0));
        let at = app.world().resource::<MapMarks>().marks()[0].at;
        assert!(on_sheet(on_map(at)), "the pin stays on the sheet: {at}");
        release_left(&mut app);
        app.update();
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
        let out = map_plugin().home_view().zoomed(-50.0, [0.5; 2], ZOOM_MAX);
        app.insert_resource(FullMapView(out));
        // Left of the sheet (it spans about 0.23..0.77 of the frame's width).
        point_at(&mut app, Vec2::new(-0.45, 0.0));
        assert!(!on_sheet(to_map(out, Vec2::new(0.05, 0.5))));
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
        let out = map_plugin().home_view().zoomed(-50.0, [0.5; 2], ZOOM_MAX);
        app.insert_resource(FullMapView(out));
        let mut marks = MapMarks::default();
        marks.place(world_at(to_map(out, Vec2::splat(0.5))), "p");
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
        use crate::world::{SURVEY_RANGE, new_survey};
        let mut explored = new_survey();
        let far = Vec2::new(-1400.0, 500.0);
        assert!(!explored.contains(far.to_array()));
        let mut marks = MapMarks::default();
        marks.place(far, "unsurveyed");
        assert!(!explored.contains(far.to_array()), "a pin reveals nothing");
        explored.reveal_around([840.0, -113.0], SURVEY_RANGE);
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
        let draft = &app.world().resource::<MapDraft>().0;
        draft.as_ref().map(|draft| draft.note.clone())
    }

    #[test]
    fn notes_fit_right_left_and_clamped_inside_the_frame() {
        let frame = Vec2::new(600.0, 300.0);
        let size = Vec2::new(200.0, 22.0);
        let pin = Vec2::new(100.0, 100.0);
        assert!(note_origin(pin, size, frame).x > pin.x);
        let pin = Vec2::new(590.0, 100.0);
        assert!(note_origin(pin, size, frame).x + size.x < pin.x);
        let pin = Vec2::new(300.0, 295.0);
        let wide = Vec2::new(576.0, 44.0);
        let origin = note_origin(pin, wide, frame);
        assert!(origin.cmpge(Vec2::splat(NOTE_EDGE)).all());
        assert!((origin + wide).cmple(frame - NOTE_EDGE).all());
        assert!(origin.y + wide.y <= pin.y);
        let top = note_origin(Vec2::new(100.0, 0.0), size, frame);
        assert_eq!(top.y, NOTE_EDGE);
    }

    #[test]
    fn note_bounds_for_long_words_at_corners_and_centre() {
        // A conservative measured 40-character word: simulate WordOrCharacter
        // wrapping at each cap, with a 22 px measured line height.
        let word_width = NOTE_CHARS as f32 * NOTE_SIZE;
        for width in [150.0, 200.0, 300.0, 600.0, 1030.0] {
            let frame = Vec2::new(width, 200.0);
            let cap = note_width(width);
            assert_eq!(cap, width - 2.0 * NOTE_EDGE);
            let size = Vec2::new(word_width.min(cap), (word_width / cap).ceil() * 22.0);
            for corner in [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE, Vec2::splat(0.5)] {
                let origin = note_origin(corner * frame, size, frame);
                assert!(origin.cmpge(Vec2::splat(NOTE_EDGE)).all());
                assert!((origin + size).cmple(frame - NOTE_EDGE).all());
            }
        }
        // A frame narrower than a glyph cannot fit it; the cap does not
        // shrink the glyph. A taller-than-frame word starts at the top.
        assert_eq!(note_width(10.0), NOTE_SIZE);
        let size = Vec2::new(210.0, 240.0);
        for corner in [Vec2::ZERO, Vec2::X, Vec2::Y, Vec2::ONE, Vec2::splat(0.5)] {
            let frame = Vec2::new(200.0, 100.0);
            assert_eq!(note_origin(corner * frame, size, frame), Vec2::ZERO);
            let frame = Vec2::new(20.0, 12.0);
            let size = Vec2::new(NOTE_SIZE, 22.0);
            let origin = note_origin(corner * frame, size, frame);
            assert_eq!(origin.y, 0.0);
            assert!(origin.x >= 0.0 && origin.x + size.x <= frame.x);
        }
    }

    /// Supply the text box sizes that the headless HUD fixture cannot measure.
    fn measured_notes(app: &mut App, size: Vec2) {
        let world = app.world_mut();
        let entities = world
            .query_filtered::<Entity, With<PinNote>>()
            .iter(world)
            .collect::<Vec<_>>();
        assert!(!entities.is_empty());
        for entity in entities {
            world.entity_mut(entity).insert(ComputedNode {
                size,
                inverse_scale_factor: 1.0,
                ..default()
            });
        }
    }

    #[test]
    fn all_nine_note_copies_have_the_same_layout_and_origin() {
        let mut app = ui_app();
        let mut marks = MapMarks::default();
        let view = app.world().resource::<FullMapView>().0;
        let share = to_map(view, Vec2::new(0.95, 0.5));
        marks.place(world_at(share), "MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM");
        app.insert_resource(marks);
        app.update();
        let size = Vec2::new(240.0, 22.0);
        measured_notes(&mut app, size);
        app.update();
        let world = app.world_mut();
        let mut notes = world.query::<(&PinNote, &Node, &TextLayout, &LabelOffset, &UiTransform)>();
        let copies = notes.iter(world).collect::<Vec<_>>();
        assert_eq!(copies.len(), 9);
        let (pin, layout, _, _, _) = copies[0];
        let frame = Vec2::new(1000.0, 600.0);
        let origin = note_origin(to_frame(view, pin.0) * frame, size, frame);
        assert!(origin.x + size.x < 950.0);
        for (other, node, text_layout, offset, transform) in copies {
            assert_eq!(node, layout);
            assert_eq!(node.max_width, Val::Px(992.0));
            assert_eq!(text_layout.linebreak, LineBreak::WordOrCharacter);
            assert_eq!(
                note_origin(to_frame(view, other.0) * frame, size, frame),
                origin
            );
            assert_eq!(
                transform.translation,
                Val2::px(origin.x + offset.0.x, origin.y + offset.0.y)
            );
        }
    }

    #[derive(Resource, Default)]
    struct ChangedNotes(Vec<Entity>);

    /// Read change detection inside the schedule: App::update clears the
    /// world's change trackers at the end of the frame.
    fn record_note_changes(
        notes: Query<(Entity, Ref<UiTransform>), With<PinNote>>,
        mut changed: ResMut<ChangedNotes>,
    ) {
        changed.0 = notes
            .iter()
            .filter_map(|(entity, transform)| transform.is_changed().then_some(entity))
            .collect();
        changed.0.sort_unstable();
    }

    fn note_change_app() -> (App, Vec<Entity>) {
        let mut app = ui_app();
        app.init_resource::<ChangedNotes>()
            .add_systems(PostUpdate, record_note_changes.after(place_notes));
        let mut view = app.world().resource::<FullMapView>().0;
        view.zoom = 2.0;
        app.insert_resource(FullMapView(view));
        let mut marks = MapMarks::default();
        marks.place(world_at(to_map(view, Vec2::new(0.95, 0.5))), "visible");
        marks.place(world_at(to_map(view, Vec2::new(1.2, 0.5))), "off frame");
        app.insert_resource(marks);
        app.update();
        measured_notes(&mut app, Vec2::new(100.0, 22.0));
        app.update();
        let world = app.world_mut();
        let mut visible = world
            .query::<(Entity, &PinNote)>()
            .iter(world)
            .filter_map(|(entity, pin)| on_sheet(to_frame(view, pin.0)).then_some(entity))
            .collect::<Vec<_>>();
        visible.sort_unstable();
        assert_eq!(visible.len(), 9);
        assert_eq!(world.resource::<ChangedNotes>().0, visible);
        for (entity, shown) in world
            .query_filtered::<(Entity, &Visibility), With<PinNote>>()
            .iter(world)
        {
            assert_eq!(*shown == Visibility::Inherited, visible.contains(&entity));
        }
        (app, visible)
    }

    #[test]
    fn an_idle_second_note_placement_changes_no_transforms() {
        let (mut app, _) = note_change_app();
        app.update();
        assert!(app.world().resource::<ChangedNotes>().0.is_empty());
    }

    #[test]
    fn panning_and_resizing_change_only_the_affected_note_transforms() {
        let (mut app, visible) = note_change_app();
        let mut view = app.world().resource::<FullMapView>().0;
        view.centre[0] += 0.02;
        app.insert_resource(FullMapView(view));
        app.update();
        assert_eq!(app.world().resource::<ChangedNotes>().0, visible);
        app.update();
        assert!(app.world().resource::<ChangedNotes>().0.is_empty());
        let world = app.world_mut();
        let frame = world
            .query_filtered::<Entity, With<FullMapFrame>>()
            .single(world)
            .expect("frame");
        world
            .get_mut::<ComputedNode>(frame)
            .expect("frame size")
            .size
            .x = 150.0;
        app.update();
        assert_eq!(app.world().resource::<ChangedNotes>().0, visible);
        let world = app.world_mut();
        for node in world.query_filtered::<&Node, With<PinNote>>().iter(world) {
            assert_eq!(node.max_width, Val::Px(142.0));
        }
        app.update();
        assert!(app.world().resource::<ChangedNotes>().0.is_empty());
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
    /// The ink the map has drawn: one node per stroke segment, in a stable
    /// order.
    fn ink_segments(app: &mut App) -> Vec<Entity> {
        let world = app.world_mut();
        let mut segments = world
            .query_filtered::<Entity, With<crate::ui::map_pen::StrokeSegment>>()
            .iter(world)
            .collect::<Vec<_>>();
        segments.sort_unstable();
        segments
    }

    /// The drawn segments' pixel lengths and thicknesses, which a zoom
    /// changes even when the number of nodes stays the same.
    fn ink_sizes(app: &mut App) -> Vec<(f32, f32)> {
        let world = app.world_mut();
        let mut sizes = world
            .query_filtered::<&Node, With<crate::ui::map_pen::StrokeSegment>>()
            .iter(world)
            .filter_map(|node| match (node.width, node.height) {
                (Val::Px(width), Val::Px(height)) => Some((width, height)),
                _ => None,
            })
            .collect::<Vec<_>>();
        sizes.sort_by(|a, b| a.0.total_cmp(&b.0));
        sizes
    }

    /// The fill and keyline of every drawn segment, in a stable order.
    fn ink_colours(app: &mut App) -> Vec<(BackgroundColor, BorderColor)> {
        let world = app.world_mut();
        world
            .query_filtered::<(&BackgroundColor, &BorderColor), With<crate::ui::map_pen::StrokeSegment>>()
            .iter(world)
            .map(|(fill, border)| (*fill, *border))
            .collect()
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
    fn a_press_move_release_draws_through_the_real_systems_frame_by_frame() {
        // The map's own `PreUpdate` input and its `Update` chain, in the
        // game's order, with the ink on the sheet: the live stroke is shown as
        // it grows, the release keeps it, and the frames after it are idle.
        let mut app = ui_app();
        assert!(
            ink_segments(&mut app).is_empty(),
            "no strokes to begin with"
        );
        point_at(&mut app, Vec2::splat(0.0));
        press_left(&mut app);
        assert!(
            app.world().resource::<MapPen>().drawing(),
            "the press started a stroke"
        );
        assert!(ink_segments(&mut app).is_empty(), "one point is no segment");
        point_at(&mut app, Vec2::new(0.1, 0.0));
        app.update();
        assert_eq!(ink_segments(&mut app).len(), 1, "the live segment");
        assert_eq!(
            ink_colours(&mut app),
            vec![(
                BackgroundColor(ink(crate::world::STROKE_COLOURS[0])),
                BorderColor::all(ink(KEYLINE))
            )],
            "the pen's default orange over the keyline"
        );
        point_at(&mut app, Vec2::new(0.2, 0.0));
        app.update();
        assert_eq!(ink_segments(&mut app).len(), 2, "the second live segment");
        assert!(
            app.world().resource::<MapStrokes>().is_empty(),
            "not kept before the release"
        );
        release_left(&mut app);
        app.update();
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "the release ends the pen"
        );
        let strokes = app.world().resource::<MapStrokes>();
        assert_eq!(strokes.strokes().len(), 1);
        assert_eq!(strokes.strokes()[0].points.len(), 2, "a straight line");
        let kept = strokes.strokes()[0].clone();
        let first = ink_segments(&mut app);
        assert_eq!(first.len(), 1, "the kept stroke's one segment");
        for frame in 0..4 {
            app.update();
            assert_eq!(ink_segments(&mut app), first, "idle frame {frame}");
            assert_eq!(
                app.world().resource::<MapStrokes>().strokes()[0],
                kept,
                "idle frame {frame} kept the stroke"
            );
        }
    }

    #[test]
    fn an_idle_map_and_a_slide_draw_no_new_stroke_nodes_but_a_zoom_does() {
        // The ink is rebuilt when a stroke changes, the map opens or the zoom
        // changes; a slide at a constant zoom moves the sheet, and the stroke
        // with it, without redrawing a single node.
        let mut app = ui_app();
        draw_stroke(&mut app, Vec2::splat(0.0), Vec2::new(0.1, 0.0));
        app.update();
        let first = ink_segments(&mut app);
        let first_sizes = ink_sizes(&mut app);
        assert_eq!(first.len(), 1);
        for frame in 0..5 {
            app.update();
            assert_eq!(ink_segments(&mut app), first, "idle frame {frame}");
            assert_eq!(ink_sizes(&mut app), first_sizes, "idle frame {frame}");
        }
        let view = app.world().resource::<FullMapView>().0;
        let mut slid = view;
        slid.centre[0] = (slid.centre[0] + 0.01).clamp(0.0, 1.0);
        app.insert_resource(FullMapView(slid));
        app.update();
        assert_eq!(
            ink_segments(&mut app),
            first,
            "a slide at one zoom redraws nothing"
        );
        assert_eq!(ink_sizes(&mut app), first_sizes);
        let mut closer = view;
        closer.zoom = (view.zoom * 2.0).min(4.0);
        app.insert_resource(FullMapView(closer));
        app.update();
        let zoomed = ink_segments(&mut app);
        assert_eq!(
            zoomed.len(),
            first.len(),
            "the same stroke, the same one bar"
        );
        assert_ne!(
            ink_sizes(&mut app),
            first_sizes,
            "a zoom rebuilds the pixels longer"
        );
    }

    #[test]
    fn the_map_closing_with_the_button_held_keeps_the_stroke_and_ends_the_pen() {
        let mut app = ui_app();
        start_stroke(&mut app, Vec2::splat(0.0), Vec2::new(0.1, 0.0));
        assert!(app.world().resource::<MapPen>().drawing());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyM);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset(KeyCode::KeyM);
        assert!(!map_shown(&mut app), "M closed the map");
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "the closing frame ended the stroke"
        );
        let strokes = app.world().resource::<MapStrokes>();
        assert_eq!(strokes.strokes().len(), 1, "what was drawn is kept");
        let kept = strokes.points();
        // The button is still down as far as anything can tell: moving the
        // pointer adds no point and starts no stroke.
        point_at(&mut app, Vec2::new(0.3, 0.1));
        app.update();
        assert!(!app.world().resource::<MapPen>().drawing());
        assert_eq!(app.world().resource::<MapStrokes>().points(), kept);
        assert_eq!(app.world().resource::<MapStrokes>().strokes().len(), 1);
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
        // first `Update`).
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

    #[test]
    fn a_stroke_ended_at_the_per_stroke_cap_does_not_resume_while_the_button_is_held() {
        // The stroke's own cap (256 points) ends it with the map's whole budget
        // (4096) still nearly all free, unlike the last-two-points test: a held
        // button must still not resume it, and the next press must start a
        // fresh stroke.
        let mut app = app();
        point_at(&mut app, Vec2::splat(0.0));
        press_left(&mut app);
        assert!(
            app.world().resource::<MapPen>().drawing(),
            "the press started a stroke"
        );
        // Back and forth across a frame-tenth of a percent, past the pen's
        // four-screen-pixel step at this zoom: a point a frame.
        for step in 0..STROKE_POINTS {
            let x = if step % 2 == 0 { 0.01 } else { 0.0 };
            point_at(&mut app, Vec2::new(x, 0.0));
            app.update();
            if !app.world().resource::<MapPen>().drawing() {
                break;
            }
        }
        assert!(
            !app.world().resource::<MapPen>().drawing(),
            "the per-stroke cap ended the stroke"
        );
        assert_eq!(
            app.world().resource::<MapStrokes>().strokes().len(),
            1,
            "and kept it"
        );
        let kept = app.world().resource::<MapStrokes>().points();
        assert!(
            kept + STROKE_POINTS <= STROKE_TOTAL_POINTS,
            "the whole budget is far from spent: {kept} points"
        );
        // The button is held: more movement draws nothing.
        point_at(&mut app, Vec2::new(0.02, 0.0));
        app.update();
        assert!(!app.world().resource::<MapPen>().drawing());
        assert_eq!(app.world().resource::<MapStrokes>().points(), kept);
        // Released and pressed again, a fresh stroke starts: there is room.
        release_left(&mut app);
        app.update();
        point_at(&mut app, Vec2::new(-0.2, -0.2));
        press_left(&mut app);
        assert!(
            app.world().resource::<MapPen>().drawing(),
            "a fresh press starts another stroke"
        );
        release_left(&mut app);
        app.update();
        assert_eq!(
            app.world().resource::<MapStrokes>().points(),
            kept,
            "a one-point stroke is dropped"
        );
    }

    /// A colour as CIELAB, for the pen palette's distances.
    fn lab(colour: Vec3) -> Vec3 {
        let (x, y, z) = (
            0.412_456_4 * colour.x + 0.357_576_1 * colour.y + 0.180_437_5 * colour.z,
            0.212_672_9 * colour.x + 0.715_152_2 * colour.y + 0.072_175_0 * colour.z,
            0.019_333_9 * colour.x + 0.119_192_0 * colour.y + 0.950_304_1 * colour.z,
        );
        let f = |t: f32| {
            let limit = (6.0_f32 / 29.0).powi(3);
            if t > limit {
                t.cbrt()
            } else {
                t / (3.0 * (6.0_f32 / 29.0).powi(2)) + 4.0 / 29.0
            }
        };
        let (fx, fy, fz) = (f(x / 0.950_47), f(y), f(z / 1.088_83));
        Vec3::new(116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz))
    }

    /// How far apart two colours look to a colour vision, as CIE76 ΔE.
    fn delta_e76(a: Color, b: Color, vision: [[f32; 3]; 3]) -> f32 {
        (lab(seen(a, vision)) - lab(seen(b, vision))).length()
    }

    #[test]
    fn the_pens_five_colours_are_distinct_and_read_on_its_keyline() {
        // The five fills, measured under the ordinary eye and the three
        // dichromacies: every pair is at least ΔE76 15 apart (the worst is sky
        // blue against bluish green under tritanopia, 16.05). Each fill reads
        // at least 5:1 off the near-black keyline (the worst is bluish green
        // under deuteranopia, 5.42:1) and at least 4.5:1 off the fog (the worst
        // is bluish green under deuteranopia, 4.87:1); the keyline itself is
        // 8.48:1 off the sampled pale paper. The numbers were measured offline
        // before the thresholds were chosen.
        let keyline = ink(KEYLINE);
        let paper = ink(PAPER);
        let fog = ink(FOG_SMOKE);
        assert!(contrast(keyline, paper, VISION[0].1) >= READABLE);
        for (vision_name, vision) in VISION {
            for (index, &fill) in crate::world::STROKE_COLOURS.iter().enumerate() {
                let fill = ink(fill);
                let on_keyline = contrast(fill, keyline, vision);
                assert!(
                    on_keyline >= 5.0,
                    "colour {index} against the keyline: {on_keyline:.2}:1 under {vision_name}"
                );
                let on_fog = contrast(fill, fog, vision);
                assert!(
                    on_fog >= 4.5,
                    "colour {index} over the fog: {on_fog:.2}:1 under {vision_name}"
                );
            }
            let colours = crate::world::STROKE_COLOURS;
            for (first, a) in colours.iter().enumerate() {
                for (second, b) in colours.iter().enumerate().skip(first + 1) {
                    let apart = delta_e76(ink(*a), ink(*b), vision);
                    assert!(
                        apart >= 15.0,
                        "colours {first} and {second} look alike: ΔE76 {apart:.2} under {vision_name}"
                    );
                }
            }
        }
    }
}
