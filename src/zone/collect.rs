//! Collectibles (design 9; design 8's stash loot reuses them): things the
//! stalker takes once, on foot, by walking onto them. Each carries a stable
//! ID within its hoard, from a baked table; what has been taken is the
//! `Claimed` set, which the save keeps (`claimed` lines). A claimed one is
//! hidden, not despawned, so a load in place over a running Zone puts back
//! whatever was taken after that save.

use std::collections::BTreeSet;

use bevy::prelude::*;

use super::dropped::{Dropped, Grace};
use super::inventory::{Helpers, Inventory, Refusal, helpers_near};
use crate::player::{Driving, Dying, Player};

/// Which table a collectible's ID is a row of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(crate) enum Hoard {
    /// The Zone's artifacts (`zone::artifacts::ARTIFACTS`).
    Artifact,
    /// The stalkers' stashes (`zone::stash::STASHES`).
    Stash,
    /// The dressing's loose props, taken with R (`zone::carry`): row `id` of
    /// `world::dressing`'s table. Never claimed: a prop is carried or
    /// placed (`PlacedProps`), not taken from the world for good.
    Prop,
}

impl Hoard {
    pub(crate) const ALL: [Self; 3] = [Self::Artifact, Self::Stash, Self::Prop];

    /// Its word in the save.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Artifact => "artifact",
            Self::Stash => "stash",
            Self::Prop => "prop",
        }
    }

    pub(crate) fn from_word(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|hoard| hoard.word() == word)
    }
}

/// Something the stalker can take once: row `id` of its hoard's table.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Collectible {
    pub hoard: Hoard,
    pub id: u16,
}

/// Every collectible taken, by hoard and ID: what the save keeps.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Claimed(BTreeSet<(Hoard, u16)>);

impl Claimed {
    pub(crate) fn contains(&self, collectible: Collectible) -> bool {
        self.0.contains(&(collectible.hoard, collectible.id))
    }

    /// Takes it; false when it was already taken.
    pub(crate) fn claim(&mut self, collectible: Collectible) -> bool {
        self.0.insert((collectible.hoard, collectible.id))
    }

    /// Puts it back among what lies in the world; false when it was not taken.
    pub(crate) fn release(&mut self, collectible: Collectible) -> bool {
        self.0.remove(&(collectible.hoard, collectible.id))
    }

    /// The IDs taken from `hoard`, in order.
    pub(crate) fn ids(&self, hoard: Hoard) -> impl Iterator<Item = u16> + '_ {
        self.0
            .iter()
            .filter(move |(taken, _)| *taken == hoard)
            .map(|&(_, id)| id)
    }

    pub(crate) fn count(&self, hoard: Hoard) -> usize {
        self.ids(hoard).count()
    }
}

impl FromIterator<(Hoard, u16)> for Claimed {
    fn from_iter<I: IntoIterator<Item = (Hoard, u16)>>(pairs: I) -> Self {
        Self(pairs.into_iter().collect())
    }
}

/// The stalker took a collectible, standing at `at`.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Collected {
    pub hoard: Hoard,
    pub id: u16,
    pub at: Vec3,
}

/// The stalker could not take a collectible: why, and which.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub(crate) struct PickupRefused {
    pub item: Collectible,
    pub reason: Refusal,
}

/// How near the stalker's feet come to take one: across the ground, and up
/// or down.
pub(crate) const REACH: f32 = 1.0;
const REACH_UP: f32 = 1.5;

pub(super) fn in_pickup_reach(feet: Vec3, at: Vec3) -> bool {
    let offset = at - feet;
    offset.xz().length_squared() <= REACH * REACH && offset.y.abs() <= REACH_UP
}

/// The stalker on foot.
type OnFoot<'w, 's> =
    Query<'w, 's, &'static Transform, (With<Player>, Without<Driving>, Without<Dying>)>;

/// The stalker on foot within `REACH` of an unclaimed collectible takes it
/// if it fits what they carry (`Inventory`); if not, it stays where it lies,
/// and the stalker is told once (not every frame they stand over it).
/// An artifact lies just outside its anomaly's edge, so taking one from the
/// edge is not being inside it. A thing the stalker just dropped (`Grace`)
/// waits until they have stepped away from it.
pub(super) fn collect_on_foot(
    stalker: OnFoot,
    helpers: Helpers,
    collectibles: Query<(&Collectible, &GlobalTransform)>,
    (mut claimed, mut inventory): (ResMut<Claimed>, ResMut<Inventory>),
    (mut dropped, mut grace): (ResMut<Dropped>, ResMut<Grace>),
    (mut collected, mut refusals): (MessageWriter<Collected>, MessageWriter<PickupRefused>),
    mut refused: Local<Option<Collectible>>,
) {
    let Ok(stalker) = stalker.single() else {
        return;
    };
    let feet = stalker.translation;
    let helped = helpers_near(&helpers, feet);
    grace.release_left(feet.xz(), &dropped);
    let mut turned_away = None;
    for (&collectible, pose) in &collectibles {
        if !in_pickup_reach(feet, pose.translation())
            || claimed.contains(collectible)
            || grace.holds(collectible)
        {
            continue;
        }
        match inventory.check(collectible, helped) {
            Ok(()) => {
                let _ = inventory.take(collectible, helped);
                claimed.claim(collectible);
                dropped.lift(collectible);
                collected.write(Collected {
                    hoard: collectible.hoard,
                    id: collectible.id,
                    at: feet,
                });
            }
            Err(reason) => turned_away = turned_away.or(Some((collectible, reason))),
        }
    }
    let turned_away_item = turned_away.map(|(item, _)| item);
    if let Some((item, reason)) = turned_away
        && *refused != Some(item)
    {
        refusals.write(PickupRefused { item, reason });
    }
    *refused = turned_away_item;
}

/// Hides what is claimed and shows what is not, whenever `Claimed` changes
/// (a pickup, or a save loaded over the running Zone).
pub(super) fn hide_claimed(
    claimed: Res<Claimed>,
    mut collectibles: Query<(&Collectible, &mut Visibility)>,
) {
    if !claimed.is_changed() {
        return;
    }
    for (&collectible, mut visibility) in &mut collectibles {
        visibility.set_if_neq(if claimed.contains(collectible) {
            Visibility::Hidden
        } else {
            Visibility::Inherited
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::player::{DeathMotion, dying};
    use crate::zone::artifacts::{ARTIFACTS, ArtifactKind};
    use crate::zone::inventory::{HELPER_REACH, Helper};

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Collected>()
            .add_message::<PickupRefused>()
            .init_resource::<Claimed>()
            .init_resource::<Inventory>()
            .init_resource::<Dropped>()
            .init_resource::<Grace>()
            .add_systems(Update, (collect_on_foot, hide_claimed).chain());
        app
    }

    fn lay(app: &mut App, id: u16, at: Vec3) -> Entity {
        app.world_mut()
            .spawn((
                Collectible {
                    hoard: Hoard::Artifact,
                    id,
                },
                Transform::from_translation(at),
                GlobalTransform::from_translation(at),
                Visibility::default(),
            ))
            .id()
    }

    fn collected(app: &mut App) -> Vec<u16> {
        app.world_mut()
            .resource_mut::<Messages<Collected>>()
            .drain()
            .map(|collected| collected.id)
            .collect()
    }

    #[test]
    // Walking within reach takes it once: one message, one claim, and the
    // taken one hides; the one out of reach stays.
    fn the_stalker_on_foot_takes_one_within_reach_once() {
        let mut app = app();
        let near = lay(&mut app, 3, Vec3::new(0.8, 0.2, 0.0));
        lay(&mut app, 4, Vec3::new(REACH + 0.3, 0.0, 0.0));
        app.world_mut()
            .spawn((Player::default(), Transform::default()));
        app.update();
        assert_eq!(collected(&mut app), [3]);
        app.update();
        assert!(collected(&mut app).is_empty(), "taken once");
        let claimed = app.world().resource::<Claimed>();
        assert_eq!(claimed.ids(Hoard::Artifact).collect::<Vec<_>>(), [3]);
        let carried = app.world().resource::<Inventory>();
        assert_eq!(carried.carried().len(), 1, "taken means carried");
        assert_eq!(
            app.world().get::<Visibility>(near),
            Some(&Visibility::Hidden)
        );
    }

    /// Lays the `n`th baked artifact of `kind` at `at`, and its ID.
    fn lay_kind(app: &mut App, kind: ArtifactKind, n: usize, at: Vec3) -> (Entity, u16) {
        let id = ARTIFACTS
            .iter()
            .enumerate()
            .filter(|(_, row)| row.kind == kind)
            .nth(n)
            .map(|(id, _)| u16::try_from(id).expect("under 65 536 rows"))
            .expect("enough rows of the kind");
        (lay(app, id, at), id)
    }

    fn refusals(app: &mut App) -> Vec<Refusal> {
        app.world_mut()
            .resource_mut::<Messages<PickupRefused>>()
            .drain()
            .map(|refused| refused.reason)
            .collect()
    }

    #[test]
    // The fifth small thing stays where it lies, unclaimed and shown, and the
    // stalker is told once, not every frame they stand over it.
    fn a_full_stalker_leaves_the_thing_and_is_told_once() {
        let mut app = app();
        for n in 0..4 {
            lay_kind(
                &mut app,
                ArtifactKind::SoSo,
                n,
                Vec3::new(0.1 * n as f32, 0.0, 0.0),
            );
        }
        app.world_mut()
            .spawn((Player::default(), Transform::default()));
        app.update();
        assert_eq!(app.world().resource::<Inventory>().carried().len(), 4);
        assert!(refusals(&mut app).is_empty());
        assert_eq!(collected(&mut app).len(), 4);
        let (fifth, id) = lay_kind(&mut app, ArtifactKind::SoSo, 4, Vec3::ZERO);
        app.update();
        app.update();
        assert_eq!(refusals(&mut app), [Refusal::NoRoom], "told once");
        let claimed = app.world().resource::<Claimed>();
        assert!(!claimed.contains(Collectible {
            hoard: Hoard::Artifact,
            id
        }));
        assert_eq!(
            app.world().get::<Visibility>(fifth),
            Some(&Visibility::Inherited)
        );
        assert!(collected(&mut app).is_empty(), "nothing more taken");
    }

    #[test]
    // A big thing waits for a helper in reach, then is lifted.
    fn a_big_thing_is_lifted_only_with_a_helper_near() {
        let mut app = app();
        let (_, id) = lay_kind(&mut app, ArtifactKind::FullEmpty, 0, Vec3::ZERO);
        app.world_mut()
            .spawn((Player::default(), Transform::default()));
        let helper = app
            .world_mut()
            .spawn((
                Helper,
                GlobalTransform::from_xyz(HELPER_REACH + 1.0, 0.0, 0.0),
            ))
            .id();
        app.update();
        assert_eq!(refusals(&mut app), [Refusal::NeedsHelper]);
        assert!(collected(&mut app).is_empty());
        app.world_mut()
            .entity_mut(helper)
            .insert(GlobalTransform::from_xyz(HELPER_REACH - 1.0, 0.0, 0.0));
        app.update();
        assert_eq!(collected(&mut app), [id]);
        assert_eq!(app.world().resource::<Inventory>().carried().len(), 1);
    }

    #[test]
    fn driving_or_dying_takes_nothing() {
        for state in ["driving", "dying"] {
            let mut app = app();
            lay(&mut app, 0, Vec3::ZERO);
            let stalker = app
                .world_mut()
                .spawn((Player::default(), Transform::default()))
                .id();
            let car = app.world_mut().spawn_empty().id();
            if state == "driving" {
                app.world_mut().entity_mut(stalker).insert(Driving(car));
            } else {
                let body = Transform::default();
                app.world_mut()
                    .entity_mut(stalker)
                    .insert(dying(DeathMotion::Bald, &body, 0.0));
            }
            app.update();
            assert!(collected(&mut app).is_empty(), "{state} takes nothing");
        }
    }

    #[test]
    // A save loaded over the running Zone without the claim puts it back.
    fn a_claimed_one_comes_back_when_the_claim_goes() {
        let mut app = app();
        let lying = lay(&mut app, 7, Vec3::new(50.0, 0.0, 0.0));
        app.world_mut()
            .insert_resource([(Hoard::Artifact, 7)].into_iter().collect::<Claimed>());
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(lying),
            Some(&Visibility::Hidden)
        );
        app.world_mut().insert_resource(Claimed::default());
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(lying),
            Some(&Visibility::Inherited)
        );
    }

    #[test]
    fn a_hoard_reads_back_its_save_word() {
        for hoard in Hoard::ALL {
            assert_eq!(Hoard::from_word(hoard.word()), Some(hoard));
        }
        assert_eq!(Hoard::from_word("stash?"), None);
    }
}
