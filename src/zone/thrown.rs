//! Throwing a carried thing: J (the list on I picks which, `ui/inventory.rs`)
//! sends it flying toward the pointer, up to the nuts' `RANGE`, on foot or
//! from the galosh's deck. The thing settles exactly as a dropped one does
//! (`dropped::lay_down`), but where the aim marker stands, and the record is
//! written at the throw so a save made in flight is already right; the arc
//! on the thing's own entity is only for the eye. A big thing is not thrown.
//! One that lands inside an anomaly gives it away as a nut does and lies in
//! it, out of reach. One that lands in water or off the map is not recorded:
//! it goes back to its baked spot, with the splash heard at once and a jelly
//! under the water given away as a nut gives it (`nuts::landing_on`), and
//! it is left alone for `dropped::RETURN_SETTLE_SECONDS` before it can be
//! taken again. Any anomaly under the landing is marked `Found`, whatever the
//! kind.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use super::anomalies::{Anomaly, AnomalyDischarged, AnomalyKind, Found, Link};
use super::carry::{PlacedProps, Pointer, StoneThrown, is_stone};
use super::collect::{Claimed, Collectible, Hoard};
use super::dropped::{Dropped, Grace, lay_down};
use super::inventory::{Inventory, Weight};
use super::nuts::aim::{landing_point, may_throw};
use super::nuts::{Landing, NutLanded, Thrower, landing_on, lies_within};
use super::reveal::Reveal;
use crate::player::{Galosh, Player};
use crate::save::SaveRestored;
use crate::world::TERRAIN_HALF_SIZE;

/// How long a thrown thing is in the air, in seconds.
const FLIGHT_SECONDS: f32 = 0.8;
/// How high the arc rises over the straight line, in meters.
const ARC_HEIGHT: f32 = 1.5;
/// Water deeper than this takes a landing, as for a nut's splash.
pub(super) const WET_DEPTH: f32 = 0.05;
/// How high above the stalker's feet a thrown thing leaves the hand, in meters.
pub(super) const HAND_HEIGHT: f32 = 1.5;

/// The stalker asks to throw a carried thing (J).
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ThrowItem(pub Collectible);

/// A thing the stalker laid down (U, R) at this ground point.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct Landed(pub Vec2);

/// A thing laid down on an anomaly's ground gives it away.
pub(super) fn find_by_landing(
    mut commands: Commands,
    mut landed: MessageReader<Landed>,
    anomalies: Query<(Entity, &Anomaly, &GlobalTransform, Option<&Link>)>,
) {
    for &Landed(at) in landed.read() {
        let point = Vec3::new(at.x, 0.0, at.y);
        for (anomaly, kind, center, link) in &anomalies {
            if lies_within(kind, center, link, point) {
                commands.entity(anomaly).insert((Found, Reveal::new()));
            }
        }
    }
}

/// A throw with the pointer's ground point, which may lie past the range.
#[derive(Message, Clone, Copy, Debug)]
pub(super) struct ThrowAt {
    item: Collectible,
    target: Vec3,
}

/// A thing was thrown, for the HUD to name.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Thrown(pub Collectible);

/// A thing is too heavy to throw, for the HUD to say so.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ThrowRefused(pub Collectible);

/// A thing on its arc; `place_dropped` leaves it alone until it lands. A
/// stone thrown with R or J flies it too (`world::dressing::moved`).
#[derive(Component)]
pub(crate) struct Flight {
    from: Vec3,
    to: Vec3,
    t: f32,
    on: Landing,
}

impl Flight {
    /// A flight from the hand at `from` to the ground at `to`, which comes
    /// down `on` what its landing sound is.
    pub(crate) fn new(from: Vec3, to: Vec3, on: Landing) -> Self {
        Self {
            from,
            to,
            t: 0.0,
            on,
        }
    }

    #[cfg(test)]
    pub(crate) fn to(&self) -> Vec3 {
        self.to
    }
}

/// Everything a throw says.
#[derive(SystemParam)]
pub(super) struct Reports<'w> {
    thrown: MessageWriter<'w, Thrown>,
    refused: MessageWriter<'w, ThrowRefused>,
    landed: MessageWriter<'w, NutLanded>,
    stones: MessageWriter<'w, StoneThrown>,
    discharges: MessageWriter<'w, AnomalyDischarged>,
}

/// Whether the stalker can throw now: on foot or from the galosh's deck, not
/// from inside the armoured car.
fn throw_allowed(stalkers: &Thrower, galoshes: &Query<(), With<Galosh>>) -> bool {
    stalkers
        .single()
        .is_ok_and(|(_, driving)| may_throw(driving, galoshes))
}

/// Pairs each throw asked for with the pointer's ground point; no throw
/// where none is possible (at the armoured car's wheel, or no pointer on the ground).
pub(super) fn aim_throws(
    mut asks: MessageReader<ThrowItem>,
    pointer: Pointer,
    (stalkers, galoshes): (Thrower, Query<(), With<Galosh>>),
    mut aimed: MessageWriter<ThrowAt>,
) {
    let target = pointer
        .ground()
        .filter(|_| throw_allowed(&stalkers, &galoshes));
    for &ThrowItem(item) in asks.read() {
        if let Some(target) = target {
            aimed.write(ThrowAt { item, target });
        }
    }
}

/// Throws each asked thing: frees its slot and settles its row where it lands.
pub(super) fn throw_carried(
    (mut commands, mut asks): (Commands, MessageReader<ThrowAt>),
    (terrain, stalkers): (Res<crate::world::Terrain>, Thrower),
    mut inventory: ResMut<Inventory>,
    (mut claimed, mut dropped, mut placed, mut grace): (
        ResMut<Claimed>,
        ResMut<Dropped>,
        ResMut<PlacedProps>,
        ResMut<Grace>,
    ),
    anomalies: Query<(Entity, &Anomaly, &GlobalTransform, Option<&Link>)>,
    mut things: Query<(Entity, &Collectible, &mut Transform), Without<Player>>,
    mut report: Reports,
) {
    let Ok((stalker, _)) = stalkers.single() else {
        asks.clear();
        return;
    };
    let hand = stalker.translation + Vec3::Y * HAND_HEIGHT;
    for &ThrowAt { item, target } in asks.read() {
        if !inventory.carried().contains(&item) {
            continue;
        }
        if Weight::of(item) == Weight::Big {
            report.refused.write(ThrowRefused(item));
            continue;
        }
        let landing = landing_point(&terrain, stalker.translation, target);
        let at = landing.xz();
        inventory.put_down(item);
        report.thrown.write(Thrown(item));
        let wet = terrain.water_depth_at(at.x, at.y) > WET_DEPTH;
        let off_map = at.abs().max_element() > TERRAIN_HALF_SIZE;
        let into = anomalies
            .iter()
            .find(|(_, anomaly, center, link)| lies_within(anomaly, center, *link, landing))
            .map(|(entity, anomaly, ..)| (entity, anomaly.kind, anomaly.index));
        // Whatever lies under the landing is given away, wet or dry, recorded or not.
        if let Some((anomaly, ..)) = into {
            commands.entity(anomaly).insert((Found, Reveal::new()));
        }
        // The nut's own rule for what it lands on.
        let (on, _) = landing_on(into.map(|(entity, kind, _)| (entity, kind)), wet);
        if wet || off_map || !lay_down(item, at, (&mut claimed, &mut dropped, &mut placed)) {
            // No record: the thing is back at its baked spot, and the water
            // (or the edge) is heard at once. It settles there a few seconds,
            // so a stalker in reach of it does not take it straight back.
            claimed.release(item);
            if item.hoard != Hoard::Prop {
                grace.settle(item);
            }
            report.landed.write(NutLanded { at: landing, on });
            continue;
        }
        if item.hoard != Hoard::Prop {
            grace.push(item);
        }
        if let Some((_, AnomalyKind::MosquitoBald, index)) = into {
            report.discharges.write(AnomalyDischarged {
                index,
                kind: AnomalyKind::MosquitoBald,
                at: landing,
            });
        }
        if is_stone(item) {
            report.stones.write(StoneThrown {
                row: item.id,
                from: hand,
                on,
            });
            continue;
        }
        match things.iter_mut().find(|(_, lying, _)| **lying == item) {
            Some((thing, _, mut pose)) => {
                pose.translation = hand;
                commands.entity(thing).insert(Flight {
                    from: hand,
                    to: landing,
                    t: 0.0,
                    on,
                });
            }
            None => {
                report.landed.write(NutLanded { at: landing, on });
            }
        }
    }
}

#[cfg(test)]
pub(crate) fn add_throw_test_systems(app: &mut App) {
    app.init_resource::<Claimed>()
        .init_resource::<Dropped>()
        .init_resource::<Grace>()
        .add_message::<ThrowItem>()
        .add_message::<ThrowAt>()
        .add_message::<Thrown>()
        .add_message::<ThrowRefused>()
        .add_message::<AnomalyDischarged>()
        .add_message::<StoneThrown>()
        .add_systems(Update, (aim_throws, throw_carried).chain());
}

/// Where a thing `t` of the way through its flight is: the straight line
/// plus a parabola that is zero at both ends.
fn arc(from: Vec3, to: Vec3, t: f32) -> Vec3 {
    from.lerp(to, t) + Vec3::Y * (ARC_HEIGHT * 4.0 * t * (1.0 - t))
}

/// Flies the things in the air, and sets each down with its clink.
pub(crate) fn fly_thrown(
    mut commands: Commands,
    time: Res<Time>,
    mut flying: Query<(Entity, &mut Transform, &mut Flight)>,
    mut landed: MessageWriter<NutLanded>,
) {
    for (thing, mut pose, mut flight) in &mut flying {
        flight.t = (flight.t + time.delta_secs() / FLIGHT_SECONDS).min(1.0);
        pose.translation = arc(flight.from, flight.to, flight.t);
        if flight.t >= 1.0 {
            landed.write(NutLanded {
                at: flight.to,
                on: flight.on,
            });
            commands.entity(thing).remove::<Flight>();
        }
    }
}

/// A save loaded in place puts every thing where the save says: none stays in
/// the air to land at its old target.
pub(super) fn clear_flights(
    mut commands: Commands,
    mut restored: MessageReader<SaveRestored>,
    mut dropped: ResMut<Dropped>,
    flying: Query<Entity, With<Flight>>,
) {
    if restored.read().count() == 0 {
        return;
    }
    // `place_dropped` skips a thing in flight: have it seat them all again.
    dropped.set_changed();
    for thing in &flying {
        commands.entity(thing).remove::<Flight>();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::Player;
    use crate::world::Terrain;
    use crate::zone::artifacts::{ARTIFACTS, ArtifactKind};
    use crate::zone::collect::{Collected, PickupRefused, collect_on_foot, hide_claimed};
    use crate::zone::dropped::{Laid, RETURN_SETTLE_SECONDS, note_homes, place_dropped};
    use crate::zone::nuts::RANGE;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    fn artifact(kind: ArtifactKind, n: usize) -> Collectible {
        let (id, _) = ARTIFACTS
            .iter()
            .enumerate()
            .filter(|(_, row)| row.kind == kind)
            .nth(n)
            .expect("enough rows of the kind");
        Collectible {
            hoard: Hoard::Artifact,
            id: u16::try_from(id).expect("under 65 536 rows"),
        }
    }

    fn ground(app: &App, x: f32, z: f32) -> Vec3 {
        let at = Vec2::new(x, z);
        at.extend(app.world().resource::<Terrain>().mesh_height_at(at))
            .xzy()
    }

    /// A stalker at the origin who has taken one thing lying beside them.
    fn app() -> (App, Collectible, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                100,
            )))
            .add_plugins(crate::player::controls::test_actions())
            .add_message::<Collected>()
            .add_message::<PickupRefused>()
            .add_message::<Laid>()
            .add_message::<ThrowAt>()
            .add_message::<Thrown>()
            .add_message::<ThrowRefused>()
            .add_message::<NutLanded>()
            .add_message::<StoneThrown>()
            .add_message::<AnomalyDischarged>()
            .add_message::<SaveRestored>()
            .insert_resource(Terrain::new())
            .init_resource::<Claimed>()
            .init_resource::<Inventory>()
            .init_resource::<PlacedProps>()
            .init_resource::<Dropped>()
            .init_resource::<Grace>()
            .add_systems(
                Update,
                (
                    clear_flights,
                    note_homes,
                    throw_carried,
                    fly_thrown,
                    collect_on_foot,
                    place_dropped,
                    hide_claimed,
                )
                    .chain(),
            );
        let item = artifact(ArtifactKind::SoSo, 0);
        let at = ground(&app, 0.5, 0.0);
        let lying = app
            .world_mut()
            .spawn((
                item,
                Transform::from_translation(at),
                GlobalTransform::from_translation(at),
                Visibility::default(),
            ))
            .id();
        let feet = ground(&app, 0.0, 0.0);
        let mut motion = crate::player::Locomotion::default();
        motion.stand_still();
        let stalker = app
            .world_mut()
            .spawn((Player::default(), Transform::from_translation(feet), motion))
            .id();
        for _ in 0..10 {
            app.update();
        }
        (app, item, lying, stalker)
    }

    fn throw(app: &mut App, item: Collectible, x: f32, z: f32) {
        let target = ground(app, x, z);
        app.world_mut().write_message(ThrowAt { item, target });
        app.update();
    }

    fn walk_to(app: &mut App, stalker: Entity, at: Vec3) {
        app.world_mut()
            .entity_mut(stalker)
            .insert(Transform::from_translation(at));
        app.update();
    }

    /// Settles the world's transforms, as `PostUpdate` does in the game.
    fn propagate(app: &mut App, lying: Entity) {
        let pose = *app.world().get::<Transform>(lying).expect("it lies");
        app.world_mut()
            .entity_mut(lying)
            .insert(GlobalTransform::from(pose));
    }

    fn carried(app: &App) -> usize {
        app.world().resource::<Inventory>().carried().len()
    }

    fn drain<M: Message>(app: &mut App) -> Vec<M> {
        app.world_mut()
            .resource_mut::<Messages<M>>()
            .drain()
            .collect()
    }

    #[test]
    // The slot frees, the claim goes, the thing flies and lies where aimed,
    // never past the nuts' range however far the pointer is.
    fn a_throw_frees_the_slot_and_lays_the_thing_at_most_a_range_away() {
        let (mut app, item, lying, _) = app();
        assert_eq!(carried(&app), 1);
        throw(&mut app, item, 200.0, 0.0);
        assert_eq!(carried(&app), 0);
        assert!(!app.world().resource::<Claimed>().contains(item));
        let at = app.world().resource::<Dropped>().at(item).expect("lies");
        assert!(at.distance(Vec2::ZERO) <= RANGE + 1e-3, "{at}");
        assert!(at.distance(Vec2::ZERO) > RANGE - 1e-3, "held to the range");
        assert_eq!(drain::<Thrown>(&mut app), [Thrown(item)]);
        assert!(app.world().get::<Flight>(lying).is_some(), "in the air");
        let mut clinks = 0;
        for _ in 0..12 {
            app.update();
            propagate(&mut app, lying);
            clinks += drain::<NutLanded>(&mut app).len();
        }
        assert!(app.world().get::<Flight>(lying).is_none(), "landed");
        let pose = app.world().get::<Transform>(lying).expect("it lies");
        assert_eq!(pose.translation, ground(&app, at.x, at.y));
        assert_eq!(clinks, 1, "it clinks once, as it lands");
    }

    #[test]
    // A prop is placed, not recorded as dropped.
    fn a_thrown_prop_is_placed() {
        let (mut app, _, _, _) = app();
        let row = (0..crate::world::dressing_row_count())
            .find(|&id| {
                crate::world::carryable(id).is_some_and(|(_, weight)| weight == Weight::Small)
            })
            .expect("a small carryable prop");
        let prop = Collectible {
            hoard: Hoard::Prop,
            id: row,
        };
        app.world_mut()
            .resource_mut::<Inventory>()
            .take(prop, true)
            .expect("it fits");
        throw(&mut app, prop, 6.0, 0.0);
        assert!(app.world().resource::<PlacedProps>().contains(row));
        assert!(app.world().resource::<Dropped>().at(prop).is_none());
        assert!(
            !app.world()
                .resource::<Inventory>()
                .carried()
                .contains(&prop)
        );
    }

    #[test]
    // A big thing stays carried and the HUD is told.
    fn a_big_thing_is_refused_and_stays_carried() {
        let (mut app, _, _, _) = app();
        let lamp = artifact(ArtifactKind::DeathLamp, 0);
        app.world_mut()
            .resource_mut::<Inventory>()
            .take(lamp, true)
            .expect("it fits");
        throw(&mut app, lamp, 5.0, 0.0);
        assert!(
            app.world()
                .resource::<Inventory>()
                .carried()
                .contains(&lamp)
        );
        assert!(app.world().resource::<Dropped>().at(lamp).is_none());
        assert_eq!(drain::<ThrowRefused>(&mut app), [ThrowRefused(lamp)]);
        assert!(drain::<Thrown>(&mut app).is_empty());
    }

    #[test]
    // A bald gives itself away to a thrown thing, which lies inside it.
    fn a_landing_in_an_anomaly_marks_it_found_and_discharges() {
        let (mut app, item, _, _) = app();
        let centre = ground(&app, 8.0, 0.0);
        let bald = app
            .world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::MosquitoBald, 4),
                GlobalTransform::from_translation(centre),
            ))
            .id();
        throw(&mut app, item, 8.0, 0.0);
        assert!(app.world().get::<Found>(bald).is_some());
        assert!(
            app.world().get::<Reveal>(bald).is_some(),
            "and shows its limits for a moment"
        );
        let discharges = drain::<AnomalyDischarged>(&mut app);
        assert_eq!(discharges.len(), 1);
        assert_eq!(discharges[0].index, 4);
        let at = app.world().resource::<Dropped>().at(item).expect("lies");
        assert!(at.distance(Vec2::new(8.0, 0.0)) < 1e-3, "inside it");
        let mut sounds = Vec::new();
        for _ in 0..12 {
            app.update();
            sounds.extend(drain::<NutLanded>(&mut app));
        }
        assert_eq!(sounds.len(), 1);
        assert_eq!(sounds[0].on, Landing::Bald, "the bald's own sound");
    }

    /// A point of deep water on the map.
    fn deep_water(app: &App) -> Vec2 {
        let terrain = app.world().resource::<Terrain>();
        (-1500..1500)
            .step_by(20)
            .flat_map(|x| (-1500..1500).step_by(20).map(move |z| (x, z)))
            .map(|(x, z)| Vec2::new(x as f32, z as f32))
            .find(|at| terrain.water_depth_at(at.x, at.y) > 0.5)
            .expect("water on the map")
    }

    /// The stalker beside `wet`, who throws the held thing into it.
    fn throw_into_water(app: &mut App, stalker: Entity, item: Collectible) -> Vec2 {
        let wet = deep_water(app);
        // Stand the stalker beside the water so the throw reaches it.
        let beside = ground(app, wet.x - 2.0, wet.y);
        walk_to(app, stalker, beside);
        drain::<NutLanded>(app);
        throw(app, item, wet.x, wet.y);
        wet
    }

    #[test]
    // Water takes no record: the thing is home again, the slot is free, and
    // the splash is heard at once.
    fn a_landing_in_deep_water_is_not_recorded_but_splashes() {
        let (mut app, item, lying, stalker) = app();
        let wet = throw_into_water(&mut app, stalker, item);
        assert_eq!(carried(&app), 0, "the slot is free all the same");
        assert!(app.world().resource::<Dropped>().at(item).is_none());
        assert!(!app.world().resource::<Claimed>().contains(item));
        assert!(app.world().get::<Flight>(lying).is_none(), "it never flew");
        // The splash is written in the throw's frame: read it before it ages out.
        let splashes = drain::<NutLanded>(&mut app);
        let home = ground(&app, 0.5, 0.0);
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            app.world()
                .get::<Transform>(lying)
                .expect("it lies")
                .translation,
            home,
            "back at its baked spot"
        );
        assert_eq!(
            *app.world().get::<Visibility>(lying).expect("it is there"),
            Visibility::Inherited,
            "shown again at its baked spot"
        );
        assert_eq!(splashes.len(), 1, "{splashes:?}");
        assert_eq!(splashes[0].on, Landing::Water);
        assert!(
            splashes[0].at.xz().distance(wet) < 1.0,
            "the splash is where it was aimed: {splashes:?}"
        );
    }

    /// The stalker standing 0.6 m from a thing lying at the water's edge,
    /// holding it: the thing's baked spot is in reach of where they stand.
    fn app_at_the_water() -> (App, Collectible, Vec2) {
        let (mut app, item, lying, stalker) = app();
        let wet = deep_water(&app);
        let spot = ground(&app, wet.x, wet.y);
        // Its baked spot is the water's: respawn the held thing there.
        app.world_mut().entity_mut(lying).despawn();
        app.world_mut().spawn((
            item,
            Transform::from_translation(spot),
            GlobalTransform::from_translation(spot),
            Visibility::default(),
        ));
        let beside = ground(&app, wet.x - 0.6, wet.y);
        walk_to(&mut app, stalker, beside);
        (app, item, wet)
    }

    #[test]
    // A wet throw within reach of the thing's baked spot sends it home, where
    // the stalker standing still does not take it back the same second; once
    // it has settled the ordinary pickup works.
    fn a_thing_sent_home_beside_the_stalker_is_not_retaken_at_once() {
        let (mut app, item, wet) = app_at_the_water();
        assert_eq!(carried(&app), 1, "held, so not taken from its spot");
        throw(&mut app, item, wet.x, wet.y);
        assert_eq!(carried(&app), 0);
        assert!(!app.world().resource::<Claimed>().contains(item));
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(carried(&app), 0, "a second on, it is still left alone");
        assert!(!app.world().resource::<Claimed>().contains(item));
        let settle = (RETURN_SETTLE_SECONDS / 0.1) as usize;
        for _ in 0..settle + 10 {
            app.update();
        }
        assert_eq!(carried(&app), 1, "settled, so taken as any thing is");
    }

    #[test]
    // A jelly under the water is given away as a nut gives it away.
    fn a_landing_in_a_jelly_under_water_marks_it_found() {
        let (mut app, item, _, stalker) = app();
        let wet = deep_water(&app);
        let centre = ground(&app, wet.x, wet.y);
        let jelly = app
            .world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::WitchsJelly, 2),
                GlobalTransform::from_translation(centre),
            ))
            .id();
        throw_into_water(&mut app, stalker, item);
        assert!(app.world().get::<Found>(jelly).is_some());
        assert!(app.world().resource::<Dropped>().at(item).is_none());
        let splashes = drain::<NutLanded>(&mut app);
        assert_eq!(splashes.len(), 1);
        assert_eq!(splashes[0].on, Landing::Water);
    }

    #[test]
    // Off the map is no record either, and it is heard.
    fn a_landing_off_the_map_is_not_recorded_but_heard() {
        let (mut app, item, _) = app_at_edge();
        drain::<NutLanded>(&mut app);
        throw(&mut app, item, TERRAIN_HALF_SIZE + 50.0, 0.0);
        assert!(app.world().resource::<Dropped>().at(item).is_none());
        assert!(!app.world().resource::<Claimed>().contains(item));
        assert_eq!(carried(&app), 0);
        assert_eq!(drain::<NutLanded>(&mut app).len(), 1);
    }

    #[test]
    // A heat patch is given away, but only a bald is discharged.
    fn a_non_bald_landing_marks_it_found_and_discharges_nothing() {
        let (mut app, item, _, _) = app();
        let centre = ground(&app, 8.0, 0.0);
        let heat = app
            .world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::HeatPatch, 3),
                GlobalTransform::from_translation(centre),
            ))
            .id();
        throw(&mut app, item, 8.0, 0.0);
        assert!(app.world().get::<Found>(heat).is_some());
        assert!(drain::<AnomalyDischarged>(&mut app).is_empty());
        assert!(app.world().resource::<Dropped>().at(item).is_some());
    }

    #[test]
    // Any kind is given away, wet or dry; here a grinder, dry and recorded,
    // and a cobweb in the water, unrecorded.
    fn a_landing_in_any_anomaly_marks_it_found() {
        let (mut dry, item, _, _) = app();
        let centre = ground(&dry, 8.0, 0.0);
        let grinder = dry
            .world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::MeatGrinder, 5),
                GlobalTransform::from_translation(centre),
            ))
            .id();
        throw(&mut dry, item, 8.0, 0.0);
        assert!(dry.world().get::<Found>(grinder).is_some(), "dry");
        assert!(dry.world().resource::<Dropped>().at(item).is_some());

        let (mut app, item, _, stalker) = app();
        let wet = deep_water(&app);
        let centre = ground(&app, wet.x, wet.y);
        let cobweb = app
            .world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::SilverCobweb, 6),
                GlobalTransform::from_translation(centre),
            ))
            .id();
        throw_into_water(&mut app, stalker, item);
        assert!(app.world().get::<Found>(cobweb).is_some(), "wet");
        assert!(app.world().resource::<Dropped>().at(item).is_none());
    }

    #[test]
    // A save loaded in place while a thing is in the air: it neither lands
    // at its old target nor clinks, and sits where the save says.
    fn a_load_in_place_cancels_a_flight() {
        let (mut app, item, lying, _) = app();
        let home = ground(&app, 0.5, 0.0);
        throw(&mut app, item, 9.0, 3.0);
        assert!(app.world().get::<Flight>(lying).is_some());
        // What a load does: the save's own `Dropped` (this one lays nothing).
        // One frame consumes that change (`place_dropped` skips the flying
        // thing), so only `clear_flights`' own re-seat can bring it home.
        drain::<NutLanded>(&mut app);
        *app.world_mut().resource_mut::<Dropped>() = Dropped::default();
        app.update();
        drain::<NutLanded>(&mut app);
        app.world_mut().write_message(SaveRestored);
        let mut clinks = 0;
        for _ in 0..12 {
            app.update();
            clinks += drain::<NutLanded>(&mut app).len();
        }
        assert!(app.world().get::<Flight>(lying).is_none());
        assert_eq!(
            app.world()
                .get::<Transform>(lying)
                .expect("it lies")
                .translation,
            home
        );
        assert_eq!(clinks, 0, "no late clink");
    }

    #[test]
    // A thing in the air, whose stale transform lies at the stalker's feet,
    // is not taken; the same thing lying still is.
    fn a_thing_in_flight_is_not_picked_up() {
        let (mut app, _, _, _) = app();
        let flying = artifact(ArtifactKind::SoSo, 1);
        let still = artifact(ArtifactKind::SoSo, 2);
        for (item, x, z) in [(flying, 0.05, 0.0), (still, 0.4, -0.2)] {
            let at = ground(&app, x, z);
            let mut thing = app.world_mut().spawn((
                item,
                Transform::from_translation(at),
                GlobalTransform::from_translation(at),
                Visibility::default(),
            ));
            if item == flying {
                thing.insert(Flight {
                    from: at,
                    to: at,
                    // Far from landing for the whole test.
                    t: -100.0,
                    on: Landing::Ground,
                });
            }
        }
        for _ in 0..15 {
            app.update();
        }
        let inventory = app.world().resource::<Inventory>();
        assert!(inventory.carried().contains(&still), "the control is taken");
        assert!(!inventory.carried().contains(&flying));
    }

    #[test]
    // No throw from inside the armoured car; the galosh's deck and the open
    // ground are fine.
    fn only_the_galosh_or_the_ground_may_throw() {
        use crate::player::Driving;
        let (mut app, _, _, stalker) = app();
        let allowed = |app: &mut App| {
            app.world_mut()
                .run_system_once(|stalkers: Thrower, galoshes: Query<(), With<Galosh>>| {
                    throw_allowed(&stalkers, &galoshes)
                })
                .expect("the gate runs")
        };
        assert!(allowed(&mut app), "on foot");
        let car = app.world_mut().spawn_empty().id();
        app.world_mut().entity_mut(stalker).insert(Driving(car));
        assert!(!allowed(&mut app), "at the armoured car's wheel");
        let deck = app.world_mut().spawn(Galosh::default()).id();
        app.world_mut().entity_mut(stalker).insert(Driving(deck));
        assert!(allowed(&mut app), "on the galosh's deck");
    }

    /// The stalker on the map's edge, holding a thing.
    fn app_at_edge() -> (App, Collectible, Entity) {
        let (mut app, item, lying, stalker) = app();
        walk_to(
            &mut app,
            stalker,
            Vec3::new(TERRAIN_HALF_SIZE - 1.0, 0.0, 0.0),
        );
        (app, item, lying)
    }

    #[test]
    // As for a dropped thing: not taken while the stalker stays in reach of
    // where it came down, taken once they have been out and back.
    fn a_thrown_thing_is_taken_back_only_after_stepping_away() {
        let (mut app, item, lying, stalker) = app();
        throw(&mut app, item, 0.5, 0.0);
        for _ in 0..15 {
            app.update();
        }
        assert_eq!(carried(&app), 0, "the grace holds within reach");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        let (out, back) = (ground(&app, 5.0, 0.0), ground(&app, 0.0, 0.0));
        walk_to(&mut app, stalker, out);
        propagate(&mut app, lying);
        walk_to(&mut app, stalker, back);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::KeyW);
        for _ in 0..10 {
            app.update();
        }
        assert_eq!(carried(&app), 1, "taken back");
    }

    #[test]
    // The save's `dropped` lines keep a thrown thing's spot.
    fn a_thrown_things_spot_survives_a_save_round_trip() {
        let (mut app, item, _, _) = app();
        throw(&mut app, item, 9.0, 3.0);
        let mut progress = crate::save::progress_sample();
        progress.dropped = app.world().resource::<Dropped>().clone();
        let loaded =
            crate::save::Progress::from_text(&progress.to_text()).expect("the text reads back");
        assert_eq!(loaded.dropped.at(item), progress.dropped.at(item));
        assert!(loaded.dropped.at(item).is_some());
    }
}
