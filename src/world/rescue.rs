//! The yard's rescue helicopter and its pad, east of the hangar. It waits on
//! the pad until sent. Standing by it, the stalker picks what to fetch out of
//! the Zone (for now their car, wherever it is stuck); out in the Zone on
//! Institute business, having come in through the Institute's gate rather
//! than the crawl hole, they can call it to fly them out. It flies like the
//! Institute's helicopters (`helicopters.rs`): out to a hover over the load,
//! where it lowers its winch cable and lifts. A car is carried home on the
//! cable and set down beside the pad; the stalker is winched aboard and flown
//! home. Then it lands on its pad and spins down. The pad's lights are in
//! `rescue/lights.rs`.

mod lights;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::assets;
use crate::player::vehicle::{Driving, Seat, Vehicle};
use crate::player::{Locomotion, MoveOrder, Player, Respawn};

use super::WorldRoot;
use super::collision::{Collider, Pillar};
use super::cordon::in_zone;
use super::footing::{Footing, Underfoot};
use super::helicopters::{Helicopter, Phase, attach_rotors};
use super::places::{Describe, Place};
use super::terrain::{BASE, Terrain};
use super::turrets::Trespasser;

pub(super) use lights::flash_pad_beacons;

/// The pad's middle: east of the hangar, between its wall and the yard's,
/// clear of the driveway to the gate and of the row of parked machines.
pub(crate) const PAD: Vec2 = Vec2::new(BASE.0 + 35.0, BASE.1 + 18.0);
/// The pad's side, in meters: room around the 21 m rotor.
const PAD_SIDE: f32 = 26.0;
/// The slab's top over the highest ground under it, and its depth under the
/// lowest, so no edge shows a gap.
const PAD_LIFT: f32 = 0.03;
const PAD_FOOTING: f32 = 0.1;
/// Meters per model unit: a 19 m fuselage under a 21 m rotor.
const SCALE: f32 = 22.0;
/// It stands on its pad nose to the north, toward the yard's gate.
const PAD_YAW: f32 = 0.0;
/// Its cruise over the pad, and its hover over the ground at a pickup or drop.
const CRUISE: f32 = 45.0;
const HOVER: f32 = 22.0;
/// The winch's hook under its belly, over the airframe's origin.
const HOOK: f32 = 0.6;
/// The cable a car hangs on in flight, and the winch's speed in m/s.
const SLING: f32 = 6.0;
const WINCH: f32 = 3.0;
/// How fast a load swinging in from the side settles under the hook, per second.
const SETTLE: f32 = 1.5;
/// Where it sets a car down: north of the pad, short of the yard's wall.
const DROP: Vec2 = Vec2::new(PAD.x, PAD.y + 28.0);
/// Where the stalker steps out: off the pad's south edge, clear of the rotor.
const STEP_OUT: Vec2 = Vec2::new(PAD.x, PAD.y - PAD_SIDE / 2.0 - 4.0);
/// The stalker's height: the harness takes them under the arms.
const STALKER_TOP: f32 = 1.7;
/// Where the stalker rides, over the airframe's origin.
const CABIN: f32 = 1.2;
/// A car's resting height over the ground.
const PARKED: f32 = 0.035;
/// How near the helicopter on its pad the stalker opens its menu.
const MENU_REACH: f32 = 16.0;
/// How near under the hook the stalker must stand to be winched up, and how
/// far they may walk off before it flies after them.
const WINCH_REACH: f32 = 8.0;
const FOLLOW: f32 = 60.0;
/// The menu's option keys, in order.
const OPTION_KEYS: [KeyCode; 9] = [
    KeyCode::Digit1,
    KeyCode::Digit2,
    KeyCode::Digit3,
    KeyCode::Digit4,
    KeyCode::Digit5,
    KeyCode::Digit6,
    KeyCode::Digit7,
    KeyCode::Digit8,
    KeyCode::Digit9,
];
const COLLISION: &[Pillar] = include!("pillars/rescue_helicopter.rs");

/// The rescue helicopter, and the errand it is on.
#[derive(Component, Default)]
pub(super) struct RescueHelicopter {
    mission: Option<Mission>,
}

#[derive(Clone, Copy, Debug)]
struct Mission {
    load: Entity,
    /// The stalker, winched aboard, or a vehicle, carried on the cable.
    stalker: bool,
    stage: Stage,
    /// Cable paid out under the hook, in meters.
    cable: f32,
    /// The load's offset from under the hook, closing as it rises.
    swing: Vec2,
}

/// A mission's stages, in order.
#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
enum Stage {
    Outbound,
    /// Paying the cable out to the load (or the ground, until the stalker comes).
    Lowering,
    Lifting,
    Carrying,
    SettingDown,
    Reeling,
    Returning,
}

impl Mission {
    fn new(load: Entity, stalker: bool) -> Self {
        Self {
            load,
            stalker,
            stage: Stage::Outbound,
            cable: 0.0,
            swing: Vec2::ZERO,
        }
    }

    fn errand(&self) -> Errand {
        match self.stage {
            Stage::Outbound => Errand::FlyingOut,
            Stage::Lowering | Stage::Lifting => Errand::Winching,
            Stage::Carrying | Stage::Returning => Errand::FlyingHome,
            Stage::SettingDown | Stage::Reeling => Errand::SettingDown,
        }
    }

    /// Where the load hangs on the cable under `hook`, `top` meters tall.
    fn hang(&self, hook: Vec3, top: f32) -> Vec3 {
        (hook.xz() + self.swing)
            .extend(hook.y - self.cable - top)
            .xzy()
    }
}

/// What the rescue helicopter is doing, for the HUD.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Errand {
    FlyingOut,
    Winching,
    FlyingHome,
    SettingDown,
}

/// Something the helicopter can lift out of the Zone.
#[derive(Component)]
pub(crate) struct Recoverable;

/// Hanging under the rescue helicopter or riding in it: its own movement
/// leaves it alone.
#[derive(Component)]
pub(crate) struct Slung;

/// The winch cable under the rescue helicopter.
#[derive(Component)]
pub(super) struct Cable;

/// What the rescue helicopter offers the stalker this frame, for the HUD.
#[derive(Resource, Default)]
pub(crate) struct RescueMenu {
    /// The stalker stands by it on its pad: its menu shows.
    pub(crate) open: bool,
    /// What it can fetch, numbered from 1 in the menu: each thing's place.
    pub(crate) options: Vec<(Entity, Place)>,
    /// The stalker may call it to fly them out.
    pub(crate) can_call: bool,
    pub(crate) errand: Option<Errand>,
}

/// Whether `at` lies on the helipad.
pub(crate) fn on_pad(at: Vec2) -> bool {
    (at - PAD).abs().max_element() <= PAD_SIDE / 2.0
}

/// Out in the Zone on Institute business: in it, and not through the crawl hole.
fn on_institute_business(at: Vec2, trespassing: bool) -> bool {
    in_zone(at) && !trespassing
}

/// Where a car it fetched stands once set down.
pub(crate) fn drop_spot(terrain: &Terrain) -> Vec3 {
    DROP.extend(terrain.height_at(DROP.x, DROP.y) + PARKED)
        .xzy()
}

/// Where the stalker stands after it flies them home.
pub(crate) fn landing_spot(terrain: &Terrain) -> Vec3 {
    STEP_OUT
        .extend(terrain.height_at(STEP_OUT.x, STEP_OUT.y))
        .xzy()
}

fn hover_over(terrain: &Terrain, at: Vec2) -> Vec3 {
    at.extend(terrain.mesh_height_at(at) + HOVER).xzy()
}

/// The lowest and highest rendered ground under the pad.
fn ground_under_pad(terrain: &Terrain) -> (f32, f32) {
    let steps = 8;
    (0..=steps)
        .flat_map(|i| (0..=steps).map(move |j| (i, j)))
        .map(|(i, j)| {
            let offset = Vec2::new(i as f32, j as f32) / steps as f32 - 0.5;
            terrain.mesh_height_at(PAD + offset * PAD_SIDE)
        })
        .fold((f32::INFINITY, f32::NEG_INFINITY), |(low, high), h| {
            (low.min(h), high.max(h))
        })
}

pub(super) fn spawn_rescue(
    mut commands: Commands,
    server: Res<AssetServer>,
    terrain: Res<Terrain>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let (low, high) = ground_under_pad(&terrain);
    let top = high + PAD_LIFT;
    let depth = top - low + PAD_FOOTING;
    // Tangents for the plates' normal map: the slab is a primitive, built here.
    let slab = Mesh::from(Cuboid::new(PAD_SIDE, depth, PAD_SIDE))
        .with_generated_tangents()
        .expect("a cuboid has normals and UVs");
    let surface = assets::load_repeating(&server, assets::HELIPAD_SURFACE, false);
    commands.spawn((
        Name::new("Helipad"),
        WorldRoot,
        Mesh3d(meshes.add(slab)),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color_texture: Some(assets::load_repeating(
                &server,
                assets::HELIPAD_ALBEDO,
                true,
            )),
            normal_map_texture: Some(assets::load_repeating(
                &server,
                assets::HELIPAD_NORMAL,
                false,
            )),
            metallic_roughness_texture: Some(surface.clone()),
            occlusion_texture: Some(surface),
            perceptual_roughness: 1.0,
            metallic: 1.0,
            ..default()
        })),
        Transform::from_xyz(PAD.x, top - depth / 2.0, PAD.y),
        NotShadowCaster,
    ));
    lights::spawn_pad_lights(&mut commands, &mut meshes, &mut materials, top);

    let pad = PAD.extend(top).xzy();
    let helicopter = Helicopter::on_call(pad, PAD_YAW, top + CRUISE);
    commands
        .spawn((
            Name::new("Rescue helicopter"),
            Transform::from_translation(pad)
                .with_rotation(helicopter.pose())
                .with_scale(Vec3::splat(SCALE)),
            helicopter,
            RescueHelicopter::default(),
            Collider(COLLISION),
            Underfoot(Footing::Metal),
            Describe {
                place: Place::RescueHelicopter,
                radius: 0.45 * SCALE,
                height: 0.3 * SCALE,
            },
            WorldRoot,
            WorldAssetRoot(assets::load_vehicle_scene(
                &server,
                assets::RESCUE_HELICOPTER,
            )),
        ))
        .observe(attach_rotors);
    commands.spawn((
        Cable,
        WorldRoot,
        Mesh3d(meshes.add(Cylinder::new(0.05, 1.0))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.1, 0.1, 0.1),
            perceptual_roughness: 0.45,
            metallic: 0.9,
            ..default()
        })),
        Transform::default(),
        Visibility::Hidden,
    ));
}

/// The stalker: on foot or at the wheel, through the crawl hole or not.
type Stalker<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        Option<&'static Driving>,
        Has<Trespasser>,
        Has<Slung>,
    ),
    With<Player>,
>;

/// Fills the HUD's [`RescueMenu`] and sends the helicopter on the errand the
/// stalker picks: a number key by its pad, H out in the Zone.
pub(super) fn offer_rescue(
    keys: Res<ButtonInput<KeyCode>>,
    terrain: Res<Terrain>,
    mut menu: ResMut<RescueMenu>,
    mut helicopters: Query<(&mut Helicopter, &mut RescueHelicopter)>,
    stalkers: Stalker,
    recoverables: Query<(Entity, &Transform, &Describe), With<Recoverable>>,
) {
    let (Ok((mut helicopter, mut rescue)), Ok((stalker, feet, driving, trespassing, slung))) =
        (helicopters.single_mut(), stalkers.single())
    else {
        *menu = RescueMenu::default();
        return;
    };
    let at = feet.translation.xz();
    let idle = rescue.mission.is_none() && helicopter.phase() == Phase::Landed;
    let on_foot = driving.is_none() && !slung;
    menu.open = idle && on_foot && at.distance(helicopter.at.xz()) < MENU_REACH;
    menu.can_call = idle && on_foot && on_institute_business(at, trespassing);
    menu.options.clear();
    if menu.open {
        menu.options.extend(
            recoverables
                .iter()
                .filter(|(_, pose, _)| in_zone(pose.translation.xz()))
                .map(|(entity, _, describe)| (entity, describe.place)),
        );
    }
    let picked = OPTION_KEYS
        .iter()
        .position(|&key| keys.just_pressed(key))
        .and_then(|i| menu.options.get(i))
        .and_then(|&(entity, _)| recoverables.get(entity).ok())
        .map(|(entity, pose, _)| (Mission::new(entity, false), pose.translation.xz()));
    let called = (menu.can_call && keys.just_pressed(KeyCode::KeyH))
        .then_some((Mission::new(stalker, true), at));
    if let Some((mission, spot)) = picked.or(called) {
        rescue.mission = Some(mission);
        helicopter.fly_to(hover_over(&terrain, spot));
        menu.open = false;
        menu.can_call = false;
    }
    menu.errand = rescue.mission.as_ref().map(Mission::errand);
}

/// What the helicopter may lift: the stalker or a vehicle.
type Loads<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Transform,
        &'static mut Visibility,
        Option<&'static mut Seat>,
        Option<&'static mut Vehicle>,
        Option<&'static mut Locomotion>,
        Option<&'static mut MoveOrder>,
    ),
    (Without<Helicopter>, Without<Cable>),
>;

/// Flies the rescue helicopter's errand once `fly_helicopters` has moved it:
/// works the winch over the load, carries it and sets it down, and pays the
/// cable out under the hook.
pub(super) fn run_rescue(
    mut commands: Commands,
    (time, terrain): (Res<Time>, Res<Terrain>),
    mut respawns: MessageReader<Respawn>,
    mut helicopters: Query<(&mut Helicopter, &mut RescueHelicopter)>,
    mut loads: Loads,
    drivers: Query<(Entity, &Driving), With<Player>>,
    mut cables: Query<(&mut Transform, &mut Visibility), With<Cable>>,
) {
    let Ok((mut helicopter, mut rescue)) = helicopters.single_mut() else {
        return;
    };
    // The stalker it came for died and woke at base: the errand is off, and
    // they are no longer its to hold or hide.
    let respawned = respawns.read().count() > 0;
    if let Some(mission) = rescue
        .mission
        .filter(|mission| mission.stalker && respawned)
    {
        if let Ok((_, mut visibility, ..)) = loads.get_mut(mission.load) {
            *visibility = Visibility::Inherited;
        }
        commands.entity(mission.load).remove::<Slung>();
        helicopter.fly_home();
        rescue.mission = None;
    }
    let hook = helicopter.at + Vec3::Y * HOOK;
    let mut cable = 0.0;
    if let Some(mut mission) = rescue.mission {
        // Someone drives the car, or the stalker to be fetched took the wheel.
        let driven = drivers
            .iter()
            .any(|(driver, driving)| driving.0 == mission.load || driver == mission.load);
        rescue.mission = match loads.get_mut(mission.load) {
            Ok(load) if !driven || mission.stage > Stage::Lowering => {
                let step = Step {
                    dt: time.delta_secs(),
                    hook,
                    terrain: &terrain,
                };
                let done = step.advance(&mut mission, &mut helicopter, load, &mut commands);
                cable = mission.cable;
                (!done).then_some(mission)
            }
            // The load is gone or the stalker drove it off: called off.
            _ => {
                helicopter.fly_home();
                None
            }
        };
    }
    if let Ok((mut pose, mut visibility)) = cables.single_mut() {
        *visibility = if cable > 0.05 {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
        pose.translation = hook - Vec3::Y * cable / 2.0;
        pose.scale = Vec3::new(1.0, cable.max(0.01), 1.0);
    }
}

type Load<'a> = (
    Mut<'a, Transform>,
    Mut<'a, Visibility>,
    Option<Mut<'a, Seat>>,
    Option<Mut<'a, Vehicle>>,
    Option<Mut<'a, Locomotion>>,
    Option<Mut<'a, MoveOrder>>,
);

/// One frame of a mission.
struct Step<'a> {
    dt: f32,
    hook: Vec3,
    terrain: &'a Terrain,
}

impl Step<'_> {
    /// Advances `mission` a frame; true once it is over.
    fn advance(
        &self,
        mission: &mut Mission,
        helicopter: &mut Helicopter,
        load: Load,
        commands: &mut Commands,
    ) -> bool {
        let (mut pose, mut visibility, mut seat, mut vehicle, mut locomotion, mut order) = load;
        let top = match &seat {
            Some(seat) if !mission.stalker => 2.0 * seat.half_hull().y,
            _ => STALKER_TOP,
        };
        let at = pose.translation.xz();
        match mission.stage {
            Stage::Outbound if helicopter.phase() == Phase::Hover => {
                mission.stage = Stage::Lowering;
            }
            Stage::Outbound => {}
            Stage::Lowering => {
                let under = self.hook.xz();
                if mission.stalker && !in_zone(at) {
                    helicopter.fly_home();
                    return true;
                }
                if at.distance(under) > if mission.stalker { FOLLOW } else { WINCH_REACH } {
                    if !mission.stalker {
                        helicopter.fly_home();
                        return true;
                    }
                    // The stalker walked off: it reels in and flies after them.
                    *mission = Mission::new(mission.load, true);
                    helicopter.fly_to(hover_over(self.terrain, at));
                    return false;
                }
                let near = at.distance(under) < WINCH_REACH;
                let bottom = if near {
                    pose.translation.y + top
                } else {
                    self.terrain.mesh_height_at(under)
                };
                let reach = self.hook.y - bottom;
                mission.cable = (mission.cable + WINCH * self.dt).min(reach);
                if near && mission.cable >= reach - 0.01 {
                    mission.stage = Stage::Lifting;
                    mission.swing = at - under;
                    commands.entity(mission.load).insert(Slung);
                    if let Some(seat) = seat.as_mut() {
                        seat.open = false;
                    }
                    if let Some(vehicle) = vehicle.as_mut() {
                        vehicle.park();
                    }
                    if let Some(locomotion) = locomotion.as_mut() {
                        locomotion.stand_still();
                    }
                    if let Some(order) = order.as_mut() {
                        order.cancel();
                    }
                }
            }
            Stage::Lifting => {
                let stop = if mission.stalker { 0.0 } else { SLING };
                mission.cable = (mission.cable - WINCH * self.dt).max(stop);
                mission.swing *= (-SETTLE * self.dt).exp();
                pose.translation = mission.hang(self.hook, top);
                if mission.cable <= stop {
                    mission.swing = Vec2::ZERO;
                    if mission.stalker {
                        *visibility = Visibility::Hidden;
                        mission.stage = Stage::Returning;
                        helicopter.fly_home();
                    } else {
                        mission.stage = Stage::Carrying;
                        helicopter.fly_to(hover_over(self.terrain, DROP));
                    }
                }
            }
            Stage::Carrying => {
                pose.translation = mission.hang(self.hook, top);
                if helicopter.phase() == Phase::Hover {
                    mission.stage = Stage::SettingDown;
                }
            }
            Stage::SettingDown => {
                mission.cable += WINCH * self.dt;
                pose.translation = mission.hang(self.hook, top);
                let floor = self.terrain.height_at(at.x, at.y) + PARKED;
                if pose.translation.y <= floor {
                    pose.translation.y = floor;
                    mission.cable = self.hook.y - floor - top;
                    commands.entity(mission.load).remove::<Slung>();
                    if let Some(seat) = seat.as_mut() {
                        seat.open = true;
                    }
                    mission.stage = Stage::Reeling;
                }
            }
            Stage::Reeling => {
                mission.cable = (mission.cable - WINCH * self.dt).max(0.0);
                if mission.cable <= 0.0 {
                    mission.stage = Stage::Returning;
                    helicopter.fly_home();
                }
            }
            Stage::Returning => {
                let landed = matches!(helicopter.phase(), Phase::SpinDown | Phase::Landed);
                if !mission.stalker {
                    return landed;
                }
                if !landed {
                    pose.translation = helicopter.at + Vec3::Y * CABIN;
                    return false;
                }
                pose.translation = landing_spot(self.terrain);
                *visibility = Visibility::Inherited;
                if let Some(locomotion) = locomotion.as_mut() {
                    locomotion.stand_still();
                }
                commands.entity(mission.load).remove::<Slung>();
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::world::cordon::PERIMETER_X;
    use crate::world::helicopters::fly_helicopters;

    /// The rescue systems on a bare world: the helicopter on its pad, the
    /// stalker at `stalker` and the car at `car`.
    struct Yard {
        app: App,
        helicopter: Entity,
        stalker: Entity,
        car: Entity,
    }

    impl Yard {
        fn new(stalker: Vec2, car: Vec2) -> Self {
            let terrain = Terrain::new();
            let mut app = App::new();
            app.insert_resource(Time::<()>::default())
                .insert_resource(terrain.clone())
                .add_message::<Respawn>()
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<RescueMenu>()
                .add_systems(Update, (offer_rescue, fly_helicopters, run_rescue).chain());
            let ground = |at: Vec2| at.extend(terrain.height_at(at.x, at.y)).xzy();
            let pad = ground(PAD) + Vec3::Y * PAD_LIFT;
            let world = app.world_mut();
            let helicopter = world
                .spawn((
                    Helicopter::on_call(pad, PAD_YAW, pad.y + CRUISE),
                    RescueHelicopter::default(),
                    Transform::from_translation(pad),
                ))
                .id();
            world.spawn((Cable, Transform::default(), Visibility::Hidden));
            let stalker = world
                .spawn((
                    Player::default(),
                    Transform::from_translation(ground(stalker)),
                ))
                .id();
            let car = world
                .spawn((
                    Recoverable,
                    Seat::CAR,
                    Vehicle::default(),
                    Describe {
                        place: Place::Vehicle,
                        radius: 2.4,
                        height: 2.6,
                    },
                    Transform::from_translation(ground(car) + Vec3::Y * PARKED),
                    Visibility::default(),
                ))
                .id();
            Self {
                app,
                helicopter,
                stalker,
                car,
            }
        }

        fn press(&mut self, key: KeyCode) {
            let mut keys = self.app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release_all();
            keys.clear();
            keys.press(key);
        }

        fn step(&mut self) {
            self.app
                .world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(50));
            self.app.update();
            self.app
                .world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
        }

        fn menu(&self) -> &RescueMenu {
            self.app.world().resource::<RescueMenu>()
        }

        fn at(&self, entity: Entity) -> Vec3 {
            self.app
                .world()
                .get::<Transform>(entity)
                .expect("spawned")
                .translation
        }

        fn mission(&self) -> Option<Mission> {
            self.app
                .world()
                .get::<RescueHelicopter>(self.helicopter)
                .and_then(|rescue| rescue.mission)
        }

        /// Steps until the mission is over and the helicopter is down on its pad.
        fn fly_out(&mut self) -> Vec<Vec3> {
            let mut car = Vec::new();
            for _ in 0..60_000 {
                self.step();
                car.push(self.at(self.car));
                let landed = self
                    .app
                    .world()
                    .get::<Helicopter>(self.helicopter)
                    .is_some_and(|helicopter| helicopter.phase() == Phase::Landed);
                if landed && self.mission().is_none() {
                    return car;
                }
            }
            panic!("still out: {:?}", self.mission());
        }
    }

    const IN_ZONE: Vec2 = Vec2::new(PERIMETER_X - 90.0, -60.0);
    const BESIDE_PAD: Vec2 = Vec2::new(PAD.x - 10.0, PAD.y);

    #[test]
    fn the_pad_lies_inside_the_yard_clear_of_the_hangar_and_driveway() {
        use crate::world::cordon::inside_yard;
        let half = PAD_SIDE / 2.0;
        for corner in [Vec2::new(-1.0, -1.0), Vec2::new(1.0, 1.0)] {
            assert!(inside_yard(PAD + corner * half), "{corner}");
        }
        // The hangar's east wall stands 17 m east of BASE, the gate's lane at x 839.
        assert!(PAD.x - half > BASE.0 + 17.0 + 3.0);
        assert!(inside_yard(DROP) && !on_pad(DROP));
        assert!(inside_yard(STEP_OUT) && !on_pad(STEP_OUT));
        assert!(DROP.distance(PAD) > HOVER);
    }

    #[test]
    fn its_menu_offers_the_car_only_while_it_is_in_the_zone() {
        let mut yard = Yard::new(BESIDE_PAD, IN_ZONE);
        yard.step();
        let menu = yard.menu();
        assert!(menu.open && !menu.can_call);
        assert_eq!(menu.options, vec![(yard.car, Place::Vehicle)]);

        let mut yard = Yard::new(BESIDE_PAD, DROP);
        yard.step();
        assert!(yard.menu().open && yard.menu().options.is_empty());

        let mut far = Yard::new(PAD + Vec2::Y * (MENU_REACH + 30.0), IN_ZONE);
        far.step();
        assert!(!far.menu().open && far.menu().options.is_empty());
    }

    #[test]
    fn only_a_stalker_on_institute_business_may_call_it() {
        assert!(on_institute_business(IN_ZONE, false));
        assert!(
            !on_institute_business(IN_ZONE, true),
            "through the crawl hole"
        );
        assert!(!on_institute_business(BESIDE_PAD, false), "in Harmont");

        let mut yard = Yard::new(IN_ZONE, DROP);
        yard.app
            .world_mut()
            .entity_mut(yard.stalker)
            .insert(Trespasser);
        yard.step();
        assert!(!yard.menu().can_call);
        yard.app
            .world_mut()
            .entity_mut(yard.stalker)
            .remove::<Trespasser>();
        yard.step();
        assert!(yard.menu().can_call && !yard.menu().open);
    }

    #[test]
    fn it_fetches_the_car_out_of_the_zone_and_sets_it_down_by_the_pad() {
        let mut yard = Yard::new(BESIDE_PAD, IN_ZONE);
        yard.step();
        yard.press(KeyCode::Digit1);
        yard.step();
        assert_eq!(yard.menu().errand, Some(Errand::FlyingOut));
        let track = yard.fly_out();

        let terrain = Terrain::new();
        let set_down = yard.at(yard.car);
        assert!(set_down.xz().distance(DROP) < 0.5, "{set_down}");
        assert!(
            (set_down.y - drop_spot(&terrain).y).abs() < 0.05,
            "{set_down}"
        );
        assert!(yard.app.world().get::<Slung>(yard.car).is_none());
        assert!(
            yard.app
                .world()
                .get::<Seat>(yard.car)
                .is_some_and(|seat| seat.open)
        );
        // It hung on the cable all the way home, well over the ground.
        let flown = track.iter().filter(|at| !in_zone(at.xz())).count();
        assert!(flown > 0);
        let lowest_over_wall = track
            .iter()
            .filter(|at| (at.x - PERIMETER_X).abs() < 10.0)
            .map(|at| at.y - terrain.height_at(at.x, at.z))
            .fold(f32::INFINITY, f32::min);
        assert!(lowest_over_wall > 10.0, "{lowest_over_wall}");
        let home = yard.at(yard.helicopter);
        assert!(home.xz().distance(PAD) < 0.01, "{home}");
    }

    #[test]
    fn called_out_in_the_zone_it_winches_the_stalker_up_and_flies_them_home() {
        let mut yard = Yard::new(IN_ZONE, DROP);
        yard.step();
        yard.press(KeyCode::KeyH);
        yard.step();
        assert!(yard.mission().is_some_and(|mission| mission.stalker));
        yard.fly_out();

        let terrain = Terrain::new();
        let home = yard.at(yard.stalker);
        assert!(home.distance(landing_spot(&terrain)) < 0.01, "{home}");
        let world = yard.app.world();
        assert!(world.get::<Slung>(yard.stalker).is_none());
        assert_eq!(
            world.get::<Visibility>(yard.stalker),
            Some(&Visibility::Inherited)
        );
    }

    #[test]
    fn a_stalker_who_dies_on_the_cable_is_let_go() {
        let mut yard = Yard::new(IN_ZONE, DROP);
        yard.step();
        yard.press(KeyCode::KeyH);
        for _ in 0..20_000 {
            yard.step();
            if yard.mission().is_some_and(|m| m.stage == Stage::Lifting) {
                break;
            }
        }
        assert!(yard.app.world().get::<Slung>(yard.stalker).is_some());
        yard.app.world_mut().write_message(Respawn);
        yard.step();
        assert!(yard.mission().is_none());
        assert!(yard.app.world().get::<Slung>(yard.stalker).is_none());
        let left = yard.at(yard.stalker);
        yard.fly_out();
        assert_eq!(yard.at(yard.stalker), left, "it no longer moves them");
    }

    #[test]
    fn it_turns_back_when_the_stalker_drives_off_in_the_car_it_came_for() {
        let mut yard = Yard::new(BESIDE_PAD, IN_ZONE);
        yard.step();
        yard.press(KeyCode::Digit1);
        yard.step();
        let car = yard.car;
        let parked = yard.at(car);
        yard.app
            .world_mut()
            .entity_mut(yard.stalker)
            .insert(Driving(car));
        yard.step();
        assert!(yard.mission().is_none());
        yard.fly_out();
        assert_eq!(yard.at(car), parked);
        assert!(yard.app.world().get::<Slung>(car).is_none());
    }
}
