//! The Institute's galosh (калоша): an open hover platform that carries an
//! expedition over the Zone at a man's height and more, slowly, along the
//! marked road. It is boarded like the car (`Seat`), flies where the stalker
//! clicks (straight, around only the anomalies they have found) or steers with
//! WASD, and settles low to stand. Its course recorder (курсограф) keeps the
//! way it came, so it can fly the same way home.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;
use gt_settings::Actions;

use crate::assets;
use crate::world::{
    Body, Collider, Describe, Footing, InstitutePass, Pillar, Place, Terrain, Unclimbable,
    Underfoot,
};

use super::super::controls::GameAction;
use super::super::lamps;
use super::super::orders::MoveOrder;
use super::super::path::Mobility;
use super::{Driving, Player, Seat, axis};

/// The Tripo model is 1 unit long, its bow along +X and its middle at the origin.
const MODEL_SCALE: f32 = 7.0;
/// From the model's middle down to its keel, in meters.
const KEEL: f32 = 0.211 * MODEL_SCALE;
const HALF_EXTENTS: Vec2 = Vec2::new(1.0, 3.5);
/// The deck's height over the keel, where the crew stands.
pub(crate) const DECK: f32 = 1.25;
/// Keel heights over the ground: standing for people to step on and off, and
/// cruising over the Zone (the novel's galosh flew at about five meters).
const STANDING: f32 = 0.6;
pub(crate) const CRUISE: f32 = 5.0;
const CLIMB_RATE: f32 = 1.2;
/// Slow ahead, as expeditions fly; the stalker's own steering is no faster.
const CRUISE_SPEED: f32 = 6.0;
const ACCELERATION: f32 = 1.5;
const BRAKING: f32 = 4.0;
const TURN_RATE: f32 = 0.7;
/// The course recorder keeps a point every this many meters.
const COURSE_STEP: f32 = 5.0;
/// How close it flies to each recorded point on the way home.
const HOMING_REACH: f32 = 3.0;

/// Its hull, for walkers and routes; the crew rides above it.
const HULL: &[Pillar] = &[
    hull_pillar(-2.4),
    hull_pillar(-0.8),
    hull_pillar(0.8),
    hull_pillar(2.4),
];

/// Its hull lying overturned, its root up where its keel lies: the pillars
/// reach down from the root to below the ground.
const OVERTURNED: &[Pillar] = &[
    overturned_pillar(-2.4),
    overturned_pillar(-0.8),
    overturned_pillar(0.8),
    overturned_pillar(2.4),
];

const fn overturned_pillar(z: f32) -> Pillar {
    Pillar {
        x: 0.0,
        z,
        radius: 1.0,
        bottom: -2.0 * KEEL - 0.5,
        top: 0.0,
    }
}

/// What its wreck is built from (`HullModel`): the model under a root at
/// the keel, as `spawn_galosh` poses it.
pub(super) fn model(server: &AssetServer) -> super::HullModel {
    super::HullModel {
        scene: assets::load_vehicle_scene(server, assets::GALOSH),
        scale: 1.0,
        model: model_pose(),
        collider: Collider(HULL),
        overturned: Collider(OVERTURNED),
    }
}

/// Bow from model +X to the seat's forward, +Z; keel on the origin.
fn model_pose() -> Transform {
    Transform::from_xyz(0.0, KEEL, 0.0)
        .with_rotation(Quat::from_rotation_y(-FRAC_PI_2))
        .with_scale(Vec3::splat(MODEL_SCALE))
}

const fn hull_pillar(z: f32) -> Pillar {
    Pillar {
        x: 0.0,
        z,
        radius: 1.0,
        bottom: 0.0,
        top: DECK,
    }
}

/// Routes for the galosh: over any slope and water, around only what the
/// stalker has found (`route` passes it nothing else).
pub(in crate::player) const HOVER_ROUTING: Mobility = Mobility {
    body: Body {
        radius: 3.0,
        height: 2.0,
    },
    max_depth: f32::INFINITY,
    max_grade: f32::INFINITY,
};

#[derive(Component, Default)]
pub(crate) struct Galosh {
    speed: f32,
    /// Keel height over the ground or water.
    altitude: f32,
    /// Moving or climbing under power: what a crawling shimmer notices.
    pub(crate) under_way: bool,
    /// The way it came, in world xz, as the course recorder kept it.
    course: Vec<Vec2>,
    /// The recorded course, flown back point by point; empty unless homing.
    homing: Vec<Vec2>,
}

impl Galosh {
    /// Sets the course recorder to fly the recorded course back.
    pub(crate) fn fly_home(&mut self) {
        self.homing = self.course.drain(..).rev().collect();
    }

    pub(crate) fn homing(&self) -> bool {
        !self.homing.is_empty()
    }

    /// Settled low and still, for people to climb on and off.
    pub(crate) fn standing(&self) -> bool {
        self.altitude < STANDING + 0.3 && self.speed.abs() < 0.2
    }

    /// Forgets its course and settles where it is put back (on a reset).
    pub(crate) fn reset(&mut self) {
        *self = Self::default();
    }
}

pub(crate) fn spawn_galosh(
    commands: &mut Commands,
    assets: &AssetServer,
    at: Vec2,
    yaw: f32,
    terrain: &Terrain,
) -> Entity {
    let ground = terrain.mesh_height_at(at) + STANDING;
    commands
        .spawn((
            Galosh {
                altitude: STANDING,
                ..default()
            },
            Seat::new(HALF_EXTENTS, DECK),
            Collider(HULL),
            Unclimbable,
            Underfoot(Footing::Metal),
            InstitutePass,
            Describe {
                place: Place::Galosh,
                radius: HALF_EXTENTS.y,
                height: 3.0,
            },
            Transform::from_xyz(at.x, ground, at.y).with_rotation(Quat::from_rotation_y(yaw)),
            Visibility::default(),
            children![
                lamps::bow_lamp(DECK, HALF_EXTENTS.y - 0.3),
                (
                    model_pose(),
                    WorldAssetRoot(assets::load_vehicle_scene(assets, assets::GALOSH)),
                )
            ],
        ))
        .id()
}

/// The stalker at the galosh's controls, carried along with it.
type Pilot<'w, 's> = Query<
    'w,
    's,
    (
        &'static Driving,
        &'static mut Transform,
        &'static mut MoveOrder,
    ),
    (With<Player>, Without<Galosh>),
>;

/// Flies the galosh: home along its recorded course, to the stalker's click,
/// or under WASD; it climbs to cruise to move and settles to stand.
pub(crate) fn fly_galosh(
    time: Res<Time>,
    actions: Res<Actions<GameAction>>,
    terrain: Res<Terrain>,
    mut pilots: Pilot,
    mut galoshes: Query<(Entity, &mut Galosh, &mut Transform, &mut Seat)>,
) {
    let dt = time.delta_secs();
    let mut pilot = pilots.single_mut().ok();
    for (entity, mut galosh, mut pose, mut seat) in &mut galoshes {
        let aboard = pilot
            .as_ref()
            .is_some_and(|(driving, ..)| driving.0 == entity);
        let at = pose.translation.xz();
        let facing = (pose.rotation * Vec3::Z).xz().normalize_or(Vec2::Y);
        let command = match pilot.as_mut().filter(|_| aboard) {
            Some((_, _, order)) => command(&mut galosh, order, &actions, at, facing),
            None => Command::default(),
        };
        let wants_air = command.throttle != 0.0 || command.turn != 0.0;
        // Up to cruise before setting off; down to stand once still.
        let target = if wants_air { CRUISE } else { STANDING };
        galosh.altitude += (target - galosh.altitude).clamp(-CLIMB_RATE * dt, CLIMB_RATE * dt);
        let airborne = galosh.altitude > CRUISE - 1.0;
        let wanted = if airborne {
            command.throttle * CRUISE_SPEED
        } else {
            0.0
        };
        let rate = if command.brake || wanted.abs() < galosh.speed.abs() {
            BRAKING
        } else {
            ACCELERATION
        };
        galosh.speed += (wanted - galosh.speed).clamp(-rate * dt, rate * dt);
        let yaw = command.turn * TURN_RATE * dt;
        pose.rotate_y(yaw);
        let moved = facing * galosh.speed * dt;
        let next = at + moved;
        let ground = surface(&terrain, next);
        pose.translation = next.extend(ground + galosh.altitude).xzy();
        galosh.under_way = wants_air || galosh.speed.abs() > 0.2;
        seat.open = galosh.standing();
        if aboard && !galosh.homing() && galosh.speed.abs() > 0.5 {
            record_course(&mut galosh.course, next);
        }
        if aboard && let Some((_, stalker, _)) = pilot.as_mut() {
            stalker.translation = pose.translation + Vec3::Y * DECK;
        }
    }
}

/// The ground under the galosh, or the water over it.
fn surface(terrain: &Terrain, at: Vec2) -> f32 {
    terrain.mesh_height_at(at) + terrain.water_depth_at(at.x, at.y)
}

#[derive(Default)]
struct Command {
    /// Ahead (1) to astern (-1).
    throttle: f32,
    /// Left (positive) or right turn rate, -1 to 1.
    turn: f32,
    brake: bool,
}

/// What the galosh is told this frame: its course home first, then Space (a
/// full stop that cancels the order), then WASD (which cancels it too), then
/// the stalker's click order.
fn command(
    galosh: &mut Galosh,
    order: &mut MoveOrder,
    actions: &Actions<GameAction>,
    at: Vec2,
    facing: Vec2,
) -> Command {
    if galosh.homing() {
        order.cancel();
        while galosh
            .homing
            .first()
            .is_some_and(|&next| next.distance(at) < HOMING_REACH)
        {
            galosh.homing.remove(0);
        }
        return match galosh.homing.first() {
            Some(&next) => toward(next - at, facing, f32::INFINITY),
            None => Command::default(),
        };
    }
    if actions.pressed(GameAction::Brake) {
        order.cancel();
        return Command {
            brake: true,
            ..default()
        };
    }
    let steered = [
        GameAction::DriveForward,
        GameAction::DriveBack,
        GameAction::DriveLeft,
        GameAction::DriveRight,
    ];
    if steered.into_iter().any(|action| actions.pressed(action)) {
        order.cancel();
        return Command {
            throttle: axis(actions, GameAction::DriveForward, GameAction::DriveBack),
            turn: axis(actions, GameAction::DriveLeft, GameAction::DriveRight),
            brake: false,
        };
    }
    match order.steer(at) {
        Some(direction) => toward(direction, facing, order.remaining(at)),
        None => Command::default(),
    }
}

/// Turns toward `offset` and flies ahead once roughly facing it, slowing over
/// the last `remaining` meters.
fn toward(offset: Vec2, facing: Vec2, remaining: f32) -> Command {
    let direction = offset.normalize_or_zero();
    // Positive when the target lies to the right: looking along +Z, +X is
    // on the left, and a turn toward it is positive about +Y.
    let angle = facing.perp_dot(direction).atan2(facing.dot(direction));
    let lined_up = (1.0 - angle.abs() / 0.6).clamp(0.0, 1.0);
    let arriving = (remaining / 12.0).clamp(0.15, 1.0);
    Command {
        throttle: lined_up * arriving,
        turn: -(angle * 2.0).clamp(-1.0, 1.0),
        brake: false,
    }
}

fn record_course(course: &mut Vec<Vec2>, at: Vec2) {
    if course
        .last()
        .is_none_or(|last| last.distance(at) >= COURSE_STEP)
    {
        course.push(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_course_recorder_flies_the_way_back_in_reverse() {
        let mut galosh = Galosh::default();
        for step in 0..=20 {
            record_course(&mut galosh.course, Vec2::new(step as f32, 0.0));
        }
        assert_eq!(galosh.course.len(), 5, "a point every five meters");
        galosh.fly_home();
        assert!(galosh.homing());
        assert_eq!(galosh.homing.first(), Some(&Vec2::new(20.0, 0.0)));
        assert_eq!(galosh.homing.last(), Some(&Vec2::ZERO));
        assert!(galosh.course.is_empty());
    }

    #[test]
    fn space_stops_the_galosh_and_drops_its_order() {
        let mut galosh = Galosh::default();
        let mut order = MoveOrder::default();
        order.give(vec![Vec2::new(0.0, 100.0)], Vec2::ZERO, false, 1.0);
        let mut app = App::new();
        app.add_plugins(crate::player::controls::test_actions());
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::Space);
        app.update();
        let actions = app.world().resource::<Actions<GameAction>>();
        let stop = command(&mut galosh, &mut order, actions, Vec2::ZERO, Vec2::Y);
        assert!(stop.brake);
        assert_eq!(
            (stop.throttle, stop.turn),
            (0.0, 0.0),
            "no thrust, so it settles"
        );
        assert!(order.steer(Vec2::ZERO).is_none(), "the click order is gone");
    }

    #[test]
    fn it_turns_toward_its_target_before_flying_ahead() {
        // Facing +Z, a target toward -X lies to the right: a negative turn
        // about +Y, and no thrust until lined up.
        let west = toward(Vec2::NEG_X * 50.0, Vec2::Y, 50.0);
        assert_eq!(west.turn, -1.0);
        assert_eq!(west.throttle, 0.0);
        let ahead = toward(Vec2::Y * 50.0, Vec2::Y, 50.0);
        assert!(ahead.turn.abs() < 1e-6);
        assert_eq!(ahead.throttle, 1.0);
    }
}
