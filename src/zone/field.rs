//! Where the anomalies reach: one footprint rule for everything that asks
//! whether a point is inside an anomaly, or how near it is.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::anomalies::{Anomaly, AnomalyKind, Link, segment_offset};
use super::footprint::Footprint;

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

    /// Every anomaly whose edge lies within `distance` of `point` across the
    /// ground, however high above or below it the point is.
    pub(crate) fn around(&self, point: Vec3, distance: f32) -> impl Iterator<Item = FieldHit> {
        self.hits(point, distance)
            .filter(move |hit| hit.across < distance)
    }

    /// Every anomaly whose edge may lie within `within` of `point` across
    /// the ground: the rest are dropped by a bound on their outline, so a
    /// Zone of hundreds costs a distance each, not an outline each.
    fn hits(&self, point: Vec3, within: f32) -> impl Iterator<Item = FieldHit> {
        self.anomalies
            .iter()
            .filter_map(move |(entity, anomaly, center, link)| {
                let link = link.map(|link| link.0);
                let (offset, height) = footprint_offset(center.translation(), link, point);
                let footprint = anomaly.footprint();
                if offset.length() - footprint.bound() >= within {
                    return None;
                }
                Some(FieldHit {
                    entity,
                    index: anomaly.index,
                    kind: anomaly.kind,
                    offset,
                    edge: footprint_edge(footprint, anomaly.kind.reach(), offset, height),
                    across: footprint.edge(offset),
                })
            })
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::zone::anomalies::{Anomaly, AnomalyKind, Found, Link};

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
}
