//! How much of the M map shows: the wheel zooms around the pointer, from the
//! whole world (the sheet, taller than the frame) in through the painted map
//! (zoom 1, the default view) to a quarter of its width, and a drag slides the
//! view anywhere on the sheet. The map is one sheet inside a clipping frame
//! (`map::MapSheet`); scaling and sliding that sheet keeps everything on it
//! aligned.

use bevy::prelude::*;

use super::map::{MapOverlay, MapSheet};
use crate::world::{MAP_SIZE, PAINTED_AT, SHEET_SIZE};

/// The most the map zooms in: a quarter of the painted map's width (and height) shows.
pub(super) const ZOOM_MAX: f32 = 4.0;
/// The share of the sheet the frame shows at zoom 1: the painted image.
const FRAME_SPAN: Vec2 = Vec2::new(MAP_SIZE.x / SHEET_SIZE.x, MAP_SIZE.y / SHEET_SIZE.y);
/// The most the map zooms out: the whole world fits the frame.
pub(super) const ZOOM_MIN: f32 = FRAME_SPAN.y;
/// How much one notch of the wheel zooms.
const ZOOM_STEP: f32 = 1.3;

/// The part of the map in view: `center` is a share of the whole sheet
/// (0..1 across and down), `zoom` how many times larger than the painted map
/// fills the frame it is drawn.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub(super) struct MapView {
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
}
