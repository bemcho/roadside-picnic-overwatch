//! Props as markers: R takes a loose dressing prop (a stone, a boot, a gas
//! mask, a lead canister; `world::dressing::heft`) into the inventory, under
//! the same slot and helper rules as an artifact, and puts the last one taken
//! down in front of the stalker, toward the pointer, to mark an anomaly the
//! eye does not see. The map keeps no record of it; the save does
//! (`placed` lines), up to `MAX_PLACED`.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use gt_settings::Actions;

use super::collect::{Collected, Collectible, Hoard, PickupRefused};
use super::inventory::{Helpers, Inventory, helpers_near};
use super::locker::Stored;
use super::nuts::{Landing, aim, landing_on};
use super::thrown::{Flight, HAND_HEIGHT, Landed, WET_DEPTH};
use crate::assets::zone::ZoneProp;
use crate::player::controls::GameAction;
use crate::player::{Driving, Dying, Player, PlayerCamera, cast_to_ground};
use crate::world::{Carryable, Terrain, carryable};

/// Props lying where the stalker put them, at most: past it the oldest goes
/// back to where the dressing baked it, so saves stay small.
pub(crate) const MAX_PLACED: usize = 64;
/// How near the stalker's feet a prop must lie for R to take it, across the
/// ground and up or down: a step farther than walking onto an artifact.
const CARRY_REACH: f32 = 1.5;
/// How far ahead of the stalker's feet a prop is put down, in meters.
const PUT_AHEAD: f32 = 1.0;

/// A prop put down: dressing row `row`, standing at `at` turned by `yaw`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    pub row: u16,
    pub at: Vec2,
    pub yaw: f32,
}

/// A stone was thrown with R or J. `world::dressing::moved` gives the drawn
/// stone its arc from the hand to the mark in `PlacedProps`.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub(crate) struct StoneThrown {
    pub row: u16,
    pub from: Vec3,
    pub on: Landing,
}

/// The props lying away from their baked rows, oldest first.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub(crate) struct PlacedProps(Vec<Placed>);

impl PlacedProps {
    pub(crate) fn placed(&self) -> &[Placed] {
        &self.0
    }

    pub(crate) fn contains(&self, row: u16) -> bool {
        self.0.iter().any(|mark| mark.row == row)
    }

    /// Puts a prop down as the newest; one already placed moves. Past
    /// `MAX_PLACED` the oldest goes home. False for a row that is no
    /// carryable prop (a rebaked dressing, a save edited by hand).
    pub(crate) fn put(&mut self, mark: Placed) -> bool {
        if carryable(mark.row).is_none() || !mark.at.is_finite() || !mark.yaw.is_finite() {
            return false;
        }
        self.lift(mark.row);
        self.0.push(mark);
        if self.0.len() > MAX_PLACED {
            self.0.remove(0);
        }
        true
    }

    /// Takes row `row` up from where it was put; false when it was not.
    pub(crate) fn lift(&mut self, row: u16) -> bool {
        let before = self.0.len();
        self.0.retain(|mark| mark.row != row);
        self.0.len() != before
    }
}

/// A save's placed props, oldest first, under `put`'s rules.
impl FromIterator<Placed> for PlacedProps {
    fn from_iter<I: IntoIterator<Item = Placed>>(marks: I) -> Self {
        let mut placed = Self::default();
        for mark in marks {
            placed.put(mark);
        }
        placed
    }
}

/// Whether dressing row `row` is away from its baked spot: carried, placed
/// or left in the hangar's locker.
pub(crate) fn is_moved(
    row: u16,
    inventory: &Inventory,
    placed: &PlacedProps,
    stored: &Stored,
) -> bool {
    let item = Collectible {
        hoard: Hoard::Prop,
        id: row,
    };
    placed.contains(row) || inventory.carried().contains(&item) || stored.items().contains(&item)
}

/// Whether the last prop taken is a cairn stone, the one prop thrown
/// to the pointer by R.
pub(crate) fn holds_stone(inventory: &Inventory) -> bool {
    inventory.last_prop().is_some_and(is_stone)
}

pub(super) fn is_stone(item: Collectible) -> bool {
    item.hoard == Hoard::Prop
        && carryable(item.id).is_some_and(|(prop, _)| prop == ZoneProp::CairnStone)
}

/// Whether a stone with the pointer there is thrown to it, rather than put
/// down a step ahead like any other prop.
fn throws_stone(feet: Vec3, pointer: Option<Vec3>, stone: bool) -> bool {
    stone && pointer.is_some_and(|at| (at - feet).xz().length() > PUT_AHEAD)
}

/// The flight a thrown stone makes to `at`, or none when it is put down.
fn stone_thrown(
    terrain: &Terrain,
    row: u16,
    feet: Vec3,
    pointer: Option<Vec3>,
    stone: bool,
    at: Vec2,
) -> Option<StoneThrown> {
    throws_stone(feet, pointer, stone).then(|| StoneThrown {
        row,
        from: feet + Vec3::Y * HAND_HEIGHT,
        on: landing_on(None, terrain.water_depth_at(at.x, at.y) > WET_DEPTH).0,
    })
}

/// Where a prop comes to lie, and the turn it lies at. A stone with the
/// pointer beyond `PUT_AHEAD` is thrown to where the aim marker stands
/// (`aim::landing_point`, held to the nuts' `RANGE`); any other prop, or a
/// pointer within a step, puts it `PUT_AHEAD` in front of the feet toward the
/// pointer, else the way the stalker faces.
fn put_spot(
    terrain: &Terrain,
    feet: Vec3,
    pointer: Option<Vec3>,
    facing: Vec3,
    stone: bool,
) -> (Vec2, f32) {
    let ahead = pointer
        .map(|at| (at - feet).xz())
        .and_then(Vec2::try_normalize)
        .or_else(|| facing.xz().try_normalize())
        .unwrap_or(Vec2::Y);
    let yaw = ahead.x.atan2(ahead.y);
    match pointer {
        Some(target) if throws_stone(feet, pointer, stone) => {
            (aim::landing_point(terrain, feet, target).xz(), yaw)
        }
        _ => (feet.xz() + ahead * PUT_AHEAD, yaw),
    }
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

/// The pointer's ground point, through the stalker's camera.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Pointer<'w, 's> {
    windows: Query<'w, 's, &'static Window, With<PrimaryWindow>>,
    cameras: Query<'w, 's, (&'static Camera, &'static GlobalTransform), With<PlayerCamera>>,
    pub(super) terrain: Res<'w, Terrain>,
}

impl Pointer<'_, '_> {
    pub(super) fn ground(&self) -> Option<Vec3> {
        let cursor = self.windows.single().ok()?.cursor_position()?;
        let (camera, eye) = self.cameras.single().ok()?;
        let ray = camera.viewport_to_world(eye, cursor).ok()?;
        cast_to_ground(&self.terrain, ray)
    }
}

/// R on foot: takes the nearest loose prop in reach if it fits (else says
/// why), or with none in reach puts the last prop taken down ahead, or
/// throws it to the pointer if it is a stone.
pub(super) fn carry_props(
    (actions, pointer): (Res<Actions<GameAction>>, Pointer),
    stalker: OnFoot,
    // A stone in the air is not in reach: its pose is the hand's.
    (helpers, props): (
        Helpers,
        Query<(&Carryable, &GlobalTransform), Without<Flight>>,
    ),
    (mut inventory, mut placed, stored): (ResMut<Inventory>, ResMut<PlacedProps>, Res<Stored>),
    (mut taken, mut refused, mut landed, mut flew): (
        MessageWriter<Collected>,
        MessageWriter<PickupRefused>,
        MessageWriter<Landed>,
        MessageWriter<StoneThrown>,
    ),
) {
    if !actions.just_pressed(GameAction::Prop) {
        return;
    }
    let Ok(stalker) = stalker.single() else {
        return;
    };
    let feet = stalker.translation;
    let in_reach = |at: Vec3| {
        let offset = at - feet;
        offset.xz().length() <= CARRY_REACH && offset.y.abs() <= CARRY_REACH
    };
    let nearest = props
        .iter()
        .filter(|(prop, _)| prop.placed || !is_moved(prop.row, &inventory, &placed, &stored))
        .map(|(prop, pose)| (prop.row, pose.translation()))
        .filter(|&(_, at)| in_reach(at))
        .min_by(|a, b| feet.distance(a.1).total_cmp(&feet.distance(b.1)));
    if let Some((row, _)) = nearest {
        let item = Collectible {
            hoard: Hoard::Prop,
            id: row,
        };
        match inventory.take(item, helpers_near(&helpers, feet)) {
            Ok(()) => {
                placed.lift(row);
                taken.write(Collected {
                    hoard: Hoard::Prop,
                    id: row,
                    at: feet,
                });
            }
            Err(reason) => {
                refused.write(PickupRefused { item, reason });
            }
        }
        return;
    }
    let Some(item) = inventory.last_prop() else {
        return;
    };
    let stone = holds_stone(&inventory);
    let aim = pointer.ground();
    let (at, yaw) = put_spot(
        &pointer.terrain,
        feet,
        aim,
        stalker.rotation * Vec3::Z,
        stone,
    );
    if placed.put(Placed {
        row: item.id,
        at,
        yaw,
    }) {
        inventory.put_down(item);
        landed.write(Landed(at));
        if let Some(flight) = stone_thrown(&pointer.terrain, item.id, feet, aim, stone, at) {
            flew.write(flight);
        }
    }
}

#[cfg(test)]
pub(crate) fn add_carry_test_system(app: &mut App) {
    app.add_plugins(crate::player::controls::test_actions())
        .add_message::<Collected>()
        .add_message::<PickupRefused>()
        .add_message::<Landed>()
        .add_message::<StoneThrown>()
        .add_systems(Update, carry_props);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::dressing_row_count;
    use crate::zone::anomalies::{Anomaly, AnomalyKind, Found};
    use crate::zone::inventory::{HELPER_REACH, Helper, SMALL_SLOTS, Weight};
    use crate::zone::thrown::find_by_landing;

    /// The first `n` baked rows that carry off with `weight`.
    fn rows_of(weight: Weight, n: usize) -> Vec<u16> {
        (0..dressing_row_count())
            .filter(|&id| carryable(id).is_some_and(|(_, heavy)| heavy == weight))
            .take(n)
            .collect()
    }

    fn app() -> App {
        let mut app = App::new();
        add_carry_test_system(&mut app);
        app.add_plugins(MinimalPlugins)
            .insert_resource(Terrain::new())
            .init_resource::<Inventory>()
            .init_resource::<PlacedProps>()
            .init_resource::<crate::zone::locker::Stored>()
            .add_systems(Update, find_by_landing.after(carry_props));
        app.world_mut()
            .spawn((Player::default(), Transform::default()));
        app
    }

    fn lay(app: &mut App, row: u16, at: Vec3) -> Entity {
        app.world_mut()
            .spawn((
                Carryable { row, placed: false },
                GlobalTransform::from_translation(at),
            ))
            .id()
    }

    fn press_r(app: &mut App) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::KeyR);
        keys.clear();
        keys.press(KeyCode::KeyR);
        app.update();
    }

    fn carried(app: &App) -> Vec<Collectible> {
        app.world().resource::<Inventory>().carried().to_vec()
    }

    fn prop(row: u16) -> Collectible {
        Collectible {
            hoard: Hoard::Prop,
            id: row,
        }
    }

    #[test]
    // Loose gear and stones carry off; remains, glass and machines stay.
    fn loose_props_carry_off_and_fixed_dressing_stays() {
        use crate::assets::zone::ZoneProp::*;
        use crate::world::heft;
        for small in [Boot, GasMask, CeramicContainer, CairnStone] {
            assert_eq!(heft(small), Some(Weight::Small), "{small:?}");
        }
        for big in [LeadCanister, PapersAndBoards, MetalScrap] {
            assert_eq!(heft(big), Some(Weight::Big), "{big:?}");
        }
        for fixed in [
            HumanSkeleton,
            BirdCarcass,
            RubberSuit,
            BurstBottles,
            Sedan,
            Boxcar,
            MotionPole,
            HollowStump,
        ] {
            assert_eq!(heft(fixed), None, "{fixed:?}");
        }
        assert!(
            rows_of(Weight::Small, 1).len() == 1,
            "the bake lays small props"
        );
        assert!(rows_of(Weight::Big, 1).len() == 1, "and big ones");
        assert_eq!(carryable(u16::MAX), None);
        let stone = rows_of(Weight::Small, 1)[0];
        assert_eq!(Weight::of(prop(stone)), Weight::Small);
    }

    #[test]
    // R takes the prop in reach, the next R puts it down ahead of the
    // stalker; R again takes the placed one back up.
    fn r_takes_a_prop_and_puts_it_down_ahead() {
        let mut app = app();
        let row = rows_of(Weight::Small, 1)[0];
        lay(&mut app, row, Vec3::new(0.0, 0.0, 1.2));
        lay(
            &mut app,
            rows_of(Weight::Small, 2)[1],
            Vec3::new(CARRY_REACH + 0.5, 0.0, 0.0),
        );
        press_r(&mut app);
        assert_eq!(carried(&app), [prop(row)], "the one in reach");
        let world = app.world();
        assert!(is_moved(
            row,
            world.resource::<Inventory>(),
            world.resource::<PlacedProps>(),
            world.resource::<Stored>()
        ));
        // Walk off: nothing else in reach, so R puts it down ahead (+Z).
        app.world_mut()
            .query_filtered::<&mut Transform, With<Player>>()
            .single_mut(app.world_mut())
            .expect("one stalker")
            .translation = Vec3::new(20.0, 0.0, 20.0);
        press_r(&mut app);
        assert!(carried(&app).is_empty());
        let placed = app.world().resource::<PlacedProps>().placed().to_vec();
        assert_eq!(placed.len(), 1);
        assert_eq!(placed[0].row, row);
        assert!(placed[0].at.distance(Vec2::new(20.0, 21.0)) < 1e-4);
        // Drawn where it was put, R takes it back up.
        app.world_mut().spawn((
            Carryable { row, placed: true },
            GlobalTransform::from_xyz(20.0, 0.0, 21.0),
        ));
        press_r(&mut app);
        assert_eq!(carried(&app), [prop(row)]);
        assert!(app.world().resource::<PlacedProps>().placed().is_empty());
    }

    #[test]
    // A prop left in the hangar's locker is away from its baked spot: R
    // finds nothing to take there.
    fn a_stashed_prop_cannot_be_taken_again_from_its_baked_spot() {
        let mut app = app();
        let row = rows_of(Weight::Small, 1)[0];
        lay(&mut app, row, Vec3::new(0.0, 0.0, 1.2));
        *app.world_mut()
            .resource_mut::<crate::zone::locker::Stored>() = [prop(row)].into_iter().collect();
        press_r(&mut app);
        assert!(carried(&app).is_empty(), "stored, so not lying there");
    }

    fn stone_row() -> u16 {
        (0..dressing_row_count())
            .find(|&id| carryable(id).is_some_and(|(prop, _)| prop == ZoneProp::CairnStone))
            .expect("the bake lays cairn stones")
    }

    #[test]
    // A stone with the pointer beyond a step lands on the aim marker's point,
    // held to RANGE; a boot, or a pointer within a step, is put 1 m ahead.
    fn a_stone_is_thrown_to_the_pointer_within_range() {
        let terrain = Terrain::new();
        let feet = Vec3::new(40.0, terrain.mesh_height_at(Vec2::new(40.0, -20.0)), -20.0);
        let facing = Vec3::Z;
        let aim_at = |metres: f32| {
            let at = feet.xz() + Vec2::X * metres;
            at.extend(terrain.mesh_height_at(at)).xzy()
        };
        let (at, yaw) = put_spot(&terrain, feet, Some(aim_at(8.0)), facing, true);
        assert!(at.distance(feet.xz() + Vec2::X * 8.0) < 1e-4, "{at}");
        assert!((yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        let (far, _) = put_spot(&terrain, feet, Some(aim_at(30.0)), facing, true);
        assert!((far.distance(feet.xz()) - crate::zone::nuts::RANGE).abs() < 1e-3);
        let (boot, _) = put_spot(&terrain, feet, Some(aim_at(8.0)), facing, false);
        assert!(boot.distance(feet.xz() + Vec2::X * PUT_AHEAD) < 1e-4);
        let (near, _) = put_spot(&terrain, feet, Some(aim_at(0.5)), facing, true);
        assert!(near.distance(feet.xz() + Vec2::X * PUT_AHEAD) < 1e-4);
    }

    #[test]
    // Only a stone, with the pointer beyond a step, flies; anything else is
    // put down ahead.
    fn only_a_stone_with_the_pointer_beyond_a_step_is_thrown() {
        let feet = Vec3::new(3.0, 1.0, 4.0);
        let aim = |metres: f32| Some(feet + Vec3::X * metres);
        assert!(throws_stone(feet, aim(8.0), true));
        assert!(!throws_stone(feet, aim(8.0), false), "a boot");
        assert!(
            !throws_stone(feet, aim(PUT_AHEAD - 0.1), true),
            "within a step"
        );
        assert!(!throws_stone(feet, None, true), "no pointer on the ground");
    }

    #[test]
    // R with a stone in hand frees its slot and lays it down as a marker
    // that sets nothing off; only a stone counts as thrown.
    fn throwing_a_stone_frees_the_slot_and_marks_it() {
        let mut app = app();
        let row = stone_row();
        assert!(
            app.world_mut()
                .resource_mut::<Inventory>()
                .take(prop(row), false)
                .is_ok()
        );
        assert!(holds_stone(app.world().resource::<Inventory>()));
        press_r(&mut app);
        assert!(carried(&app).is_empty(), "slot freed");
        assert!(app.world().resource::<PlacedProps>().contains(row));
        assert!(!holds_stone(app.world().resource::<Inventory>()));
        // No pointer on the ground here, so the stone is put ahead, not thrown.
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<StoneThrown>>()
                .drain()
                .count(),
            0,
            "no flight for a stone put down"
        );
        let boot = rows_of(Weight::Small, dressing_row_count().into())
            .into_iter()
            .find(|&id| carryable(id).is_some_and(|(prop, _)| prop != ZoneProp::CairnStone))
            .expect("a small prop that is no stone");
        let mut inventory = Inventory::default();
        assert!(inventory.take(prop(boot), false).is_ok());
        assert!(!holds_stone(&inventory));
    }

    #[test]
    // A thrown stone's flight starts at the hand and lands on ground, or on
    // water where the point is deep; a stone put down makes none.
    fn a_thrown_stone_flies_from_the_hand_onto_ground_or_water() {
        let terrain = Terrain::new();
        let feet = Vec3::new(40.0, 2.0, -20.0);
        let aim = Some(feet + Vec3::X * 8.0);
        let grid = || {
            (-1500..1500)
                .step_by(20)
                .flat_map(|x| (-1500..1500).step_by(20).map(move |z| (x, z)))
                .map(|(x, z)| Vec2::new(x as f32, z as f32))
        };
        let wet = grid()
            .find(|at| terrain.water_depth_at(at.x, at.y) > 0.5)
            .expect("water on the map");
        let dry = grid()
            .find(|at| terrain.water_depth_at(at.x, at.y) == 0.0)
            .expect("dry ground on the map");
        let flight = |at| stone_thrown(&terrain, 7, feet, aim, true, at).expect("a throw");
        assert_eq!(flight(dry).from, feet + Vec3::Y * HAND_HEIGHT);
        assert_eq!(flight(dry).row, 7);
        assert_eq!(flight(dry).on, Landing::Ground);
        assert_eq!(flight(wet).on, Landing::Water);
        assert!(stone_thrown(&terrain, 7, feet, aim, false, dry).is_none());
        assert!(stone_thrown(&terrain, 7, feet, None, true, dry).is_none());
    }

    /// A bald centred `at` metres in front of the stalker at the origin.
    fn bald_ahead(app: &mut App, ahead: f32) -> Entity {
        app.world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::MosquitoBald, 4),
                GlobalTransform::from_translation(Vec3::new(0.0, 0.0, ahead)),
            ))
            .id()
    }

    #[test]
    // map-find-tests: a prop put down (R) on an anomaly's ground gives it away.
    fn a_prop_put_down_in_an_anomaly_finds_it() {
        let mut app = app();
        let row = rows_of(Weight::Small, 1)[0];
        assert!(
            app.world_mut()
                .resource_mut::<Inventory>()
                .take(prop(row), false)
                .is_ok()
        );
        let bald = bald_ahead(&mut app, PUT_AHEAD);
        let far = bald_ahead(&mut app, 50.0);
        press_r(&mut app);
        assert!(app.world().get::<Found>(bald).is_some());
        assert!(app.world().get::<Found>(far).is_none());
    }

    #[test]
    // A big prop needs a helper, a full small slot refuses: the same lines
    // as an artifact.
    fn props_keep_the_slot_and_helper_rules() {
        let mut app = app();
        let canister = rows_of(Weight::Big, 1)[0];
        lay(&mut app, canister, Vec3::new(0.5, 0.0, 0.0));
        press_r(&mut app);
        let reasons: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<PickupRefused>>()
            .drain()
            .map(|refused| refused.reason)
            .collect();
        assert_eq!(reasons, [crate::zone::inventory::Refusal::NeedsHelper]);
        assert!(carried(&app).is_empty());
        app.world_mut().spawn((
            Helper,
            GlobalTransform::from_xyz(HELPER_REACH - 1.0, 0.0, 0.0),
        ));
        press_r(&mut app);
        assert_eq!(carried(&app), [prop(canister)], "lifted with a helper");
    }

    #[test]
    fn a_full_stalker_cannot_take_another_small_prop() {
        let mut app = app();
        let rows = rows_of(Weight::Small, SMALL_SLOTS + 1);
        let full: Inventory = rows[..SMALL_SLOTS].iter().map(|&row| prop(row)).collect();
        app.insert_resource(full);
        lay(&mut app, rows[SMALL_SLOTS], Vec3::new(0.5, 0.0, 0.0));
        press_r(&mut app);
        assert_eq!(carried(&app).len(), SMALL_SLOTS);
        let told = app
            .world_mut()
            .resource_mut::<Messages<PickupRefused>>()
            .drain()
            .count();
        assert_eq!(told, 1, "told why");
    }

    #[test]
    // Past the cap the oldest goes home; a moved one is not counted twice;
    // what is no carryable prop is not placed.
    fn the_placed_list_is_capped_oldest_out() {
        let rows = rows_of(Weight::Small, 2);
        let mut placed = PlacedProps::default();
        for n in 0..=MAX_PLACED {
            let mark = Placed {
                row: rows[n % 2],
                at: Vec2::new(n as f32, 0.0),
                yaw: 0.0,
            };
            assert!(placed.put(mark));
        }
        assert_eq!(
            placed.placed().len(),
            2,
            "each row lies once, where put last"
        );
        assert_eq!(placed.placed()[1].at.x, MAX_PLACED as f32);
        let many = rows_of(Weight::Small, MAX_PLACED + 3);
        let full: PlacedProps = many
            .iter()
            .map(|&row| Placed {
                row,
                at: Vec2::ZERO,
                yaw: 0.0,
            })
            .collect();
        assert_eq!(full.placed().len(), MAX_PLACED);
        assert!(!full.contains(many[0]), "the oldest went home");
        assert!(full.contains(many[MAX_PLACED + 2]));
        let fixed = (0..dressing_row_count())
            .find(|&id| carryable(id).is_none())
            .expect("fixed dressing");
        let mark = |row| Placed {
            row,
            at: Vec2::ZERO,
            yaw: 0.0,
        };
        assert!(!PlacedProps::default().put(mark(fixed)));
        assert!(!PlacedProps::default().put(Placed {
            at: Vec2::NAN,
            ..mark(rows[0])
        }));
    }

    #[test]
    fn a_prop_goes_down_toward_the_pointer_or_ahead() {
        let feet = Vec3::new(5.0, 2.0, 5.0);
        let (at, _) = put_spot(
            &Terrain::new(),
            feet,
            Some(Vec3::new(5.0, 0.0, -10.0)),
            Vec3::Z,
            false,
        );
        assert!(
            at.distance(Vec2::new(5.0, 4.0)) < 1e-4,
            "toward the pointer"
        );
        let (at, yaw) = put_spot(&Terrain::new(), feet, None, Vec3::X, false);
        assert!(at.distance(Vec2::new(6.0, 5.0)) < 1e-4, "ahead");
        assert!((yaw - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        let (at, _) = put_spot(&Terrain::new(), feet, Some(feet), Vec3::ZERO, false);
        assert!(
            at.is_finite(),
            "a pointer on the feet still puts it somewhere"
        );
    }
}
