//! Render-frame impact adapter for existing game vehicle movement and falls.
//! Snapshot before movement, consume once after movement. Fixed solver ticks
//! never repeat an impact sampled from the same render interval.
use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use crate::{
    player::{
        Dying, ExclusiveAvatarPose, Locomotion, Player, Respawn,
        vehicle::{
            Carrier, Driving, ImpactYield, Patrol, Traffic, Vehicle, drive_carrier, drive_patrol,
            drive_traffic,
        },
    },
    states::{AppState, CutScene, InGamePhase},
    world::{Body, Collider, Pillar, Slung},
    zone::Wrecked,
};

use super::Knockdown;

const MIN_CLOSING_SPEED: f32 = 3.0;
// A stationary hull does not knock down a stalker who runs into it.
const MIN_HULL_APPROACH: f32 = 0.8;
const LANDING_SPEED: f32 = 6.5;
const CONTACT_SLOP: f32 = 0.015;
const RELEASE_SLOP: f32 = 0.15;

#[derive(Clone, Copy, Debug)]
struct ActorSample {
    entity: Entity,
    at: Transform,
    body: Body,
    grounded: bool,
    vertical_speed: f32,
}

type Actor<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static Transform, &'static Locomotion),
    (
        With<Player>,
        Without<Driving>,
        Without<Slung>,
        Without<Dying>,
        Without<ExclusiveAvatarPose>,
    ),
>;

type Hulls<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static Collider, &'static Transform),
    (
        Or<(With<Vehicle>, With<Traffic>, With<Patrol>, With<Carrier>)>,
        Without<Slung>,
        Without<Wrecked>,
    ),
>;

#[derive(Resource, Default)]
struct Contacts {
    actor: Option<ActorSample>,
    hulls: HashMap<Entity, Transform>,
    latched: HashSet<Entity>,
    pending_vehicle: Option<(Entity, Knockdown)>,
}

impl Contacts {
    fn sample_actor(actor: &Actor) -> Option<ActorSample> {
        let (entity, at, motion) = actor.single().ok()?;
        Some(ActorSample {
            entity,
            at: *at,
            body: crate::player::STALKER_WALK.body(motion.posture),
            grounded: motion.grounded,
            vertical_speed: motion.vertical_speed,
        })
    }
}

pub(super) fn install(app: &mut App) {
    app.init_resource::<Contacts>()
        .add_systems(PreUpdate, snapshot.run_if(in_state(AppState::InGame)))
        .add_systems(
            PostUpdate,
            detect
                .before(super::recovery::receive_requests)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            release_yields
                .before(drive_traffic)
                .before(drive_patrol)
                .before(drive_carrier)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(OnExit(AppState::InGame), clear_contacts);
}

fn clear_contacts(mut contacts: ResMut<Contacts>) {
    *contacts = Contacts::default();
}

fn snapshot(actor: Actor, hulls: Hulls, mut contacts: ResMut<Contacts>) {
    contacts.actor = Contacts::sample_actor(&actor);
    contacts.hulls.clear();
    contacts
        .hulls
        .extend(hulls.iter().map(|(entity, _, at)| (entity, *at)));
}

#[derive(Clone, Copy, Debug)]
struct Hit {
    fraction: f32,
    speed: f32,
    point: Vec3,
    impulse: Vec3,
}

fn detect(
    (time, phase, scene): (Res<Time>, Res<State<InGamePhase>>, Res<State<CutScene>>),
    actor: Actor,
    hulls: Hulls,
    mut respawns: MessageReader<Respawn>,
    mut contacts: ResMut<Contacts>,
    mut requests: MessageWriter<Knockdown>,
) {
    contacts.pending_vehicle = None;
    if respawns.read().count() > 0 || *scene.get() != CutScene::Off {
        contacts.latched.clear();
        return;
    }
    if *phase.get() != InGamePhase::Running {
        return;
    }

    let Some(now) = Contacts::sample_actor(&actor) else {
        // Preserve the contact latch while the physical actor is down.
        return;
    };
    let Some(old) = contacts.actor.take() else {
        return;
    };
    let dt = time.delta_secs();
    let accepted = now.entity == old.entity
        && finite_motion(old.at, now.at, dt, 7.0)
        && (now.at.translation.y - old.at.translation.y).abs() <= 30.0 * dt + 0.1;
    if !accepted {
        contacts.latched.clear();
        return;
    }

    let mut earliest: Option<(Entity, Hit)> = None;
    let mut touching = HashSet::new();
    for (entity, collider, hull) in &hulls {
        let Some(previous) = contacts.hulls.get(&entity).copied() else {
            continue;
        };
        if !finite_motion(previous, *hull, dt, 36.0)
            || (hull.translation.y - previous.translation.y).abs() > 20.0 * dt + 0.2
        {
            continue;
        }
        // Any vehicle capable of crossing the player's local body this
        // interval is comfortably inside this broadphase, even the carrier.
        if previous.translation.xz().distance(old.at.translation.xz()) > 36.0 {
            continue;
        }
        let before = GlobalTransform::from(previous);
        let after = GlobalTransform::from(*hull);
        let mut best: Option<Hit> = None;
        for (a, b) in collider.posed(&before).zip(collider.posed(&after)) {
            if touches(now.at.translation, now.body, b, RELEASE_SLOP) {
                touching.insert(entity);
            }
            if !contacts.latched.contains(&entity)
                && let Some(hit) = sweep(old, now, a, b, dt)
                && best.is_none_or(|best| hit.fraction < best.fraction)
            {
                best = Some(hit);
            }
        }
        if let Some(hit) = best
            && earliest.is_none_or(|(other, best)| {
                hit.fraction < best.fraction
                    || (hit.fraction == best.fraction && entity.to_bits() < other.to_bits())
            })
        {
            earliest = Some((entity, hit));
        }
    }

    contacts.latched.retain(|entity| touching.contains(entity));
    if let Some((entity, hit)) = earliest {
        contacts.latched.insert(entity);
        info!(
            "Avatar A10: vehicle contact {entity:?} fraction={:.3} closing={:.3}m/s point={:?} delta_velocity={:?}",
            hit.fraction, hit.speed, hit.point, hit.impulse
        );
        let request = Knockdown {
            target: now.entity,
            point: hit.point,
            impulse: hit.impulse,
        };
        contacts.pending_vehicle = Some((entity, request));
        requests.write(request);
    } else if let Some(hit) = landing(old, now, dt) {
        info!(
            "Avatar A10: hard landing at {:?} downward_speed={:.3}m/s delta_velocity={:?}",
            hit.point, hit.speed, hit.impulse
        );
        requests.write(Knockdown {
            target: now.entity,
            point: hit.point,
            impulse: hit.impulse,
        });
    }
}

/// Only the request that actually took physical pose ownership may stop the
/// involved autonomous mover. A staged/rejected event and the player-driven
/// armored vehicle have no braking side effect.
pub(super) fn confirm_vehicle_impact(world: &mut World, accepted: Knockdown) {
    let Some((source, request)) = world
        .get_resource_mut::<Contacts>()
        .and_then(|mut contacts| contacts.pending_vehicle.take())
    else {
        return;
    };
    if request.target != accepted.target
        || request.point != accepted.point
        || request.impulse != accepted.impulse
    {
        return;
    }
    let stopped = if let Some(mut traffic) = world.get_mut::<Traffic>(source) {
        traffic.stop_for_impact();
        true
    } else if let Some(mut patrol) = world.get_mut::<Patrol>(source) {
        patrol.stop_for_impact();
        true
    } else if let Some(mut carrier) = world.get_mut::<Carrier>(source) {
        carrier.stop_for_impact()
    } else {
        false
    };
    if stopped {
        world.entity_mut(source).insert(ImpactYield {
            remaining: super::clearance::MAX_RETREAT,
            reported_unsafe_retreat: false,
        });
        info!("Avatar A10: autonomous hull {source:?} stopped for accepted impact");
    }
}

fn release_yields(
    mut commands: Commands,
    mut respawns: MessageReader<Respawn>,
    avatar: Query<&Transform, (With<Player>, With<super::RecoveryPhase>)>,
    held: Query<(Entity, &Transform, Option<&Collider>, &ImpactYield)>,
) {
    let reset = respawns.read().count() > 0;
    let body = avatar.single().ok();
    for (entity, pose, collider, hold) in &held {
        let near_body = body.zip(collider).is_some_and(|(at, collider)| {
            collider
                .posed(&GlobalTransform::from(*pose))
                .any(|pillar| pillar.xz().distance(at.translation.xz()) < pillar.radius + 2.0)
        });
        if reset || !near_body {
            info!(
                "Avatar A10: released autonomous hull {entity:?}, checked clearance route travel={:.3}m",
                super::clearance::MAX_RETREAT - hold.remaining
            );
            commands.entity(entity).remove::<ImpactYield>();
        }
    }
}

/// Ignore load/respawn/fixture repositions, not accepted movement.
fn finite_motion(before: Transform, after: Transform, dt: f32, max_planar_speed: f32) -> bool {
    dt > 0.0
        && dt.is_finite()
        && before.translation.is_finite()
        && after.translation.is_finite()
        && before.translation.xz().distance(after.translation.xz()) <= max_planar_speed * dt + 0.1
}

fn touches(feet: Vec3, body: Body, pillar: Pillar, slop: f32) -> bool {
    feet.y + body.height > pillar.bottom
        && feet.y < pillar.top
        && feet.xz().distance_squared(pillar.xz()) <= (body.radius + pillar.radius + slop).powi(2)
}

/// Solve the entry time against horizontally moving *posed* cylinders;
/// the relative chord includes vehicle steering as well as both translations.
fn sweep(old: ActorSample, now: ActorSample, a: Pillar, b: Pillar, dt: f32) -> Option<Hit> {
    let start = old.at.translation.xz() - a.xz();
    let end = now.at.translation.xz() - b.xz();
    let delta = end - start;
    let radius = old.body.radius.max(now.body.radius) + a.radius.max(b.radius) + CONTACT_SLOP;
    let speed_sq = delta.length_squared();
    let toward = start.dot(delta);
    let c = start.length_squared() - radius * radius;
    if speed_sq <= 1e-10 || toward >= 0.0 || dt <= 0.0 {
        return None;
    }
    // A contact at the start is eligible only near its surface; a spawned
    // overlap, or a pair already pushing apart, is not a new collision.
    let t = if c <= 0.0 {
        if start.length() < radius - RELEASE_SLOP {
            return None;
        }
        0.0
    } else {
        let discriminant = toward * toward - speed_sq * c;
        if discriminant <= 0.0 {
            return None;
        }
        (-toward - discriminant.sqrt()) / speed_sq
    };
    if !(0.0..=1.0).contains(&t) {
        return None;
    }
    let feet = old.at.translation.lerp(now.at.translation, t);
    let bottom = a.bottom + (b.bottom - a.bottom) * t;
    let top = a.top + (b.top - a.top) * t;
    let height = old.body.height + (now.body.height - old.body.height) * t;
    if feet.y + height <= bottom || feet.y >= top {
        return None;
    }
    let outward = (start + delta * t).normalize_or_zero();
    let closing = -(delta / dt).dot(outward);
    let hull_approach = ((b.xz() - a.xz()) / dt).dot(outward);
    if closing < MIN_CLOSING_SPEED || hull_approach < MIN_HULL_APPROACH {
        return None;
    }
    let point = feet - outward.extend(0.0).xzy() * now.body.radius;
    Some(Hit {
        fraction: t,
        speed: closing,
        point: point.with_y((feet.y + height * 0.5).clamp(bottom, top)),
        impulse: outward.extend(0.0).xzy() * (closing * 0.35).min(4.0),
    })
}

/// Measure downward speed at the actual accepted contact height. The
/// ordinary controller has already zeroed vertical speed on landing.
fn landing(old: ActorSample, now: ActorSample, _dt: f32) -> Option<Hit> {
    let drop = old.at.translation.y - now.at.translation.y;
    if old.grounded || !now.grounded || old.vertical_speed >= 0.0 || drop < 0.0 {
        return None;
    }
    let speed = (old.vertical_speed.powi(2) + 2.0 * crate::player::GRAVITY * drop).sqrt();
    if speed < LANDING_SPEED {
        return None;
    }
    let feet = now.at.translation;
    let forward = (now.at.rotation * Vec3::Z).with_y(0.0).normalize_or_zero();
    Some(Hit {
        fraction: 1.0,
        speed,
        point: feet + Vec3::Y * 0.8 + forward * 0.22,
        impulse: -Vec3::Y * (speed * 0.35).min(4.0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn actor(at: Vec3) -> ActorSample {
        ActorSample {
            entity: Entity::PLACEHOLDER,
            at: Transform::from_translation(at),
            body: Body {
                radius: 0.35,
                height: 1.8,
            },
            grounded: true,
            vertical_speed: 0.0,
        }
    }

    fn car(x: f32, z: f32) -> Pillar {
        Pillar {
            x,
            z,
            radius: 0.8,
            bottom: 0.0,
            top: 1.6,
        }
    }

    #[test]
    fn avatar_impact_swept_relative_contact() {
        let before = actor(Vec3::new(0., 0., -0.1));
        let after = actor(Vec3::new(0., 0., 0.1));
        let hit = sweep(before, after, car(-3., 0.), car(3., 0.), 0.25)
            .expect("vehicle crosses between endpoints");
        assert!(hit.fraction > 0.0 && hit.fraction < 0.5);
        assert!(hit.impulse.x > 3.0);
        assert!(hit.point.x < 0.0);
        let high = actor(Vec3::Y * 5.0);
        assert!(sweep(high, high, car(-3., 0.), car(3., 0.), 0.25).is_none());
        assert!(sweep(before, after, car(-3., 2.), car(3., 2.), 0.25).is_none());
    }

    #[test]
    fn avatar_impact_weak_or_stationary_hull_never_launches() {
        let a = actor(Vec3::ZERO);
        assert!(sweep(a, a, car(-1.3, 0.), car(-1.1, 0.), 0.25).is_none());
        assert!(sweep(a, a, car(-1.15, 0.), car(-2., 0.), 0.1).is_none());
        assert!(sweep(actor(Vec3::X * -1.5), a, car(0., 0.), car(0., 0.), 0.1).is_none());
        assert!(sweep(a, a, car(-0.3, 0.), car(0.3, 0.), 0.1).is_none());
    }

    #[test]
    fn avatar_impact_hard_landing_excludes_hops_and_grounded_steps() {
        let mut airborne = actor(Vec3::Y * 0.25);
        airborne.grounded = false;
        airborne.vertical_speed = -3.65;
        let grounded = actor(Vec3::ZERO);
        assert!(landing(airborne, grounded, 0.1).is_none());
        airborne.vertical_speed = -8.0;
        assert!(landing(airborne, grounded, 0.1).is_some());
        assert!(landing(grounded, grounded, 0.1).is_none());
    }

    #[test]
    fn avatar_lifecycle_teleport_not_a_contact_velocity() {
        assert!(!finite_motion(
            Transform::IDENTITY,
            Transform::from_xyz(50., 0., 0.),
            0.02,
            36.0
        ));
        assert!(!finite_motion(
            Transform::IDENTITY,
            Transform::IDENTITY,
            0.0,
            36.0
        ));
    }

    #[test]
    fn avatar_impact_small_hit_and_repeat_contact_episodes() {
        use bevy::ecs::message::MessageCursor;
        use std::time::Duration;
        const HULL: &[Pillar] = &[Pillar {
            x: 0.0,
            z: 0.0,
            radius: 0.8,
            bottom: 0.0,
            top: 1.6,
        }];
        #[derive(Resource)]
        struct NextHullX(f32);
        fn move_hull(next: Res<NextHullX>, mut hull: Query<&mut Transform, With<Vehicle>>) {
            hull.single_mut().expect("test hull").translation.x = next.0;
        }
        let mut app = App::new();
        app.init_resource::<Time>()
            .init_resource::<Contacts>()
            .insert_resource(State::new(CutScene::Off))
            .insert_resource(State::new(InGamePhase::Running))
            .insert_resource(NextHullX(-1.5))
            .add_message::<Respawn>()
            .add_message::<Knockdown>()
            .add_systems(Update, (snapshot, move_hull, detect, detect).chain());
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Transform::IDENTITY,
                Locomotion {
                    motion: gt_collision::Walker {
                        grounded: true,
                        ..default()
                    },
                    ..default()
                },
            ))
            .id();
        app.world_mut().spawn((
            Vehicle::default(),
            Collider(HULL),
            Transform::from_xyz(-1.5, 0., 0.),
        ));
        let mut reader = MessageCursor::<Knockdown>::default();
        let mut frame = |app: &mut App, hull_x| {
            app.world_mut().resource_mut::<NextHullX>().0 = hull_x;
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(100));
            app.update();
            reader
                .read(app.world().resource::<Messages<Knockdown>>())
                .copied()
                .collect::<Vec<_>>()
        };
        // Weak entry does not knock down.
        assert!(frame(&mut app, -1.42).is_empty());
        let hits = frame(&mut app, -1.0);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].target, player);
        assert!(frame(&mut app, -0.9).is_empty());
        assert!(frame(&mut app, -3.0).is_empty());
        let next = frame(&mut app, -1.0);
        assert_eq!(next.len(), 1);
        // Pausing and resuming during the same episode cannot relaunch.
        app.world_mut()
            .insert_resource(State::new(InGamePhase::Paused));
        assert!(frame(&mut app, -1.15).is_empty());
        app.world_mut()
            .insert_resource(State::new(InGamePhase::Running));
        assert!(frame(&mut app, -0.75).is_empty());
        assert!(frame(&mut app, -3.0).is_empty());
        // The load/respawn frame rejects even a plausible swept crossing.
        app.world_mut().write_message(Respawn);
        assert!(frame(&mut app, -1.0).is_empty());
    }

    #[test]
    fn avatar_impact_emergency_yield_only_for_confirmed_autonomous_contact() {
        use bevy::ecs::system::RunSystemOnce;
        const HULL: &[Pillar] = &[Pillar {
            x: 0.0,
            z: 0.0,
            radius: 0.8,
            bottom: 0.0,
            top: 1.6,
        }];
        let mut world = World::new();
        world.init_resource::<Contacts>();
        world.init_resource::<Messages<Respawn>>();
        let actor = world
            .spawn((
                Player::default(),
                Transform::from_xyz(1.0, 0.0, 0.0),
                super::super::RecoveryPhase::KnockedDown,
            ))
            .id();
        let patrol = world
            .spawn((Patrol::default(), Collider(HULL), Transform::IDENTITY))
            .id();
        let car = world
            .spawn((Vehicle::default(), Collider(HULL), Transform::IDENTITY))
            .id();
        let hit = Knockdown {
            target: actor,
            point: Vec3::Y,
            impulse: Vec3::X,
        };
        world.resource_mut::<Contacts>().pending_vehicle = Some((patrol, hit));
        confirm_vehicle_impact(
            &mut world,
            Knockdown {
                impulse: Vec3::Z,
                ..hit
            },
        );
        assert!(world.get::<ImpactYield>(patrol).is_none());
        world.resource_mut::<Contacts>().pending_vehicle = Some((car, hit));
        confirm_vehicle_impact(&mut world, hit);
        assert!(world.get::<ImpactYield>(car).is_none());
        world.resource_mut::<Contacts>().pending_vehicle = Some((patrol, hit));
        confirm_vehicle_impact(&mut world, hit);
        assert!(world.get::<ImpactYield>(patrol).is_some());
        world
            .run_system_once(release_yields)
            .expect("yield while beside body");
        assert!(world.get::<ImpactYield>(patrol).is_some());
        world
            .get_mut::<Transform>(actor)
            .expect("actor")
            .translation
            .x = 4.0;
        world
            .run_system_once(release_yields)
            .expect("release after separation");
        assert!(world.get::<ImpactYield>(patrol).is_none());
        world
            .get_mut::<Transform>(actor)
            .expect("actor")
            .translation
            .x = 1.0;
        world.resource_mut::<Contacts>().pending_vehicle = Some((patrol, hit));
        confirm_vehicle_impact(&mut world, hit);
        assert!(world.get::<ImpactYield>(patrol).is_some());
        world.write_message(Respawn);
        world
            .run_system_once(release_yields)
            .expect("release on load/respawn");
        assert!(world.get::<ImpactYield>(patrol).is_none());
    }
}
