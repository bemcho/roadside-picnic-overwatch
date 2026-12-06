//! The player's own pen on the M map: a left press on the sheet (not on a pin,
//! a swatch or the black bars beside a zoomed-out sheet) starts a stroke of the
//! chosen colour, a drag draws it, and letting go keeps it. Five swatches in
//! the frame choose the colour, a right click on a stroke rubs it out (a pin
//! under the pointer wins), and Backspace undoes the last stroke. The strokes
//! live in `world::MapStrokes` (world metres, saved with the game); this
//! module owns the gesture, the palette's swatches and the sheet's ink.
//!
//! The gesture is one state machine, [`MapPen`], and every way a stroke can end
//! goes through [`end_stroke`]: the button's release, the map closing, a note
//! opening, the pointer leaving the sheet or the window, the window losing
//! focus (no release is synthesized for a button let go outside it), a pin or
//! stroke being rubbed out and the point caps. A held button never resumes a
//! stroke once it has ended; only a fresh press starts one. The pen rides the
//! sheet's own scale and slide: `draw_strokes` rebuilds the stroke's nodes only
//! when a stroke changes, the map opens or the zoom (or the frame's size)
//! changes, never on a slide or an idle frame.

use bevy::prelude::*;

use super::map::{KEYLINE, MapFrame, MapInk, MapOverlay, NOTE_FILL, ink, on_map};
use super::map_view::{MapView, ZOOM_MAX, ZOOM_MIN};
use crate::world::{
    MAP_SIZE, METERS_PER_PIXEL, MapStrokes, STROKE_COLOURS, STROKE_POINTS, STROKE_TOTAL_POINTS,
    Stroke, point_to_segment, simplify, spaced,
};

/// The pointer must move this far on screen (logical pixels) before the pen
/// adds a point: the same step at every zoom, converted through the view.
const PEN_SPACING: f32 = 4.0;
/// A released stroke is simplified to within this many screen pixels, at the
/// zoom it was released at.
const PEN_SIMPLIFY: f32 = 1.5;
/// How close on screen the pointer must come to a stroke's line for a right
/// click to rub it out.
pub(super) const STROKE_REACH: f32 = 8.0;
/// The swatches: side, gap and margin inside the frame's padding box.
const SWATCH: f32 = 24.0;
const SWATCH_GAP: f32 = 6.0;
const SWATCH_MARGIN: f32 = 8.0;
/// The frame's border, in pixels (`map::spawn_map`), between the frame's outer
/// edge - where the pointer's share is measured - and the swatches' box.
const FRAME_BORDER: f32 = 2.0;
/// A stroke's thickness on screen, keyline included, at the painted map's zoom
/// and at the closest zoom: it grows gently, so a zoomed-in stroke covers no
/// more map than a zoomed-out one. A pencil's line, not the marker it first
/// was: 3.2 px at the painted map and 4 at the closest zoom, against 5 and 8,
/// and the fill between the keylines - the coloured ink - a third of its old
/// width. 3.2 is the thinnest law that keeps a pixel of fill at every zoom (see
/// [`STROKE_KEYLINE`]): the law falls to 3.08 px at `ZOOM_MIN`, and a bar under
/// 3 px can round to a 2 px row that a 1 px keyline on each side would eat
/// whole.
const STROKE_MIN: f32 = 3.2;
const STROKE_MAX: f32 = 4.0;
/// The near-black keyline around a stroke, in pixels: the fill is what reads on
/// the fog, the keyline what reads on the pale paper. It stays a whole pixel:
/// `bevy_ui` lays a border out from taffy's rounded layout, which rounds each
/// border edge to a whole physical pixel (`round(cum + edge) - round(cum)`), so
/// a half-pixel keyline would come and go, edge by edge and bar by bar, with
/// where the segment happens to sit. One pixel is the smallest that always
/// draws.
const STROKE_KEYLINE: f32 = 1.0;
/// A segment shorter than this on screen is not drawn: at the caps the sheet
/// holds at most 4096 points, so the most nodes it can ask for is one per
/// segment. The fewest strokes that can hold 4096 points is 16 (256 points a
/// stroke), so there are at most 4096 - 16 = 4080 segments, before this skip.
const MIN_SEGMENT: f32 = 1.0;

/// The pen's chosen colour and the stroke being drawn, if any. The colour is a
/// preference, kept across the map's open and close and not saved; the stroke
/// in flight is the player's hand, committed to [`MapStrokes`] when it ends.
#[derive(Resource, Debug, Default, PartialEq)]
pub(crate) struct MapPen {
    colour: u8,
    stroke: Option<Stroke>,
}

/// What adding the pointer's position to the stroke did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PenStep {
    /// No stroke is being drawn.
    Idle,
    /// The point was not added (the pointer has not moved far enough).
    Held,
    /// The point was added and the stroke goes on.
    Added,
    /// The point was added and a cap ended the stroke: commit it now.
    Ended,
}

impl MapPen {
    pub fn colour(&self) -> u8 {
        self.colour
    }

    pub fn stroke(&self) -> Option<&Stroke> {
        self.stroke.as_ref()
    }

    pub fn drawing(&self) -> bool {
        self.stroke.is_some()
    }

    /// Chooses a swatch's colour; a swatch the pen already wears changes
    /// nothing (so the stroke ink is not redrawn for a no-op click).
    pub fn choose(&mut self, colour: u8) -> bool {
        if usize::from(colour) >= STROKE_COLOURS.len() || colour == self.colour {
            return false;
        }
        self.colour = colour;
        true
    }

    /// Starts a stroke at `at` in the world's metres, unless the map's stroke
    /// room is already spent: at the stroke cap (`world::strokes::STROKE_CAP`,
    /// 64) or when the whole point budget has room for fewer than a stroke's
    /// two points, the player must undo or rub one out.
    pub fn begin(&mut self, at: Vec2, strokes: &MapStrokes) -> bool {
        if strokes.is_full() || strokes.points() + 2 > STROKE_TOTAL_POINTS || !at.is_finite() {
            return false;
        }
        self.stroke = Some(Stroke {
            colour: self.colour,
            points: vec![at],
        });
        true
    }

    /// Whether the pointer has moved far enough from the stroke's last point
    /// for another one (see [`spaced`]).
    pub fn needs_point(&self, at: Vec2, spacing: f32) -> bool {
        self.stroke
            .as_ref()
            .and_then(|stroke| stroke.points.last())
            .is_some_and(|last| spaced(*last, at, spacing))
    }

    /// Adds a point the stroke is due (the caller has checked
    /// [`Self::needs_point`]): `used` is the points the committed strokes hold.
    /// A stroke that reaches its own cap or the map's whole point budget ends
    /// here, at the cap.
    pub fn extend(&mut self, at: Vec2, used: usize) -> PenStep {
        let Some(stroke) = self.stroke.as_mut() else {
            return PenStep::Idle;
        };
        if !at.is_finite() {
            return PenStep::Held;
        }
        stroke.points.push(at);
        if stroke.points.len() >= STROKE_POINTS || used + stroke.points.len() >= STROKE_TOTAL_POINTS
        {
            return PenStep::Ended;
        }
        PenStep::Added
    }

    /// Ends the stroke: simplified to within `tolerance` metres and kept if at
    /// least two points survive, dropped otherwise. Returns whether a stroke
    /// was kept.
    pub fn finish(&mut self, strokes: &mut MapStrokes, tolerance: f32) -> bool {
        let Some(stroke) = self.stroke.take() else {
            return false;
        };
        if stroke.points.len() < 2 {
            return false;
        }
        let points = simplify(&stroke.points, tolerance);
        if points.len() < 2 {
            return false;
        }
        strokes.place(stroke.colour, &points)
    }
}

/// The world's metres one screen pixel covers at a view and a frame `width`
/// pixels wide (logical, as the UI lays out). The painted map's width over the
/// frame's width, zoom included; a frame that is not laid out yet has no
/// scale, and answers zero.
pub(super) fn metres_per_px(view: &MapView, width: f32) -> f32 {
    if !width.is_finite() || width <= 0.0 || !view.zoom.is_finite() || view.zoom <= 0.0 {
        return 0.0;
    }
    MAP_SIZE.x * METERS_PER_PIXEL / (width * view.zoom)
}

/// The smallest step the pen's stroke takes, in metres at this view.
pub(super) fn pen_spacing(view: &MapView, width: f32) -> f32 {
    metres_per_px(view, width) * PEN_SPACING
}

/// The release's simplification tolerance, in metres at this view.
pub(super) fn release_tolerance(view: &MapView, width: f32) -> f32 {
    metres_per_px(view, width) * PEN_SIMPLIFY
}

/// A stroke's thickness on screen at a zoom, keyline included, in logical px
/// (`Val::Px`, which the display scale multiplies): 3.2 at the painted map and
/// 4 at the closest zoom, so it grows gently with the sheet - about 5 to 6
/// physical px at the walk's 1.5x. The keyline takes a logical pixel a side, so
/// the fill is 1 px at the painted map and 2 at the closest zoom; the law stays
/// at or above 3 px down to `ZOOM_MIN`, so the keyline never eats the fill
/// whole.
pub(super) fn stroke_px(zoom: f32) -> f32 {
    let zoom = zoom.clamp(ZOOM_MIN, ZOOM_MAX);
    STROKE_MIN + (STROKE_MAX - STROKE_MIN) * (zoom - 1.0) / (ZOOM_MAX - 1.0)
}

/// Ends the stroke in flight, if any: every path that ends a stroke calls
/// this, so the pen has one way out. `frame` is the map frame's size in
/// logical pixels, for the release's tolerance; an unmeasured frame keeps the
/// stroke's points as they are.
pub(super) fn end_stroke(
    pen: &mut MapPen,
    strokes: &mut MapStrokes,
    view: &MapView,
    frame: Option<Vec2>,
) {
    if !pen.drawing() {
        return;
    }
    let tolerance = frame.map_or(0.0, |size| release_tolerance(view, size.x));
    pen.finish(strokes, tolerance);
}

/// Ends a stroke because the map was closed by its own M toggle, in `Update`
/// right after the toggle: the frame the map closes commits what was drawn,
/// with the button still down. The other closes (a cut scene, the pause menu,
/// the death splash) have their own `OnEnter` runs of [`end_stroke_any`].
pub(super) fn end_pen(
    maps: Query<&Visibility, With<MapOverlay>>,
    frames: Query<&ComputedNode, With<MapFrame>>,
    view: Res<MapView>,
    (mut pen, mut strokes): (ResMut<MapPen>, ResMut<MapStrokes>),
) {
    let open = maps
        .single()
        .is_ok_and(|shown| *shown != Visibility::Hidden);
    if open || !pen.drawing() {
        return;
    }
    end_stroke(&mut pen, &mut strokes, &view, frame_px(&frames));
}

/// Ends a stroke because the screen was taken from the map (the pause menu,
/// the death splash, a cut scene): the map may still be open underneath, so
/// this does not ask whether it shows.
pub(super) fn end_stroke_any(
    frames: Query<&ComputedNode, With<MapFrame>>,
    view: Res<MapView>,
    (mut pen, mut strokes): (ResMut<MapPen>, ResMut<MapStrokes>),
) {
    if !pen.drawing() {
        return;
    }
    end_stroke(&mut pen, &mut strokes, &view, frame_px(&frames));
}

/// The map frame's size in logical pixels, when it has been laid out.
fn frame_px(frames: &Query<&ComputedNode, With<MapFrame>>) -> Option<Vec2> {
    frames
        .single()
        .ok()
        .map(|frame| frame.size() * frame.inverse_scale_factor)
        .filter(|size| size.min_element() > 0.0)
}

/// Backspace undoes the last stroke while the map is open and no note is open.
/// A note owns Backspace (it pops a letter and `capture_note_keys` clears the
/// key), and the game reads it nowhere else, so the undo takes no press from
/// anything. The map's open state is read after `toggle_map` (`end_pen` and the
/// undo sit right after the toggle in the same chain), so the frame M closes
/// the map undoes nothing.
pub(super) fn undo_stroke(
    keys: Res<ButtonInput<KeyCode>>,
    maps: Query<&Visibility, With<MapOverlay>>,
    draft: Res<super::map_pins::MapDraft>,
    mut strokes: ResMut<MapStrokes>,
) {
    if !keys.just_pressed(KeyCode::Backspace)
        || draft.typing()
        || !maps
            .single()
            .is_ok_and(|shown| *shown != Visibility::Hidden)
        || strokes.is_empty()
    {
        return;
    }
    strokes.undo();
}

/// Whether a point of the frame (pixels from its outer top-left) lies on the
/// sheet's paper rather than on the frame's own border, which is chrome: a
/// press there starts no stroke.
pub(super) fn on_paper(at: Vec2, size: Vec2) -> bool {
    at.cmpge(Vec2::splat(FRAME_BORDER)).all() && at.cmple(size - Vec2::splat(FRAME_BORDER)).all()
}

/// The swatch under a point of the frame (pixels from its outer top-left), if
/// any: five squares in a row along the frame's bottom-left, inside its
/// border's padding box. Pure, so the click and the drawn nodes agree.
pub(super) fn swatch_at(at: Vec2, size: Vec2) -> Option<u8> {
    if size.min_element() <= 0.0 || !at.is_finite() || !size.is_finite() {
        return None;
    }
    let bottom = size.y - FRAME_BORDER - SWATCH_MARGIN;
    if at.y < bottom - SWATCH || at.y > bottom {
        return None;
    }
    let along = at.x - FRAME_BORDER - SWATCH_MARGIN;
    if along < 0.0 {
        return None;
    }
    let pitch = SWATCH + SWATCH_GAP;
    let index = (along / pitch) as usize;
    if index >= STROKE_COLOURS.len() || along - index as f32 * pitch > SWATCH {
        return None;
    }
    Some(index as u8)
}

/// A swatch in the map frame: which colour.
#[derive(Component)]
pub(super) struct Swatch(u8);

/// One segment of a stroke's ink: a rounded bar in the pen's colour, a
/// near-black keyline around it.
#[derive(Component)]
pub(super) struct StrokeSegment;

/// The five colour swatches in the map frame, along its bottom-left, the
/// chosen one ringed: `chosen` is the pen's colour, which outlives a map that
/// is closed and opened again (or a new game) while the pen keeps it.
pub(super) fn spawn_swatches(frame: &mut ChildSpawnerCommands, chosen: u8) {
    for index in 0..STROKE_COLOURS.len() as u8 {
        let selected = index == chosen;
        frame.spawn((
            Swatch(index),
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(SWATCH_MARGIN + index as f32 * (SWATCH + SWATCH_GAP)),
                bottom: Val::Px(SWATCH_MARGIN),
                width: Val::Px(SWATCH),
                height: Val::Px(SWATCH),
                border: UiRect::all(Val::Px(if selected { 2.0 } else { 1.0 })),
                ..default()
            },
            BackgroundColor(ink(STROKE_COLOURS[index as usize])),
            BorderColor::all(ink(if selected { NOTE_FILL } else { KEYLINE })),
            Outline::new(
                Val::Px(if selected { 2.0 } else { 0.0 }),
                Val::ZERO,
                if selected { ink(KEYLINE) } else { Color::NONE },
            ),
        ));
    }
}

/// Rings the chosen swatch and unrings the rest, only when the choice changes.
pub(super) fn draw_swatches(
    pen: Res<MapPen>,
    mut swatches: Query<(&Swatch, &mut Node, &mut BorderColor, &mut Outline)>,
) {
    if !pen.is_changed() {
        return;
    }
    for (swatch, mut node, mut border, mut outline) in &mut swatches {
        let selected = swatch.0 == pen.colour();
        let width = if selected { 2.0 } else { 1.0 };
        let wanted = UiRect::all(Val::Px(width));
        if node.border != wanted {
            node.border = wanted;
        }
        let colour = BorderColor::all(ink(if selected { NOTE_FILL } else { KEYLINE }));
        if *border != colour {
            *border = colour;
        }
        let ring = Outline::new(
            Val::Px(if selected { 2.0 } else { 0.0 }),
            Val::ZERO,
            if selected { ink(KEYLINE) } else { Color::NONE },
        );
        if *outline != ring {
            *outline = ring;
        }
    }
}

/// The strokes as the ink layer draws them, plus the one being drawn.
///
/// The nodes are children of the sheet's ink layer, positioned by share of the
/// sheet, so the sheet's own zoom and slide carry them: the rebuild happens on
/// a change of the strokes, of the stroke in flight, of the map's open state,
/// or of the zoom (the segment lengths and the stroke's width are pixels) or
/// the frame's size; a slide at a constant zoom rebuilds nothing, and an idle
/// frame nothing at all.
pub(super) fn draw_strokes(
    mut commands: Commands,
    maps: Query<Ref<Visibility>, With<MapOverlay>>,
    frames: Query<&ComputedNode, With<MapFrame>>,
    ink_layers: Query<Entity, With<MapInk>>,
    drawn: Query<Entity, With<StrokeSegment>>,
    (strokes, pen, view): (Res<MapStrokes>, Res<MapPen>, Res<MapView>),
    mut built: Local<Option<(f32, Vec2)>>,
) {
    let Ok(shown) = maps.single() else {
        return;
    };
    if *shown == Visibility::Hidden {
        return;
    }
    let Ok(frame) = frames.single() else {
        return;
    };
    let size = frame.size() * frame.inverse_scale_factor;
    if size.min_element() <= 0.0 {
        return;
    }
    let now = (view.zoom, size);
    if *built == Some(now) && !(shown.is_changed() || strokes.is_changed() || pen.is_changed()) {
        return;
    }
    *built = Some(now);
    for segment in &drawn {
        commands.entity(segment).despawn();
    }
    let Ok(layer) = ink_layers.single() else {
        return;
    };
    let thickness = stroke_px(view.zoom);
    for stroke in strokes.strokes() {
        spawn_stroke(&mut commands, layer, stroke, &view, size, thickness);
    }
    if let Some(stroke) = pen.stroke() {
        spawn_stroke(&mut commands, layer, stroke, &view, size, thickness);
    }
}

/// Spawns one stroke's segments into the ink layer.
fn spawn_stroke(
    commands: &mut Commands,
    layer: Entity,
    stroke: &Stroke,
    view: &MapView,
    frame: Vec2,
    thickness: f32,
) {
    let Some(&colour) = STROKE_COLOURS.get(usize::from(stroke.colour)) else {
        return;
    };
    for pair in stroke.points.windows(2) {
        let (from, to) = (on_map(pair[0]), on_map(pair[1]));
        let across = (view.to_screen(to) - view.to_screen(from)) * frame;
        let length = across.length();
        if length < MIN_SEGMENT || !length.is_finite() {
            continue;
        }
        let middle = (from + to) * 0.5 * 100.0;
        commands.spawn((
            StrokeSegment,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(middle.x),
                top: Val::Percent(middle.y),
                width: Val::Px(length + thickness),
                height: Val::Px(thickness),
                border: UiRect::all(Val::Px(STROKE_KEYLINE)),
                border_radius: BorderRadius::all(Val::Px(thickness / 2.0)),
                ..default()
            },
            UiTransform {
                translation: Val2::percent(-50.0, -50.0),
                rotation: Rot2::radians(across.y.atan2(across.x)),
                ..UiTransform::IDENTITY
            },
            BackgroundColor(ink(colour)),
            BorderColor::all(ink(KEYLINE)),
            ChildOf(layer),
        ));
    }
}

/// The stroke under a point of the frame (pixels from its outer top-left),
/// within `reach` pixels of one of its segments: the nearest stroke, the
/// newest when two lie equally close (it is drawn on top). `None` when the
/// point is not on a stroke.
pub(super) fn stroke_near(
    strokes: &MapStrokes,
    view: &MapView,
    frame: Vec2,
    at: Vec2,
    reach: f32,
) -> Option<usize> {
    if frame.min_element() <= 0.0 || !at.is_finite() {
        return None;
    }
    let screen = |point: Vec2| view.to_screen(on_map(point)) * frame;
    let mut nearest: Option<(f32, usize)> = None;
    for (index, stroke) in strokes.strokes().iter().enumerate() {
        let points: Vec<Vec2> = stroke.points.iter().map(|point| screen(*point)).collect();
        let mut away = f32::INFINITY;
        for pair in points.windows(2) {
            away = away.min(point_to_segment(at, pair[0], pair[1]));
        }
        if away <= reach {
            let better = nearest.is_none_or(|(best, _)| away <= best);
            if better {
                nearest = Some((away, index));
            }
        }
    }
    nearest.map(|(_, index)| index)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A view at `zoom`, the sheet centred.
    fn view(zoom: f32) -> MapView {
        MapView {
            zoom,
            center: Vec2::splat(0.5),
        }
    }

    #[test]
    fn the_frames_own_border_is_chrome_and_not_paper() {
        let size = Vec2::new(1000.0, 600.0);
        assert!(on_paper(Vec2::new(2.0, 2.0), size), "the inner edge");
        assert!(on_paper(Vec2::new(500.0, 300.0), size));
        assert!(!on_paper(Vec2::new(1.0, 300.0), size), "the left border");
        assert!(
            !on_paper(Vec2::new(500.0, 599.0), size),
            "the bottom border"
        );
        assert!(!on_paper(Vec2::new(1000.0, 300.0), size), "outside");
        assert!(!on_paper(Vec2::new(500.0, 300.0), Vec2::ZERO), "no frame");
    }

    #[test]
    fn the_swatch_under_the_pointer_is_the_one_the_frame_draws_there() {
        let size = Vec2::new(1000.0, 600.0);
        for index in 0..STROKE_COLOURS.len() {
            let middle = Vec2::new(
                FRAME_BORDER + SWATCH_MARGIN + index as f32 * (SWATCH + SWATCH_GAP) + SWATCH / 2.0,
                size.y - FRAME_BORDER - SWATCH_MARGIN - SWATCH / 2.0,
            );
            assert_eq!(swatch_at(middle, size), Some(index as u8), "swatch {index}");
        }
        // The gaps and everything around the row take no click.
        let row_y = size.y - FRAME_BORDER - SWATCH_MARGIN - SWATCH / 2.0;
        assert_eq!(
            swatch_at(
                Vec2::new(FRAME_BORDER + SWATCH_MARGIN + SWATCH + 2.0, row_y),
                size
            ),
            None,
            "a gap"
        );
        assert_eq!(
            swatch_at(Vec2::new(4.0, row_y), size),
            None,
            "left of the row"
        );
        assert_eq!(
            swatch_at(Vec2::new(4.0 + SWATCH_MARGIN + 5.0 * 30.0, row_y), size),
            None,
            "past the row"
        );
        assert_eq!(swatch_at(Vec2::new(500.0, 100.0), size), None, "above it");
        assert_eq!(
            swatch_at(Vec2::new(500.0, size.y + 10.0), size),
            None,
            "below the frame"
        );
        assert_eq!(swatch_at(Vec2::splat(1.0), Vec2::ZERO), None, "no frame");
    }

    #[test]
    fn a_swatch_click_chooses_its_colour_and_a_repeat_changes_nothing() {
        let mut pen = MapPen::default();
        assert_eq!(pen.colour(), 0, "orange, the default");
        assert!(pen.choose(3));
        assert_eq!(pen.colour(), 3);
        assert!(!pen.choose(3), "a repeat is no change");
        assert!(!pen.choose(9), "no such swatch");
        assert_eq!(pen.colour(), 3);
    }

    #[test]
    fn the_pen_steps_a_screen_distance_at_every_zoom_and_ends_at_the_caps() {
        // The pen's step is four logical pixels on screen at every zoom, so the
        // world step it takes shrinks as the sheet is magnified: a move that is
        // four pixels at zoom 1 is sixteen at zoom 4, and one that is four at
        // zoom 4 is a quarter of the world distance it would be at zoom 1. The
        // spacing rule is right and this test's old arithmetic was wrong: the
        // same world move that is accepted at 1x is more than enough at 4x.
        let width = 1000.0;
        let one = view(1.0);
        let four = view(4.0);
        let step = metres_per_px(&one, width) * PEN_SPACING;
        assert!((pen_spacing(&one, width) - step).abs() < 1e-6);
        assert!((pen_spacing(&four, width) - step / 4.0).abs() < 1e-5);
        assert!(spaced(
            Vec2::ZERO,
            Vec2::new(step, 0.0),
            pen_spacing(&one, width)
        ));
        assert!(
            spaced(Vec2::ZERO, Vec2::new(step, 0.0), pen_spacing(&four, width)),
            "four screen pixels at 1x are sixteen at 4x: still a point"
        );
        // Four pixels at 4x is a quarter of that world step; anything shorter
        // is a still pointer to the pen at 4x, though it moved at 1x.
        let four_px_at_four = pen_spacing(&four, width);
        assert!(!spaced(
            Vec2::ZERO,
            Vec2::new(four_px_at_four * 0.9, 0.0),
            four_px_at_four
        ));
        assert!(!spaced(
            Vec2::ZERO,
            Vec2::new(four_px_at_four, 0.0),
            pen_spacing(&one, width)
        ));
        // An unmeasurable frame adds a point on any move but never on a still
        // pointer, and simplifies nothing on release.
        assert_eq!(metres_per_px(&one, 0.0), 0.0);
        assert_eq!(release_tolerance(&one, 0.0), 0.0);
        let mut pen = MapPen::default();
        let mut strokes = MapStrokes::default();
        assert!(pen.begin(Vec2::ZERO, &strokes));
        let mut at = Vec2::ZERO;
        let mut ended = false;
        for _ in 0..STROKE_POINTS - 1 {
            at.x += 1.0;
            ended |= pen.extend(at, strokes.points()) == PenStep::Ended;
        }
        assert!(ended, "the per-stroke cap ends it");
        assert_eq!(
            pen.stroke().map(|stroke| stroke.points.len()),
            Some(STROKE_POINTS)
        );
        assert!(pen.finish(&mut strokes, 0.0));
        assert_eq!(strokes.points(), STROKE_POINTS);
        // The whole budget ends the next stroke early too: once it is spent,
        // no new stroke starts at all.
        let mut pen = MapPen::default();
        while strokes.points() + STROKE_POINTS <= STROKE_TOTAL_POINTS {
            assert!(pen.begin(Vec2::ZERO, &strokes));
            for index in 0..STROKE_POINTS {
                if pen.extend(Vec2::new(index as f32, 0.0), strokes.points()) == PenStep::Ended {
                    break;
                }
            }
            pen.finish(&mut strokes, 0.0);
            if strokes.is_empty() || strokes.points() >= STROKE_TOTAL_POINTS {
                break;
            }
        }
        assert_eq!(strokes.points(), STROKE_TOTAL_POINTS);
        assert!(!pen.begin(Vec2::ZERO, &strokes), "no room for another");
    }

    #[test]
    fn the_pen_starts_no_stroke_once_the_map_holds_its_sixty_four() {
        let mut pen = MapPen::default();
        let mut strokes = MapStrokes::default();
        for _ in 0..crate::world::STROKE_CAP {
            assert!(strokes.place(0, &[Vec2::ZERO, Vec2::ONE]));
        }
        assert!(!pen.begin(Vec2::ZERO, &strokes), "the stroke cap");
        assert!(!pen.drawing());
    }

    #[test]
    fn a_stroke_is_dropped_unless_two_points_survive_simplification() {
        let mut pen = MapPen::default();
        let mut strokes = MapStrokes::default();
        assert!(pen.begin(Vec2::ZERO, &strokes));
        assert!(!pen.finish(&mut strokes, 0.0), "one point is no line");
        assert!(strokes.is_empty());
        // A release with the button held still: two points at the same spot
        // simplify to two, and a zero-length line is still a line.
        assert!(pen.begin(Vec2::ZERO, &strokes));
        pen.extend(Vec2::new(1.0, 0.0), 0);
        assert!(pen.finish(&mut strokes, 0.0));
        assert_eq!(strokes.strokes().len(), 1);
        // A simplify tolerance that flattens every point but one's own line
        // still keeps the ends, so a drawn line is never lost.
        assert!(pen.begin(Vec2::ZERO, &strokes));
        pen.extend(Vec2::new(1.0, 0.0), 1);
        assert!(pen.finish(&mut strokes, 1000.0));
        assert_eq!(strokes.strokes().len(), 2);
    }

    #[test]
    fn the_stroke_under_the_pointer_is_found_in_screen_pixels() {
        let view = view(1.0);
        let frame = Vec2::new(1000.0, 600.0);
        let mut strokes = MapStrokes::default();
        // A line across the painted map's middle, in world metres.
        let left = crate::world::map(600.0, 383.0);
        let right = crate::world::map(800.0, 383.0);
        strokes.place(0, &[left, right]);
        let middle = view.to_screen(on_map((left + right) / 2.0)) * frame;
        assert_eq!(
            stroke_near(&strokes, &view, frame, middle, STROKE_REACH),
            Some(0)
        );
        assert_eq!(
            stroke_near(
                &strokes,
                &view,
                frame,
                middle + Vec2::new(0.0, STROKE_REACH - 0.5),
                STROKE_REACH
            ),
            Some(0),
            "just within reach"
        );
        assert_eq!(
            stroke_near(
                &strokes,
                &view,
                frame,
                middle + Vec2::new(0.0, STROKE_REACH + 2.0),
                STROKE_REACH
            ),
            None,
            "out of reach"
        );
        // The newest of two equally near strokes wins.
        strokes.place(1, &[left, right]);
        assert_eq!(
            stroke_near(&strokes, &view, frame, middle, STROKE_REACH),
            Some(1)
        );
        // A stroke that is one point has no segment but is still found at it.
        let mut dot = MapStrokes::default();
        dot.place(
            2,
            &[
                middle_world(&view, &frame, middle),
                middle_world(&view, &frame, middle),
            ],
        );
        assert_eq!(
            stroke_near(&dot, &view, frame, middle, STROKE_REACH),
            Some(0)
        );
        assert_eq!(
            stroke_near(&dot, &view, Vec2::ZERO, middle, STROKE_REACH),
            None
        );
    }

    /// The world position under a point of the frame, for a test's stroke.
    fn middle_world(view: &MapView, frame: &Vec2, at: Vec2) -> Vec2 {
        crate::world::sheet_world(view.to_map(at / *frame) * crate::world::SHEET_SIZE)
    }

    #[test]
    fn a_stroke_grows_gently_with_the_zoom() {
        assert_eq!(stroke_px(1.0), STROKE_MIN);
        assert_eq!(stroke_px(ZOOM_MAX), STROKE_MAX);
        assert!(stroke_px(2.0) > stroke_px(1.0) && stroke_px(2.0) < stroke_px(ZOOM_MAX));
        assert_eq!(stroke_px(100.0), STROKE_MAX, "never past its widest");
        assert_eq!(stroke_px(-3.0), stroke_px(ZOOM_MIN));
    }

    #[test]
    fn the_ink_keeps_a_pixel_of_fill_at_every_zoom() {
        // The pen is a pencil now, not the marker it was (5 px at the painted
        // map, 8 at the closest zoom). The keyline stays a whole pixel - taffy
        // rounds each border edge to a physical pixel, so a half-pixel keyline
        // would drop off some bars - which leaves the fill two pixels narrower
        // than the bar, and no thinner than a pixel: a bar under 3 px can
        // round to 2 px and lose its fill to the keyline entirely. The law's
        // own value at the whole-world zoom (ZOOM_MIN, 768/1440) has to clear
        // 3 px too, which is what makes the painted map 3.2 rather than 3.
        for step in 0..=1000 {
            let zoom = ZOOM_MIN + (ZOOM_MAX - ZOOM_MIN) * step as f32 / 1000.0;
            let thickness = stroke_px(zoom);
            assert!(
                thickness - 2.0 * STROKE_KEYLINE >= 1.0,
                "the fill thins to {} px at zoom {zoom}",
                thickness - 2.0 * STROKE_KEYLINE
            );
            assert!(
                thickness >= 3.0,
                "{thickness} px at zoom {zoom} can round to a bar whose keyline eats the fill"
            );
            assert!(
                thickness <= STROKE_MAX,
                "{thickness} px at zoom {zoom} is a marker again"
            );
        }
        assert_eq!(stroke_px(1.0), 3.2, "the painted map's half-marker line");
        assert_eq!(stroke_px(ZOOM_MAX), 4.0, "the closest zoom's");
        let painted_fill = stroke_px(1.0) - 2.0 * STROKE_KEYLINE;
        let closest_fill = stroke_px(ZOOM_MAX) - 2.0 * STROKE_KEYLINE;
        assert!((painted_fill - 1.2).abs() < 1e-6, "a pixel of ink at 1x");
        assert!((closest_fill - 2.0).abs() < 1e-6, "two at the closest zoom");
    }

    #[test]
    fn a_right_click_on_a_pointer_dot_finds_its_stroke() {
        // One point next to the pointer in world metres, at the middle of the
        // frame: the dot's screen position is where the pen drew it.
        let view = MapView::default();
        let frame = Vec2::new(1029.6, 561.6);
        let world = Vec2::ZERO;
        let mut strokes = MapStrokes::default();
        strokes.place(3, &[world, world + Vec2::new(1.0, 0.0)]);
        let across = view.to_screen(on_map(world)) * frame;
        assert_eq!(
            stroke_near(&strokes, &view, frame, across, STROKE_REACH),
            Some(0)
        );
        assert_eq!(
            stroke_near(
                &strokes,
                &view,
                frame,
                across + Vec2::new(9.0, 0.0),
                STROKE_REACH
            ),
            None
        );
    }
}
