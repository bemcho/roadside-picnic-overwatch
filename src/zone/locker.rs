//! The hangar's stash: a steel locker (`world/base/props.rs`) where the
//! stalker leaves what they carry. F beside it unloads everything into it, no
//! helper needed to set a thing down; with nothing carried, F takes the last
//! thing stored back out if a slot is free (a big one too, with no helper).
//! What it holds, `Stored`, is saved (`stashed` line). `Claimed` is not
//! touched: a stored artifact or loot still counts as taken and stays hidden
//! (`collect::hide_claimed`), a stored prop stays hidden because
//! `carry::is_moved` consults `Stored`. A vehicle at least as near as the locker keeps its F
//! (`interact_vehicle`), so this runs first and takes the key only when the
//! locker is the nearest thing to use. Only while grounded and free to act (not
//! in the air or a roll), as a pickup is.

use bevy::prelude::*;

use super::collect::{Collectible, Hoard, PickupRefused};
use super::inventory::{Inventory, Weight};
use crate::player::actions::AvatarAction;
use crate::player::vehicle::Seat;
use crate::player::{Driving, Dying, ExclusiveAvatarPose, Locomotion, Player};
use crate::states::Expedition;
use crate::world::{Slung, carryable};

/// Things the locker holds at most.
pub(crate) const CAPACITY: usize = 64;
/// How near the stalker stands to the locker's middle for F to use it, in meters.
pub(crate) const REACH: f32 = 2.0;

/// The locker prop; the entity carries its `Collider` and `Describe`.
#[derive(Component)]
pub(crate) struct Locker;

/// What the locker holds, in the order stored.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Stored(Vec<Collectible>);

impl Stored {
    pub(crate) fn items(&self) -> &[Collectible] {
        &self.0
    }

    pub(crate) fn is_full(&self) -> bool {
        self.0.len() >= CAPACITY
    }
}

/// A save's stored things, in order; what repeats, is past the cap or is no
/// carryable prop (a rebaked dressing) is dropped.
impl FromIterator<Collectible> for Stored {
    fn from_iter<I: IntoIterator<Item = Collectible>>(items: I) -> Self {
        let mut stored = Self::default();
        for item in items {
            let lost_prop = item.hoard == Hoard::Prop && carryable(item.id).is_none();
            if !lost_prop && !stored.is_full() && !stored.0.contains(&item) {
                stored.0.push(item);
            }
        }
        stored
    }
}

/// The stalker left these in the locker, in the order they went in.
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Unloaded(pub Vec<Collectible>);

/// The stalker took this out of the locker.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Retrieved(pub Collectible);

/// An unload stopped because the locker holds `CAPACITY` things.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LockerFull;

/// Takes the last thing stored into the inventory, big or small, with no
/// helper: the free slot is the only condition. None when nothing is stored.
fn take_back(
    inventory: &mut Inventory,
    stored: &mut Stored,
) -> Option<Result<Collectible, PickupRefused>> {
    let item = *stored.0.last()?;
    Some(match inventory.take(item, true) {
        Ok(()) => {
            stored.0.pop();
            Ok(item)
        }
        Err(reason) => Err(PickupRefused { item, reason }),
    })
}

/// Moves what is carried into the locker, small things first, each in the
/// order taken, until the cap. Returns what went in and whether it stopped
/// at the cap.
fn unload(inventory: &mut Inventory, stored: &mut Stored) -> (Vec<Collectible>, bool) {
    let mut carried = inventory.carried().to_vec();
    carried.sort_by_key(|&item| Weight::of(item) == Weight::Big);
    let mut put_in = Vec::new();
    for item in carried {
        if stored.is_full() {
            return (put_in, true);
        }
        inventory.put_down(item);
        // Never twice: a stored prop taken again from where it lay is only put down.
        if !stored.0.contains(&item) {
            stored.0.push(item);
            put_in.push(item);
        }
    }
    (put_in, false)
}

/// The stalker on foot and standing, for the locker.
type OnFoot<'w, 's> = Query<
    'w,
    's,
    (&'static Transform, &'static Locomotion),
    (
        With<Player>,
        Without<Driving>,
        Without<Dying>,
        Without<Slung>,
        Without<ExclusiveAvatarPose>,
    ),
>;

/// What the stalker could climb into instead.
type Seats<'w, 's> = Query<'w, 's, (&'static Seat, &'static Transform), Without<Player>>;

pub(crate) fn within_reach<'a>(
    feet: Vec3,
    locomotion: &Locomotion,
    lockers: &Query<&GlobalTransform, With<Locker>>,
    seats: impl Iterator<Item = (&'a Seat, &'a Transform)>,
) -> bool {
    // On both feet and free to act, as for a pickup: not mid-air or in a roll.
    if !locomotion.grounded || locomotion.action != AvatarAction::Free {
        return false;
    }
    let near = lockers
        .iter()
        .map(|locker| locker.translation().xz().distance(feet.xz()))
        .min_by(f32::total_cmp)
        .filter(|&distance| distance <= REACH);
    let Some(near) = near else {
        return false;
    };
    // A vehicle at least as near keeps its F (`interact_vehicle`).
    let seat = seats
        .filter(|(seat, at)| seat.can_enter(locomotion, at, feet))
        .map(|(seat, at)| seat.distance(at, feet))
        .min_by(f32::total_cmp);
    seat.is_none_or(|seat| seat > near)
}

/// The messages F at the locker writes.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Reports<'w> {
    unloaded: MessageWriter<'w, Unloaded>,
    retrieved: MessageWriter<'w, Retrieved>,
    full: MessageWriter<'w, LockerFull>,
    refused: MessageWriter<'w, PickupRefused>,
}

/// F beside the locker, when it is the nearest thing to use: unloads what is
/// carried, or with nothing carried takes the last thing stored back. Takes
/// the key before `interact_vehicle` reads it, as `claim_lift` does.
pub(super) fn use_locker(
    (mut keys, expedition): (ResMut<ButtonInput<KeyCode>>, Option<Res<State<Expedition>>>),
    stalker: OnFoot,
    lockers: Query<&GlobalTransform, With<Locker>>,
    seats: Seats,
    (mut inventory, mut stored): (ResMut<Inventory>, ResMut<Stored>),
    mut report: Reports,
) {
    let walking = expedition.is_some_and(|state| *state.get() == Expedition::UnderWay);
    if !keys.just_pressed(KeyCode::KeyF) || walking {
        return;
    }
    let Ok((feet, locomotion)) = stalker.single() else {
        return;
    };
    if !within_reach(feet.translation, locomotion, &lockers, seats.iter()) {
        return;
    }
    if inventory.carried().is_empty() {
        match take_back(&mut inventory, &mut stored) {
            None => return,
            Some(Ok(item)) => {
                report.retrieved.write(Retrieved(item));
            }
            // Unreachable with empty hands today (a slot is always free); kept
            // for a future carry limit that could refuse a big thing.
            Some(Err(refusal)) => {
                report.refused.write(refusal);
            }
        }
    } else {
        let (put_in, full) = unload(&mut inventory, &mut stored);
        if !put_in.is_empty() {
            report.unloaded.write(Unloaded(put_in));
        }
        if full {
            report.full.write(LockerFull);
        }
    }
    keys.clear_just_pressed(KeyCode::KeyF);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone::artifacts::{ARTIFACTS, ArtifactKind};
    use crate::zone::collect::Claimed;
    use crate::zone::inventory::SMALL_SLOTS;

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

    fn small(n: usize) -> Collectible {
        nth_of(ArtifactKind::SoSo, n)
    }

    /// Stash loot: always a small thing.
    fn loot(id: u16) -> Collectible {
        Collectible {
            hoard: Hoard::Stash,
            id,
        }
    }

    fn big() -> Collectible {
        nth_of(ArtifactKind::DeathLamp, 0)
    }

    /// A stalker at the origin on foot, a locker 1 m east of them.
    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<Unloaded>()
            .add_message::<Retrieved>()
            .add_message::<LockerFull>()
            .add_message::<PickupRefused>()
            .init_resource::<Claimed>()
            .init_resource::<Inventory>()
            .init_resource::<Stored>()
            .add_systems(Update, use_locker);
        let mut motion = Locomotion::default();
        motion.stand_still();
        app.world_mut()
            .spawn((Player::default(), Transform::IDENTITY, motion));
        app.world_mut().spawn((
            Locker,
            Transform::from_xyz(1.0, 0.0, 0.0),
            GlobalTransform::from_xyz(1.0, 0.0, 0.0),
        ));
        app
    }

    /// Carries `items` as a stalker who took them, claims included.
    fn carry(app: &mut App, items: &[Collectible]) {
        for &item in items {
            app.world_mut()
                .resource_mut::<Inventory>()
                .take(item, true)
                .expect("room to carry");
            app.world_mut().resource_mut::<Claimed>().claim(item);
        }
    }

    fn store(app: &mut App, items: impl IntoIterator<Item = Collectible>) {
        *app.world_mut().resource_mut::<Stored>() = items.into_iter().collect();
    }

    fn press_e(app: &mut App) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::KeyF);
        keys.clear();
        keys.press(KeyCode::KeyF);
        app.update();
    }

    fn interaction_is_left(app: &App) -> bool {
        app.world()
            .resource::<ButtonInput<KeyCode>>()
            .just_pressed(KeyCode::KeyF)
    }

    fn drained<M: Message>(app: &mut App) -> Vec<M> {
        app.world_mut()
            .resource_mut::<Messages<M>>()
            .drain()
            .collect()
    }

    fn stored(app: &App) -> Vec<Collectible> {
        app.world().resource::<Stored>().items().to_vec()
    }

    fn carried(app: &App) -> Vec<Collectible> {
        app.world().resource::<Inventory>().carried().to_vec()
    }

    fn move_stalker(app: &mut App, x: f32) {
        let mut query = app
            .world_mut()
            .query_filtered::<&mut Transform, With<Player>>();
        query
            .single_mut(app.world_mut())
            .expect("one stalker")
            .translation
            .x = x;
    }

    #[test]
    // Everything goes in, the small things in the order taken and then the
    // big one, no helper near; the claims stay, so the count does too.
    fn e_unloads_everything_small_then_big_and_keeps_the_claims() {
        let mut app = app();
        carry(&mut app, &[big(), small(0), small(1)]);
        let claims = app.world().resource::<Claimed>().clone();
        press_e(&mut app);
        assert_eq!(stored(&app), [small(0), small(1), big()]);
        assert!(carried(&app).is_empty());
        assert_eq!(*app.world().resource::<Claimed>(), claims, "still taken");
        assert_eq!(
            drained::<Unloaded>(&mut app),
            [Unloaded(vec![small(0), small(1), big()])]
        );
        assert!(!interaction_is_left(&app), "the locker took the key");
    }

    #[test]
    // At the cap the unload stops, the rest stays carried, and the locker
    // says it is full.
    fn the_cap_stops_the_unload_and_keeps_the_rest_carried() {
        let mut app = app();
        let filler = (0..CAPACITY as u16 - 2).map(|id| Collectible {
            hoard: Hoard::Stash,
            id: id + 100,
        });
        store(&mut app, filler);
        let carried_four: Vec<_> = (0..SMALL_SLOTS).map(small).collect();
        carry(&mut app, &carried_four);
        press_e(&mut app);
        assert_eq!(app.world().resource::<Stored>().items().len(), CAPACITY);
        assert_eq!(carried(&app), carried_four[2..]);
        assert_eq!(
            drained::<Unloaded>(&mut app),
            [Unloaded(carried_four[..2].to_vec())]
        );
        assert_eq!(drained::<LockerFull>(&mut app), [LockerFull]);
        press_e(&mut app);
        assert_eq!(carried(&app), carried_four[2..], "full: nothing moves");
        assert_eq!(drained::<LockerFull>(&mut app), [LockerFull]);
        assert!(drained::<Unloaded>(&mut app).is_empty());
    }

    #[test]
    // With nothing carried F takes the last thing stored back, a big one with
    // no helper; a thing is not stored twice, the claim is not touched.
    fn e_with_empty_hands_takes_the_last_thing_back_even_a_big_one() {
        let mut app = app();
        store(&mut app, [small(0), small(1), big()]);
        app.world_mut().resource_mut::<Claimed>().claim(big());
        press_e(&mut app);
        assert_eq!(carried(&app), [big()]);
        assert_eq!(stored(&app), [small(0), small(1)]);
        assert_eq!(drained::<Retrieved>(&mut app), [Retrieved(big())]);
        assert!(app.world().resource::<Claimed>().contains(big()));
        assert!(!interaction_is_left(&app));
    }

    #[test]
    // Carried things and stored things: F unloads, it never swaps.
    fn e_with_things_on_both_sides_unloads_and_never_swaps() {
        let mut app = app();
        store(&mut app, [small(5)]);
        carry(&mut app, &[small(0)]);
        press_e(&mut app);
        assert_eq!(stored(&app), [small(5), small(0)]);
        assert!(carried(&app).is_empty());
        assert!(drained::<Retrieved>(&mut app).is_empty());
    }

    #[test]
    // A take-back with no slot free says why and moves nothing. F only gets
    // here with empty hands, so the refusal is exercised on `take_back`.
    fn a_refused_take_back_says_why_and_moves_nothing() {
        let mut inventory = Inventory::default();
        for n in 0..SMALL_SLOTS {
            inventory.take(loot(n as u16), true).expect("room");
        }
        let mut stored: Stored = [loot(9)].into_iter().collect();
        let refused = take_back(&mut inventory, &mut stored);
        assert_eq!(
            refused,
            Some(Err(PickupRefused {
                item: loot(9),
                reason: crate::zone::inventory::Refusal::NoRoom
            }))
        );
        assert_eq!(stored.items(), [loot(9)]);
        assert_eq!(inventory.carried().len(), SMALL_SLOTS);
    }

    #[test]
    fn nothing_carried_and_nothing_stored_does_nothing_and_says_nothing() {
        let mut app = app();
        press_e(&mut app);
        assert!(stored(&app).is_empty() && carried(&app).is_empty());
        assert!(drained::<Unloaded>(&mut app).is_empty());
        assert!(drained::<Retrieved>(&mut app).is_empty());
        assert!(drained::<LockerFull>(&mut app).is_empty());
        assert!(drained::<PickupRefused>(&mut app).is_empty());
        assert!(
            interaction_is_left(&app),
            "it did nothing, so F is left for others"
        );
    }

    #[test]
    // Past two meters of the locker's middle F is left for others.
    fn out_of_reach_does_nothing() {
        let mut app = app();
        carry(&mut app, &[small(0)]);
        move_stalker(&mut app, 1.0 - REACH - 0.5);
        press_e(&mut app);
        assert!(stored(&app).is_empty());
        assert_eq!(carried(&app), [small(0)]);
        assert!(interaction_is_left(&app), "not the locker's key");
    }

    #[test]
    // A seat the stalker can enter that is nearer than the locker keeps F;
    // one farther lets the locker have it.
    fn a_nearer_vehicle_keeps_the_key_and_a_farther_one_does_not() {
        let mut app = app();
        carry(&mut app, &[small(0)]);
        let seat = Seat::new(Vec2::new(1.0, 1.0), 1.5);
        let car = app
            .world_mut()
            .spawn((seat, Transform::from_xyz(2.0, 0.0, 0.0)))
            .id();
        press_e(&mut app);
        assert!(stored(&app).is_empty(), "the car is nearer: the car's F");
        assert!(interaction_is_left(&app));
        app.world_mut()
            .entity_mut(car)
            .insert(Transform::from_xyz(2.4, 0.0, 0.0));
        press_e(&mut app);
        assert_eq!(stored(&app), [small(0)], "the locker is nearer");
        assert!(!interaction_is_left(&app));
    }

    #[test]
    // A seat strictly nearer than the locker (not just tied) keeps F too.
    fn a_strictly_nearer_vehicle_keeps_the_key() {
        let mut app = app();
        carry(&mut app, &[small(0)]);
        app.world_mut().spawn((
            Seat::new(Vec2::new(1.0, 1.0), 1.5),
            Transform::from_xyz(1.6, 0.0, 0.0),
        ));
        press_e(&mut app);
        assert!(stored(&app).is_empty());
        assert!(interaction_is_left(&app));
    }

    #[test]
    // At the cap a big thing stays carried too, and the locker says it is full.
    fn a_big_thing_stays_carried_when_the_locker_is_full() {
        let mut app = app();
        store(
            &mut app,
            (0..CAPACITY as u16).map(|id| Collectible {
                hoard: Hoard::Stash,
                id: id + 100,
            }),
        );
        carry(&mut app, &[big()]);
        press_e(&mut app);
        assert_eq!(carried(&app), [big()]);
        assert_eq!(app.world().resource::<Stored>().items().len(), CAPACITY);
        assert_eq!(drained::<LockerFull>(&mut app), [LockerFull]);
        assert!(drained::<Unloaded>(&mut app).is_empty());
    }

    #[test]
    // A thing already stored is never stored twice (a prop that was taken
    // again from where it lay, say): it is only put down.
    fn unloading_never_stores_a_thing_twice() {
        let mut inventory = Inventory::default();
        inventory.take(loot(1), true).expect("room");
        inventory.take(loot(2), true).expect("room");
        let mut stored: Stored = [loot(1)].into_iter().collect();
        let (put_in, full) = unload(&mut inventory, &mut stored);
        assert_eq!(put_in, [loot(2)]);
        assert!(!full);
        assert_eq!(stored.items(), [loot(1), loot(2)]);
        assert!(inventory.carried().is_empty());
    }

    #[test]
    fn avatar_recovery_or_other_exclusive_control_blocks_locker() {
        for case in 0..4 {
            let mut app = app();
            carry(&mut app, &[small(0)]);
            let stalker = app
                .world_mut()
                .query_filtered::<Entity, With<Player>>()
                .single(app.world())
                .expect("one stalker");
            match case {
                0 => {
                    app.world_mut().entity_mut(stalker).insert(Driving(stalker));
                }
                1 => {
                    app.world_mut().entity_mut(stalker).insert(Slung);
                }
                2 => {
                    app.insert_resource(State::new(Expedition::UnderWay));
                }
                _ => {
                    app.world_mut()
                        .entity_mut(stalker)
                        .insert(ExclusiveAvatarPose);
                }
            }
            press_e(&mut app);
            assert!(stored(&app).is_empty(), "case {case}");
            assert_eq!(carried(&app), [small(0)], "case {case}");
            assert!(
                interaction_is_left(&app),
                "case {case}: F is not the locker's"
            );
        }
    }

    #[test]
    // Airborne, taking off or rolling: F is left for others and nothing moves.
    fn e_does_nothing_in_the_air_or_during_a_roll() {
        for case in 0..4 {
            let mut app = app();
            carry(&mut app, &[small(0)]);
            let mut motion = app
                .world_mut()
                .query_filtered::<&mut Locomotion, With<Player>>();
            let mut motion = motion.single_mut(app.world_mut()).expect("one stalker");
            match case {
                0 => motion.grounded = false,
                1 => motion.action = AvatarAction::Airborne,
                2 => motion.action = AvatarAction::Takeoff,
                _ => motion.action = AvatarAction::Roll,
            }
            press_e(&mut app);
            assert!(stored(&app).is_empty(), "case {case}");
            assert_eq!(carried(&app), [small(0)], "case {case}");
            assert!(
                interaction_is_left(&app),
                "case {case}: F is not the locker's"
            );
        }
    }
}
