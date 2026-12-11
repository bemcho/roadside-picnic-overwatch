//! How a Perimeter gun shoots: locked on, it spins its barrels up, fires
//! tracer bursts while aimed and brings the target down once enough rounds
//! have landed; then its barrels spin down and the scan resumes.

use bevy::prelude::*;

use crate::player::vehicle::{Driving, Seat};
use crate::player::{Cause, Died, Locomotion, Mortal, Player, Stride};

use super::super::rescue::Slung;
use super::super::terrain::lattice_hash;
use super::super::wildlife::Downed;
use super::scan::{PRONE, STALKER_RADIUS, STANDING, Target};
use super::{Gun, Tracer, Turret};

/// Seconds for the barrels to spin up to firing speed, and to stop again.
const SPIN_UP: f32 = 1.0;
const SPIN_DOWN: f32 = 1.6;
/// The gun fires only while pointing this close to its target, in radians (3 degrees).
const AIMED: f32 = 0.052;
/// Seconds of fire in a burst and between bursts.
const BURST: f32 = 0.6;
const PAUSE: f32 = 0.35;
/// Seconds of fire on target that bring a creature, or the stalker, down
/// (once the rounds have flown there).
const CREATURE_HITS: f32 = 0.3;
const STALKER_HITS: f32 = 0.5;
/// How far a tracer flies at most, in meters.
const TRACER_RANGE: f32 = 480.0;

/// A gun fires a burst at `at`, its muzzle.
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct GunSound {
    pub at: Vec3,
    pub gun: Gun,
}

/// A gun's hold on a target, and its fire at it so far.
#[derive(Clone, Copy, Debug)]
pub(super) struct Lock {
    pub(super) target: Target,
    /// Seconds spent firing, bursts and pauses, of which `hits` on target.
    firing: f32,
    hits: f32,
    /// Rounds owed to the next tracer.
    shots: f32,
}

impl Lock {
    pub(super) fn new(target: Target) -> Self {
        Self {
            target,
            firing: 0.0,
            hits: 0.0,
            shots: 0.0,
        }
    }
}

impl Gun {
    /// How fast the head turns, in radians per second.
    pub(super) fn traverse(self) -> f32 {
        match self {
            Gun::Gatling => 1.4,
            Gun::Naval => 0.9,
        }
    }

    /// Tracers a second (one round in several carries one), their speed in m/s and their spread in radians.
    fn tracers(self) -> (f32, f32, f32) {
        match self {
            Gun::Gatling => (14.0, 450.0, 0.010),
            Gun::Naval => (6.0, 380.0, 0.005),
        }
    }

    /// How fast the barrels spin at firing speed, in radians per second, and how big a tracer is.
    fn barrels(self) -> (f32, f32) {
        match self {
            Gun::Gatling => (42.0, 1.0),
            Gun::Naval => (9.0, 1.6),
        }
    }
}

/// A living body, or a crewed vehicle, a gun's rounds would strike on their way.
#[derive(Clone, Copy, Debug)]
pub(super) struct Body {
    entity: Entity,
    feet: Vec3,
    radius: f32,
    height: f32,
}

impl Body {
    /// Whether this body stands in the way of rounds from `muzzle` to `target`:
    /// within its radius of the segment on the ground, at a height the
    /// segment passes between its feet and its head. The target itself never
    /// blocks, and a body behind it (past the segment's end) is clear.
    pub(super) fn blocks(&self, muzzle: Vec3, target: &Target) -> bool {
        if self.entity == target.entity {
            return false;
        }
        let aim = target.feet + Vec3::Y * target.height * 0.5;
        let (from, along) = (muzzle.xz(), (aim - muzzle).xz());
        let length_squared = along.length_squared();
        let reach = if length_squared > 1e-6 {
            ((self.feet.xz() - from).dot(along) / length_squared).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let passing = muzzle.lerp(aim, reach);
        passing.xz().distance(self.feet.xz()) < self.radius
            && (self.feet.y..=self.feet.y + self.height).contains(&passing.y)
    }
}

/// What a gun did this frame: started a burst, fired tracers, brought a target down.
#[derive(Default, Debug)]
pub(super) struct Volley {
    burst: bool,
    shots: u32,
    hit: Option<Target>,
}

impl Turret {
    /// Spins the barrels and, locked on and aimed, fires in bursts; the target
    /// falls once enough fire has reached it, and the gun lets it go. While
    /// something stands in the line of fire (`blocked`) the barrels spin on but
    /// the burst clock, the rounds and the hit wait.
    fn shoot(&mut self, dt: f32, blocked: bool) -> Volley {
        let spin = if self.lock.is_some() {
            dt / SPIN_UP
        } else {
            -dt / SPIN_DOWN
        };
        self.spin = (self.spin + spin).clamp(0.0, 1.0);
        self.turn += self.spin * self.gun.barrels().0 * dt;
        self.flash = false;
        let mut volley = Volley::default();
        let Some(mut lock) = self.lock else {
            return volley;
        };
        if blocked || self.spin < 1.0 || self.aim_error(lock.target.feet) > AIMED {
            return volley;
        }
        let cycle = BURST + PAUSE;
        let before = lock.firing;
        lock.firing += dt;
        if lock.firing % cycle < BURST {
            volley.burst =
                before == 0.0 || (before / cycle).floor() < (lock.firing / cycle).floor();
            lock.hits += dt;
            lock.shots += dt * self.gun.tracers().0;
            volley.shots = lock.shots as u32;
            lock.shots = lock.shots.fract();
            self.flash = true;
        }
        self.lock = Some(lock);
        let flight = self.muzzle_at().distance(lock.target.feet) / self.gun.tracers().1;
        let needed = if lock.target.who.is_some() {
            STALKER_HITS
        } else {
            CREATURE_HITS
        };
        if lock.hits >= needed + flight {
            volley.hit = Some(lock.target);
            self.release();
        }
        volley
    }

    /// A tracer from the muzzle at `target`, spread by round, flying until it reaches it.
    fn tracer(&self, target: &Target) -> (Tracer, Transform) {
        let (_, speed, spread) = self.gun.tracers();
        let muzzle = self.muzzle_at();
        let aim = target.feet + Vec3::Y * target.height * 0.5;
        let jitter = |channel| {
            (lattice_hash(self.rounds as i32, self.base.z as i32, channel) * 2.0 - 1.0) * spread
        };
        let direction = (aim - muzzle).normalize_or(Vec3::NEG_X);
        let velocity = Quat::from_euler(EulerRot::YXZ, jitter(0x7AC3), jitter(0x7AC4), 0.0)
            * direction
            * speed;
        let pose = Transform::from_translation(muzzle)
            .looking_to(velocity, Vec3::Y)
            .with_scale(Vec3::splat(self.gun.barrels().1));
        let life = muzzle.distance(aim).min(TRACER_RANGE) / speed;
        (Tracer { velocity, life }, pose)
    }
}

/// How bright the muzzle flash flickers, from 0.55 to 1, as the barrels turn.
pub(super) fn flicker(turn: f32) -> f32 {
    0.55 + 0.45 * (turn * 7.3).sin().abs()
}

/// Which side a creature hit from `muzzle` falls to: away from the gun.
fn fall_side(target: &Target, muzzle: Vec3) -> f32 {
    let right = target.facing * Vec3::X;
    if right.dot(target.feet - muzzle) >= 0.0 {
        1.0
    } else {
        -1.0
    }
}

/// The death a hit on `target` is: the stalker's or Arthur's where they
/// stood; a creature (no `who`) is only downed.
fn shot_dead(target: &Target) -> Option<Died> {
    target.who.map(|who| Died {
        who,
        cause: Cause::Gun,
        at: target.feet,
    })
}

/// The bodies that can stand in a gun's line of fire: the stalker (on foot,
/// or aboard a vehicle, which is then the body), and Arthur.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Bodies<'w, 's> {
    stalkers: Stalkers<'w, 's>,
    companions: Companions<'w, 's>,
    vehicles: Query<'w, 's, (&'static Transform, &'static Seat), Without<Tracer>>,
}

// Not one the rescue helicopter has in hand: aboard, out of the line.
type Stalkers<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        Option<&'static Driving>,
        &'static Locomotion,
    ),
    (With<Player>, Without<Slung>, Without<Tracer>),
>;
type Companions<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static Transform, &'static Stride),
    (With<Mortal>, Without<Player>, Without<Tracer>),
>;

impl Bodies<'_, '_> {
    fn all(&self) -> impl Iterator<Item = Body> + '_ {
        let stalkers = self.stalkers.iter().map(|(entity, pose, driving, motion)| {
            let crewed = driving.and_then(|driving| self.vehicles.get(driving.0).ok());
            match crewed {
                Some((hull, seat)) => {
                    let half = seat.half_hull();
                    Body {
                        entity,
                        feet: hull.translation,
                        radius: half.x.max(half.z),
                        height: half.y * 2.0,
                    }
                }
                None => Body {
                    entity,
                    feet: pose.translation,
                    radius: STALKER_RADIUS,
                    height: if motion.gait.is_prone() {
                        PRONE
                    } else {
                        STANDING
                    },
                },
            }
        });
        let companions = self.companions.iter().map(|(entity, pose, stride)| Body {
            entity,
            feet: pose.translation,
            radius: STALKER_RADIUS,
            height: if stride.0.is_prone() { PRONE } else { STANDING },
        });
        stalkers.chain(companions)
    }
}

/// Fires the locked guns: burst sounds, tracers from the pool and what they bring down.
pub(super) fn fire_turrets(
    time: Res<Time>,
    mut commands: Commands,
    mut turrets: Query<&mut Turret>,
    mut tracers: Query<(&mut Tracer, &mut Transform, &mut Visibility)>,
    (mut deaths, mut sounds): (MessageWriter<Died>, MessageWriter<GunSound>),
    bodies: Bodies,
    mut in_the_way: Local<Vec<Body>>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    in_the_way.clear();
    in_the_way.extend(bodies.all());
    let mut idle = tracers.iter_mut().filter(|(tracer, ..)| tracer.life <= 0.0);
    for mut turret in &mut turrets {
        let aim = turret.lock.map(|lock| lock.target);
        let muzzle = turret.muzzle_at();
        let blocked =
            aim.is_some_and(|target| in_the_way.iter().any(|b| b.blocks(muzzle, &target)));
        let volley = turret.shoot(dt, blocked);
        if volley.burst {
            sounds.write(GunSound {
                at: muzzle,
                gun: turret.gun,
            });
        }
        if let Some(target) = aim {
            for _ in 0..volley.shots {
                turret.rounds = turret.rounds.wrapping_add(1);
                let Some((mut tracer, mut pose, mut visibility)) = idle.next() else {
                    break;
                };
                (*tracer, *pose) = turret.tracer(&target);
                *visibility = Visibility::Inherited;
            }
        }
        let Some(target) = volley.hit else {
            continue;
        };
        if let Some(died) = shot_dead(&target) {
            deaths.write(died);
        } else {
            let side = fall_side(&target, muzzle);
            commands
                .entity(target.entity)
                .try_insert(Downed::shot(side));
        }
    }
}

/// Flies the tracers in flight and puts them back in the pool when spent.
pub(super) fn fly_tracers(
    time: Res<Time>,
    mut tracers: Query<(&mut Tracer, &mut Transform, &mut Visibility)>,
) {
    let dt = time.delta_secs();
    for (mut tracer, mut pose, mut visibility) in &mut tracers {
        if tracer.life <= 0.0 {
            continue;
        }
        tracer.life -= dt;
        pose.translation += tracer.velocity * dt;
        if tracer.life <= 0.0 {
            *visibility = Visibility::Hidden;
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::super::cordon::PERIMETER_X;
    use super::super::{Effects, Post, ZONE_HEADING, draw_beams, pose_turret_parts, posts, scan};
    use super::*;
    use crate::player::{Cause, Respawn, Who};
    use crate::world::CreatureKind;
    use crate::world::InstitutePass;
    use crate::world::places::{Describe, Place};
    use crate::world::terrain::Terrain;
    use crate::world::{Weather, WorldClock};

    fn locked_gun(gun: Gun, stalker: bool) -> Turret {
        let effects = Effects {
            beam: Entity::PLACEHOLDER,
            spot: Entity::PLACEHOLDER,
            flash: Entity::PLACEHOLDER,
        };
        let mut turret = Turret::new(gun, Vec3::new(PERIMETER_X, 9.0, 0.0), 0.0, effects);
        turret.yaw = ZONE_HEADING;
        turret.lock = Some(Lock::new(Target {
            entity: Entity::PLACEHOLDER,
            feet: Vec3::new(PERIMETER_X - 150.0, 0.0, 0.0),
            radius: 0.5,
            height: 1.0,
            facing: Quat::IDENTITY,
            who: stalker.then_some(Who::Stalker),
        }));
        turret
    }

    /// Seconds until the gun brings its target down, with its first burst's time and the tracers fired.
    fn fire_until_hit(turret: &mut Turret) -> (f32, f32, u32) {
        let (mut time, mut first, mut shots) = (0.0, f32::INFINITY, 0);
        while time < 10.0 {
            time += 0.02;
            let volley = turret.shoot(0.02, false);
            if volley.burst {
                first = first.min(time);
            }
            shots += volley.shots;
            if volley.hit.is_some() {
                return (time, first, shots);
            }
        }
        panic!("the gun never brought its target down");
    }

    #[test]
    fn a_gun_spins_up_fires_bursts_and_brings_a_creature_down_then_spins_down() {
        let mut gun = locked_gun(Gun::Gatling, false);
        let (hit, first, shots) = fire_until_hit(&mut gun);
        assert!((1.0..1.1).contains(&first), "first burst at {first} s");
        let flight = 150.0 / gun.gun.tracers().1;
        assert!(
            hit >= first + CREATURE_HITS + flight - 0.05,
            "hit at {hit} s"
        );
        assert!(hit < 3.5 && shots >= 5, "{hit} s, {shots} tracers");
        assert!(gun.lock.is_none(), "it lets the target go");
        gun.shoot(1.0, false);
        assert!(gun.spin < 0.5 && !gun.flash);
    }

    #[test]
    fn a_hit_on_the_stalker_is_a_gun_death_where_they_stood() {
        let gun = locked_gun(Gun::Gatling, true);
        let target = gun.lock.map(|lock| lock.target).expect("locked");
        let died = Died {
            who: Who::Stalker,
            cause: Cause::Gun,
            at: target.feet,
        };
        assert_eq!(shot_dead(&target), Some(died));
        let creature = locked_gun(Gun::Gatling, false);
        let target = creature.lock.map(|lock| lock.target).expect("locked");
        assert_eq!(shot_dead(&target), None, "a creature is only downed");
    }

    #[test]
    fn the_stalker_takes_longer_and_a_gun_off_aim_holds_fire() {
        let (creature, ..) = fire_until_hit(&mut locked_gun(Gun::Naval, false));
        let (stalker, ..) = fire_until_hit(&mut locked_gun(Gun::Naval, true));
        assert!(stalker > creature);
        let mut gun = locked_gun(Gun::Gatling, true);
        gun.yaw += 0.2;
        for _ in 0..200 {
            let volley = gun.shoot(0.02, false);
            assert!(!volley.burst && volley.shots == 0 && volley.hit.is_none());
        }
    }

    #[test]
    fn tracers_fly_from_the_muzzle_to_the_target_and_no_further() {
        let gun = locked_gun(Gun::Gatling, false);
        let target = gun.lock.map(|lock| lock.target).expect("locked");
        let (tracer, pose) = gun.tracer(&target);
        assert_eq!(pose.translation, gun.muzzle_at());
        let landing = pose.translation + tracer.velocity * tracer.life;
        let aim = target.feet + Vec3::Y * 0.5;
        assert!(
            landing.distance(aim) < 3.0,
            "lands {} m off",
            landing.distance(aim)
        );
        let (_, speed, _) = Gun::Gatling.tracers();
        assert!((tracer.velocity.length() - speed).abs() < 0.01);
    }

    fn body_at(x: f32, z: f32) -> Body {
        Body {
            entity: Entity::from_raw_u32(7).expect("a valid index"),
            feet: Vec3::new(PERIMETER_X - x, 0.0, z),
            radius: STALKER_RADIUS,
            height: STANDING,
        }
    }

    /// A creature target 150 m out, its middle 0.5 m up, the gun muzzle high on the wall.
    fn creature_line() -> (Vec3, Target) {
        let gun = locked_gun(Gun::Gatling, false);
        (
            gun.muzzle_at(),
            gun.lock.map(|lock| lock.target).expect("locked"),
        )
    }

    #[test]
    fn a_body_on_the_line_of_fire_blocks_it_beside_or_behind_the_target_does_not() {
        let (muzzle, target) = creature_line();
        // The line is 9 m up at the wall and 0.5 m over the creature: about 1.5 m high at 145 m.
        assert!(body_at(145.0, 0.0).blocks(muzzle, &target), "on the line");
        assert!(
            body_at(145.0, 0.3).blocks(muzzle, &target),
            "within its radius"
        );
        assert!(!body_at(145.0, 1.0).blocks(muzzle, &target), "beside it");
        assert!(
            !body_at(155.0, 0.0).blocks(muzzle, &target),
            "behind the target"
        );
        assert!(
            !body_at(20.0, 0.0).blocks(muzzle, &target),
            "the line passes over their head"
        );
        let mut itself = body_at(145.0, 0.0);
        itself.entity = target.entity;
        assert!(
            !itself.blocks(muzzle, &target),
            "the target is never in its own way"
        );
    }

    #[test]
    fn a_gun_holds_fire_while_blocked_and_fires_again_once_clear() {
        let mut gun = locked_gun(Gun::Gatling, false);
        for _ in 0..200 {
            let volley = gun.shoot(0.02, true);
            assert!(!volley.burst && volley.shots == 0 && volley.hit.is_none());
            assert!(!gun.flash);
        }
        assert_eq!(gun.spin, 1.0, "the barrels keep spinning");
        assert!(gun.lock.is_some(), "and the lock holds");
        let (hit, first, _) = fire_until_hit(&mut gun);
        assert!(
            first < 0.1 && hit < 2.0,
            "fires at once when clear: {first}, {hit}"
        );
    }

    #[test]
    fn a_blocked_stalker_target_is_not_his_own_blocker() {
        let gun = locked_gun(Gun::Gatling, true);
        let target = gun.lock.map(|lock| lock.target).expect("locked");
        let mut stalker = body_at(150.0, 0.0);
        stalker.entity = target.entity;
        assert!(!stalker.blocks(gun.muzzle_at(), &target));
    }

    /// The full game's gun systems, stepping at 20 Hz as `TurretPlugin` chains
    /// them (`turrets.rs`).
    const STEP: Duration = Duration::from_millis(50);

    /// A Mutt's targeting hull, as `wildlife::spawn_seen` sets it: the radius
    /// and height a gun judges it by.
    const MUTT: (f32, f32) = (0.90, 1.15);

    /// A gun on the wall locked on a creature, and the line its rounds take:
    /// from the muzzle to the creature's middle.
    struct Line {
        terrain: Terrain,
        post: Post,
        muzzle: Vec3,
        feet: Vec3,
    }

    impl Line {
        /// The gun-lock walk's scene (`--place gun-lock 600 92`): the post
        /// nearest z 92, the one the Institute gate pushed clear, with a Mutt
        /// where its beam will meet the ground on the first step.
        fn walk() -> Self {
            let terrain = Terrain::new();
            let post = posts(&terrain)
                .min_by(|a, b| (a.base.z - 92.0).abs().total_cmp(&(b.base.z - 92.0).abs()))
                .expect("the Perimeter has guns");
            let none = Entity::PLACEHOLDER;
            let effects = Effects {
                beam: none,
                spot: none,
                flash: none,
            };
            let mut probe = Turret::new(post.gun, post.base, post.phase, effects);
            probe.sweep(&terrain, STEP.as_secs_f32());
            let feet = probe.end;
            // The muzzle once the locked head has turned onto the creature.
            probe.yaw = (feet.x - post.base.x).atan2(feet.z - post.base.z);
            let muzzle = probe.muzzle_at();
            Self {
                terrain,
                post,
                muzzle,
                feet,
            }
        }

        /// What the gun aims at: the creature's middle.
        fn aim(&self) -> Vec3 {
            self.feet + Vec3::Y * MUTT.1 * 0.5
        }

        fn target(&self, entity: Entity) -> Target {
            Target {
                entity,
                feet: self.feet,
                radius: MUTT.0,
                height: MUTT.1,
                facing: Quat::IDENTITY,
                who: None,
            }
        }

        /// Where the line passes `above` meters over the ground, bisected
        /// between the muzzle and the creature's middle.
        fn over(&self, above: f32) -> Vec3 {
            let (muzzle, aim) = (self.muzzle, self.aim());
            let height = |t: f32| {
                let at = muzzle.lerp(aim, t);
                at.y - self.terrain.mesh_height_at(at.xz())
            };
            let (mut low, mut high) = (0.0, 1.0);
            assert!(
                height(low) > above && height(high) < above,
                "the line does not pass {above} m over the ground"
            );
            for _ in 0..40 {
                let mid = (low + high) * 0.5;
                if height(mid) > above {
                    low = mid;
                } else {
                    high = mid;
                }
            }
            let at = muzzle.lerp(aim, (low + high) * 0.5);
            Vec3::new(at.x, self.terrain.mesh_height_at(at.xz()), at.z)
        }

        /// `over`'s spot moved `across` meters to one side of the line: a body
        /// standing there is that far off the rounds' path.
        fn beside(&self, above: f32, across: f32) -> Vec3 {
            let at = self.over(above);
            let along = (self.feet.xz() - self.muzzle.xz()).normalize_or(Vec2::NEG_X);
            let moved = at.xz() + Vec2::new(-along.y, along.x) * across;
            Vec3::new(moved.x, self.terrain.mesh_height_at(moved), moved.y)
        }
    }

    /// What one frame told: the bursts heard, a tracer in flight, the creature
    /// lying down, and the deaths sent.
    #[derive(Clone, Copy, Debug, Default)]
    struct News {
        bursts: usize,
        flight: bool,
        downed: bool,
        deaths: usize,
    }

    impl News {
        fn and(self, next: Self) -> Self {
            Self {
                bursts: self.bursts + next.bursts,
                flight: self.flight || next.flight,
                downed: self.downed || next.downed,
                deaths: self.deaths + next.deaths,
            }
        }
    }

    /// A full app running the real gun systems: the scan, fire and tracer
    /// systems, one gun locked on one Mutt, and the tracer pool.
    struct Scene {
        app: App,
        line: Line,
        creature: Entity,
        gun: Entity,
        tracers: Vec<Entity>,
    }

    impl Scene {
        fn new() -> Self {
            let line = Line::walk();
            let mut app = App::new();
            let noon = WorldClock::at(12.0);
            app.insert_resource(Time::<()>::default())
                .insert_resource(noon)
                // A clear noon: no ground fog to hide the Mutt.
                .insert_resource(Weather {
                    fog: 0.0,
                    ..gt_atmos::Atmos::default().weather(&noon)
                })
                .insert_resource(line.terrain.clone())
                .add_message::<Died>()
                .add_message::<Respawn>()
                .add_message::<GunSound>()
                .add_systems(
                    Update,
                    (
                        scan::mark_trespassers,
                        scan::aim_turrets,
                        fire_turrets,
                        fly_tracers,
                        (draw_beams, pose_turret_parts),
                    )
                        .chain(),
                );
            let world = app.world_mut();
            let mut effect = || {
                world
                    .spawn((Transform::default(), Visibility::default()))
                    .id()
            };
            let effects = Effects {
                beam: effect(),
                spot: effect(),
                flash: effect(),
            };
            world
                .entity_mut(effects.flash)
                .insert((Visibility::Hidden, PointLight::default()));
            let tracers = (0..8)
                .map(|_| {
                    world
                        .spawn((Tracer::default(), Transform::default(), Visibility::Hidden))
                        .id()
                })
                .collect();
            let gun = world
                .spawn(Turret::new(
                    line.post.gun,
                    line.post.base,
                    line.post.phase,
                    effects,
                ))
                .id();
            let creature = world
                .spawn((
                    Transform::from_translation(line.feet),
                    Describe {
                        place: Place::Creature(CreatureKind::Mutt),
                        radius: MUTT.0,
                        height: MUTT.1,
                    },
                ))
                .id();
            Self {
                app,
                line,
                creature,
                gun,
                tracers,
            }
        }

        /// A standing stalker at `feet`: a body in the line of fire, and no
        /// target (a restored save is no trespasser).
        fn stand_stalker(&mut self, feet: Vec3) -> Entity {
            self.app
                .world_mut()
                .spawn((Player::default(), Transform::from_translation(feet)))
                .id()
        }

        fn move_stalker(&mut self, stalker: Entity, feet: Vec3) {
            if let Some(mut pose) = self.app.world_mut().get_mut::<Transform>(stalker) {
                pose.translation = feet;
            }
        }

        /// One game frame, at the step the app's clock took.
        fn step(&mut self) -> News {
            self.app.world_mut().resource_mut::<Time>().advance_by(STEP);
            self.app.update();
            let world = self.app.world_mut();
            let bursts = world.resource_mut::<Messages<GunSound>>().drain().count();
            let deaths = world.resource_mut::<Messages<Died>>().drain().count();
            let flight = self.tracers.iter().any(|&tracer| {
                world
                    .get::<Tracer>(tracer)
                    .is_some_and(|tracer| tracer.life > 0.0)
            });
            let downed = world.get::<Downed>(self.creature).is_some();
            News {
                bursts,
                flight,
                downed,
                deaths,
            }
        }

        /// Steps until the creature lies down or `seconds` pass.
        fn run_until_down(&mut self, seconds: f32) -> News {
            let frames = (seconds / STEP.as_secs_f32()) as usize;
            let mut news = News::default();
            for _ in 0..frames {
                news = news.and(self.step());
                if news.downed {
                    break;
                }
            }
            news
        }

        /// The gun's own state: how far the barrels have spun up, whether the
        /// lock holds and whether the muzzle flashes this frame.
        fn gun_state(&self) -> (f32, bool, bool) {
            let turret = self.app.world().get::<Turret>(self.gun).expect("the gun");
            (turret.spin, turret.lock.is_some(), turret.flash)
        }
    }

    #[test]
    fn the_full_app_draws_the_beam_to_the_feet_and_tracers_from_the_muzzle_to_the_middle() {
        let mut scene = Scene::new();
        for _ in 0..120 {
            if !scene.step().flight {
                continue;
            }
            let world = scene.app.world();
            let gun = world.get::<Turret>(scene.gun).expect("the gun");
            assert!(
                gun.lock.is_some(),
                "the first tracer leaves during the lock"
            );
            let muzzle = scene.line.muzzle;
            let aim = scene.line.aim();
            // The scan beam ends at the Mutt's FEET, while Body::blocks
            // tests the segment to its middle. They have a common muzzle,
            // not a common end. Check the drawn unit cylinder's two ends.
            let beam = world
                .get::<Transform>(gun.effects.beam)
                .expect("the scan beam");
            assert!(beam.transform_point(-Vec3::Y * 0.5).distance(muzzle) < 0.01);
            assert!(
                beam.transform_point(Vec3::Y * 0.5)
                    .distance(scene.line.feet)
                    < 0.01
            );
            for &entity in &scene.tracers {
                let tracer = world.get::<Tracer>(entity).expect("pooled tracer");
                if tracer.life <= 0.0 {
                    continue;
                }
                let pose = world.get::<Transform>(entity).expect("tracer pose");
                assert_eq!(
                    world.get::<Visibility>(entity),
                    Some(&Visibility::Inherited)
                );
                // A zero-scale tracer would pass every pose check below
                // while staying invisible.
                assert!(pose.scale.min_element() > 0.0);
                // fly_tracers already advanced the freshly spawned tracer
                // one frame. Recover its origin, to within a centimetre.
                let origin = pose.translation - tracer.velocity * STEP.as_secs_f32();
                assert!(origin.distance(muzzle) < 0.01, "tracer origin: {origin}");
                let forward = tracer.velocity.normalize();
                assert!((pose.rotation * Vec3::NEG_Z).distance(forward) < 0.001);
                // The nominal line is to the middle, with intentional spread
                // (up to 0.010 rad on each axis). The direction may differ
                // by 0.015 rad; the nominal travel length must still agree
                // within a centimetre.
                let nominal = aim - muzzle;
                assert!(forward.angle_between(nominal) < 0.015);
                let landing = pose.translation + tracer.velocity * tracer.life;
                assert!(
                    (landing.distance(origin) - nominal.length()).abs() < 0.01,
                    "tracer travel length disagrees with the firing segment"
                );
                assert!(
                    landing.distance(aim) < nominal.length() * 0.015 + 0.01,
                    "tracer ends outside the nominal line's spread: {landing}"
                );
            }
            return;
        }
        panic!("no tracer in flight");
    }

    #[test]
    fn a_creature_outside_the_scan_sector_or_beyond_its_reach_is_never_engaged() {
        // scan::sweep scans +/-60 degrees about -X and reaches at most
        // 400 m (with the body's catch margin). These Mutts are both still
        // in the Zone, but one is well outside the angle at a valid radius,
        // the other straight ahead beyond even the 450 m lock-retention range.
        // This pins acquisition, not release of an existing lock.
        for offset in [Vec2::new(-50.0, 200.0), Vec2::new(-500.0, 0.0)] {
            let mut scene = Scene::new();
            let at = scene.line.post.base.xz() + offset;
            let feet = Vec3::new(at.x, scene.line.terrain.mesh_height_at(at), at.y);
            scene
                .app
                .world_mut()
                .get_mut::<Transform>(scene.creature)
                .expect("the Mutt")
                .translation = feet;
            // 37 seconds covers one full reach cycle and more than a full
            // heading sweep, rather than just the first scan frame.
            for frame in 0..740 {
                let news = scene.step();
                let (_, locked, flash) = scene.gun_state();
                assert!(!locked && !flash, "{offset:?}, frame {frame}: engaged");
                let gun = scene.app.world().get::<Turret>(scene.gun).expect("the gun");
                let span = (gun.end - gun.base).xz();
                assert!(span.normalize().dot(Vec2::NEG_X) >= 0.5 - 1e-4);
                assert!(span.length() <= 400.01);
                assert_eq!(
                    (news.bursts, news.flight, news.downed, news.deaths),
                    (0, false, false, 0),
                    "{offset:?}, frame {frame}: {news:?}"
                );
            }
        }
    }

    #[test]
    fn a_gun_brings_a_creature_down_with_a_standing_body_on_the_line_or_two_metres_off_it() {
        // On the line where the rounds pass 2.5 m up, over a standing
        // stalker's head; and on the spot where they come down to 1 m — which
        // blocks — moved 2 m aside.
        for (above, across) in [(2.5, 0.0), (1.0, 2.0)] {
            let mut scene = Scene::new();
            let feet = scene.line.beside(above, across);
            scene.stand_stalker(feet);
            let news = scene.run_until_down(6.0);
            assert!(
                news.bursts >= 1 && news.flight && news.downed,
                "{across} m off the line: the Mutt did not fall ({news:?})"
            );
            assert_eq!(news.deaths, 0, "the stalker is not a target");
        }
    }

    #[test]
    fn a_body_the_rounds_come_down_to_holds_the_fire_until_it_steps_two_metres_aside() {
        let mut scene = Scene::new();
        let blocked = scene.line.over(1.0);
        let stalker = scene.stand_stalker(blocked);
        // Two seconds: the barrels spin up to firing speed and the lock holds,
        // but nothing leaves the gun and the Mutt stays on its feet.
        for frame in 0..40 {
            let held = scene.step();
            assert_eq!(
                (held.bursts, held.flight, held.downed, held.deaths),
                (0, false, false, 0),
                "frame {frame}: the gun fired through the body: {held:?}"
            );
            let (_, _, flash) = scene.gun_state();
            assert!(!flash, "frame {frame}: no muzzle flash while blocked");
            let world = scene.app.world();
            let gun = world.get::<Turret>(scene.gun).expect("the gun");
            assert_eq!(
                world.get::<Visibility>(gun.effects.flash),
                Some(&Visibility::Hidden)
            );
        }
        let (spin, locked, _) = scene.gun_state();
        assert!(spin >= 1.0, "the barrels keep spinning: {spin}");
        assert!(locked, "the lock holds");
        // Two metres aside the whole body clears the line: the burst starts.
        let aside = scene.line.beside(1.0, 2.0);
        scene.move_stalker(stalker, aside);
        let news = scene.run_until_down(6.0);
        assert!(
            news.bursts >= 1 && news.flight && news.downed,
            "once clear: no burst, tracer or fall ({news:?})"
        );
        assert_eq!(news.deaths, 0);
    }

    #[test]
    fn the_guns_leave_anyone_on_institute_business_alone() {
        // Chapter 1's Kirill, standing where the beam comes down: shot without
        // the pass (the control), never even locked on with it.
        for (pass, dies) in [(false, true), (true, false)] {
            let mut scene = Scene::new();
            let feet = scene.line.feet;
            let world = scene.app.world_mut();
            world.despawn(scene.creature);
            let kirill = world
                .spawn((
                    Mortal(Who::Kirill),
                    Stride::default(),
                    Transform::from_translation(feet),
                ))
                .id();
            if pass {
                world.entity_mut(kirill).insert(InstitutePass);
            }
            let (mut locked, mut deaths) = (false, 0);
            for _ in 0..(6.0 / STEP.as_secs_f32()) as usize {
                deaths += scene.step().deaths;
                locked |= scene.gun_state().1;
                if deaths > 0 {
                    break;
                }
            }
            assert_eq!((locked, deaths > 0), (dies, dies), "pass: {pass}");
        }
    }

    #[test]
    fn on_a_gun_s_line_only_a_body_the_rounds_come_down_to_blocks_it() {
        let line = Line::walk();
        let muzzle = line.muzzle;
        let creature = line.target(Entity::from_raw_u32(9).expect("a valid index"));
        // The muzzle stands about 11 m over the ground at the wall.
        assert!(
            muzzle.y - line.terrain.mesh_height_at(muzzle.xz()) > 10.0,
            "muzzle {} m up",
            muzzle.y - line.terrain.mesh_height_at(muzzle.xz())
        );
        let stalker = |feet: Vec3, height: f32| Body {
            entity: Entity::from_raw_u32(7).expect("a valid index"),
            feet,
            radius: STALKER_RADIUS,
            height,
        };
        // Standing, 1.8 m: the rounds come down through them only near the
        // creature, not where they pass overhead or 2 m aside.
        assert!(
            stalker(line.over(1.0), STANDING).blocks(muzzle, &creature),
            "standing where the line is 1 m up"
        );
        assert!(
            !stalker(line.beside(1.0, 2.0), STANDING).blocks(muzzle, &creature),
            "2 m aside"
        );
        assert!(
            !stalker(line.over(2.5), STANDING).blocks(muzzle, &creature),
            "the rounds pass over their head"
        );
        // A crawler, 0.5 m, is under them even where the line comes down to
        // 0.6 m over the ground: only the ground's own dip just short of the
        // creature can bring the rounds into a crawler.
        assert!(
            !stalker(line.over(0.6), PRONE).blocks(muzzle, &creature),
            "a crawler is under the rounds"
        );
        assert!(
            stalker(line.over(0.6), STANDING).blocks(muzzle, &creature),
            "a standing body still reaches them where they are 0.6 m up"
        );
        // The armored car's hull: `CAR_SEAT`'s half hull, from 3.5 cm over
        // the ground, so it reaches the line where a standing body does and
        // higher, up to its 2.44 m roof.
        let car = |ground: Vec3| {
            let half = crate::player::vehicle::CAR_SEAT.half_hull();
            let hull = crate::player::vehicle::parked_vehicle(ground);
            Body {
                entity: Entity::from_raw_u32(8).expect("a valid index"),
                feet: Vec3::new(ground.x, hull.translation.y, ground.z),
                radius: half.x.max(half.z),
                height: half.y * 2.0,
            }
        };
        assert!(
            car(line.over(1.0)).blocks(muzzle, &creature),
            "the car's hull reaches the line"
        );
        assert!(
            !car(line.over(3.0)).blocks(muzzle, &creature),
            "the rounds pass over the car's roof"
        );
    }
}
