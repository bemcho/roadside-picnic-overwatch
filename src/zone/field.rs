//! Where the anomalies reach: one footprint rule for everything that asks
//! whether a point is inside an anomaly, or how near it is.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::anomalies::{Anomaly, AnomalyKind, Link, segment_offset};
use super::footprint::{Footprint, Shape};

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
/// the edge of `footprint` (a bare radius is a disc) `reach` high: negative
/// inside, zero on the edge. Under the reach it is the ground distance
/// alone (`Footprint::edge`); above it, never less than how far over the
/// reach the point is. A point is inside (what `effect` judges) exactly when
/// this is below zero.
pub(crate) fn footprint_edge(
    footprint: impl Into<Footprint>,
    reach: f32,
    offset: Vec2,
    height: f32,
) -> f32 {
    let across = footprint.into().edge(offset);
    let over = height - reach;
    if over < 0.0 { across } else { across.max(over) }
}

/// One anomaly as the field sees it from a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FieldHit {
    pub entity: Entity,
    /// Its row in `placements` (`Anomaly::index`), the save's key.
    pub index: u16,
    pub kind: AnomalyKind,
    /// From its centre, or its bolt's nearest point, to the point, on the
    /// ground plane (`footprint_offset`): away from it is along this.
    pub offset: Vec2,
    /// Signed distance to its edge (`footprint_edge`): negative inside.
    pub edge: f32,
    /// Signed distance to its edge across the ground alone, whatever the
    /// height: what an ear hears by, above even a low reach.
    pub across: f32,
}

/// Every anomaly in the Zone, found or not, for whatever needs to keep out
/// of them, flee them or sound near them. Positions are read live, since a
/// shimmer drifts. A linear scan, each anomaly first cut by its bound: no
/// spatial index until a measurement asks for one.
#[derive(SystemParam)]
pub(crate) struct AnomalyField<'w, 's> {
    anomalies: Query<
        'w,
        's,
        (
            Entity,
            &'static Anomaly,
            &'static GlobalTransform,
            Option<&'static Link>,
        ),
    >,
}

impl AnomalyField<'_, '_> {
    /// Live footprint geometry, including a linked bolt's partner.
    pub(crate) fn geometry(&self, entity: Entity) -> Option<(Vec3, Option<Vec2>, Footprint)> {
        let (_, anomaly, center, link) = self.anomalies.get(entity).ok()?;
        Some((
            center.translation(),
            link.map(|link| link.0),
            anomaly.footprint(),
        ))
    }

    /// The anomaly whose edge is nearest `point`, if the Zone holds any.
    #[cfg_attr(
        target_arch = "wasm32",
        expect(dead_code, reason = "only the playtest aid asks")
    )]
    #[cfg_attr(test, allow(dead_code))]
    pub(crate) fn edge_distance(&self, point: Vec3) -> Option<FieldHit> {
        self.hits(point, f32::INFINITY)
            .min_by(|a, b| a.edge.total_cmp(&b.edge))
    }

    /// Whether `point` is inside an anomaly widened by `margin` meters (0:
    /// inside one, as `effect` judges it).
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "used by the Zone-anomaly plans 02-06")
    )]
    pub(crate) fn within(&self, point: Vec3, margin: f32) -> bool {
        self.near(point, margin).next().is_some()
    }

    /// Every anomaly `point` is inside of, widened by `margin` meters.
    pub(crate) fn near(&self, point: Vec3, margin: f32) -> impl Iterator<Item = FieldHit> {
        self.hits(point, margin)
            .filter(move |hit| hit.edge < margin)
    }

    /// Whether this point is inside the current footprint of one anomaly.
    pub(super) fn contains(&self, entity: Entity, point: Vec3) -> bool {
        self.anomalies
            .get(entity)
            .is_ok_and(|(_, anomaly, center, link)| {
                hit_at(entity, anomaly, center, link.map(|link| link.0), point).edge < 0.0
            })
    }

    /// Every anomaly whose edge lies within `distance` of `point` across the
    /// ground, however high above or below it the point is.
    pub(crate) fn around(&self, point: Vec3, distance: f32) -> impl Iterator<Item = FieldHit> {
        self.hits(point, distance)
            .filter(move |hit| hit.across < distance)
    }

    /// Every anomaly the straight path from `from` to `to` enters: the
    /// stalker's travel between two frames, so a fast car or a hitch frame
    /// cannot skip a small footprint. Each is read at the path's deepest
    /// point inside it (`swept_deepest`).
    pub(crate) fn swept(&self, from: Vec3, to: Vec3) -> impl Iterator<Item = FieldHit> {
        let middle = from.midpoint(to);
        let half = from.distance(to) / 2.0;
        self.anomalies
            .iter()
            .filter_map(move |(entity, anomaly, center, link)| {
                let link = link.map(|link| link.0);
                let footprint = anomaly.footprint();
                let (offset, _) = footprint_offset(center.translation(), link, middle);
                if offset.length() - footprint.bound() >= half {
                    return None;
                }
                let (point, edge) = swept_deepest(
                    footprint,
                    anomaly.kind.reach(),
                    (center.translation(), link),
                    (from, to),
                );
                (edge < 0.0).then(|| hit_at(entity, anomaly, center, link, point))
            })
    }

    /// Every anomaly whose edge may lie within `within` of `point` across
    /// the ground: the rest are dropped by a bound on their outline, so a
    /// Zone of hundreds costs a distance each, not an outline each.
    fn hits(&self, point: Vec3, within: f32) -> impl Iterator<Item = FieldHit> {
        self.anomalies
            .iter()
            .filter_map(move |(entity, anomaly, center, link)| {
                let link = link.map(|link| link.0);
                let (offset, _) = footprint_offset(center.translation(), link, point);
                if offset.length() - anomaly.footprint().bound() >= within {
                    return None;
                }
                Some(hit_at(entity, anomaly, center, link, point))
            })
    }
}

/// One anomaly as the field sees it from `point`.
fn hit_at(
    entity: Entity,
    anomaly: &Anomaly,
    center: &GlobalTransform,
    link: Option<Vec2>,
    point: Vec3,
) -> FieldHit {
    let (offset, height) = footprint_offset(center.translation(), link, point);
    let footprint = anomaly.footprint();
    FieldHit {
        entity,
        index: anomaly.index,
        kind: anomaly.kind,
        offset,
        edge: footprint_edge(footprint, anomaly.kind.reach(), offset, height),
        across: footprint.edge(offset),
    }
}

/// Most samples a path is cut into: paths are a frame's travel, a few meters.
const MAX_SAMPLES: usize = 256;

/// The point of the straight path `from`..`to` deepest inside a footprint
/// centred on `anchor` (its centre and its bolt's partner pole, as
/// `footprint_offset` takes them), with its signed edge distance
/// (`footprint_edge`): negative when the path enters it. Check the nearest
/// approach as well as regularly spaced samples to catch short grazes.
fn swept_deepest(
    footprint: Footprint,
    reach: f32,
    (center, link): (Vec3, Option<Vec2>),
    (from, to): (Vec3, Vec3),
) -> (Vec3, f32) {
    let edge_at = |point| {
        let (offset, height) = footprint_offset(center, link, point);
        (point, footprint_edge(footprint, reach, offset, height))
    };
    let nearest = nearest_approach(center, reach, link, from, to).map(edge_at);
    if footprint.shape == Shape::ROUND {
        return nearest.unwrap_or_else(|| edge_at(from));
    }
    let inner = footprint.radius * (1.0 - footprint.shape.wobble()).max(0.25);
    let steps = (from.distance(to) / (inner / 4.0))
        .ceil()
        .clamp(1.0, MAX_SAMPLES as f32) as usize;
    (0..=steps)
        .map(|step| edge_at(from.lerp(to, step as f32 / steps as f32)))
        .chain(nearest)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .expect("a path has at least its two ends")
}

/// Nearest point on the part of the path below an anomaly's reach. For a
/// linked bolt, the nearest pair of points either touches an endpoint of
/// one of the segments, or the two segments cross.
fn nearest_approach(
    center: Vec3,
    reach: f32,
    link: Option<Vec2>,
    mut from: Vec3,
    mut to: Vec3,
) -> Option<Vec3> {
    let ceiling = center.y + reach;
    if from.y >= ceiling && to.y >= ceiling {
        return None;
    }
    if from.y >= ceiling {
        from = to.lerp(from, ((ceiling - to.y) / (from.y - to.y)).next_down());
        from.y = from.y.min(ceiling.next_down());
    }
    if to.y >= ceiling {
        to = from.lerp(to, ((ceiling - from.y) / (to.y - from.y)).next_down());
        to.y = to.y.min(ceiling.next_down());
    }

    let start = from.xz();
    let direction = to.xz() - start;
    let length_squared = direction.length_squared();
    if length_squared == 0.0 {
        return Some(from);
    }
    let closest_to = |point: Vec2| (point - start).dot(direction) / length_squared;
    let center = center.xz();
    let mut fractions = [0.0, 1.0, closest_to(center), 0.0, 0.0];
    if let Some(partner) = link {
        fractions[3] = closest_to(partner);
        let bolt = partner - center;
        let cross = direction.perp_dot(bolt);
        if cross != 0.0 {
            fractions[4] = (center - start).perp_dot(bolt) / cross;
        }
    }
    fractions
        .into_iter()
        .map(|fraction| from.lerp(to, fraction.clamp(0.0, 1.0)))
        .min_by(|a, b| {
            let distance = |point: Vec3| {
                link.map_or_else(
                    || point.xz() - center,
                    |partner| segment_offset(point.xz(), center, partner),
                )
                .length_squared()
            };
            distance(*a).total_cmp(&distance(*b))
        })
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::zone::anomalies::{Anomaly, AnomalyKind, Found, Link};

    const BALD_RADIUS: f32 = 4.5;
    const BALD_REACH: f32 = 25.0;

    #[test]
    fn a_short_round_graze_is_found_between_two_points_outside() {
        let from = Vec3::new(-0.16, 0.0, 1.499);
        let to = Vec3::new(0.16, 0.0, 1.499);
        let footprint = Footprint::round(1.5);
        assert!(footprint.edge(from.xz()) > 0.0 && footprint.edge(to.xz()) > 0.0);
        let (_, edge) = swept_deepest(footprint, 2.0, (Vec3::ZERO, None), (from, to));
        assert!(edge < 0.0);

        let (_, edge) = swept_deepest(
            footprint,
            2.0,
            (Vec3::ZERO, Some(Vec2::new(6.0, 0.0))),
            (Vec3::new(7.499, 0.0, -0.16), Vec3::new(7.499, 0.0, 0.16)),
        );
        assert!(edge < 0.0, "grazes the bolt's far pole");
    }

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

    /// The field's answer for `point` in a world with `anomalies`.
    fn ask<T: Send + 'static>(
        world: &mut World,
        ask: impl Fn(&AnomalyField) -> T + Send + Sync + 'static,
    ) -> T {
        world
            .run_system_once(move |field: AnomalyField| ask(&field))
            .expect("the field reads")
    }

    fn lay(world: &mut World, kind: AnomalyKind, index: u16, at: Vec3) -> Entity {
        world
            .spawn((
                Anomaly::new(kind, index),
                GlobalTransform::from_translation(at),
            ))
            .id()
    }

    #[test]
    fn the_nearest_edge_is_signed_and_names_its_anomaly() {
        let mut world = World::new();
        let bald = lay(&mut world, AnomalyKind::MosquitoBald, 3, Vec3::ZERO);
        lay(
            &mut world,
            AnomalyKind::MeatGrinder,
            9,
            Vec3::new(40.0, 0.0, 0.0),
        );
        let inside = ask(&mut world, |field| field.edge_distance(Vec3::X));
        let inside = inside.expect("a hit");
        assert_eq!((inside.entity, inside.index), (bald, 3));
        assert_eq!(inside.kind, AnomalyKind::MosquitoBald);
        assert_eq!(inside.offset, Vec2::X);
        assert!((inside.edge + 3.5).abs() < 1e-5, "{}", inside.edge);
        let nearer_grinder = Vec3::new(30.0, 0.0, 0.0);
        let hit = ask(&mut world, move |field| field.edge_distance(nearer_grinder));
        let hit = hit.expect("a hit");
        assert_eq!(hit.index, 9);
        assert!((hit.edge - 7.0).abs() < 1e-5, "{}", hit.edge);
    }

    #[test]
    fn a_margin_widens_the_footprint() {
        let mut world = World::new();
        lay(&mut world, AnomalyKind::MeatGrinder, 0, Vec3::ZERO);
        let point = Vec3::new(5.0, 0.0, 0.0);
        assert!(!ask(&mut world, move |field| field.within(point, 0.0)));
        assert!(!ask(&mut world, move |field| field.within(point, 2.0)));
        assert!(ask(&mut world, move |field| field.within(point, 2.5)));
        let near = ask(&mut world, move |field| field.near(point, 2.5).count());
        assert_eq!(near, 1);
    }

    #[test]
    // Gameplay judges what lies there, not what the stalker knows of.
    fn found_and_unfound_anomalies_alike_are_in_the_field() {
        let mut world = World::new();
        let hidden = lay(&mut world, AnomalyKind::SilverCobweb, 11, Vec3::ZERO);
        let found = lay(
            &mut world,
            AnomalyKind::SilverCobweb,
            12,
            Vec3::new(10.0, 0.0, 0.0),
        );
        world.entity_mut(found).insert(Found);
        let hit = ask(&mut world, |field| field.edge_distance(Vec3::ZERO));
        assert_eq!(hit.map(|hit| hit.entity), Some(hidden));
        let hit = ask(&mut world, |field| field.edge_distance(Vec3::X * 10.0));
        assert_eq!(hit.map(|hit| hit.entity), Some(found));
        let both = ask(&mut world, |field| field.near(Vec3::X * 5.0, 5.0).count());
        assert_eq!(both, 2);
    }

    #[test]
    // An ear well above a jelly's 0.6 m reach is still near it: `around`
    // goes by the ground alone, where `near` lifts the reach only by its margin.
    fn around_measures_across_the_ground_whatever_the_height() {
        let mut world = World::new();
        lay(&mut world, AnomalyKind::WitchsJelly, 0, Vec3::ZERO);
        let ear = Vec3::new(3.0, 2.7, 0.0);
        let hit = ask(&mut world, move |field| field.around(ear, 2.0).next());
        let hit = hit.expect("the jelly is around");
        assert!((hit.across - 1.4).abs() < 1e-5 && (hit.edge - 2.1).abs() < 1e-5);
        assert_eq!(
            ask(&mut world, move |field| field.near(ear, 2.0).count()),
            0
        );
        assert_eq!(
            ask(&mut world, move |field| field.around(ear, 1.0).count()),
            0
        );
    }

    #[test]
    fn an_empty_zone_has_no_edge_and_nothing_within() {
        let mut world = World::new();
        assert_eq!(
            ask(&mut world, |field| field.edge_distance(Vec3::ZERO)),
            None
        );
        assert!(!ask(&mut world, |field| field.within(Vec3::ZERO, 100.0)));
    }

    #[test]
    // A bald grown five times its kind's radius, and a jelly whose outline
    // reaches far along +X and short along +Z: the field asks each
    // anomaly's own footprint, not its kind's.
    fn the_field_reads_each_anomaly_s_own_footprint() {
        use crate::zone::footprint::Shape;
        let mut world = World::new();
        let big = Anomaly {
            radius: 22.5,
            ..Anomaly::new(AnomalyKind::MosquitoBald, 0)
        };
        world.spawn((big, GlobalTransform::IDENTITY));
        let twenty = Vec3::new(20.0, 0.0, 0.0);
        let hit = ask(&mut world, move |field| field.edge_distance(twenty));
        assert!((hit.expect("a hit").edge + 2.5).abs() < 1e-4);
        let mut world = World::new();
        let jelly = Anomaly {
            radius: 2.0,
            shape: Shape([0.3, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]),
            ..Anomaly::new(AnomalyKind::WitchsJelly, 1)
        };
        world.spawn((jelly, GlobalTransform::IDENTITY));
        let along = Vec3::new(2.4, 0.0, 0.0);
        let across = Vec3::new(0.0, 0.0, 2.4);
        assert!(ask(&mut world, move |field| field.within(along, 0.0)));
        assert!(!ask(&mut world, move |field| field.within(across, 0.0)));
        let ear = ask(&mut world, move |field| field.around(across, 1.5).next());
        assert!((ear.expect("around").across - 1.0).abs() < 1e-4);
    }

    #[test]
    fn the_field_follows_a_linked_bolt_and_its_reach() {
        let mut world = World::new();
        let bolt = lay(&mut world, AnomalyKind::Lightning, 20, Vec3::ZERO);
        world.entity_mut(bolt).insert(Link(Vec2::new(20.0, 0.0)));
        let beside_middle = Vec3::new(10.0, 0.0, 2.0);
        assert!(ask(&mut world, move |field| field.within(beside_middle, 0.0)));
        // Over the gap but above the bolt's 12 m reach.
        let above = beside_middle.with_y(30.0);
        assert!(!ask(&mut world, move |field| field.within(above, 0.0)));
    }

    /// How deep into a footprint centred on the origin the path goes: the
    /// bald's reach unless `reach` says otherwise.
    fn deepest(footprint: Footprint, reach: f32, from: Vec3, to: Vec3) -> f32 {
        swept_deepest(footprint, reach, (Vec3::ZERO, None), (from, to)).1
    }

    #[test]
    // A hitch frame at 20 m/s moves the car 1.8 m, a faster one past a small
    // footprint: neither end is inside, the chord between them is.
    fn a_path_across_a_small_disc_is_inside_though_neither_end_is() {
        let disc = Footprint::round(1.6);
        let (from, to) = (Vec3::new(-3.0, 0.0, 1.5), Vec3::new(3.0, 0.0, 1.5));
        assert!(deepest(disc, 0.6, from, from) > 0.0);
        assert!(deepest(disc, 0.6, to, to) > 0.0);
        assert!(
            deepest(disc, 0.6, from, to) < 0.0,
            "the chord is 1.1 m long"
        );
        // The same path beside the edge finds nothing.
        let (from, to) = (Vec3::new(-3.0, 0.0, 1.7), Vec3::new(3.0, 0.0, 1.7));
        assert!(deepest(disc, 0.6, from, to) > 0.0);
    }

    #[test]
    // A path reads at its deepest point, and a still one is just its point.
    fn the_deepest_point_of_a_path_is_where_it_comes_nearest_the_center() {
        let disc = Footprint::round(4.0);
        let (point, edge) = swept_deepest(
            disc,
            3.0,
            (Vec3::ZERO, None),
            (Vec3::new(-6.0, 0.0, 1.0), Vec3::new(6.0, 0.0, 1.0)),
        );
        assert!(point.x.abs() < 0.5 && point.z == 1.0, "{point}");
        assert!((edge - (1.0 - 4.0)).abs() < 0.05, "{edge}");
        let still = Vec3::new(1.0, 0.0, 0.0);
        assert_eq!(deepest(disc, 3.0, still, still), -3.0);
    }

    #[test]
    // The outline's lobe is found by sampling, where the path's nearest point
    // to the center is outside it.
    fn a_path_through_a_lobe_is_inside_though_its_nearest_point_is_not() {
        use crate::zone::footprint::Shape;
        let shape = Shape([
            0.3,
            -std::f32::consts::FRAC_PI_2,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
            0.0,
        ]);
        let lobed = Footprint { radius: 3.0, shape };
        assert!(
            lobed.edge(Vec2::new(3.2, 0.0)) > 0.0,
            "nearest point is out"
        );
        let (from, to) = (Vec3::new(3.2, 0.0, -4.0), Vec3::new(3.2, 0.0, 4.0));
        assert!(deepest(lobed, 3.0, from, to) < 0.0);
    }

    #[test]
    // A path over a bolt's gap is inside it, as a point is; high above the
    // reach it is not.
    fn a_path_follows_a_linked_bolt_and_its_reach() {
        let anchor = (Vec3::ZERO, Some(Vec2::new(20.0, 0.0)));
        let bolt = Footprint::round(4.0);
        let (from, to) = (Vec3::new(8.0, 0.0, 3.0), Vec3::new(12.0, 0.0, 3.0));
        assert!(swept_deepest(bolt, 12.0, anchor, (from, to)).1 < 0.0);
        let (from, to) = (from.with_y(30.0), to.with_y(30.0));
        assert!(swept_deepest(bolt, 12.0, anchor, (from, to)).1 > 0.0);
    }

    #[test]
    // The field names every anomaly a path enters and none it passes beside,
    // found or not, each read where the path is deepest in it.
    fn the_field_sweeps_a_path_through_its_anomalies() {
        let mut world = World::new();
        let jelly = lay(&mut world, AnomalyKind::WitchsJelly, 4, Vec3::ZERO);
        lay(
            &mut world,
            AnomalyKind::Shadow,
            5,
            Vec3::new(0.0, 0.0, 12.0),
        );
        world.entity_mut(jelly).insert(Found);
        let (from, to) = (Vec3::new(-5.0, 0.0, 0.5), Vec3::new(5.0, 0.0, 0.5));
        let hits = ask(&mut world, move |field| {
            field.swept(from, to).collect::<Vec<_>>()
        });
        assert_eq!(hits.len(), 1);
        assert_eq!((hits[0].entity, hits[0].index), (jelly, 4));
        assert!(hits[0].edge < 0.0);
        let (from, to) = (Vec3::new(-5.0, 0.0, 3.0), Vec3::new(5.0, 0.0, 3.0));
        let beside = ask(&mut world, move |field| field.swept(from, to).count());
        assert_eq!(beside, 0);
    }
}
