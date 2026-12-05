//! An anomaly's footprint on the ground: how far it reaches across it on
//! every bearing. A bald presses a round disc; every other kind spreads in a
//! natural, irregular outline, a smooth radial profile
//!
//! ```text
//! r(θ) = radius · (1 + Σ a_k · cos(k·θ + φ_k)),  k = 2..=5
//! ```
//!
//! whose amplitudes and phases are baked once per anomaly
//! (`footprint_bake.rs`) into the table `footprint/rows.rs`, one entry per
//! row of `placements()`. `radius` is the mean reach; the amplitudes add up
//! to at most 0.35, so the outline stays within 0.65 and 1.35 times it:
//! simply connected, with no spikes. θ is measured on the ground plane from
//! world +X toward +Z (`Vec2::to_angle` of an XZ offset).

use std::f32::consts::TAU;

use bevy::prelude::*;

use super::anomalies::Placement;

/// The harmonics an outline is made of: k = 2, 3, 4 and 5.
pub(crate) const HARMONICS: usize = 4;
const FIRST_HARMONIC: usize = 2;
#[cfg(test)]
/// Bearings `extent` samples the profile on.
const EXTENT_SAMPLES: usize = 720;

/// An outline's wobble: each harmonic's amplitude and phase, in order
/// `[a2, φ2, a3, φ3, a4, φ4, a5, φ5]`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Shape(pub [f32; 2 * HARMONICS]);

impl Shape {
    /// No wobble: a disc.
    pub(crate) const ROUND: Self = Self([0.0; 2 * HARMONICS]);

    /// The profile's scale on bearing `angle`: 1.0 everywhere for a disc.
    pub(crate) fn scale(&self, angle: f32) -> f32 {
        let terms = self.0.as_chunks::<2>().0;
        1.0 + terms
            .iter()
            .zip(FIRST_HARMONIC..)
            .map(|([amplitude, phase], k)| amplitude * (k as f32 * angle + phase).cos())
            .sum::<f32>()
    }

    /// The most the profile strays from 1.0 on any bearing, at most: the
    /// sum of its amplitudes.
    pub(crate) fn wobble(&self) -> f32 {
        let terms = self.0.as_chunks::<2>().0;
        terms.iter().map(|[amplitude, _]| amplitude.abs()).sum()
    }
}

/// How far an anomaly reaches across the ground, on every bearing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Footprint {
    /// The mean reach, in meters (`Anomaly::radius`).
    pub radius: f32,
    pub shape: Shape,
}

impl Footprint {
    /// A footprint from the baked table's terms (`footprint/rows.rs`).
    pub(crate) const fn new(radius: f32, terms: [f32; 2 * HARMONICS]) -> Self {
        Self {
            radius,
            shape: Shape(terms),
        }
    }

    /// A disc `radius` across.
    pub(crate) const fn round(radius: f32) -> Self {
        Self::new(radius, Shape::ROUND.0)
    }

    /// How far it reaches from its centre along `direction` (any length; a
    /// zero one reads as +X).
    pub(crate) fn reach_toward(&self, direction: Vec2) -> f32 {
        if self.shape == Shape::ROUND {
            return self.radius;
        }
        self.radius * self.shape.scale(direction.to_angle())
    }

    /// Signed distance from a point at `offset` from the centre (on the
    /// ground plane) to the outline, along the same bearing: negative
    /// inside, zero on the outline. On these smooth outlines it is within a
    /// few percent of the shortest distance to the outline.
    pub(crate) fn edge(&self, offset: Vec2) -> f32 {
        offset.length() - self.reach_toward(offset)
    }

    /// How wide it is across: twice the mean reach, whatever the outline's
    /// wobble (cheap, and the same for a given row every frame).
    pub(crate) fn span(&self) -> f32 {
        2.0 * self.radius
    }

    /// The farthest it can reach on any bearing, at most, without sampling:
    /// the radius with the outline's amplitudes added.
    pub(crate) fn bound(&self) -> f32 {
        self.radius * (1.0 + self.shape.wobble())
    }

    #[cfg(test)]
    /// Its farthest reach on any bearing.
    pub(crate) fn extent(&self) -> f32 {
        if self.shape == Shape::ROUND {
            return self.radius;
        }
        // Sampled every half degree: within a hundredth of a percent of the
        // peak on harmonics up to the fifth.
        (0..EXTENT_SAMPLES)
            .map(|i| self.shape.scale(i as f32 / EXTENT_SAMPLES as f32 * TAU))
            .fold(0.0, f32::max)
            * self.radius
    }

    /// `count` points of the outline, from the centre, counterclockwise from
    /// +X (toward +Z): what a highlight, a map mark or a tell draws.
    pub(crate) fn outline(&self, count: usize) -> Vec<Vec2> {
        (0..count)
            .map(|i| {
                let direction = Vec2::from_angle(i as f32 / count as f32 * TAU);
                direction * self.reach_toward(direction)
            })
            .collect()
    }
}

/// An anomaly's size class, by its span across (`Footprint::span`): xs, s, m,
/// l, xl and xxl start at 5, 10, 20, 40, 70 and 100 m. Anything under 5 m
/// (a cobweb, a jelly) is xs, anything past 100 m xxl. What sounds carry is
/// by class (`sound_reach`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum SizeClass {
    Xs,
    S,
    M,
    L,
    Xl,
    Xxl,
}

impl SizeClass {
    pub(crate) const ALL: [Self; 6] = [Self::Xs, Self::S, Self::M, Self::L, Self::Xl, Self::Xxl];
    /// The span across, in meters, each class starts at.
    pub(crate) const STARTS: [f32; 6] = [5.0, 10.0, 20.0, 40.0, 70.0, 100.0];

    /// The class of a span across, in meters.
    pub(crate) fn of_span(span: f32) -> Self {
        let class = Self::STARTS.iter().rposition(|&start| span >= start);
        Self::ALL[class.unwrap_or(0)]
    }

    /// The class of `footprint`.
    pub(crate) fn of(footprint: Footprint) -> Self {
        Self::of_span(footprint.span())
    }

    /// Meters past its edge an anomaly of this class's main voice carries
    /// (`audio/falloff.rs` takes it as `Reach::Within`): 3 m for xs to 25 m
    /// for xxl, the farthest any anomaly is heard. Its other voices keep
    /// their ratio to the main one, and its one-shots (a bald's slam, a
    /// ghost's gust, a bolt's crack, the tells' pops and crackles) carry it.
    const SOUND_REACH: [f32; 6] = [3.0, 6.0, 10.0, 15.0, 20.0, 25.0];

    /// Meters past its edge an anomaly of this class is heard (`SOUND_REACH`).
    pub(crate) fn sound_reach(self) -> f32 {
        Self::SOUND_REACH[self as usize]
    }

    #[cfg(test)]
    /// The span across, in meters, this class starts at.
    pub(crate) fn start(self) -> f32 {
        Self::STARTS[self as usize]
    }
}

/// The widest a bald reaches: seven times its kind's 4.5 m
/// (`footprint_bake::factors`), for what must know a bald's span without
/// asking which.
pub(crate) const LARGEST_BALD: f32 = 31.5;

/// Every anomaly's footprint, one per row of `placements()` in save order,
/// baked once (`footprint_bake.rs`, `bake_footprints`).
#[allow(
    clippy::approx_constant,
    reason = "Generated terms: a baked amplitude or phase may land on a constant"
)]
pub(crate) const FOOTPRINTS: &[Footprint] = include!("footprint/rows.rs");

/// Gives each placement its baked footprint; a row the table does not yet
/// hold (appended since the last bake) keeps its authored disc.
pub(crate) fn lay(placements: &mut [Placement]) {
    for (placement, footprint) in placements.iter_mut().zip(FOOTPRINTS) {
        placement.radius = footprint.radius;
        placement.shape = footprint.shape;
    }
}

impl From<f32> for Footprint {
    /// A disc of that radius: what a kind's base radius reaches.
    fn from(radius: f32) -> Self {
        Self::round(radius)
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    /// A wobbly one, its amplitudes adding up to 0.35.
    const PUDDLE: Footprint = Footprint::new(10.0, [0.15, 0.4, 0.1, 2.0, 0.06, -1.0, 0.04, 3.0]);

    /// Whether `point` is inside the closed polygon `outline` (even-odd).
    fn in_polygon(outline: &[Vec2], point: Vec2) -> bool {
        let mut inside = false;
        for (i, &a) in outline.iter().enumerate() {
            let b = outline[(i + 1) % outline.len()];
            if (a.y > point.y) != (b.y > point.y)
                && point.x < a.x + (point.y - a.y) / (b.y - a.y) * (b.x - a.x)
            {
                inside = !inside;
            }
        }
        inside
    }

    #[test]
    fn a_round_footprint_is_a_disc() {
        let disc = Footprint::round(13.5);
        for i in 0..36 {
            let direction = Vec2::from_angle(i as f32 / 36.0 * TAU);
            assert!((disc.reach_toward(direction) - 13.5).abs() < 1e-5);
            assert!((disc.edge(direction * 20.0) - 6.5).abs() < 1e-4);
        }
        assert_eq!(disc.extent(), 13.5);
        assert_eq!(Shape::ROUND.wobble(), 0.0);
        assert_eq!(Footprint::from(4.5), Footprint::round(4.5));
    }

    #[test]
    fn the_class_is_the_spans_from_xs_at_5_m_to_xxl_at_100_m() {
        assert_eq!(SizeClass::STARTS[0], 5.0);
        assert_eq!(SizeClass::STARTS[5], 100.0);
        for (i, class) in SizeClass::ALL.into_iter().enumerate() {
            assert_eq!(class.start(), SizeClass::STARTS[i]);
            assert_eq!(SizeClass::of_span(class.start()), class);
            if let Some(&next) = SizeClass::STARTS.get(i + 1) {
                assert_eq!(SizeClass::of_span(next - 0.01), class);
            }
        }
        // Under 5 m is xs, past 100 m is xxl.
        assert_eq!(SizeClass::of_span(1.0), SizeClass::Xs);
        assert_eq!(SizeClass::of_span(0.0), SizeClass::Xs);
        assert_eq!(SizeClass::of_span(250.0), SizeClass::Xxl);
    }

    #[test]
    fn a_footprints_class_comes_from_its_span_not_its_outline() {
        // A 9 m bald (4.5 m radius) spans 9 m: xs; a 13.5 m one 27 m: m.
        assert_eq!(SizeClass::of(Footprint::round(4.5)), SizeClass::Xs);
        assert_eq!(SizeClass::of(Footprint::round(13.5)), SizeClass::M);
        assert_eq!(SizeClass::of(Footprint::round(31.5)), SizeClass::L);
        assert_eq!(SizeClass::of(Footprint::round(50.0)), SizeClass::Xxl);
        let wobbly = Footprint::new(9.5, [0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(wobbly.span(), 19.0);
        assert_eq!(SizeClass::of(wobbly), SizeClass::S);
        assert_eq!(SizeClass::of_span(2.0 * wobbly.extent()), SizeClass::M);
    }

    #[test]
    fn the_profile_follows_its_harmonics() {
        let pure = Footprint::new(2.0, [0.2, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        // cos(2θ): long on ±X, short on ±Z.
        assert!((pure.reach_toward(Vec2::X) - 2.4).abs() < 1e-5);
        assert!((pure.reach_toward(Vec2::NEG_X) - 2.4).abs() < 1e-5);
        assert!((pure.reach_toward(Vec2::Y) - 1.6).abs() < 1e-5);
        assert!((pure.extent() - 2.4).abs() < 1e-3);
        assert!((PUDDLE.shape.wobble() - 0.35).abs() < 1e-6);
    }

    #[test]
    fn the_reach_stays_within_its_wobble_of_the_mean() {
        let wobble = PUDDLE.shape.wobble();
        let (mut least, mut most) = (f32::INFINITY, 0.0_f32);
        for i in 0..3600 {
            let reach = PUDDLE.reach_toward(Vec2::from_angle(i as f32 / 3600.0 * TAU));
            (least, most) = (least.min(reach), most.max(reach));
        }
        assert!(least >= PUDDLE.radius * (1.0 - wobble) - 1e-4, "{least}");
        assert!(most <= PUDDLE.radius * (1.0 + wobble) + 1e-4, "{most}");
        assert!((0.5 * PUDDLE.radius..0.95 * PUDDLE.radius).contains(&least));
        assert!((PUDDLE.extent() - most).abs() < 0.01, "{}", PUDDLE.extent());
    }

    #[test]
    // The edge's sign is the outline's inside: what a highlight draws is
    // what kills.
    fn the_edge_is_negative_exactly_inside_the_outline() {
        let outline = PUDDLE.outline(720);
        assert_eq!(outline.len(), 720);
        assert!((outline[0].length() - PUDDLE.reach_toward(Vec2::X)).abs() < 1e-5);
        for x in -15..=15 {
            for z in -15..=15 {
                let point = Vec2::new(x as f32, z as f32) + 0.37;
                let edge = PUDDLE.edge(point);
                if edge.abs() < 0.05 {
                    continue;
                }
                assert_eq!(edge < 0.0, in_polygon(&outline, point), "{point}: {edge}");
            }
        }
        // On the outline itself the edge is zero.
        for point in PUDDLE.outline(16) {
            assert!(PUDDLE.edge(point).abs() < 1e-4, "{point}");
        }
    }

    #[test]
    // An ordered outline turns counterclockwise from +X toward +Z, once.
    fn the_outline_turns_once_round_the_centre() {
        let outline = PUDDLE.outline(64);
        let turned: f32 = (0..64)
            .map(|i| outline[i].angle_to(outline[(i + 1) % 64]))
            .sum();
        assert!((turned - TAU).abs() < 1e-3, "{turned}");
        assert!(outline[16].y > 0.0, "a quarter turn lies toward +Z");
    }
}
