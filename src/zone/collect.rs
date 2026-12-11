//! Collectibles (design 9; design 8's stash loot reuses them): things the
//! stalker takes once, on foot, by stopping within reach. Each carries a stable
//! ID within its hoard, from a baked table; what has been taken is the
//! `Claimed` set, which the save keeps (`claimed` lines). A claimed one is
//! hidden, not despawned, so a load in place over a running Zone puts back
//! whatever was taken after that save.

use std::collections::BTreeSet;

use bevy::prelude::*;
use gt_settings::Actions;

use super::dropped::{Dropped, Grace};
use super::inventory::{Helpers, Inventory, Refusal, helpers_near};
use super::thrown::Flight;
use crate::player::controls::{GameAction, walk_held};
use crate::player::{
    Driving, Dying, Gait, Locomotion, MoveOrder, Player,
    actions::{AvatarAction, PICKUP_CONTACT, PICKUP_SECONDS, PickupState, Posture},
    effort::CarryLoad,
};
use crate::states::CutScene;
use crate::world::Slung;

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

/// Pickup clocks and claims run independently of the animation graph.
type PickupOwner<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Transform,
        &'static mut Locomotion,
        &'static MoveOrder,
        Has<Driving>,
        Has<Dying>,
        Has<Slung>,
        Has<CarryLoad>,
    ),
    With<Player>,
>;

type PickupInput<'w> = (
    Res<'w, Time>,
    Res<'w, Actions<GameAction>>,
    Option<Res<'w, State<CutScene>>>,
);

/// Choose one collectible once and validate its identity, reach and capacity
/// at hand contact. Do not move the controller toward an artifact.
pub(super) fn collect_on_foot(
    (time, actions, scene): PickupInput,
    mut stalkers: PickupOwner,
    helpers: Helpers,
    // A thing in the air has a stale transform: not for the hand.
    collectibles: Query<(&Collectible, &GlobalTransform), Without<Flight>>,
    (mut claimed, mut inventory, mut dropped, mut grace): (
        ResMut<Claimed>,
        ResMut<Inventory>,
        ResMut<Dropped>,
        ResMut<Grace>,
    ),
    (mut collected, mut refusals): (MessageWriter<Collected>, MessageWriter<PickupRefused>),
    mut refused: Local<Option<Collectible>>,
) {
    let Ok((mut stalker, mut motion, order, driving, dying, slung, trace)) = stalkers.single_mut()
    else {
        return;
    };
    let feet = stalker.translation;
    grace.tick(time.delta_secs());
    if !driving && !dying && !slung {
        grace.release_left(feet.xz(), &dropped);
    }
    let allowed = motion.grounded
        && motion.posture == Posture::Standing
        && motion.gait == Gait::Idle
        && matches!(motion.action, AvatarAction::Free | AvatarAction::Busy)
        && !order.has_waypoints()
        && !driving
        && !dying
        && !slung
        && !scene.is_some_and(|scene| *scene.get() == CutScene::Playing)
        && !walk_held(&actions)
        && crate::player::actions::roll_pressed(&actions).is_none()
        && ![GameAction::Jump, GameAction::Interact, GameAction::Rescue]
            .into_iter()
            .any(|action| actions.just_pressed(action));
    if !allowed {
        motion.cancel_pickup();
        *refused = None;
        return;
    }

    let helped = helpers_near(&helpers, feet);
    let mut turned_away = None;
    if let Some(mut pickup) = motion.pickup {
        if pickup.feet.distance_squared(feet) > 0.08_f32.powi(2) {
            motion.cancel_pickup();
            return;
        }
        pickup.elapsed += time.delta_secs();
        if !pickup.committed {
            let target = collectibles
                .iter()
                .find(|(item, _)| **item == pickup.target);
            let Some((item, pose)) = target else {
                motion.cancel_pickup();
                return;
            };
            if claimed.contains(*item)
                || grace.holds(*item)
                || !in_pickup_reach(feet, pose.translation())
            {
                motion.cancel_pickup();
                return;
            }
            pickup.at = pose.translation();
            if pickup.elapsed >= PICKUP_CONTACT {
                match inventory.take(*item, helped) {
                    Ok(()) => {
                        claimed.claim(*item);
                        dropped.lift(*item);
                        collected.write(Collected {
                            hoard: item.hoard,
                            id: item.id,
                            at: feet,
                        });
                        pickup.committed = true;
                        if trace {
                            info!(
                                "Avatar pickup: t={:.4} contact target={:?} at={:?}",
                                time.elapsed_secs(),
                                item,
                                feet
                            );
                        }
                    }
                    Err(reason) => {
                        turned_away = Some((*item, reason));
                        pickup.elapsed = PICKUP_SECONDS;
                    }
                }
            }
        }
        if pickup.elapsed >= PICKUP_SECONDS {
            motion.cancel_pickup();
        } else {
            motion.pickup = Some(pickup);
            motion.action = AvatarAction::Busy;
        }
    } else {
        // Stable ID tie-breaking makes the same scene select the same item.
        let mut nearest = None;
        for (&item, pose) in &collectibles {
            let at = pose.translation();
            if !in_pickup_reach(feet, at) || claimed.contains(item) || grace.holds(item) {
                continue;
            }
            if let Err(reason) = inventory.check(item, helped) {
                turned_away = turned_away.or(Some((item, reason)));
                continue;
            }
            let distance = at.distance_squared(feet);
            let key = (item.hoard, item.id);
            if nearest
                .as_ref()
                .is_none_or(|&(old_distance, old_key, _, _)| {
                    distance
                        .total_cmp(&old_distance)
                        .then_with(|| key.cmp(&old_key))
                        .is_lt()
                })
            {
                nearest = Some((distance, key, item, at));
            }
        }
        if let Some((_, _, target, at)) = nearest {
            // The authored contact is forward-right of the root. Face that
            // hand toward the item in place, without changing feet or route.
            if let Some(toward) = (at - feet).xz().try_normalize() {
                const HAND_HEADING: f32 = -0.735;
                stalker.rotation = Quat::from_rotation_y(toward.x.atan2(toward.y) - HAND_HEADING);
            }
            motion.pickup = Some(PickupState {
                target,
                at,
                feet,
                elapsed: 0.0,
                committed: false,
            });
            motion.action = AvatarAction::Busy;
            if trace {
                info!(
                    "Avatar pickup: t={:.4} reach target={:?} at={:?}",
                    time.elapsed_secs(),
                    target,
                    feet
                );
            }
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
    use crate::states::InGamePhase;
    use crate::zone::artifacts::{ARTIFACTS, ArtifactKind};
    use crate::zone::inventory::{HELPER_REACH, Helper};
    use std::time::Duration;

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<Time>()
            .add_plugins(crate::player::controls::test_actions())
            .add_message::<Collected>()
            .add_message::<PickupRefused>()
            .init_resource::<Claimed>()
            .init_resource::<Inventory>()
            .init_resource::<Dropped>()
            .init_resource::<Grace>()
            .insert_resource(State::new(InGamePhase::Running))
            .add_systems(
                Update,
                (
                    collect_on_foot.run_if(in_state(InGamePhase::Running)),
                    hide_claimed,
                )
                    .chain(),
            );
        app
    }

    fn spawn_stalker(app: &mut App) -> Entity {
        let mut motion = Locomotion::default();
        motion.stand_still();
        app.world_mut()
            .spawn((Player::default(), Transform::default(), motion))
            .id()
    }

    fn tick(app: &mut App, count: usize) {
        for _ in 0..count {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(100));
            // The actions are read in `PreUpdate`.
            app.world_mut().run_schedule(PreUpdate);
            app.world_mut().run_schedule(Update);
        }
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
    fn avatar_pickup_cancel_before_contact() {
        let mut app = app();
        lay(&mut app, 3, Vec3::new(0.8, 0.2, 0.0));
        let player = spawn_stalker(&mut app);
        tick(&mut app, 2);
        assert!(collected(&mut app).is_empty(), "approach must first reach");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        tick(&mut app, 10);
        assert!(collected(&mut app).is_empty());
        assert!(
            app.world()
                .get::<Locomotion>(player)
                .expect("motion")
                .pickup
                .is_none()
        );
        assert_eq!(app.world().resource::<Inventory>().carried().len(), 0);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::KeyW);
        tick(&mut app, 5);
        assert_eq!(collected(&mut app), [3]);
    }

    #[test]
    fn avatar_pickup_action_takeovers_and_post_contact_movement() {
        for takeover in [
            KeyCode::Space,
            KeyCode::Digit2,
            KeyCode::Digit3,
            KeyCode::KeyQ,
            KeyCode::KeyE,
            KeyCode::KeyF,
            KeyCode::KeyH,
        ] {
            let mut app = app();
            lay(&mut app, 3, Vec3::ZERO);
            let stalker = spawn_stalker(&mut app);
            tick(&mut app, 2);
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(takeover);
            tick(&mut app, 8);
            assert!(
                app.world()
                    .get::<Locomotion>(stalker)
                    .expect("motion")
                    .pickup
                    .is_none()
            );
            assert!(collected(&mut app).is_empty(), "{takeover:?} interrupts");
        }
        for rescued in [false, true] {
            let mut app = app();
            lay(&mut app, 3, Vec3::ZERO);
            let stalker = spawn_stalker(&mut app);
            tick(&mut app, 2);
            if rescued {
                app.world_mut().entity_mut(stalker).insert(Slung);
            } else {
                let car = app.world_mut().spawn_empty().id();
                app.world_mut().entity_mut(stalker).insert(Driving(car));
            }
            tick(&mut app, 8);
            assert!(collected(&mut app).is_empty());
            assert!(
                app.world()
                    .get::<Locomotion>(stalker)
                    .expect("motion")
                    .pickup
                    .is_none()
            );
        }
        let mut app = app();
        lay(&mut app, 3, Vec3::ZERO);
        let stalker = spawn_stalker(&mut app);
        tick(&mut app, 5);
        assert_eq!(collected(&mut app), [3]);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyW);
        tick(&mut app, 1);
        assert!(
            app.world()
                .get::<Locomotion>(stalker)
                .expect("motion")
                .pickup
                .is_none()
        );
        assert_eq!(app.world().resource::<Inventory>().carried().len(), 1);
        assert!(app.world().resource::<Claimed>().contains(Collectible {
            hoard: Hoard::Artifact,
            id: 3,
        }));
        assert!(collected(&mut app).is_empty());
    }

    #[test]
    fn avatar_pickup_shove_cancels_before_replacement() {
        use crate::zone::anomalies::{Shoved, throw_shoved};
        let mut app = app();
        app.world_mut()
            .insert_resource(crate::world::Terrain::new());
        lay(&mut app, 3, Vec3::ZERO);
        let player = spawn_stalker(&mut app);
        tick(&mut app, 2);
        app.world_mut()
            .entity_mut(player)
            .insert(Shoved(Vec2::X * 0.1));
        app.world_mut()
            .run_system_cached(throw_shoved)
            .expect("shove");
        app.world_mut().flush();
        tick(&mut app, 1);
        let motion = app.world().get::<Locomotion>(player).expect("motion");
        assert!(motion.pickup.is_none());
        assert_eq!(motion.action, AvatarAction::Overridden);
        assert!(collected(&mut app).is_empty());
    }

    #[test]
    fn avatar_pickup_faces_side_target_without_moving_feet() {
        let mut app = app();
        lay(&mut app, 3, -Vec3::X * 0.45);
        let player = spawn_stalker(&mut app);
        tick(&mut app, 1);
        let pose = app.world().get::<Transform>(player).expect("pose");
        assert_eq!(pose.translation, Vec3::ZERO);
        let authored = Vec3::new(-0.3127, 0.0, 0.3453).normalize();
        assert!((pose.rotation * authored).dot(Vec3::NEG_X) > 0.99);
        tick(&mut app, 4);
        assert_eq!(collected(&mut app), [3]);
    }

    #[test]
    fn avatar_pickup_commit_once() {
        let mut app = app();
        let target = lay(&mut app, 3, Vec3::ZERO);
        spawn_stalker(&mut app);
        tick(&mut app, 4);
        assert!(collected(&mut app).is_empty());
        tick(&mut app, 1);
        assert_eq!(collected(&mut app), [3]);
        tick(&mut app, 20);
        assert!(collected(&mut app).is_empty());
        assert_eq!(
            app.world().get::<Visibility>(target),
            Some(&Visibility::Hidden)
        );
    }

    #[test]
    fn avatar_pickup_target_gone_or_out_of_reach() {
        for absent in [true, false] {
            let mut app = app();
            let item = lay(&mut app, 3, Vec3::ZERO);
            let player = spawn_stalker(&mut app);
            tick(&mut app, 2);
            if absent {
                app.world_mut().despawn(item);
            } else {
                *app.world_mut()
                    .get_mut::<GlobalTransform>(item)
                    .expect("item") = GlobalTransform::from_xyz(2.0, 0.0, 0.0);
            }
            tick(&mut app, 8);
            assert!(collected(&mut app).is_empty());
            assert!(
                app.world()
                    .get::<Locomotion>(player)
                    .expect("motion")
                    .pickup
                    .is_none()
            );
        }
    }

    #[test]
    fn avatar_pickup_unseen_and_pause() {
        let mut app = app();
        let item = lay(&mut app, 3, Vec3::ZERO);
        let player = spawn_stalker(&mut app);
        tick(&mut app, 2);
        // With no animation graph, action clocks still own contact. Paused
        // execution leaves the clock and claim unchanged.
        let elapsed = app
            .world()
            .get::<Locomotion>(player)
            .expect("motion")
            .pickup
            .expect("reach")
            .elapsed;
        assert!(elapsed < PICKUP_CONTACT);
        app.world_mut()
            .insert_resource(State::new(InGamePhase::Paused));
        tick(&mut app, 10);
        for _ in 0..2 {
            assert_eq!(
                app.world()
                    .get::<Locomotion>(player)
                    .expect("motion")
                    .pickup
                    .expect("reach")
                    .elapsed,
                elapsed
            );
        }
        app.world_mut()
            .insert_resource(State::new(InGamePhase::Running));
        tick(&mut app, 3);
        assert_eq!(collected(&mut app), [3]);
        assert_eq!(
            app.world().get::<Visibility>(item),
            Some(&Visibility::Hidden)
        );
    }

    #[test]
    // Walking within reach takes it once: one message, one claim, and the
    // taken one hides; the one out of reach stays.
    fn the_stalker_on_foot_takes_one_within_reach_once() {
        let mut app = app();
        let near = lay(&mut app, 3, Vec3::new(0.8, 0.2, 0.0));
        lay(&mut app, 4, Vec3::new(REACH + 0.3, 0.0, 0.0));
        spawn_stalker(&mut app);
        tick(&mut app, 5);
        assert_eq!(collected(&mut app), [3]);
        tick(&mut app, 1);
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
        spawn_stalker(&mut app);
        tick(&mut app, 40);
        assert_eq!(app.world().resource::<Inventory>().carried().len(), 4);
        assert!(refusals(&mut app).is_empty());
        assert_eq!(collected(&mut app).len(), 4);
        let (fifth, id) = lay_kind(&mut app, ArtifactKind::SoSo, 4, Vec3::ZERO);
        tick(&mut app, 1);
        tick(&mut app, 1);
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
        spawn_stalker(&mut app);
        let helper = app
            .world_mut()
            .spawn((
                Helper,
                GlobalTransform::from_xyz(HELPER_REACH + 1.0, 0.0, 0.0),
            ))
            .id();
        tick(&mut app, 1);
        assert_eq!(refusals(&mut app), [Refusal::NeedsHelper]);
        assert!(collected(&mut app).is_empty());
        app.world_mut()
            .entity_mut(helper)
            .insert(GlobalTransform::from_xyz(HELPER_REACH - 1.0, 0.0, 0.0));
        tick(&mut app, 5);
        assert_eq!(collected(&mut app), [id]);
        assert_eq!(app.world().resource::<Inventory>().carried().len(), 1);
    }

    #[test]
    fn avatar_pickup_rechecks_helper_at_contact() {
        let mut app = app();
        let (_, id) = lay_kind(&mut app, ArtifactKind::FullEmpty, 0, Vec3::ZERO);
        spawn_stalker(&mut app);
        let helper = app
            .world_mut()
            .spawn((
                Helper,
                GlobalTransform::from_xyz(HELPER_REACH - 0.5, 0.0, 0.0),
            ))
            .id();
        tick(&mut app, 2);
        *app.world_mut()
            .get_mut::<GlobalTransform>(helper)
            .expect("helper") = GlobalTransform::from_xyz(HELPER_REACH + 0.5, 0.0, 0.0);
        tick(&mut app, 10);
        assert!(collected(&mut app).is_empty());
        assert_eq!(refusals(&mut app), [Refusal::NeedsHelper]);
        assert!(!app.world().resource::<Claimed>().contains(Collectible {
            hoard: Hoard::Artifact,
            id
        }));
    }

    #[test]
    fn driving_or_dying_takes_nothing() {
        for state in ["driving", "dying"] {
            let mut app = app();
            lay(&mut app, 0, Vec3::ZERO);
            let stalker = spawn_stalker(&mut app);
            let car = app.world_mut().spawn_empty().id();
            if state == "driving" {
                app.world_mut().entity_mut(stalker).insert(Driving(car));
            } else {
                let body = Transform::default();
                app.world_mut()
                    .entity_mut(stalker)
                    .insert(dying(DeathMotion::Bald, &body, 0.0));
            }
            tick(&mut app, 1);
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
        tick(&mut app, 1);
        assert_eq!(
            app.world().get::<Visibility>(lying),
            Some(&Visibility::Hidden)
        );
        app.world_mut().insert_resource(Claimed::default());
        tick(&mut app, 1);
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
