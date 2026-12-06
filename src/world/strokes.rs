//! The player's own hand on the M map: free strokes in five bright colours,
//! drawn with the left button, for ringing an anomaly or marking a route.
//! They are the player's, not the map's knowledge: a stroke may run over
//! unsurveyed ground and reveals nothing. Each is a polyline in the world's
//! metres (x, z), so zooming and sliding the sheet keep it aligned, and the
//! sheet's own larger extension is drawn with the same mapping.
//!
//! Strokes are saved with the progress: `stroke <colour> <x> <z> <x> <z>...`,
//! one line each, next to the `mark` lines (see `save/progress.rs`).

use bevy::prelude::*;

/// How many strokes the map holds.
pub const STROKE_CAP: usize = 64;
/// The most points one stroke holds.
pub const STROKE_POINTS: usize = 256;
/// The most points all the strokes together hold.
pub const STROKE_TOTAL_POINTS: usize = 4096;

/// The five bright colours of the pen, Okabe and Ito's colour-blind-safe set
/// without its dark members (which would not read over the near-black fog):
/// orange, sky blue, bluish green, yellow and reddish purple. The pen draws a
/// near-black keyline around each, which is what carries it over the pale
/// paper; the fill itself carries it over the fog.
pub const STROKE_COLOURS: [[u8; 3]; 5] = [
    [0xE6, 0x9F, 0x00],
    [0x56, 0xB4, 0xE9],
    [0x00, 0x9E, 0x73],
    [0xF0, 0xE4, 0x42],
    [0xCC, 0x79, 0xA7],
];

/// One stroke: which of [`STROKE_COLOURS`], and where it runs, in the world's
/// metres (x, z).
#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub colour: u8,
    pub points: Vec<Vec2>,
}

#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct MapStrokes(Vec<Stroke>);

impl MapStrokes {
    pub fn strokes(&self) -> &[Stroke] {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn is_full(&self) -> bool {
        self.0.len() >= STROKE_CAP
    }

    /// The points every stroke together holds.
    pub fn points(&self) -> usize {
        self.0.iter().map(|stroke| stroke.points.len()).sum()
    }

    /// Adds a stroke, within every cap: a stroke over the per-stroke or the
    /// total budget has its tail cut here (the pen itself ends at the cap
    /// instead), a stroke with fewer than two sound points is dropped, and
    /// none goes past [`STROKE_CAP`]. Returns whether it was kept.
    pub fn place(&mut self, colour: u8, points: &[Vec2]) -> bool {
        if self.is_full() || usize::from(colour) >= STROKE_COLOURS.len() {
            return false;
        }
        let room = STROKE_TOTAL_POINTS.saturating_sub(self.points());
        let keep = points.len().min(STROKE_POINTS).min(room);
        if keep < 2 {
            return false;
        }
        let points: Vec<Vec2> = points[..keep]
            .iter()
            .copied()
            .filter(|point| point.is_finite())
            .collect();
        if points.len() < 2 {
            return false;
        }
        self.0.push(Stroke { colour, points });
        true
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index < self.0.len() {
            self.0.remove(index);
            return true;
        }
        false
    }

    /// Removes the last stroke drawn; returns whether there was one.
    pub fn undo(&mut self) -> bool {
        self.0.pop().is_some()
    }

    /// The strokes as the save keeps them, a line each.
    pub fn to_lines(&self) -> String {
        use std::fmt::Write;

        let mut lines = String::new();
        for stroke in &self.0 {
            let _ = write!(lines, "stroke {}", stroke.colour);
            for point in &stroke.points {
                let _ = write!(lines, " {} {}", point.x, point.y);
            }
            lines.push('\n');
        }
        lines
    }

    /// Reads the `stroke` lines back: every cap and the finite check applied
    /// again, and a line that is damaged (an unknown colour, an odd count of
    /// coordinates, a coordinate that is not a number, fewer than two points)
    /// is dropped alone with one warning, never a panic.
    pub fn from_lines(lines: &[&str]) -> Self {
        let mut strokes = Self::default();
        for line in lines {
            let mut words = line.split_whitespace();
            if words.next() != Some("stroke") {
                warn!("a stroke line without its key, dropped: {line:?}");
                continue;
            }
            let colour = words.next().and_then(|word| word.parse::<u8>().ok());
            let Some(colour) = colour else {
                warn!("a stroke line without a colour, dropped: {line:?}");
                continue;
            };
            if usize::from(colour) >= STROKE_COLOURS.len() {
                warn!("a stroke line in an unknown colour {colour}, dropped");
                continue;
            }
            let values: Vec<&str> = words.collect();
            if !values.len().is_multiple_of(2) {
                warn!("a stroke line with an odd count of coordinates, dropped");
                continue;
            }
            let mut points = Vec::with_capacity(values.len() / 2);
            let mut damaged = false;
            for pair in values.as_chunks::<2>().0 {
                match (pair[0].parse::<f32>(), pair[1].parse::<f32>()) {
                    (Ok(x), Ok(z)) if x.is_finite() && z.is_finite() => {
                        points.push(Vec2::new(x, z));
                    }
                    _ => {
                        damaged = true;
                        break;
                    }
                }
            }
            if damaged {
                warn!("a stroke line with a coordinate that is not finite, dropped");
                continue;
            }
            if points.len() < 2 {
                warn!("a stroke line with fewer than two points, dropped");
                continue;
            }
            strokes.place(colour, &points);
        }
        strokes
    }
}

/// Whether the pen has moved far enough from its last point to add `at`:
/// `spacing` is the smallest step on screen, converted to metres at the
/// current zoom. A still pointer never adds a point, whatever the spacing.
pub fn spaced(last: Vec2, at: Vec2, spacing: f32) -> bool {
    if !spacing.is_finite() {
        return false;
    }
    let moved = last.distance(at);
    moved > 0.0 && moved >= spacing.max(0.0)
}

/// The distance from `point` to the segment `from`-`to`, in the same units.
pub fn point_to_segment(point: Vec2, from: Vec2, to: Vec2) -> f32 {
    let span = to - from;
    let length = span.length_squared();
    if length <= f32::EPSILON {
        return point.distance(from);
    }
    let along = ((point - from).dot(span) / length).clamp(0.0, 1.0);
    point.distance(from + span * along)
}

/// Ramer-Douglas-Peucker: the polyline thinned to within `tolerance` of the
/// points it drops, its two ends always kept. A tolerance that is not a
/// positive number simplifies nothing.
pub fn simplify(points: &[Vec2], tolerance: f32) -> Vec<Vec2> {
    if points.len() <= 2 || tolerance <= 0.0 || !tolerance.is_finite() {
        return points.to_vec();
    }
    let mut keep = vec![false; points.len()];
    keep[0] = true;
    keep[points.len() - 1] = true;
    let mut pending = vec![(0_usize, points.len() - 1)];
    while let Some((first, last)) = pending.pop() {
        let (from, to) = (points[first], points[last]);
        let mut worst = (0.0_f32, first);
        for (index, point) in points.iter().enumerate().take(last).skip(first + 1) {
            let distance = point_to_segment(*point, from, to);
            if distance > worst.0 {
                worst = (distance, index);
            }
        }
        if worst.0 > tolerance {
            keep[worst.1] = true;
            pending.push((first, worst.1));
            pending.push((worst.1, last));
        }
    }
    points
        .iter()
        .zip(keep)
        .filter_map(|(point, kept)| kept.then_some(*point))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(count: usize, step: f32) -> Vec<Vec2> {
        (0..count)
            .map(|index| Vec2::new(index as f32 * step, 0.0))
            .collect()
    }

    #[test]
    fn strokes_round_trip_through_their_lines_and_keep_every_colour() {
        let mut strokes = MapStrokes::default();
        assert_eq!(strokes.to_lines(), "", "none written for none");
        for colour in 0..STROKE_COLOURS.len() as u8 {
            assert!(strokes.place(
                colour,
                &[
                    Vec2::new(-512.5, 80.25),
                    Vec2::new(colour as f32 * 1.5, -7.0),
                ]
            ));
        }
        let text = strokes.to_lines();
        assert_eq!(text.lines().count(), 5);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(MapStrokes::from_lines(&lines), strokes);
    }

    #[test]
    fn damaged_stroke_lines_are_dropped_alone_and_caps_reapplied() {
        let long = vec![Vec2::splat(3.0); STROKE_POINTS + 30];
        let mut strokes = MapStrokes::default();
        strokes.place(0, &line(4, 2.0));
        let good = strokes.to_lines();
        let lines = [
            good.as_str(),
            "stroke 9 1 2 3 4",
            "stroke 1 1 2 3",
            "stroke 1 1 2 nan 4",
            "stroke x 1 2 3 4",
            "stroke 1 5 6",
            "stroke 2 7 8 9 10 11 12",
        ];
        let read = MapStrokes::from_lines(&lines);
        assert_eq!(read.strokes().len(), 2, "the sound line and the last one");
        assert_eq!(read.strokes()[0], strokes.strokes()[0]);
        // A stroke over the per-stroke cap is cut to it, and the total budget
        // applies to a save that holds more than the map ever writes.
        let mut many = MapStrokes::default();
        for index in 0..40u8 {
            many.place(index % 5, &long[..]);
        }
        assert_eq!(many.points(), STROKE_TOTAL_POINTS, "the whole budget");
        assert_eq!(many.strokes().len(), STROKE_TOTAL_POINTS / STROKE_POINTS);
        assert!(
            many.strokes()
                .iter()
                .all(|stroke| stroke.points.len() <= STROKE_POINTS)
        );
    }

    #[test]
    fn the_stroke_and_point_caps_stop_at_the_cap_without_panicking() {
        let mut strokes = MapStrokes::default();
        for index in 0..STROKE_CAP + 5 {
            let placed = strokes.place(0, &[Vec2::ZERO, Vec2::splat(index as f32)]);
            assert_eq!(placed, index < STROKE_CAP, "stroke {index}");
        }
        assert!(strokes.is_full());
        assert_eq!(strokes.strokes().len(), STROKE_CAP);
        // Every stroke fits the budget the map set aside.
        assert_eq!(strokes.points(), STROKE_CAP * 2);
        // A stroke with too few sound points, or a colour the pen does not
        // know, is refused, as is one that is not finite.
        let mut fresh = MapStrokes::default();
        assert!(!fresh.place(0, &[Vec2::ONE]));
        assert!(!fresh.place(7, &[Vec2::ZERO, Vec2::ONE]));
        assert!(!fresh.place(0, &[Vec2::ZERO, Vec2::new(f32::NAN, 1.0)]));
        assert!(fresh.place(4, &[Vec2::ZERO, Vec2::ONE]));
        // Undo takes the last one back and erase takes one by index.
        assert!(fresh.undo());
        assert!(fresh.is_empty());
        fresh.place(1, &[Vec2::ZERO, Vec2::ONE]);
        fresh.place(2, &[Vec2::ZERO, Vec2::splat(2.0)]);
        assert!(fresh.remove(0));
        assert_eq!(fresh.strokes().len(), 1);
        assert_eq!(fresh.strokes()[0].colour, 2);
    }

    #[test]
    fn a_pen_adds_a_point_only_after_its_screen_step_at_each_zoom() {
        // The same world move is a step at zoom 1 and a fraction of one at
        // zoom 4, where a screen pixel is a quarter of the world distance.
        let last = Vec2::ZERO;
        let moved = Vec2::new(6.0, 0.0);
        assert!(spaced(last, moved, 4.0));
        assert!(!spaced(last, Vec2::new(3.9, 0.0), 4.0));
        assert!(spaced(last, Vec2::new(1.1, 0.0), 1.0));
        // A still pointer adds nothing, even with no measurable spacing.
        assert!(!spaced(last, last, 0.0));
        assert!(!spaced(last, last, 4.0));
        assert!(!spaced(last, Vec2::new(1.0, 0.0), f32::NAN), "a bad step");
    }

    #[test]
    fn a_simplification_keeps_the_ends_and_stays_within_its_tolerance() {
        let straight = line(40, 1.0);
        let simple = simplify(&straight, 0.5);
        assert_eq!(simple, vec![straight[0], straight[39]]);
        // A wobble a quarter of a pixel high is dropped; one above is kept.
        let mut wobbly = straight.clone();
        wobbly[20].y = 0.25;
        assert_eq!(simplify(&wobbly, 0.5).len(), 2);
        wobbly[20].y = 1.5;
        let kept = simplify(&wobbly, 0.5);
        assert!(kept.contains(&wobbly[20]), "the corner is kept");
        assert!(kept.len() < wobbly.len());
        // The ends are always there, short lines are untouched, and a zero or
        // bad tolerance simplifies nothing.
        assert_eq!(simplify(&[Vec2::ZERO, Vec2::ONE], 10.0).len(), 2);
        assert_eq!(simplify(&straight, 0.0), straight);
        assert_eq!(simplify(&straight, f32::NAN), straight);
        assert_eq!(simplify(&[], 1.0), Vec::<Vec2>::new());
        assert_eq!(simplify(&[Vec2::ONE], 1.0), vec![Vec2::ONE]);
    }

    #[test]
    fn the_distance_to_a_segment_is_across_it_and_past_its_ends() {
        let (from, to) = (Vec2::ZERO, Vec2::new(10.0, 0.0));
        assert!((point_to_segment(Vec2::new(5.0, 3.0), from, to) - 3.0).abs() < 1e-6);
        // Past an end it is the distance to that end, not to the line.
        assert!((point_to_segment(Vec2::new(13.0, 4.0), from, to) - 5.0).abs() < 1e-6);
        assert!((point_to_segment(Vec2::new(-3.0, 4.0), from, to) - 5.0).abs() < 1e-6);
        // A segment with no length is a point.
        assert!((point_to_segment(Vec2::new(3.0, 4.0), from, from) - 5.0).abs() < 1e-6);
    }
}
