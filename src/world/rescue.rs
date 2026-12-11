//! The yard's rescue helicopter and its pad, east of the hangar. It waits on
//! the pad until sent. Standing by it, the stalker picks what to fetch out of
//! the Zone (for now their car, wherever it is stuck); out in the Zone on
//! Institute business, having come in through the Institute's gate rather
//! than the crawl hole, they can call it to fly them out. It flies like the
//! Institute's helicopters (`helicopters.rs`): out to a hover over the load,
//! where it lowers its winch cable and lifts. A car is carried home on the
//! cable and set down beside the pad, with the stalker in it if they called
//! from its wheel; a stalker on foot is winched aboard and flown home. Then it lands on its pad and spins down. The pad's lights are in
//! `rescue/lights.rs`.

mod lights;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use gt_settings::{Actions, Bindings};

use crate::assets;
use crate::player::controls::{GameAction, consume_key};
use crate::player::vehicle::{Driving, Seat, Vehicle};
use crate::player::{Locomotion, MoveOrder, Player, Respawn};
use crate::save::SaveRestored;
use crate::states::Expedition;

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
/// How near under the hook the stalker must stand to be winched up.
const WINCH_REACH: f32 = 8.0;
/// How far the stalker (or the car they drive) may move from where it is
/// headed before it heads for where they are instead.
const RETARGET: f32 = 3.0;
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
    /// The stalker at the vehicle's wheel, carried home in it.
    crew: Option<Entity>,
    /// The car to fetch once the stalker is aboard: they called from its
    /// wheel and stepped out.
    then: Option<Entity>,
    /// The stalker riding in the cabin while it fetches their car.
    rider: Option<Entity>,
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
            crew: None,
            then: None,
            rider: None,
            stage: Stage::Outbound,
            cable: 0.0,
            swing: Vec2::ZERO,
        }
    }

    /// Fetching `car` with the stalker at its wheel.
    fn crewed(car: Entity, stalker: Entity) -> Self {
        Self {
            crew: Some(stalker),
            ..Self::new(car, false)
        }
    }

    /// Who it is after now that the stalker who called from the car's wheel
    /// has stepped out of it or back in, before the lift: the stalker first,
    /// then the car; or the car with them at its wheel. `driving` is what the
    /// stalker drives.
    fn regroup(self, driving: Option<Entity>) -> Self {
        if self.stage > Stage::Lowering {
            return self;
        }
        let keep = |next: Self| Self {
            stage: self.stage,
            cable: self.cable,
            ..next
        };
        match (self.crew, self.then) {
            (Some(crew), _) if driving != Some(self.load) => Self {
                then: Some(self.load),
                ..keep(Self::new(crew, true))
            },
            (_, Some(car)) if self.stalker && driving == Some(car) => {
                keep(Self::crewed(car, self.load))
            }
            _ => self,
        }
    }

    /// Whether it follows the load when it moves: the stalker, or the car
    /// they drive.
    fn follows(&self) -> bool {
        self.stalker || self.crew.is_some()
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

impl RescueMenu {
    /// At most one menu entry per selectable digit.
    pub(crate) const MAX_OPTIONS: usize = OPTION_KEYS.len();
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
    (With<Player>, Without<crate::player::ExclusiveAvatarPose>),
>;

/// Fills the HUD's [`RescueMenu`] and sends the helicopter on the errand the
/// stalker picks: a number key by its pad, H out in the Zone.
pub(super) fn offer_rescue(
    (mut keys, expedition): (ResMut<ButtonInput<KeyCode>>, Option<Res<State<Expedition>>>),
    (mut actions, bindings): (ResMut<Actions<GameAction>>, Res<Bindings<GameAction>>),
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
    // At the wheel of a car it can fetch, it lifts the car with them in it.
    let car = driving
        .map(|driving| driving.0)
        .filter(|car| recoverables.contains(*car));
    menu.open = idle && on_foot && at.distance(helicopter.at.xz()) < MENU_REACH;
    // Chapter 4's walk has no way home but its end.
    let walking = expedition.is_some_and(|state| *state.get() == Expedition::UnderWay);
    menu.can_call = idle
        && !slung
        && !walking
        && (on_foot || car.is_some())
        && on_institute_business(at, trespassing);
    menu.options.clear();
    if menu.open {
        menu.options.extend(
            recoverables
                .iter()
                .filter(|(_, pose, _)| in_zone(pose.translation.xz()))
                .map(|(entity, _, describe)| (entity, describe.place)),
        );
    }
    let picked = menu
        .options
        .iter()
        .zip(OPTION_KEYS)
        .find_map(|(&(entity, _), key)| {
            if !keys.just_pressed(key) {
                return None;
            }
            let (_, pose, _) = recoverables.get(entity).ok()?;
            // A displayed extraction option owns its digit for this press,
            // the rolls' included.
            keys.clear_just_pressed(key);
            consume_key(&mut actions, &bindings, key);
            Some((Mission::new(entity, false), pose.translation.xz()))
        });
    let called = (menu.can_call && actions.just_pressed(GameAction::Rescue)).then(|| {
        let mission = match car {
            Some(car) => Mission::crewed(car, stalker),
            None => Mission::new(stalker, true),
        };
        (mission, at)
    });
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
    (mut respawns, mut restores): (MessageReader<Respawn>, MessageReader<SaveRestored>),
    mut helicopters: Query<(&mut Helicopter, &mut RescueHelicopter)>,
    mut loads: Loads,
    drivers: Query<(Entity, &Driving), With<Player>>,
    mut cables: Query<(&mut Transform, &mut Visibility), With<Cable>>,
) {
    let Ok((mut helicopter, mut rescue)) = helicopters.single_mut() else {
        return;
    };
    let respawned = respawns.read().count() > 0;
    if restores.read().count() > 0 {
        call_off(&mut rescue, &mut helicopter, &mut loads, &mut commands);
    } else if respawned {
        let_go_on_respawn(&mut rescue, &mut helicopter, &mut loads, &mut commands);
    }
    let hook = helicopter.at + Vec3::Y * HOOK;
    let mut cable = 0.0;
    if let Some(mission) = rescue.mission {
        let stalker = mission.crew.unwrap_or(mission.load);
        let driving = drivers.get(stalker).ok().map(|(_, driving)| driving.0);
        let mut mission = mission.regroup(driving);
        // Someone else drives the car, or the stalker to be fetched took the wheel.
        let driven = drivers.iter().any(|(driver, driving)| {
            (driving.0 == mission.load && Some(driver) != mission.crew) || driver == mission.load
        });
        rescue.mission = match loads.get_mut(mission.load) {
            Ok(load) if !driven || mission.stage > Stage::Lowering => {
                let step = Step {
                    dt: time.delta_secs(),
                    hook,
                    terrain: &terrain,
                };
                let before = mission.stage;
                let done = step.advance(&mut mission, &mut helicopter, load, &mut commands);
                carry_crew(&mission, before, &mut loads, &mut commands);
                step.go_for_the_car(&mut mission, &mut helicopter, &loads);
                step.carry_rider(&mission, done, helicopter.at, &mut loads, &mut commands);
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

/// The stalker died and woke at base: whoever of them it holds is let go. An
/// errand for them is off; a car on the cable still comes home.
fn let_go_on_respawn(
    rescue: &mut RescueHelicopter,
    helicopter: &mut Helicopter,
    loads: &mut Loads,
    commands: &mut Commands,
) {
    // Riding in the car on the cable, or in the cabin while it fetches the car.
    if let Some(mission) = rescue.mission.as_mut() {
        for held in [mission.crew.take(), mission.rider.take()]
            .into_iter()
            .flatten()
        {
            let_go(held, loads, commands);
        }
    }
    if let Some(mission) = rescue.mission.filter(|mission| mission.stalker) {
        let_go(mission.load, loads, commands);
        helicopter.fly_home();
        rescue.mission = None;
    }
}

/// A save loaded in place: the errand is off, whatever it holds is let go
/// where the load put it, and it flies home.
fn call_off(
    rescue: &mut RescueHelicopter,
    helicopter: &mut Helicopter,
    loads: &mut Loads,
    commands: &mut Commands,
) {
    let Some(mission) = rescue.mission.take() else {
        return;
    };
    for held in [Some(mission.load), mission.crew, mission.rider]
        .into_iter()
        .flatten()
    {
        let_go(held, loads, commands);
    }
    helicopter.fly_home();
}

/// Off the cable or out of the cabin, and in sight again.
fn let_go(held: Entity, loads: &mut Loads, commands: &mut Commands) {
    if let Ok((_, mut visibility, ..)) = loads.get_mut(held) {
        *visibility = Visibility::Inherited;
    }
    commands.entity(held).remove::<Slung>();
}

/// Keeps the stalker at the wheel of the car on the cable with it: held from
/// the lift, carried where the car hangs, and let go once it is set down.
fn carry_crew(mission: &Mission, before: Stage, loads: &mut Loads, commands: &mut Commands) {
    let Some(crew) = mission.crew else {
        return;
    };
    let car = loads.get(mission.load).map(|(pose, ..)| pose.translation);
    let Ok((mut pose, _, _, _, _, order)) = loads.get_mut(crew) else {
        return;
    };
    if before < Stage::Lifting && mission.stage >= Stage::Lifting {
        commands.entity(crew).insert(Slung);
        if let Some(mut order) = order {
            order.cancel();
        }
    }
    if mission.stage >= Stage::Lifting
        && before <= Stage::SettingDown
        && let Ok(car) = car
    {
        pose.translation = car;
    }
    if before < Stage::Reeling && mission.stage >= Stage::Reeling {
        commands.entity(crew).remove::<Slung>();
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
    /// Once the stalker who stepped out of their car is aboard, it goes on to
    /// lift the car, with them riding in the cabin.
    fn go_for_the_car(&self, mission: &mut Mission, helicopter: &mut Helicopter, loads: &Loads) {
        if !mission.stalker || mission.stage != Stage::Returning {
            return;
        }
        let Some(car) = mission.then.take() else {
            return;
        };
        let Ok((pose, ..)) = loads.get(car) else {
            // The car is gone: it flies the stalker home.
            helicopter.fly_home();
            return;
        };
        *mission = Mission {
            rider: Some(mission.load),
            ..Mission::new(car, false)
        };
        helicopter.retarget(hover_over(self.terrain, pose.translation.xz()));
    }

    /// Keeps the stalker riding in the cabin while it fetches their car, and
    /// lets them out by the pad once it has landed.
    fn carry_rider(
        &self,
        mission: &Mission,
        done: bool,
        cabin: Vec3,
        loads: &mut Loads,
        commands: &mut Commands,
    ) {
        let Some(rider) = mission.rider else {
            return;
        };
        let Ok((mut pose, mut visibility, _, _, locomotion, _)) = loads.get_mut(rider) else {
            return;
        };
        if !done {
            pose.translation = cabin + Vec3::Y * CABIN;
            return;
        }
        pose.translation = landing_spot(self.terrain);
        *visibility = Visibility::Inherited;
        if let Some(mut locomotion) = locomotion {
            locomotion.stand_still();
        }
        commands.entity(rider).remove::<Slung>();
    }

    /// Heads the helicopter for the stalker (or their car) at `at` once they
    /// have moved from where it is headed; true if it climbs away from a hover.
    fn follow(&self, helicopter: &mut Helicopter, at: Vec2) -> bool {
        let spot = hover_over(self.terrain, at);
        spot.xz().distance(helicopter.dest().xz()) > RETARGET && helicopter.retarget(spot)
    }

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
        if mission.stage <= Stage::Lowering && mission.follows() && self.follow(helicopter, at) {
            // Too far from its hover to slide over: it reels in and flies after them.
            *mission = Mission {
                stage: Stage::Outbound,
                cable: 0.0,
                ..*mission
            };
            return false;
        }
        match mission.stage {
            // Over the load: a car it waits to be right over, as it may still
            // be sliding over to it.
            Stage::Outbound
                if helicopter.phase() == Phase::Hover
                    && (mission.follows() || at.distance(self.hook.xz()) < WINCH_REACH) =>
            {
                mission.stage = Stage::Lowering;
            }
            Stage::Outbound => {}
            Stage::Lowering => {
                let under = self.hook.xz();
                if mission.stalker && !in_zone(at) {
                    helicopter.fly_home();
                    return true;
                }
                if !mission.follows() && at.distance(under) > WINCH_REACH {
                    helicopter.fly_home();
                    return true;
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
                        // Home, unless their car is next (`go_for_the_car`).
                        if mission.then.is_none() {
                            helicopter.fly_home();
                        }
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
    use crate::player::vehicle::CAR_SEAT;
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
                .add_message::<SaveRestored>()
                .add_plugins(crate::player::controls::test_actions())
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
                    CAR_SEAT,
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

        yard.app
            .world_mut()
            .entity_mut(yard.stalker)
            .insert(crate::player::ExclusiveAvatarPose);
        yard.press(KeyCode::KeyH);
        yard.step();
        assert!(!yard.menu().can_call && yard.mission().is_none());
        yard.app
            .world_mut()
            .entity_mut(yard.stalker)
            .remove::<crate::player::ExclusiveAvatarPose>();
        yard.press(KeyCode::KeyH);
        yard.step();
        assert!(yard.mission().is_some());
    }

    #[test]
    fn only_listed_extraction_digits_take_precedence_over_a_roll() {
        for (index, key) in [(1, KeyCode::Digit2), (2, KeyCode::Digit3)] {
            let mut yard = Yard::new(BESIDE_PAD, IN_ZONE);
            yard.press(key);
            yard.app.update();
            assert!(yard.mission().is_none());
            assert!(
                yard.app
                    .world()
                    .resource::<ButtonInput<KeyCode>>()
                    .just_pressed(key)
            );

            // Populate this slot with another recoverable in the Zone.
            for _ in 0..index {
                let pose = *yard.app.world().get::<Transform>(yard.car).unwrap();
                yard.app.world_mut().spawn((
                    Recoverable,
                    pose,
                    Visibility::default(),
                    Describe {
                        place: Place::Vehicle,
                        radius: 2.4,
                        height: 2.6,
                    },
                ));
            }
            yard.press(key);
            yard.app.update();
            assert_eq!(
                yard.mission().map(|mission| mission.load),
                Some(yard.menu().options[index].0)
            );
            assert!(
                !yard
                    .app
                    .world()
                    .resource::<ButtonInput<KeyCode>>()
                    .just_pressed(key)
            );
        }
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
    fn called_from_the_wheel_it_lifts_the_car_with_the_stalker_in_it() {
        let mut yard = Yard::new(IN_ZONE, IN_ZONE);
        let (stalker, car) = (yard.stalker, yard.car);
        let seat = yard.at(car);
        let world = yard.app.world_mut();
        world.entity_mut(stalker).insert(Driving(car));
        world
            .entity_mut(stalker)
            .insert(Transform::from_translation(seat));
        yard.step();
        assert!(yard.menu().can_call);
        yard.press(KeyCode::KeyH);
        yard.step();
        assert!(
            yard.mission()
                .is_some_and(|mission| !mission.stalker && mission.crew == Some(stalker))
        );
        let mut carried = 0;
        while yard.mission().is_some() {
            yard.step();
            if yard.app.world().get::<Slung>(car).is_some() {
                carried += 1;
                assert!(yard.app.world().get::<Slung>(stalker).is_some());
                assert_eq!(yard.at(stalker), yard.at(car), "rides in the car");
            }
        }
        assert!(carried > 100, "{carried}");
        let home = yard.at(car);
        assert!(home.xz().distance(DROP) < 0.5, "{home}");
        assert_eq!(yard.at(stalker), home);
        let world = yard.app.world();
        assert!(world.get::<Slung>(stalker).is_none() && world.get::<Slung>(car).is_none());
        assert_eq!(world.get::<Driving>(stalker).map(|d| d.0), Some(car));
    }

    #[test]
    fn it_heads_for_where_the_stalker_moves_after_calling_it() {
        let terrain = Terrain::new();
        let mut yard = Yard::new(IN_ZONE, DROP);
        let move_to = |yard: &mut Yard, at: Vec2| {
            let ground = at.extend(terrain.height_at(at.x, at.y)).xzy();
            yard.app
                .world_mut()
                .entity_mut(yard.stalker)
                .insert(Transform::from_translation(ground));
        };
        let hovering = |yard: &Yard| {
            let helicopter = yard.app.world().get::<Helicopter>(yard.helicopter);
            helicopter.is_some_and(|helicopter| helicopter.phase() == Phase::Hover)
        };
        yard.step();
        yard.press(KeyCode::KeyH);
        yard.step();
        // On its way out, it turns for where they went.
        let moved = IN_ZONE + Vec2::new(0.0, 40.0);
        move_to(&mut yard, moved);
        while !hovering(&yard) {
            yard.step();
        }
        assert!(yard.at(yard.helicopter).xz().distance(moved) < RETARGET);
        // Hovering, it slides over to them rather than climbing away.
        let near = moved + Vec2::new(25.0, 0.0);
        move_to(&mut yard, near);
        while yard.at(yard.helicopter).xz().distance(near) > 1.0 {
            yard.step();
            assert!(hovering(&yard), "it climbed away");
        }
        assert!(yard.app.world().get::<Slung>(yard.stalker).is_none());
        // Far off, it climbs and flies after them, then winches them up.
        let far = near + Vec2::new(-150.0, 0.0);
        move_to(&mut yard, far);
        yard.step();
        assert!(!hovering(&yard));
        assert!(
            yard.mission()
                .is_some_and(|mission| mission.stage == Stage::Outbound)
        );
        while yard.app.world().get::<Slung>(yard.stalker).is_none() {
            yard.step();
        }
        assert!(yard.at(yard.helicopter).xz().distance(far) < WINCH_REACH);
        yard.fly_out();
        assert!(yard.at(yard.stalker).distance(landing_spot(&terrain)) < 0.01);
    }

    #[test]
    fn stepping_out_of_the_car_it_takes_the_stalker_first_then_the_car() {
        let mut world = World::new();
        let (stalker, car) = (world.spawn_empty().id(), world.spawn_empty().id());
        let crewed = Mission {
            stage: Stage::Lowering,
            cable: 5.0,
            ..Mission::crewed(car, stalker)
        };
        assert_eq!(
            crewed.regroup(Some(car)).crew,
            Some(stalker),
            "still at the wheel"
        );
        let out = crewed.regroup(None);
        assert!(out.stalker && out.load == stalker && out.then == Some(car));
        assert_eq!((out.stage, out.cable), (Stage::Lowering, 5.0));
        let back = out.regroup(Some(car));
        assert!(!back.stalker && back.load == car && back.crew == Some(stalker));
        let lifted = Mission {
            stage: Stage::Lifting,
            ..crewed
        };
        assert_eq!(
            lifted.regroup(None).crew,
            Some(stalker),
            "too late to step out"
        );

        let terrain = Terrain::new();
        let mut yard = Yard::new(IN_ZONE, IN_ZONE);
        let (stalker, car) = (yard.stalker, yard.car);
        let seat = yard.at(car);
        let world = yard.app.world_mut();
        world.entity_mut(stalker).insert(Driving(car));
        world
            .entity_mut(stalker)
            .insert(Transform::from_translation(seat));
        yard.step();
        yard.press(KeyCode::KeyH);
        yard.step();
        // They step out beside the car while it flies out.
        let beside = IN_ZONE + Vec2::new(4.0, 0.0);
        let world = yard.app.world_mut();
        world.entity_mut(stalker).remove::<Driving>();
        world
            .entity_mut(stalker)
            .insert(Transform::from_translation(
                beside.extend(terrain.height_at(beside.x, beside.y)).xzy(),
            ));
        yard.step();
        assert!(
            yard.mission()
                .is_some_and(|m| m.stalker && m.then == Some(car))
        );
        let mut rode = false;
        while yard.mission().is_some() {
            yard.step();
            let world = yard.app.world();
            if world.get::<Slung>(car).is_some() {
                // The stalker rides in the cabin while the car hangs on the cable.
                rode = true;
                assert!(world.get::<Slung>(stalker).is_some());
                assert_eq!(world.get::<Visibility>(stalker), Some(&Visibility::Hidden));
            }
        }
        assert!(rode, "the car was never lifted");
        assert!(yard.at(car).xz().distance(DROP) < 0.5);
        assert!(yard.at(stalker).distance(landing_spot(&terrain)) < 0.01);
        let world = yard.app.world();
        assert!(world.get::<Slung>(stalker).is_none());
        assert_eq!(
            world.get::<Visibility>(stalker),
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
    fn a_load_calls_off_a_car_on_the_cable() {
        let mut yard = Yard::new(BESIDE_PAD, IN_ZONE);
        yard.step();
        yard.press(KeyCode::Digit1);
        for _ in 0..20_000 {
            yard.step();
            if yard.mission().is_some_and(|m| m.stage == Stage::Carrying) {
                break;
            }
        }
        assert!(yard.app.world().get::<Slung>(yard.car).is_some());
        // The load puts the car back where the save had it.
        let saved = yard.at(yard.car) + Vec3::new(30.0, 0.0, 0.0);
        yard.app
            .world_mut()
            .entity_mut(yard.car)
            .insert(Transform::from_translation(saved));
        yard.app.world_mut().write_message(Respawn);
        yard.app.world_mut().write_message(SaveRestored);
        yard.step();
        assert!(yard.mission().is_none());
        assert!(yard.app.world().get::<Slung>(yard.car).is_none());
        yard.fly_out();
        assert_eq!(yard.at(yard.car), saved, "it no longer carries the car");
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
