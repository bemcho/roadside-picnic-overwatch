//! Where the anomalies reach: one footprint rule for everything that asks
//! whether a point is inside an anomaly, or how near it is.

use bevy::prelude::*;

use super::anomalies::segment_offset;

/// Where `point` stands relative to an anomaly centred on `center`: its
/// offset on the ground plane (XZ) from the centre, or, for a bolt linked to
/// a partner pole at `link` (world XZ), from the nearest point of the bolt's
/// segment; and its height above the centre. Height never enters the offset.
pub(crate) fn footprint_offset(center: Vec3, link: Option<Vec2>, point: Vec3) -> (Vec2, f32) {
    let offset = match link {
        Some(partner) => segment_offset(point.xz(), center.xz(), partner),
        None => point.xz() - center.xz(),
    };
    (offset, point.y - center.y)
}

/// Signed distance from a point at `offset`/`height` (`footprint_offset`) to
/// the edge of a footprint `radius` across and `reach` high: negative inside,
/// zero on the edge. Under the reach it is the ground distance alone; above
/// it, never less than how far over the reach the point is. A point is inside
/// (what `effect` judges) exactly when this is below zero.
pub(crate) fn footprint_edge(radius: f32, reach: f32, offset: Vec2, height: f32) -> f32 {
    let across = offset.length() - radius;
    let over = height - reach;
    if over < 0.0 { across } else { across.max(over) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BALD_RADIUS: f32 = 4.5;
    const BALD_REACH: f32 = 25.0;

    fn edge(center: Vec3, link: Option<Vec2>, point: Vec3) -> f32 {
        let (offset, height) = footprint_offset(center, link, point);
        footprint_edge(BALD_RADIUS, BALD_REACH, offset, height)
    }

    #[test]
    fn a_disc_is_negative_inside_zero_at_its_edge_and_positive_outside() {
        let center = Vec3::new(10.0, 3.0, -4.0);
        assert_eq!(edge(center, None, center), -BALD_RADIUS);
        let rim = center + Vec3::X * BALD_RADIUS;
        assert!(edge(center, None, rim).abs() < 1e-5);
        let out = center + Vec3::new(0.0, 0.0, 7.5);
        assert!((edge(center, None, out) - 3.0).abs() < 1e-5);
    }

    #[test]
    fn the_offset_is_on_the_ground_plane_and_the_height_above_the_center() {
        let center = Vec3::new(1.0, 2.0, 3.0);
        let (offset, height) = footprint_offset(center, None, Vec3::new(4.0, 7.0, -1.0));
        assert_eq!(offset, Vec2::new(3.0, -4.0));
        assert_eq!(height, 5.0);
    }

    #[test]
    // A linked bolt arcs along the ground between its poles: a point beside
    // the gap's middle is as near as one beside a pole.
    fn a_linked_footprint_measures_from_the_segment_not_the_center() {
        let center = Vec3::ZERO;
        let partner = Vec2::new(20.0, 0.0);
        let beside_middle = Vec3::new(10.0, 0.0, 2.0);
        let (offset, _) = footprint_offset(center, Some(partner), beside_middle);
        assert_eq!(offset, Vec2::new(0.0, 2.0));
        assert!(edge(center, Some(partner), beside_middle) < 0.0);
        assert!(
            edge(center, None, beside_middle) > 0.0,
            "the bare disc would miss it"
        );
        let past_far_pole = Vec3::new(26.0, 0.0, 0.0);
        let (offset, _) = footprint_offset(center, Some(partner), past_far_pole);
        assert_eq!(offset, Vec2::new(6.0, 0.0), "the far pole is the end");
        let beside_pole = Vec3::new(0.0, 0.0, -3.0);
        let (offset, _) = footprint_offset(center, Some(partner), beside_pole);
        assert_eq!(offset, Vec2::new(0.0, -3.0));
    }

    #[test]
    // Height never adds to the ground distance: the same XZ is as near at
    // any height under the reach, and never inside above it.
    fn height_neither_moves_the_edge_nor_reaches_above_the_reach() {
        let center = Vec3::ZERO;
        let beside = Vec3::new(3.0, 0.0, 0.0);
        let on_ground = edge(center, None, beside);
        assert_eq!(edge(center, None, beside.with_y(20.0)), on_ground);
        assert_eq!(edge(center, None, beside.with_y(-50.0)), on_ground);
        let far = Vec3::new(30.0, 0.0, 0.0);
        assert!(edge(center, None, far.with_y(-200.0)) > 0.0);
        assert!(edge(center, None, far.with_y(24.0)) > 0.0);
        let above = Vec3::new(0.0, BALD_REACH + 2.0, 0.0);
        assert_eq!(edge(center, None, above), 2.0, "how far over the reach");
        assert!(
            edge(center, None, Vec3::new(0.0, BALD_REACH, 0.0)) >= 0.0,
            "the reach is exclusive, as in `effect`"
        );
    }
}
