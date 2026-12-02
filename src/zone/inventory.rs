//! What the stalker carries now: four small things and one big one. `Claimed`
//! (`collect.rs`) stays the record of what has been taken from the world;
//! the `Inventory` is the part of it still in the stalker's hands. A big
//! thing (a death lamp, a full empty) is not lifted alone: a crew mate or the
//! galosh's deck must be within reach, as Chapter 1's full empty needs
//! Kirill. Dying drops everything where the stalker falls, lying to be taken
//! again (a dressing prop is placed there, `carry::PlacedProps`); the save
//! keeps what is carried (`carried` line).

use bevy::prelude::*;

use super::artifacts::ARTIFACTS;
use super::carry::{Placed, PlacedProps};
use super::collect::{Claimed, Collectible, Hoard};
use crate::player::{Died, Galosh, Who};
use crate::world::{Terrain, carryable};

/// Small things the stalker carries at once.
pub(crate) const SMALL_SLOTS: usize = 4;
/// Big things the stalker carries at once.
pub(crate) const BIG_SLOTS: usize = 1;
/// How near a helper must stand for a big thing to be lifted, in meters.
pub(super) const HELPER_REACH: f32 = 4.0;
/// Things dropped at a death lie on a ring this wide, in meters.
const DROP_RING: f32 = 0.6;

/// How much a thing weighs on the stalker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Weight {
    Small,
    Big,
}

impl Weight {
    pub(crate) fn of(item: Collectible) -> Self {
        match item.hoard {
            Hoard::Artifact => ARTIFACTS
                .get(usize::from(item.id))
                .map_or(Self::Small, |row| row.kind.weight()),
            Hoard::Stash => Self::Small,
            Hoard::Prop => carryable(item.id).map_or(Self::Small, |(_, weight)| weight),
        }
    }

    fn slots(self) -> usize {
        match self {
            Self::Small => SMALL_SLOTS,
            Self::Big => BIG_SLOTS,
        }
    }
}

/// Why a pickup is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refusal {
    /// No small slot is free.
    NoRoom,
    /// The one big slot is taken.
    HandsFull,
    /// It is big and nobody is near to help lift it.
    NeedsHelper,
}

/// A pair of hands to lift a big thing with: Chapter 1's crew (the galosh's
/// deck counts too, see `helpers_near`).
#[derive(Component, Default)]
pub(crate) struct Helper;

/// The carried things, in the order they were taken.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Inventory(Vec<Collectible>);

impl Inventory {
    pub(crate) fn carried(&self) -> &[Collectible] {
        &self.0
    }

    pub(crate) fn count(&self, weight: Weight) -> usize {
        self.0
            .iter()
            .filter(|&&item| Weight::of(item) == weight)
            .count()
    }

    /// Whether no slot is left for a thing of `weight`.
    pub(crate) fn is_full(&self, weight: Weight) -> bool {
        self.count(weight) >= weight.slots()
    }

    /// Whether `item` can be taken now, `helped` when a helper is near.
    pub(crate) fn check(&self, item: Collectible, helped: bool) -> Result<(), Refusal> {
        let weight = Weight::of(item);
        match (self.is_full(weight), weight) {
            (true, Weight::Small) => Err(Refusal::NoRoom),
            (true, Weight::Big) => Err(Refusal::HandsFull),
            (false, Weight::Big) if !helped => Err(Refusal::NeedsHelper),
            _ => Ok(()),
        }
    }

    pub(crate) fn take(&mut self, item: Collectible, helped: bool) -> Result<(), Refusal> {
        self.check(item, helped)?;
        self.0.push(item);
        Ok(())
    }

    /// The prop taken last, if any is carried.
    pub(crate) fn last_prop(&self) -> Option<Collectible> {
        self.0
            .iter()
            .rev()
            .find(|item| item.hoard == Hoard::Prop)
            .copied()
    }

    /// Lets go of `item`; false when it was not carried.
    pub(crate) fn put_down(&mut self, item: Collectible) -> bool {
        let before = self.0.len();
        self.0.retain(|&carried| carried != item);
        self.0.len() != before
    }

    /// Lets go of everything, in the order it was taken.
    pub(crate) fn drop_all(&mut self) -> Vec<Collectible> {
        std::mem::take(&mut self.0)
    }
}

/// A save's carried things, in order; what no longer fits (a save edited by
/// hand), repeats or is no carryable prop (a rebaked dressing) is dropped.
impl FromIterator<Collectible> for Inventory {
    fn from_iter<I: IntoIterator<Item = Collectible>>(items: I) -> Self {
        let mut inventory = Self::default();
        for item in items {
            let lost_prop = item.hoard == Hoard::Prop && carryable(item.id).is_none();
            if !lost_prop && !inventory.0.contains(&item) {
                let _ = inventory.take(item, true);
            }
        }
        inventory
    }
}

/// Where each of `count` dropped things lies around `at`: one on the spot,
/// more on a ring.
fn drop_spots(at: Vec2, count: usize) -> Vec<Vec2> {
    (0..count)
        .map(|index| match count {
            1 => at,
            _ => {
                let turn = std::f32::consts::TAU * index as f32 / count as f32;
                at + Vec2::from_angle(turn) * DROP_RING
            }
        })
        .collect()
}

/// A stalker who dies lets go of everything: each thing is put back to be
/// taken, lying on the ground where they fell; a prop is placed there, so the
/// save keeps it where it fell.
pub(super) fn drop_on_death(
    mut died: MessageReader<Died>,
    terrain: Res<Terrain>,
    mut inventory: ResMut<Inventory>,
    (mut claimed, mut placed): (ResMut<Claimed>, ResMut<PlacedProps>),
    mut lying: Query<(&Collectible, &mut Transform)>,
) {
    let Some(at) = died
        .read()
        .find(|died| died.who == Who::Stalker)
        .map(|died| died.at.xz())
    else {
        return;
    };
    if inventory.carried().is_empty() {
        return;
    }
    let items = inventory.drop_all();
    let spots = drop_spots(at, items.len());
    for (item, spot) in items.into_iter().zip(spots) {
        if item.hoard == Hoard::Prop {
            placed.put(Placed {
                row: item.id,
                at: spot,
                yaw: 0.0,
            });
            continue;
        }
        claimed.release(item);
        for (_, mut pose) in lying.iter_mut().filter(|(lying, _)| **lying == item) {
            pose.translation = spot.extend(terrain.mesh_height_at(spot)).xzy();
        }
    }
}

/// Whether anyone stands near enough to help lift a big thing at `feet`: a
/// crew mate, or the galosh.
pub(super) type Helpers<'w, 's> =
    Query<'w, 's, &'static GlobalTransform, Or<(With<Helper>, With<Galosh>)>>;

pub(super) fn helpers_near(helpers: &Helpers, feet: Vec3) -> bool {
    helpers
        .iter()
        .any(|helper| helper.translation().xz().distance(feet.xz()) <= HELPER_REACH)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone::artifacts::ArtifactKind;

    /// The first baked row of `kind`.
    fn row_of(kind: ArtifactKind) -> Collectible {
        let id = ARTIFACTS
            .iter()
            .position(|row| row.kind == kind)
            .expect("the bake lays every kind but the sphere");
        Collectible {
            hoard: Hoard::Artifact,
            id: u16::try_from(id).expect("under 65 536 rows"),
        }
    }

    /// The `n`th baked row of `kind`.
    fn nth_of(kind: ArtifactKind, n: usize) -> Collectible {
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

    #[test]
    fn lamps_and_empties_are_big_the_rest_small() {
        assert_eq!(Weight::of(row_of(ArtifactKind::FullEmpty)), Weight::Big);
        assert_eq!(Weight::of(row_of(ArtifactKind::DeathLamp)), Weight::Big);
        assert_eq!(Weight::of(row_of(ArtifactKind::SoSo)), Weight::Small);
        assert_eq!(Weight::of(row_of(ArtifactKind::Empty)), Weight::Small);
        let flask = Collectible {
            hoard: Hoard::Stash,
            id: 0,
        };
        assert_eq!(Weight::of(flask), Weight::Small);
    }

    #[test]
    fn four_small_things_fit_and_the_fifth_is_refused() {
        let mut inventory = Inventory::default();
        for n in 0..SMALL_SLOTS {
            assert_eq!(inventory.take(nth_of(ArtifactKind::SoSo, n), false), Ok(()));
        }
        assert!(inventory.is_full(Weight::Small));
        let fifth = nth_of(ArtifactKind::SoSo, SMALL_SLOTS);
        assert_eq!(inventory.take(fifth, true), Err(Refusal::NoRoom));
        assert_eq!(inventory.carried().len(), SMALL_SLOTS, "refused: unchanged");
    }

    #[test]
    fn a_big_thing_needs_a_helper_and_the_big_slot() {
        let mut inventory = Inventory::default();
        let empty = nth_of(ArtifactKind::FullEmpty, 0);
        let lamp = row_of(ArtifactKind::DeathLamp);
        assert_eq!(inventory.take(empty, false), Err(Refusal::NeedsHelper));
        assert!(inventory.carried().is_empty());
        assert_eq!(inventory.take(empty, true), Ok(()));
        // The big slot is taken, helped or not; small slots are not.
        assert_eq!(inventory.take(lamp, true), Err(Refusal::HandsFull));
        assert_eq!(inventory.take(row_of(ArtifactKind::SoSo), false), Ok(()));
        assert_eq!(inventory.count(Weight::Big), BIG_SLOTS);
        assert_eq!(inventory.count(Weight::Small), 1);
    }

    #[test]
    fn dropping_lets_go_of_everything_in_the_order_taken() {
        let mut inventory = Inventory::default();
        let taken = [
            row_of(ArtifactKind::SoSo),
            row_of(ArtifactKind::FullEmpty),
            row_of(ArtifactKind::Bracelet),
        ];
        for item in taken {
            inventory.take(item, true).expect("it fits");
        }
        assert_eq!(inventory.drop_all(), taken);
        assert!(inventory.carried().is_empty());
        assert!(!inventory.is_full(Weight::Big), "the slots are free again");
        assert!(inventory.drop_all().is_empty());
    }

    #[test]
    fn a_save_restores_what_fits_once() {
        let soso = nth_of(ArtifactKind::SoSo, 0);
        let items = (0..SMALL_SLOTS + 2)
            .map(|n| nth_of(ArtifactKind::SoSo, n))
            .chain([soso, row_of(ArtifactKind::DeathLamp)]);
        let restored: Inventory = items.collect();
        assert_eq!(restored.count(Weight::Small), SMALL_SLOTS);
        assert_eq!(
            restored.count(Weight::Big),
            1,
            "a saved big one needs no helper"
        );
    }

    #[test]
    fn dropped_things_lie_on_the_spot_or_a_ring_round_it() {
        let at = Vec2::new(10.0, -4.0);
        assert_eq!(drop_spots(at, 1), [at]);
        assert!(drop_spots(at, 0).is_empty());
        let ring = drop_spots(at, 4);
        assert!(
            ring.iter()
                .all(|spot| (spot.distance(at) - DROP_RING).abs() < 1e-4)
        );
        assert!(ring[0].distance(ring[1]) > 0.5, "they do not pile up");
    }

    /// A world with the stalker's death, a thing lying elsewhere and the
    /// thing taken.
    fn dying_app() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Died>()
            .insert_resource(Terrain::new())
            .init_resource::<Claimed>()
            .init_resource::<Inventory>()
            .init_resource::<PlacedProps>()
            .add_systems(Update, drop_on_death);
        let item = row_of(ArtifactKind::SoSo);
        let lying = app
            .world_mut()
            .spawn((item, Transform::from_xyz(500.0, 0.0, 500.0)))
            .id();
        app.world_mut().resource_mut::<Claimed>().claim(item);
        app.world_mut()
            .resource_mut::<Inventory>()
            .take(item, false)
            .expect("it fits");
        (app, lying)
    }

    #[test]
    // The stalker's death un-claims what they carried and lays it where
    // they fell; Arthur's death costs them nothing.
    fn a_death_drops_the_carried_things_where_the_stalker_fell() {
        let (mut app, lying) = dying_app();
        let died = |who| Died {
            who,
            cause: crate::player::Cause::Other,
            at: Vec3::new(20.0, 3.0, -8.0),
        };
        app.world_mut().write_message(died(Who::Arthur));
        app.update();
        assert_eq!(app.world().resource::<Inventory>().carried().len(), 1);
        app.world_mut().write_message(died(Who::Stalker));
        app.update();
        assert!(app.world().resource::<Inventory>().carried().is_empty());
        assert_eq!(*app.world().resource::<Claimed>(), Claimed::default());
        let at = app
            .world()
            .get::<Transform>(lying)
            .expect("it lies")
            .translation;
        assert_eq!((at.x, at.z), (20.0, -8.0));
        let ground = app.world().resource::<Terrain>().mesh_height_at(at.xz());
        assert_eq!(at.y, ground, "on the ground");
    }

    #[test]
    // A carried prop is placed where the stalker fell, so the save keeps it
    // there; the props already placed stay where they were put.
    fn a_death_places_the_carried_props_where_the_stalker_fell() {
        let (mut app, _) = dying_app();
        let mut rows = (0..crate::world::dressing_row_count())
            .filter(|&id| carryable(id).is_some_and(|(_, weight)| weight == Weight::Small));
        let (carried, earlier) = (
            rows.next().expect("a small prop"),
            rows.next().expect("two"),
        );
        let earlier_mark = Placed {
            row: earlier,
            at: Vec2::new(-5.0, 5.0),
            yaw: 1.0,
        };
        app.world_mut()
            .resource_mut::<PlacedProps>()
            .put(earlier_mark);
        app.world_mut()
            .resource_mut::<Inventory>()
            .take(
                Collectible {
                    hoard: Hoard::Prop,
                    id: carried,
                },
                false,
            )
            .expect("it fits");
        app.world_mut().write_message(Died {
            who: Who::Stalker,
            cause: crate::player::Cause::Other,
            at: Vec3::new(20.0, 3.0, -8.0),
        });
        app.update();
        assert!(app.world().resource::<Inventory>().carried().is_empty());
        let placed = app.world().resource::<PlacedProps>().placed().to_vec();
        assert_eq!(placed.len(), 2);
        assert_eq!(placed[0], earlier_mark, "the earlier mark stays");
        assert_eq!(placed[1].row, carried);
        let ring = drop_spots(Vec2::new(20.0, -8.0), 2);
        assert_eq!(placed[1].at, ring[1], "on the ring where they fell");
    }
}
