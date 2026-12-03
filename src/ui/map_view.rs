//! How much of the M map shows: the wheel zooms from the whole map in to a
//! quarter of its width around the pointer, and a drag slides it when zoomed.
//! The map is one sheet inside a clipping frame (`map::MapSheet`); scaling and
//! sliding that sheet keeps everything on it aligned.

use bevy::prelude::*;

use super::map::{MapOverlay, MapSheet};

/// The most the map zooms in: a quarter of its width (and height) shows.
pub(super) const ZOOM_MAX: f32 = 4.0;
/// How much one notch of the wheel zooms.
const ZOOM_STEP: f32 = 1.3;

/// The part of the map in view: `center` is a share of the whole map
/// (0..1 across and down), `zoom` how many times larger it is drawn.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub(super) struct MapView {
    pub zoom: f32,
    pub center: Vec2,
}

impl Default for MapView {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            center: Vec2::splat(0.5),
        }
    }
}

impl MapView {
    /// Zoom within its range and the view inside the map.
    fn clamped(self) -> Self {
        let zoom = self.zoom.clamp(1.0, ZOOM_MAX);
        let half = 0.5 / zoom;
        Self {
            zoom,
            center: self
                .center
                .clamp(Vec2::splat(half), Vec2::splat(1.0 - half)),
        }
    }

    /// Where a point of the map (a share of it) lies in the frame, as a share
    /// of the frame.
    pub fn to_screen(self, map: Vec2) -> Vec2 {
        (map - self.center) * self.zoom + 0.5
    }

    /// The point of the map (a share of it) at a place in the frame (a share
    /// of the frame): the inverse of [`Self::to_screen`].
    pub fn to_map(self, screen: Vec2) -> Vec2 {
        (screen - 0.5) / self.zoom + self.center
    }

    /// Zoomed by `notches` of the wheel, the point under `around` (a share of
    /// the frame) staying where it is.
    pub fn zoomed(self, notches: f32, around: Vec2) -> Self {
        let kept = self.to_map(around);
        let zoom = (self.zoom * ZOOM_STEP.powf(notches)).clamp(1.0, ZOOM_MAX);
        Self {
            zoom,
            center: kept - (around - 0.5) / zoom,
        }
        .clamped()
    }

    /// Slid so the map follows a drag of `by` (a share of the frame).
    pub fn dragged(self, by: Vec2) -> Self {
        Self {
            center: self.center - by / self.zoom,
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
    for mut node in &mut sheets {
        node.set_if_neq(Node {
            left: Val::Percent(corner.x),
            top: Val::Percent(corner.y),
            width: Val::Percent(view.zoom * 100.0),
            height: Val::Percent(view.zoom * 100.0),
            ..node.clone()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EDGE: Vec2 = Vec2::new(0.9, 0.2);

    #[test]
    fn the_whole_map_is_the_widest_view_and_a_quarter_the_closest() {
        let mut view = MapView::default().zoomed(-50.0, EDGE);
        assert_eq!(
            view,
            MapView::default(),
            "no zooming out past the whole map"
        );
        for _ in 0..50 {
            view = view.zoomed(1.0, EDGE);
        }
        assert_eq!(view.zoom, ZOOM_MAX);
        let (low, high) = (view.to_map(Vec2::ZERO), view.to_map(Vec2::ONE));
        assert!((high - low - Vec2::splat(0.25)).abs().max_element() < 1e-5);
        assert!(low.min_element() >= -1e-5 && high.max_element() <= 1.0 + 1e-5);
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
    }

    #[test]
    fn a_drag_slides_the_map_but_never_off_it() {
        let view = MapView::default().zoomed(5.0, Vec2::splat(0.5));
        let moved = view.dragged(Vec2::new(-0.1, 0.0));
        assert!(
            moved.center.x > view.center.x,
            "the map follows the pointer"
        );
        let far = view.dragged(Vec2::splat(50.0));
        assert!((far.to_map(Vec2::ZERO) - Vec2::ZERO).length() < 1e-5);
        let wide = MapView::default().dragged(Vec2::splat(0.3));
        assert_eq!(wide, MapView::default(), "nothing to slide when whole");
    }
}
