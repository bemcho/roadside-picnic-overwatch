//! The Harmont map (`doc/Roadside_map.jpg`, 1408 × 768 px) laid over the
//! world at one uniform scale, so every placement can be checked against the
//! image. North is +Z; the map's west (Harmont, left) is +X and its east (the
//! Zone, right) is -X, which reads the right way round from above.

use bevy::math::Vec2;

/// Meters per map pixel: the map's frame (1346 × 710 px) spans 3.2 × 1.7 km.
pub(crate) const METERS_PER_PIXEL: f32 = 2.4;
/// The map pixel at the world origin, the middle of the map's frame.
const CENTER: Vec2 = Vec2::new(705.0, 383.0);
/// The whole image, in pixels.
pub(crate) const MAP_SIZE: Vec2 = Vec2::new(1408.0, 768.0);

/// The map sheet the M screen draws: one baked square image of the whole
/// world (3440 m) at the painted map's scale (`tools/bake_world_map.py`).
pub(crate) const SHEET_SIZE: Vec2 = Vec2::new(1440.0, 1440.0);
/// Where the painted image's top-left corner lies on the sheet, in sheet
/// pixels: the world origin sits at the sheet's middle (720, 720).
pub(crate) const PAINTED_AT: Vec2 = Vec2::new(15.0, 337.0);

/// The world position of a map pixel.
pub(crate) const fn map(px: f32, py: f32) -> Vec2 {
    Vec2::new(
        (CENTER.x - px) * METERS_PER_PIXEL,
        (CENTER.y - py) * METERS_PER_PIXEL,
    )
}

/// The map pixel over a world position: the inverse of [`map`].
#[cfg(test)]
pub(crate) fn map_pixel(at: Vec2) -> Vec2 {
    CENTER - at / METERS_PER_PIXEL
}

/// The sheet pixel over a world position: [`map_pixel`] on the painted image,
/// carried to where that image lies on the sheet.
#[cfg(test)]
pub(crate) fn sheet_pixel(at: Vec2) -> Vec2 {
    map_pixel(at) + PAINTED_AT
}

/// The world position of a sheet pixel: the inverse of [`sheet_pixel`].
pub(crate) fn sheet_world(px: Vec2) -> Vec2 {
    map(px.x - PAINTED_AT.x, px.y - PAINTED_AT.y)
}

/// The old railway, south to north across the whole map (the double line on
/// the map), out to the map's edges. Sites stand beside some of its points.
pub(crate) const RAILWAY: [Vec2; 14] = [
    Vec2::new(378.0, -1700.0),
    map(650.0, 738.0),
    map(674.0, 655.0),
    map(690.0, 600.0),
    map(735.0, 500.0),
    map(765.0, 440.0),
    map(785.0, 400.0),
    map(813.0, 347.0),
    map(838.0, 300.0),
    map(900.0, 200.0),
    map(921.0, 150.0),
    map(942.0, 100.0),
    map(972.0, 30.0),
    Vec2::new(-1006.0, 1700.0),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_map_reads_west_to_east_as_harmont_to_the_zone() {
        // The Borscht (left) lies on +X, the quarry (right) on -X; north is +Z.
        assert!(map(195.0, 593.0).x > 0.0 && map(1235.0, 375.0).x < 0.0);
        assert!(map(174.0, 213.0).y > map(195.0, 593.0).y);
        assert_eq!(map(705.0, 383.0), Vec2::ZERO);
    }

    #[test]
    fn the_sheet_keeps_the_painted_mapping_and_reaches_the_whole_world() {
        // The world origin is the sheet's middle; the painted image is
        // carried over by its offset, so its own mapping is unchanged.
        assert_eq!(sheet_pixel(Vec2::ZERO), SHEET_SIZE / 2.0);
        for (px, py) in [(0.0, 0.0), (705.0, 383.0), (1408.0, 768.0), (410.0, 400.0)] {
            let at = map(px, py);
            assert_eq!(sheet_pixel(at), Vec2::new(px, py) + PAINTED_AT);
            assert!(sheet_world(Vec2::new(px, py) + PAINTED_AT).distance(at) < 1e-3);
        }
        // North (+Z) is up, the Zone (-X) right, beyond the painted frame too.
        let half = crate::world::TERRAIN_HALF_SIZE;
        let (north_east, south_west) = (Vec2::new(-half, half), Vec2::new(half, -half));
        let (top_right, bottom_left) = (sheet_pixel(north_east), sheet_pixel(south_west));
        assert!(top_right.x > SHEET_SIZE.x / 2.0 && top_right.y < SHEET_SIZE.y / 2.0);
        assert!(bottom_left.x < SHEET_SIZE.x / 2.0 && bottom_left.y > SHEET_SIZE.y / 2.0);
        assert!(
            top_right.x < SHEET_SIZE.x && top_right.y >= 0.0,
            "{top_right}"
        );
        assert!(
            bottom_left.x >= 0.0 && bottom_left.y < SHEET_SIZE.y,
            "{bottom_left}"
        );
        // A point north of the painted image lands on the extension's rows.
        let beyond = sheet_pixel(Vec2::new(0.0, 1500.0));
        assert!(beyond.y < PAINTED_AT.y, "above the painted image: {beyond}");
        // The painted image lies wholly inside the sheet.
        assert!(PAINTED_AT.min_element() >= 0.0);
        assert!((PAINTED_AT + MAP_SIZE).cmple(SHEET_SIZE).all());
    }
}
