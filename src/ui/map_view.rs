//! How much of the M map shows: the wheel zooms around the pointer, from the
//! whole world (the sheet, taller than the frame) in through the painted map
//! (zoom 1, the default view) to a quarter of its width; a drag and the arrow
//! keys slide the view anywhere on the sheet, the arrows half the visible sheet
//! a second and three times that with Shift. The map is one sheet inside a
//! clipping frame (`map::MapSheet`); scaling and sliding that sheet keeps
//! everything on it aligned.

use bevy::prelude::*;

use super::map::{MapOverlay, MapSheet};
use super::map_pins::MapDraft;
use crate::world::{MAP_SIZE, PAINTED_AT, SHEET_SIZE};

/// The most the map zooms in: a quarter of the painted map's width (and height) shows.
pub(super) const ZOOM_MAX: f32 = 4.0;
/// The share of the sheet the frame shows at zoom 1: the painted image.
const FRAME_SPAN: Vec2 = Vec2::new(MAP_SIZE.x / SHEET_SIZE.x, MAP_SIZE.y / SHEET_SIZE.y);
/// The most the map zooms out: the whole world fits the frame.
pub(super) const ZOOM_MIN: f32 = FRAME_SPAN.y;
/// How much one notch of the wheel zooms.
const ZOOM_STEP: f32 = 1.3;
/// How fast a held arrow slides the map, in visible sheets a second, and how
/// much faster it goes with Shift.
const SLIDE_PER_SECOND: f32 = 0.5;
const SLIDE_SHIFT: f32 = 3.0;
/// The longest frame the slide takes at its word, in seconds: a hitch must not
/// throw the view across the world.
const SLIDE_MAX_STEP: f32 = 0.1;

/// The part of the map in view: `center` is a share of the whole sheet
/// (0..1 across and down), `zoom` how many times larger than the painted map
/// fills the frame it is drawn.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub(crate) struct MapView {
    pub zoom: f32,
    pub center: Vec2,
}

impl Default for MapView {
    /// The painted map filling the frame, as before the sheet grew.
    fn default() -> Self {
        Self {
            zoom: 1.0,
            center: (PAINTED_AT + MAP_SIZE / 2.0) / SHEET_SIZE,
        }
    }
}

impl MapView {
    /// Zoom within its range and the view inside the sheet; an axis the sheet
    /// does not fill keeps it centred.
    fn clamped(self) -> Self {
        let zoom = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        let half = 0.5 * FRAME_SPAN / zoom;
        let keep = |center: f32, half: f32| {
            if half >= 0.5 {
                0.5
            } else {
                center.clamp(half, 1.0 - half)
            }
        };
        Self {
            zoom,
            center: Vec2::new(keep(self.center.x, half.x), keep(self.center.y, half.y)),
        }
    }

    /// Where a point of the sheet (a share of it) lies in the frame, as a
    /// share of the frame.
    pub fn to_screen(self, map: Vec2) -> Vec2 {
        (map - self.center) * self.zoom / FRAME_SPAN + 0.5
    }

    /// The point of the sheet (a share of it) at a place in the frame (a share
    /// of the frame): the inverse of [`Self::to_screen`].
    pub fn to_map(self, screen: Vec2) -> Vec2 {
        (screen - 0.5) * FRAME_SPAN / self.zoom + self.center
    }

    /// Zoomed by `notches` of the wheel, the point under `around` (a share of
    /// the frame) staying where it is.
    pub fn zoomed(self, notches: f32, around: Vec2) -> Self {
        let kept = self.to_map(around);
        let zoom = (self.zoom * ZOOM_STEP.powf(notches)).clamp(ZOOM_MIN, ZOOM_MAX);
        Self {
            zoom,
            center: kept - (around - 0.5) * FRAME_SPAN / zoom,
        }
        .clamped()
    }

    /// Slid so the map follows a drag of `by` (a share of the frame).
    pub fn dragged(self, by: Vec2) -> Self {
        Self {
            center: self.center - by * FRAME_SPAN / self.zoom,
            ..self
        }
        .clamped()
    }

    /// Slid so the view moves `by` across the sheet, a share of its width and
    /// height (east and south positive), clamped to its edges as a drag is.
    pub fn slid(self, by: Vec2) -> Self {
        Self {
            center: self.center + by,
            ..self
        }
        .clamped()
    }
}

/// Where the arrows carry the view in `seconds`: `held` is +1 for right and
/// down, -1 for left and up, and the slide is half the visible sheet a second,
/// three times that with Shift, normalised so a diagonal is no faster than a
/// straight line, and never more than a tenth of a second's worth at a time.
/// The straight slide is half the visible sheet whichever way it goes; a
/// diagonal covers the same distance across the frame, its two axes normalised
/// first so it is no faster than a straight slide. A `seconds` that is not a
/// finite number (a clock that is not a number) slides nothing.
pub(super) fn arrow_slide(view: &MapView, held: Vec2, shift: bool, seconds: f32) -> Vec2 {
    if held == Vec2::ZERO || !seconds.is_finite() {
        return Vec2::ZERO;
    }
    let pace = SLIDE_PER_SECOND * if shift { SLIDE_SHIFT } else { 1.0 };
    let step = seconds.clamp(0.0, SLIDE_MAX_STEP);
    held.normalize() * FRAME_SPAN / view.zoom * pace * step
}

/// While the open map owns the keyboard, a held arrow slides it (see
/// [`arrow_slide`]). A note being typed owns the keyboard whole, so the arrows
/// do nothing then; the camera's own roam stands down behind the open map
/// (`player::camera::map_closed`), so no key moves two things at once. A cut
/// scene has the screen: the whole set stands down for it (`ui::UiPlugin`),
/// the frame one begins included.
///
/// This runs in `Update` in `MapArrows`, right after the M toggle and before
/// `apply_view`, so it reads the open state this frame's toggle has just
/// settled: the frame the map opens slides, the frame it closes does not. It
/// takes no key at all -- nothing else reads an arrow's `just_pressed` while
/// the map is open in `Running` (the roam reads the hold and is gated, and the
/// save and load menus open only outside `Running`) -- so there is no press to
/// take. It writes the view only when it really moves, so an idle map redraws
/// nothing.
pub(super) fn scroll_map(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    maps: Query<&Visibility, With<MapOverlay>>,
    draft: Res<MapDraft>,
    mut view: ResMut<MapView>,
) {
    if draft.typing() || !super::map::map_is_open(maps) {
        return;
    }
    let held = Vec2::new(
        f32::from(keys.pressed(KeyCode::ArrowRight)) - f32::from(keys.pressed(KeyCode::ArrowLeft)),
        f32::from(keys.pressed(KeyCode::ArrowDown)) - f32::from(keys.pressed(KeyCode::ArrowUp)),
    );
    let shift = keys.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let step = arrow_slide(&view, held, shift, time.delta_secs());
    if step == Vec2::ZERO {
        return;
    }
    // Written only when the view really moves, so an idle map reports nothing
    // changed and redraws nothing (`apply_view` reads it).
    let slid = view.slid(step);
    if slid != *view {
        *view = slid;
    }
}

/// Sizes and slides the sheet to the view while the map is shown.
pub(super) fn apply_view(
    view: Res<MapView>,
    maps: Query<&Visibility, With<MapOverlay>>,
    mut sheets: Query<&mut Node, With<MapSheet>>,
) {
    if maps
        .single()
        .is_ok_and(|shown| *shown == Visibility::Hidden)
    {
        return;
    }
    let corner = view.to_screen(Vec2::ZERO) * 100.0;
    let size = (view.to_screen(Vec2::ONE) - view.to_screen(Vec2::ZERO)) * 100.0;
    for mut node in &mut sheets {
        node.set_if_neq(Node {
            left: Val::Percent(corner.x),
            top: Val::Percent(corner.y),
            width: Val::Percent(size.x),
            height: Val::Percent(size.y),
            ..node.clone()
        });
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_1_SQRT_2;

    use super::*;

    const EDGE: Vec2 = Vec2::new(0.9, 0.2);

    /// The painted image's corners on the sheet, as shares of it.
    fn painted() -> (Vec2, Vec2) {
        (
            PAINTED_AT / SHEET_SIZE,
            (PAINTED_AT + MAP_SIZE) / SHEET_SIZE,
        )
    }

    #[test]
    fn the_default_view_is_the_painted_map_filling_the_frame() {
        let view = MapView::default();
        assert_eq!(view.zoom, 1.0);
        let (low, high) = painted();
        assert!(view.to_screen(low).abs().max_element() < 1e-4, "top left");
        assert!((view.to_screen(high) - Vec2::ONE).abs().max_element() < 1e-4);
        assert_eq!(view, view.clamped(), "the default is a legal view");
    }

    #[test]
    fn the_widest_view_holds_the_whole_world_and_the_closest_a_quarter_of_the_painted_map() {
        let mut view = MapView::default().zoomed(-50.0, EDGE);
        assert_eq!(view.zoom, ZOOM_MIN, "no zooming out past the whole world");
        let (low, high) = (view.to_screen(Vec2::ZERO), view.to_screen(Vec2::ONE));
        assert!(
            (low.y - 0.0).abs() < 1e-4 && (high.y - 1.0).abs() < 1e-4,
            "fits the height"
        );
        assert!(
            low.x > 0.0 && high.x < 1.0,
            "narrower than the frame, centred"
        );
        assert!((low.x + high.x - 1.0).abs() < 1e-4);
        for _ in 0..50 {
            view = view.zoomed(1.0, EDGE);
        }
        assert_eq!(view.zoom, ZOOM_MAX);
        let (low, high) = (view.to_map(Vec2::ZERO), view.to_map(Vec2::ONE));
        let quarter = FRAME_SPAN / 4.0;
        assert!((high - low - quarter).abs().max_element() < 1e-5);
        assert!(low.min_element() >= -1e-5 && high.max_element() <= 1.0 + 1e-5);
    }

    #[test]
    fn notches_of_one_point_three_step_out_from_the_default_to_the_whole_world() {
        let one = MapView::default().zoomed(-1.0, Vec2::splat(0.5));
        assert!((one.zoom - 1.0 / 1.3).abs() < 1e-5);
        let two = one.zoomed(-1.0, Vec2::splat(0.5));
        assert!((two.zoom - 1.0 / 1.69).abs() < 1e-5);
        assert!(two.zoom > ZOOM_MIN);
        assert_eq!(two.zoomed(-1.0, Vec2::splat(0.5)).zoom, ZOOM_MIN);
    }

    #[test]
    fn the_mapping_goes_both_ways_and_zooming_keeps_the_point_under_the_pointer() {
        let view = MapView::default().zoomed(3.0, Vec2::new(0.3, 0.6));
        for map in [Vec2::new(0.3, 0.4), Vec2::new(0.8, 0.9), Vec2::splat(0.5)] {
            assert!((view.to_map(view.to_screen(map)) - map).length() < 1e-5);
        }
        let before = MapView::default().zoomed(2.0, Vec2::splat(0.5));
        let around = Vec2::new(0.6, 0.45);
        let under = before.to_map(around);
        let after = before.zoomed(1.0, around);
        assert!(after.zoom > before.zoom);
        assert!((after.to_map(around) - under).length() < 1e-5);
        // Zoomed out the sheet is narrower than the frame and stays centred
        // sideways, so only the vertical point is kept.
        let out = MapView::default().zoomed(-1.0, around);
        let under = MapView::default().to_map(around);
        assert!(
            (out.to_map(around).y - under.y).abs() < 1e-5,
            "zooming out too"
        );
    }

    #[test]
    fn a_drag_slides_the_view_anywhere_in_the_world_but_never_off_it() {
        let view = MapView::default().zoomed(5.0, Vec2::splat(0.5));
        let moved = view.dragged(Vec2::new(-0.1, 0.0));
        assert!(
            moved.center.x > view.center.x,
            "the map follows the pointer"
        );
        let far = view.dragged(Vec2::splat(50.0));
        assert!(
            (far.to_map(Vec2::ZERO) - Vec2::ZERO).length() < 1e-5,
            "far north west"
        );
        let farther = view.dragged(Vec2::splat(-50.0));
        assert!(
            (farther.to_map(Vec2::ONE) - Vec2::ONE).length() < 1e-5,
            "far south east"
        );
        // At the default zoom the world is taller than the frame: it slides
        // north and south to the sheet's edges, but not sideways (the painted
        // width is the sheet's, bar its 15 px margins).
        let default = MapView::default();
        let north = default.dragged(Vec2::new(0.0, 5.0));
        assert!(
            north.to_map(Vec2::ZERO).y.abs() < 1e-5,
            "the sheet's top edge"
        );
        assert!((north.center.x - default.center.x).abs() < 0.02);
        // Whole world in view: nothing to slide.
        let wide = default.zoomed(-50.0, EDGE);
        assert_eq!(wide.dragged(Vec2::splat(0.3)), wide);
    }

    /// A view zoomed in from the default, centred.
    fn zoomed_in(zoom: f32) -> MapView {
        MapView {
            zoom,
            center: Vec2::splat(0.5),
        }
    }

    /// The share of the sheet the frame shows, at a view.
    fn visible(view: MapView) -> Vec2 {
        FRAME_SPAN / view.zoom
    }

    /// A slide across the sheet as a share of the frame, which is what moves on
    /// screen.
    fn frame(view: MapView, by: Vec2) -> Vec2 {
        by * view.zoom / FRAME_SPAN
    }

    #[test]
    fn the_arrows_slide_half_the_visible_sheet_a_second_at_any_zoom() {
        // A frame's slide is capped at `SLIDE_MAX_STEP`, so a second of a held
        // arrow is ten frames of that length (a slower frame is less).
        const FRAMES: usize = 10;
        for zoom in [2.0, 4.0] {
            let view = zoomed_in(zoom);
            for held in [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y] {
                let tenth = arrow_slide(&view, held, false, SLIDE_MAX_STEP);
                assert!(
                    (tenth - 0.05 * visible(view) * held).abs().max_element() < 1e-6,
                    "{tenth} a frame at zoom {zoom}, held {held}"
                );
                let mut second = Vec2::ZERO;
                let mut half = Vec2::ZERO;
                for step in 0..FRAMES {
                    second += tenth;
                    if step < FRAMES / 2 {
                        half += tenth;
                    }
                }
                assert!(
                    (second - 0.5 * visible(view) * held).abs().max_element() < 1e-5,
                    "{second} in a second at zoom {zoom}, held {held}"
                );
                assert!((half - 0.5 * second).abs().max_element() < 1e-5);
                // It is the same share of the frame whichever way it goes.
                let across = frame(view, second).length();
                assert!((across - 0.5).abs() < 1e-5, "{across} of the frame");
            }
            // The view follows the slide, and keeps its zoom.
            let step = arrow_slide(&view, Vec2::X, false, SLIDE_MAX_STEP);
            let slid = view.slid(step);
            assert!((slid.center.x - view.center.x - step.x).abs() < 1e-6);
            assert_eq!(slid.center.y, view.center.y);
            assert_eq!(slid.zoom, view.zoom);
        }
    }

    #[test]
    fn shift_slides_three_times_as_fast_and_a_diagonal_no_faster_than_a_line() {
        let view = zoomed_in(4.0);
        let plain = arrow_slide(&view, Vec2::X, false, 0.5);
        let hurried = arrow_slide(&view, Vec2::X, true, 0.5);
        assert!((hurried - 3.0 * plain).abs().max_element() < 1e-6);
        // A diagonal covers the frame no faster than a straight slide, and both
        // of its axes share it.
        let straight = frame(view, arrow_slide(&view, Vec2::X, false, 0.5));
        let diagonal = frame(view, arrow_slide(&view, Vec2::new(1.0, -1.0), false, 0.5));
        assert!((diagonal.length() - straight.length()).abs() < 1e-6);
        assert!((diagonal.x - straight.x * FRAC_1_SQRT_2).abs() < 1e-6);
        assert!((diagonal.y + straight.x * FRAC_1_SQRT_2).abs() < 1e-6);
        // Opposite arrows pull equally, and no time no slide.
        assert_eq!(arrow_slide(&view, Vec2::ZERO, false, 0.5), Vec2::ZERO);
        assert_eq!(arrow_slide(&view, Vec2::ONE, false, 0.0), Vec2::ZERO);
    }

    #[test]
    fn a_slide_stops_at_the_sheets_edges_on_every_side() {
        let view = zoomed_in(4.0);
        for held in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
            let mut slid = view;
            for _ in 0..200 {
                slid = slid.slid(arrow_slide(&slid, held, true, SLIDE_MAX_STEP));
            }
            let (low, high) = (slid.to_map(Vec2::ZERO), slid.to_map(Vec2::ONE));
            assert!(
                low.min_element() >= -1e-5 && high.max_element() <= 1.0 + 1e-5,
                "held {held} slid off the sheet: {low} to {high}"
            );
            // The edge it ran into lies on the sheet's own edge, and the other
            // axis has not moved.
            let (axis, wanted) = match (held.x, held.y) {
                (x, _) if x > 0.0 => (0, 1.0),
                (x, _) if x < 0.0 => (0, 0.0),
                (_, y) if y > 0.0 => (1, 1.0),
                _ => (1, 0.0),
            };
            let reached = if wanted > 0.5 { high[axis] } else { low[axis] };
            assert!((reached - wanted).abs() < 1e-5, "held {held}: {reached}");
            assert!(
                (slid.center[1 - axis] - view.center[1 - axis]).abs() < 1e-5,
                "held {held} moved the other axis"
            );
        }
    }

    #[test]
    fn a_slide_is_a_drag_of_the_same_share_and_stops_where_a_drag_stops() {
        let view = MapView {
            zoom: 2.5,
            center: Vec2::new(0.3, 0.7),
        };
        for by in [
            Vec2::new(0.1, -0.05),
            Vec2::new(0.4, -0.9),
            Vec2::splat(2.0),
        ] {
            let slid = view.slid(by);
            let dragged = view.dragged(-by * view.zoom / FRAME_SPAN);
            assert!(
                (slid.center - dragged.center).abs().max_element() < 1e-5,
                "{by}: {slid:?} against {dragged:?}"
            );
            assert_eq!(slid.zoom, dragged.zoom);
        }
    }

    #[test]
    fn nothing_slides_while_the_whole_world_is_in_view() {
        let wide = MapView::default().zoomed(-50.0, EDGE);
        assert_eq!(wide.zoom, ZOOM_MIN);
        for held in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y, Vec2::ONE] {
            let step = arrow_slide(&wide, held, true, SLIDE_MAX_STEP);
            assert_eq!(wide.slid(step), wide, "held {held} at the whole world");
        }
    }

    #[test]
    fn a_hitch_slides_no_further_than_a_tenth_of_a_second() {
        let view = zoomed_in(2.0);
        let tenth = arrow_slide(&view, Vec2::X, false, SLIDE_MAX_STEP);
        assert_eq!(arrow_slide(&view, Vec2::X, false, 1.0), tenth);
        assert_eq!(arrow_slide(&view, Vec2::X, false, 60.0), tenth);
        assert_eq!(arrow_slide(&view, Vec2::X, false, 0.0), Vec2::ZERO);
        assert_eq!(
            arrow_slide(&view, Vec2::X, false, -0.5),
            Vec2::ZERO,
            "a clock that went backwards"
        );
        assert_eq!(
            arrow_slide(&view, Vec2::X, false, f32::NAN),
            Vec2::ZERO,
            "a clock that is not a number"
        );
        assert_eq!(
            arrow_slide(&view, Vec2::X, false, f32::INFINITY),
            Vec2::ZERO,
            "a clock that never stops"
        );
    }
}
