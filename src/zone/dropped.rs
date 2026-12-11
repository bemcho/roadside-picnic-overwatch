//! Letting go: U drops what the stalker carries where they stand (the list
//! on I picks which, `ui/inventory.rs`), and a death drops it all
//! (`inventory::drop_on_death`). A dropped artifact or stash loot is the same
//! row again: its claim is undone (so the HUD's count falls and `hide_claimed`
//! shows it) and `Dropped` records where it lies, which the save keeps
//! (`dropped` lines); a loaded save without the record sends the thing back
//! to its baked spot (`Home`). A prop is placed instead (`PlacedProps`), which
//! the save already keeps. Stopping by a dropped thing takes it back, but
//! not before the stalker has stepped out of its reach once (`Grace`); a thing
//! a throw sent home (water, the map's edge) waits `RETURN_SETTLE_SECONDS`.

use bevy::prelude::*;

use super::carry::{Placed, PlacedProps};
use super::collect::{Claimed, Collectible, Hoard, REACH};
use super::inventory::Inventory;
use super::thrown::{Flight, Landed};
use crate::player::{Driving, Dying, Player};
use crate::world::Terrain;

/// Things lying where they were dropped, at most: past it the oldest goes
/// back to its baked spot, so saves stay small.
pub(crate) const MAX_DROPPED: usize = 32;

/// The stalker asks to let go of a carried thing.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DropItem(pub Collectible);

/// The stalker put a thing down, for the HUD to name.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Laid(pub Collectible);

/// The artifacts and stash loot lying where they were dropped, oldest first.
/// Props are not here: they are placed (`PlacedProps`).
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub(crate) struct Dropped(Vec<(Collectible, Vec2)>);

impl Dropped {
    pub(crate) fn lying(&self) -> &[(Collectible, Vec2)] {
        &self.0
    }

    pub(crate) fn at(&self, item: Collectible) -> Option<Vec2> {
        self.0.iter().find(|(lying, _)| *lying == item).map(|d| d.1)
    }

    /// Lays `item` down at `at` as the newest; one already dropped moves.
    /// Past `MAX_DROPPED` the oldest goes home. False for a prop or a place
    /// that is not finite.
    pub(crate) fn lay(&mut self, item: Collectible, at: Vec2) -> bool {
        if item.hoard == Hoard::Prop || !at.is_finite() {
            return false;
        }
        self.lift(item);
        self.0.push((item, at));
        if self.0.len() > MAX_DROPPED {
            self.0.remove(0);
        }
        true
    }

    /// Takes `item` up from where it was dropped; false when it was not.
    pub(crate) fn lift(&mut self, item: Collectible) -> bool {
        let before = self.0.len();
        self.0.retain(|(lying, _)| *lying != item);
        self.0.len() != before
    }
}

/// A save's dropped things, oldest first, under `lay`'s rules.
impl FromIterator<(Collectible, Vec2)> for Dropped {
    fn from_iter<I: IntoIterator<Item = (Collectible, Vec2)>>(things: I) -> Self {
        let mut dropped = Self::default();
        for (item, at) in things {
            dropped.lay(item, at);
        }
        dropped
    }
}

/// How long a thing that came home from the water (or off the map) is left
/// alone, in seconds, so a stalker standing within reach of its baked spot does
/// not take it straight back.
pub(crate) const RETURN_SETTLE_SECONDS: f32 = 3.0;

/// Things the stalker does not take back yet: what was just dropped, until
/// they have stepped out of its reach, and what a throw sent home, for
/// `RETURN_SETTLE_SECONDS`.
#[derive(Resource, Default)]
pub(super) struct Grace {
    until_left: Vec<Collectible>,
    settling: Vec<(Collectible, f32)>,
}

impl Grace {
    pub(super) fn push(&mut self, item: Collectible) {
        self.until_left.push(item);
    }

    /// `item` came home by itself: it stays untaken for a few seconds.
    pub(super) fn settle(&mut self, item: Collectible) {
        self.settling.retain(|(settling, _)| *settling != item);
        self.settling.push((item, RETURN_SETTLE_SECONDS));
    }

    pub(super) fn holds(&self, item: Collectible) -> bool {
        self.until_left.contains(&item) || self.settling.iter().any(|(held, _)| *held == item)
    }

    /// Runs the settling clocks down by `seconds`.
    pub(super) fn tick(&mut self, seconds: f32) {
        self.settling.retain_mut(|(_, left)| {
            *left -= seconds;
            *left > 0.0
        });
    }

    /// Ends the grace of whatever the stalker at `feet` has stepped away from.
    pub(super) fn release_left(&mut self, feet: Vec2, dropped: &Dropped) {
        self.until_left.retain(|&item| {
            dropped
                .at(item)
                .is_some_and(|at| at.distance(feet) <= REACH)
        });
    }
}

/// Where a collectible was baked, noted as it appears.
#[derive(Component)]
pub(super) struct Home(Vec3);

/// Lays `item` down at `at`: a prop is placed, anything else un-claimed and
/// recorded as dropped. False when the row cannot be laid down there.
pub(super) fn lay_down(
    item: Collectible,
    at: Vec2,
    (claimed, dropped, placed): (&mut Claimed, &mut Dropped, &mut PlacedProps),
) -> bool {
    if item.hoard == Hoard::Prop {
        return placed.put(Placed {
            row: item.id,
            at,
            yaw: 0.0,
        });
    }
    claimed.release(item);
    dropped.lay(item, at)
}

/// The stalker on foot.
type OnFoot<'w, 's> = Query<
    'w,
    's,
    &'static Transform,
    (
        With<Player>,
        Without<Driving>,
        Without<Dying>,
        Without<crate::player::ExclusiveAvatarPose>,
    ),
>;

/// A drop asked for: the thing is let go of at the stalker's feet, and
/// stays untaken until they step away.
pub(super) fn drop_carried(
    mut asks: MessageReader<DropItem>,
    stalker: OnFoot,
    mut inventory: ResMut<Inventory>,
    (mut claimed, mut dropped, mut placed): (ResMut<Claimed>, ResMut<Dropped>, ResMut<PlacedProps>),
    mut grace: ResMut<Grace>,
    (mut laid, mut landed): (MessageWriter<Laid>, MessageWriter<Landed>),
) {
    let Ok(stalker) = stalker.single() else {
        asks.clear();
        return;
    };
    let feet = stalker.translation.xz();
    for &DropItem(item) in asks.read() {
        if !inventory.carried().contains(&item)
            || !lay_down(item, feet, (&mut claimed, &mut dropped, &mut placed))
        {
            continue;
        }
        inventory.put_down(item);
        if item.hoard != Hoard::Prop {
            grace.push(item);
        }
        laid.write(Laid(item));
        landed.write(Landed(feet));
    }
}

/// Notes where each collectible was baked.
pub(super) fn note_homes(
    mut commands: Commands,
    fresh: Query<(Entity, &Transform), Added<Collectible>>,
) {
    for (thing, pose) in &fresh {
        commands.entity(thing).insert(Home(pose.translation));
    }
}

/// Puts each collectible where it was dropped, on the ground, or at its
/// baked spot when it lies nowhere else; whenever `Dropped` changes (a drop,
/// a pickup, a save loaded in place) or a thing appears.
pub(super) fn place_dropped(
    dropped: Res<Dropped>,
    terrain: Res<Terrain>,
    mut lying: Query<(&Collectible, &mut Transform, &Home), Without<Flight>>,
    fresh: Query<(), Added<Home>>,
) {
    if !dropped.is_changed() && fresh.is_empty() {
        return;
    }
    for (&item, mut pose, home) in &mut lying {
        let target = dropped
            .at(item)
            .map_or(home.0, |at| at.extend(terrain.mesh_height_at(at)).xzy());
        if pose.translation != target {
            pose.translation = target;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::Locomotion;
    use crate::zone::anomalies::{Anomaly, AnomalyKind, Found};
    use crate::zone::artifacts::{ARTIFACTS, ArtifactKind};
    use crate::zone::collect::{Collected, PickupRefused, collect_on_foot, hide_claimed};
    use crate::zone::inventory::Weight;
    use crate::zone::thrown::{Landed, find_by_landing};
    use bevy::time::TimeUpdateStrategy;
    use std::time::Duration;

    fn thing(kind: ArtifactKind, n: usize) -> Collectible {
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

    /// A point `x`, `z` on the ground.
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
            .add_message::<DropItem>()
            .add_message::<Laid>()
            .add_message::<Landed>()
            .insert_resource(Terrain::new())
            .init_resource::<Claimed>()
            .init_resource::<Inventory>()
            .init_resource::<PlacedProps>()
            .init_resource::<Dropped>()
            .init_resource::<Grace>()
            .add_systems(
                Update,
                (
                    note_homes,
                    drop_carried,
                    find_by_landing,
                    collect_on_foot,
                    place_dropped,
                    hide_claimed,
                )
                    .chain(),
            );
        let item = thing(ArtifactKind::SoSo, 0);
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
        let mut motion = Locomotion::default();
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

    fn walk_to(app: &mut App, stalker: Entity, x: f32, z: f32) {
        let at = ground(app, x, z);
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

    #[test]
    // The drop frees the slot, un-claims the row, lays it on the ground where
    // the stalker stands and shows it again.
    fn a_drop_frees_the_slot_and_lays_the_thing_where_the_stalker_stands() {
        let (mut app, item, lying, stalker) = app();
        assert_eq!(carried(&app), 1, "taken at reach contact");
        walk_to(&mut app, stalker, 30.0, -12.0);
        app.world_mut().write_message(DropItem(item));
        app.update();
        assert_eq!(carried(&app), 0, "the slot is free");
        assert!(!app.world().resource::<Claimed>().contains(item));
        let at = app.world().get::<Transform>(lying).expect("it lies");
        assert_eq!(at.translation, ground(&app, 30.0, -12.0));
        assert_eq!(
            app.world().get::<Visibility>(lying),
            Some(&Visibility::Inherited)
        );
        let laid = app
            .world_mut()
            .resource_mut::<Messages<Laid>>()
            .drain()
            .count();
        assert_eq!(laid, 1, "the HUD is told");
        assert_eq!(
            app.world().resource::<Dropped>().at(item),
            Some(Vec2::new(30.0, -12.0))
        );
    }

    #[test]
    // map-find-tests: a thing dropped (U) inside an anomaly gives it away;
    // one dropped outside does not.
    fn a_drop_inside_an_anomaly_finds_it() {
        let (mut app, item, _, stalker) = app();
        let centre = ground(&app, 30.0, -12.0);
        let bald = app
            .world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::MosquitoBald, 4),
                GlobalTransform::from_translation(centre),
            ))
            .id();
        walk_to(&mut app, stalker, 60.0, -12.0);
        app.world_mut().write_message(DropItem(item));
        app.update();
        assert!(app.world().get::<Found>(bald).is_none(), "far from it");
        let (mut app, item, _, stalker) = self::app();
        let bald = app
            .world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::MosquitoBald, 4),
                GlobalTransform::from_translation(centre),
            ))
            .id();
        walk_to(&mut app, stalker, 30.0, -12.0);
        app.world_mut().write_message(DropItem(item));
        app.update();
        assert!(app.world().get::<Found>(bald).is_some(), "dropped in it");
    }

    #[test]
    // Not taken again while the stalker stands over it, however long; taken
    // back once they have stepped out of reach and returned.
    fn it_is_taken_back_only_after_the_stalker_steps_away() {
        let (mut app, item, lying, stalker) = app();
        app.world_mut().write_message(DropItem(item));
        app.update();
        propagate(&mut app, lying);
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(carried(&app), 0, "the grace holds while they stand there");
        // Release grace during actual movement, without a stationary update
        // outside reach, then return and stop over the item.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        walk_to(&mut app, stalker, 5.0, 0.0);
        propagate(&mut app, lying);
        walk_to(&mut app, stalker, 0.0, 0.0);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::KeyW);
        app.update();
        assert_eq!(carried(&app), 0, "not taken before hand contact");
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(carried(&app), 1, "taken back at hand contact");
        assert!(app.world().resource::<Claimed>().contains(item));
        assert_eq!(app.world().resource::<Dropped>().at(item), None);
        assert_eq!(
            app.world().get::<Visibility>(lying),
            Some(&Visibility::Hidden)
        );
    }

    #[test]
    // A thing the stalker does not carry cannot be dropped; nor a carried
    // thing while the stalker is at the wheel.
    fn only_a_carried_thing_on_foot_can_be_dropped() {
        let (mut app, item, _, stalker) = app();
        let other = thing(ArtifactKind::SoSo, 1);
        app.world_mut().write_message(DropItem(other));
        app.update();
        assert_eq!(carried(&app), 1);
        let car = app.world_mut().spawn_empty().id();
        app.world_mut().entity_mut(stalker).insert(Driving(car));
        app.world_mut().write_message(DropItem(item));
        app.update();
        assert_eq!(carried(&app), 1);
        assert!(app.world().resource::<Dropped>().lying().is_empty());
    }

    #[test]
    // A big thing is let go of without a helper, freeing the big slot.
    fn a_big_thing_drops_without_a_helper() {
        let (mut app, _, _, _) = app();
        let lamp = thing(ArtifactKind::DeathLamp, 0);
        app.world_mut()
            .resource_mut::<Inventory>()
            .take(lamp, true)
            .expect("it fits");
        app.world_mut().write_message(DropItem(lamp));
        app.update();
        assert_eq!(app.world().resource::<Inventory>().count(Weight::Big), 0);
    }

    #[test]
    fn a_dropped_prop_is_placed_not_recorded_as_dropped() {
        let (mut app, _, _, _) = app();
        let row = (0..crate::world::dressing_row_count())
            .find(|&id| crate::world::carryable(id).is_some())
            .expect("a carryable prop");
        let prop = Collectible {
            hoard: Hoard::Prop,
            id: row,
        };
        app.world_mut()
            .resource_mut::<Inventory>()
            .take(prop, true)
            .expect("it fits");
        app.world_mut().write_message(DropItem(prop));
        app.update();
        assert!(app.world().resource::<PlacedProps>().contains(row));
        assert!(app.world().resource::<Dropped>().lying().is_empty());
        assert!(
            !app.world()
                .resource::<Inventory>()
                .carried()
                .contains(&prop)
        );
    }

    #[test]
    // A save without the record sends the thing home; past the cap the
    // oldest goes home too.
    fn dropped_things_are_capped_and_go_home_when_not_recorded() {
        let mut dropped = Dropped::default();
        let first = Collectible {
            hoard: Hoard::Artifact,
            id: 0,
        };
        let row = |id: usize| Collectible {
            hoard: Hoard::Artifact,
            id: u16::try_from(id).expect("a small id"),
        };
        for n in 0..=MAX_DROPPED {
            assert!(dropped.lay(row(n), Vec2::new(n as f32, 1.0)));
        }
        assert_eq!(dropped.lying().len(), MAX_DROPPED);
        assert_eq!(dropped.at(first), None, "the oldest went home");
        let prop = Collectible {
            hoard: Hoard::Prop,
            id: 0,
        };
        assert!(!dropped.lay(prop, Vec2::ZERO));
        assert!(!dropped.lay(first, Vec2::new(f32::NAN, 0.0)));

        let (mut app, item, lying, _) = app();
        app.world_mut().write_message(DropItem(item));
        app.update();
        let home = ground(&app, 0.5, 0.0);
        assert_ne!(
            app.world()
                .get::<Transform>(lying)
                .expect("it lies")
                .translation,
            home
        );
        app.world_mut().insert_resource(Dropped::default());
        app.update();
        assert_eq!(
            app.world()
                .get::<Transform>(lying)
                .expect("it lies")
                .translation,
            home
        );
    }

    #[test]
    // A thing sent home is held for the settle and then let go, whatever the
    // stalker does about its reach; a thing dropped is held until stepped away.
    fn a_settling_thing_is_held_for_the_settle_only() {
        let item = thing(ArtifactKind::SoSo, 0);
        let dropped = Dropped::default();
        let mut grace = Grace::default();
        grace.settle(item);
        assert!(grace.holds(item));
        // Standing at the spot (nothing is recorded there) does not release it.
        grace.release_left(Vec2::ZERO, &dropped);
        grace.tick(RETURN_SETTLE_SECONDS - 0.1);
        assert!(grace.holds(item), "still settling");
        grace.tick(0.2);
        assert!(!grace.holds(item), "settled");

        // Settling again restarts the clock; another thing is not held by it.
        let other = thing(ArtifactKind::SoSo, 1);
        grace.settle(item);
        grace.tick(RETURN_SETTLE_SECONDS - 0.1);
        grace.settle(item);
        grace.tick(0.5);
        assert!(grace.holds(item), "the clock restarted");
        assert!(!grace.holds(other));
    }
}
