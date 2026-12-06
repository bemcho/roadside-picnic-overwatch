//! The Zone's machines: a mecha stag and two walker drones that set out in
//! waves from the middle of the Zone and march east on the Perimeter,
//! steering around the same anomaly keep-outs as the Mutts,
//! over water, slopes and ruins alike, until a gun brings them down or they
//! walk into the wall and power down. Either way they fall, sink and are gone.
//! One an anomaly takes (`victims.rs`) stays there for good, a smouldering
//! wreck the remains log keeps (`bodies.rs`).

use std::f32::consts::TAU;

use bevy::prelude::*;

use crate::save::SaveRestored;
use crate::world::WorldClock;
use crate::world::cordon::PERIMETER_X;
use crate::world::explosions::Smoulder;
use crate::world::terrain::lattice_hash;
use crate::zone::remains::CreatureBody;
use crate::zone::senses::Senses;

use super::bodies::{Lies, rest_of};
use super::downed::Downed;
use super::movement::{Wildlife, dry_ground, heading};
use super::sound::MotionSound;
use super::wary::{Wariness, deeper, wariness};
use super::{
    CreatureSound, HALF_SIZE, HERD_VIEW, Kind, Route, Terrain, WildlifeModels, spawn_seen,
};
use crate::world::turrets::guarded_span;

pub(super) const MODELS: [Kind; 3] = [Kind::Mechastag, Kind::Clawdrone, Kind::Discdrone];
/// In-game hours between waves (3 real minutes), and the machines in each.
const WAVE_HOURS: f32 = 3.0;
const WAVE_SIZE: u32 = 6;
/// No new machines while this many march: the time-lapse runs waves 40 times
/// faster. Wrecks, down for good, do not count.
const MOST: usize = 36;
/// The middle of the Zone, halfway from the map's west edge to the Perimeter.
pub(super) const ZONE_MIDDLE: Vec2 = Vec2::new((PERIMETER_X - HALF_SIZE) / 2.0, 0.0);
/// How far from the middle a wave scatters, and how far a heading strays from due east.
const SCATTER: f32 = 28.0;
const STRAY: f32 = 0.17;
/// Walking speeds in m/s, the slowest and the fastest.
const SPEED: (f32, f32) = (1.1, 1.5);
/// Where a machine meets the wall: its front stops short of the Perimeter's footing.
const WALL_STOP: f32 = PERIMETER_X - 4.0;

/// Replan after each half meter of travel, not each rendered frame.
const STRIDE: f32 = 0.5;
/// Four meters ahead, sampled in half-meter steps.
const LOOK_AHEAD: usize = 8;
/// At most this much nearly sideways travel before giving up (about 5 s).
const STALL_DISTANCE: f32 = 6.0;
/// Search east from the scattered start if it lies in a keep-out.
const START_SEARCH: u32 = 60;

/// A machine on its march. The original east heading is immutable; its
/// current leg and remaining length carry across frames.
#[derive(Component, Clone, Copy, Debug)]
pub(in crate::world) struct Machine {
    heading: Vec2,
    speed: f32,
    leg: Vec2,
    remaining: f32,
    stalled: f32,
    lured: bool,
    power_down: Option<f32>,
}

impl Machine {
    pub(super) fn marching(heading: Vec2, speed: f32) -> Self {
        Self {
            heading,
            speed,
            leg: heading,
            remaining: 0.0,
            stalled: 0.0,
            lured: false,
            power_down: None,
        }
    }

    /// Only the native fixture deliberately walks into a sensed anomaly.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn lured(heading: Vec2, speed: f32) -> Self {
        Self {
            lured: true,
            ..Self::marching(heading, speed)
        }
    }

    /// Look in angular order away from the original heading, never west.
    /// A short safe leg is enough to commit; the next leg reads the live field.
    fn steer(&self, at: Vec2, senses: &Senses, wary: &mut Wariness) -> Option<Vec2> {
        wariness(senses, at.extend(0.0).xzy(), wary);
        let (south, north) = guarded_span();
        let angle = self.heading.y.atan2(self.heading.x);
        let limit = std::f32::consts::FRAC_PI_2;
        // Nearer to the original heading wins; its signed stray breaks ties.
        let side = if angle < 0.0 { -1.0 } else { 1.0 };
        // In a narrow passage, shorten the preview before declaring the
        // machine boxed in. The same keep-out still guards every step.
        [LOOK_AHEAD, 2].into_iter().find_map(|look| {
            (0..=18)
                .flat_map(|step| {
                    [side, -side].map(move |sign| angle + sign * step as f32 * limit / 18.0)
                })
                .chain([limit, -limit])
                .filter(|candidate| candidate.abs() <= limit)
                .map(Vec2::from_angle)
                .find(|leg| {
                    let end = at + *leg * (STRIDE * look as f32);
                    (south..north).contains(&end.y)
                        && (1..=look).all(|step| !deeper(&wary.fences, *leg * STRIDE * step as f32))
                })
        })
    }

    /// Move by distance rather than frame count. Return the reached position
    /// and whether the machine can keep marching, even if a replan fails.
    fn advance(
        &mut self,
        mut at: Vec2,
        mut distance: f32,
        senses: &Senses,
        wary: &mut Wariness,
    ) -> (Vec2, bool) {
        if self.lured {
            return (at + self.heading * distance, true);
        }
        while distance > 1e-5 {
            if self.remaining <= 1e-5 {
                let Some(leg) = self.steer(at, senses, wary) else {
                    return (at, false);
                };
                self.leg = leg;
                if self.leg.x < 0.05 {
                    self.stalled += STRIDE;
                    if self.stalled >= STALL_DISTANCE {
                        return (at, false);
                    }
                } else {
                    self.stalled = 0.0;
                }
                self.remaining = STRIDE;
            }
            let step = distance.min(self.remaining);
            at += self.leg * step;
            self.remaining -= step;
            distance -= step;
        }
        (at, true)
    }
}

/// Where the machines' entities live, under one root despawned with the world.
#[derive(Component)]
pub(in crate::world) struct MachineYard;

#[derive(Clone, Copy, Debug)]
struct Marcher {
    kind: Kind,
    start: Vec2,
    machine: Machine,
    phase: f32,
}

/// Wave `number`'s machines: fixed by the number, so every run sends the same ones.
fn wave(number: u32, terrain: &Terrain, senses: &Senses) -> Vec<Marcher> {
    let mut wary = Wariness::default();
    (0..WAVE_SIZE)
        .filter_map(|i| {
            let roll = |salt: u32| lattice_hash(number as i32, i as i32, 0x3AC4 + salt);
            let around = Vec2::from_angle(roll(1) * TAU) * SCATTER * roll(2).sqrt();
            // The baked central maze can cover a rolled start. Keep its
            // scatter, but move east to the first clear dry spot if needed.
            let start = (0..=START_SEARCH)
                .flat_map(|step| {
                    [0.0, 4.0, -4.0, 8.0, -8.0]
                        .map(move |z| ZONE_MIDDLE + around + Vec2::new(step as f32 * 2.0, z))
                })
                .find(|&at| {
                    if !dry_ground(terrain, at) {
                        return false;
                    }
                    wariness(senses, at.extend(0.0).xzy(), &mut wary);
                    wary.clear()
                })?;
            Some(Marcher {
                kind: MODELS[(roll(3) * MODELS.len() as f32) as usize % MODELS.len()],
                start,
                machine: Machine::marching(
                    Vec2::from_angle((roll(4) * 2.0 - 1.0) * STRAY),
                    SPEED.0 + (SPEED.1 - SPEED.0) * roll(5),
                ),
                phase: roll(6) * TAU,
            })
        })
        .collect()
}

/// When the next wave is due, and how many have set out.
#[derive(Resource, Default)]
pub(in crate::world) struct Waves {
    due: Option<f32>,
    sent: u32,
    settled: bool,
}

impl Waves {
    /// Whether a wave sets out at `hours`: at once, then every `WAVE_HOURS`.
    fn due(&mut self, hours: f32) -> bool {
        if self.due.is_some_and(|due| hours < due) {
            return false;
        }
        self.due = Some(hours + WAVE_HOURS);
        true
    }
}

/// A restored clock starts a new cadence. Rebuild the saved wrecks from
/// the restored remains log instead of retaining bodies from another timeline.
pub(in crate::world) fn reset_waves(
    mut commands: Commands,
    mut restored: MessageReader<SaveRestored>,
    clock: Res<WorldClock>,
    mut waves: ResMut<Waves>,
    machines: Query<Entity, With<Machine>>,
) {
    if restored.read().last().is_none() {
        return;
    }
    *waves = Waves {
        due: Some(clock.hours() + WAVE_HOURS),
        ..default()
    };
    for entity in &machines {
        commands.entity(entity).despawn();
    }
}

fn wave_room(marching: usize) -> usize {
    MOST.saturating_sub(marching).min(WAVE_SIZE as usize)
}

/// Sends a wave from the middle of the Zone every `WAVE_HOURS` of the clock.
pub(in crate::world) fn launch_machines(
    mut commands: Commands,
    (clock, terrain): (Res<WorldClock>, Res<Terrain>),
    models: Option<Res<WildlifeModels>>,
    yard: Query<Entity, With<MachineYard>>,
    machines: Query<(), (With<Machine>, Without<Downed>)>,
    mut waves: ResMut<Waves>,
    senses: Senses,
) {
    let (Some(models), Ok(yard)) = (models, yard.single()) else {
        return;
    };
    // The first PostUpdate can precede the anomalies' initial transform
    // propagation; start only after the live footprint positions exist.
    if !waves.settled {
        waves.settled = true;
        return;
    }
    if !waves.due(clock.hours()) {
        return;
    }
    let room = wave_room(machines.iter().count());
    let marchers = if room > 0 {
        wave(waves.sent, &terrain, &senses)
    } else {
        Vec::new()
    };
    info!(
        "Machine wave {} sets out from the Zone's middle: {} of {WAVE_SIZE} ({} about)",
        waves.sent,
        room.min(marchers.len()),
        machines.iter().count()
    );
    waves.sent += 1;
    commands.entity(yard).with_children(|yard| {
        for marcher in marchers.into_iter().take(room) {
            let route = Route {
                center: marcher.start,
                radius: Vec2::ZERO,
                phase: marcher.phase,
                speed: 0.0,
            };
            let mut pose = Wildlife::new(marcher.kind, route, None).initial_pose(&terrain);
            pose.rotation = heading(marcher.machine.heading);
            spawn_seen(
                yard,
                &models,
                &terrain,
                (marcher.kind, route, None),
                HERD_VIEW,
            )
            .insert((pose, marcher.machine));
        }
    });
}

/// Puts back the wreck remains record `id` keeps: down where it was taken,
/// as its anomaly left it, smouldering.
pub(super) fn spawn_wreck(
    yard: &mut ChildSpawnerCommands,
    models: &WildlifeModels,
    terrain: &Terrain,
    id: u64,
    body: &CreatureBody,
) {
    let rest = rest_of(body, body.species, terrain);
    let route = Route {
        center: body.at,
        radius: Vec2::ZERO,
        phase: 0.0,
        speed: 0.0,
    };
    let facing = Vec2::new(body.yaw.sin(), body.yaw.cos());
    spawn_seen(
        yard,
        models,
        terrain,
        (body.species, route, None),
        HERD_VIEW,
    )
    .insert((
        rest,
        Machine::marching(facing, 0.0),
        Downed::laid(body.side, body.pose, rest),
        Lies(id),
        Smoulder::new(id),
    ));
}

/// The machines on their march: not one a gun brought down.
type Marchers<'w, 's> = Query<
    'w,
    's,
    (
        &'static mut Transform,
        &'static mut Wildlife,
        &'static mut Machine,
    ),
    Without<Downed>,
>;

/// March east around sensed keep-outs, powering down at the wall or if boxed in.
pub(in crate::world) fn march_machines(
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut machines: Marchers,
    mut sounds: MessageWriter<CreatureSound>,
    senses: Senses,
    mut wary: Local<Wariness>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    for (mut pose, mut motion, mut machine) in &mut machines {
        let before = MotionSound::before(pose.translation, &motion);
        motion.age += dt;
        let distance = machine.speed * dt;
        let from = pose.translation.xz();
        let (at, marching) = machine.advance(from, distance, &senses, &mut wary);
        if marching || at != from {
            motion.apply_travel(&mut pose, &terrain, at, machine.leg, dt);
            before.emit(pose.translation, &motion, false, &mut sounds);
        }
        if !marching {
            machine.power_down = Some(machine.leg.y.signum());
        } else if at.x >= WALL_STOP {
            machine.power_down = Some(machine.heading.y.signum());
        }
    }
}

/// Commit an ordinary stop only if anomaly judgement did not take the machine.
pub(super) fn power_down_machines(
    mut commands: Commands,
    machines: Query<(Entity, &Machine), Without<Downed>>,
) {
    for (entity, machine) in &machines {
        if let Some(side) = machine.power_down {
            commands.entity(entity).try_insert(Downed::new(side));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::world::cordon::in_zone;

    #[test]
    fn waves_set_out_at_once_then_every_three_hours() {
        assert_eq!((WAVE_HOURS, WAVE_SIZE, MOST), (3.0, 6, 36));
        assert_eq!([0, 30, 33, 36, 37].map(wave_room), [6, 6, 3, 0, 0]);
        let mut waves = Waves::default();
        assert!(waves.due(6.25));
        assert!(!waves.due(6.25 + WAVE_HOURS - 0.01));
        assert!(waves.due(6.25 + WAVE_HOURS));
        assert!(!waves.due(6.25 + WAVE_HOURS + 1.0));
    }

    #[test]
    fn machines_start_dry_in_the_middle_and_head_into_the_guns() {
        use bevy::ecs::system::RunSystemOnce;
        let terrain = Terrain::new();
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world
            .run_system_once(move |senses: Senses| {
                let (south, north) = guarded_span();
                let mut kinds = Vec::new();
                for number in 0..40 {
                    let marchers = wave(number, &terrain, &senses);
                    assert_eq!(marchers.len(), WAVE_SIZE as usize);
                    for marcher in marchers {
                        let start = marcher.start;
                        assert!(in_zone(start) && dry_ground(&terrain, start), "{start}");
                        assert!(start.distance(ZONE_MIDDLE) <= SCATTER + 121.0);
                        let Machine { heading, speed, .. } = marcher.machine;
                        assert!((SPEED.0..=SPEED.1).contains(&speed));
                        let wall = start + heading * (PERIMETER_X - start.x) / heading.x;
                        assert!((south..north).contains(&wall.y), "wave {number}: {wall}");
                        kinds.push(marcher.kind);
                    }
                }
                assert!(MODELS.iter().all(|kind| kinds.contains(kind)));
                assert!(MODELS.iter().all(|kind| kind.is_machine()));
            })
            .expect("the field reads");
    }

    #[test]
    fn baked_routes_are_clear_and_repeatable() {
        use crate::zone::senses::mutt_sense;
        use crate::zone::{Anomaly, Cycle, Link, Sleep, Temper, placements};
        use bevy::ecs::system::RunSystemOnce;

        let terrain = Terrain::new();
        let rows = placements(&terrain);
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        for (index, row) in rows.iter().enumerate() {
            let mut entity = world.spawn((
                Anomaly {
                    kind: row.kind,
                    index: index as u16,
                    radius: row.radius,
                    shape: row.shape,
                },
                Cycle::default(),
                GlobalTransform::from_translation(row.at),
            ));
            if row.temper == Temper::Sleeper {
                entity.insert(Sleep::Dormant);
            }
            if let Some(link) = row.link {
                entity.insert(Link(rows[usize::from(link)].at.xz()));
            }
        }
        world
            .run_system_once(move |senses: Senses| {
                let mut wary = Wariness::default();
                let mut waves_reaching_east = 0;
                let mut machines_reaching_east = 0;
                for number in 0..6 {
                    let mut reached = false;
                    let mut marchers = wave(number, &terrain, &senses);
                    assert_eq!(marchers.len(), WAVE_SIZE as usize);
                    for marcher in &mut marchers {
                        let mut twin = marcher.machine;
                        let mut at = marcher.start;
                        let mut finished = false;
                        for _ in 0..6000 {
                            let (next, marching) =
                                marcher.machine.advance(at, STRIDE, &senses, &mut wary);
                            assert_eq!(
                                (next, marching),
                                twin.advance(at, STRIDE, &senses, &mut wary)
                            );
                            if !marching {
                                // Box-in is a legitimate outcome in the baked maze.
                                finished = true;
                                break;
                            }
                            assert!(next.x + 1e-4 >= at.x, "machine turned west");
                            at = next;
                            assert!(
                                senses
                                    .around(at.extend(0.0).xzy(), 0.0)
                                    .all(|near| mutt_sense(near.hit.kind, near.stir).is_none()),
                                "wave {number} entered a sensed footprint at {at}"
                            );
                            if at.x >= WALL_STOP {
                                let (south, north) = guarded_span();
                                assert!((south..north).contains(&at.y));
                                reached = true;
                                machines_reaching_east += 1;
                                finished = true;
                                break;
                            }
                        }
                        assert!(finished, "wave {number} never finished at {at}");
                    }
                    waves_reaching_east += usize::from(reached);
                }
                assert!(
                    waves_reaching_east >= 3,
                    "only {waves_reaching_east} seeded waves reached east"
                );
                assert!(
                    machines_reaching_east >= 6,
                    "only {machines_reaching_east} of 36 machines reached east"
                );
            })
            .expect("the field reads");
    }

    #[test]
    fn boxed_machine_powers_down_instead_of_looping() {
        use crate::zone::{Anomaly, AnomalyKind, Cycle};
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        for (index, z) in [-4.0, 4.0].into_iter().enumerate() {
            world.spawn((
                Anomaly::new(AnomalyKind::MosquitoBald, index as u16),
                Cycle::default(),
                GlobalTransform::from_translation(Vec3::new(4.0, 0.0, z)),
            ));
        }
        world
            .run_system_once(|senses: Senses| {
                let mut machine = Machine::marching(Vec2::X, 1.3);
                let mut wary = Wariness::default();
                assert_eq!(
                    machine.advance(Vec2::ZERO, STRIDE, &senses, &mut wary),
                    (Vec2::ZERO, false)
                );
            })
            .expect("the field reads");
    }

    #[test]
    fn a_narrow_passage_allows_a_short_leg_when_every_long_preview_is_blocked() {
        use crate::zone::{Anomaly, AnomalyKind, Cycle};
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        // The two side keep-outs leave a 20 cm gap; the third closes it
        // 1.5 m ahead, so a four-meter preview cannot find a direction.
        for (index, at) in [
            Vec2::new(0.0, -8.6),
            Vec2::new(0.0, 8.6),
            Vec2::new(10.0, 0.0),
        ]
        .into_iter()
        .enumerate()
        {
            world.spawn((
                Anomaly::new(AnomalyKind::MosquitoBald, index as u16),
                Cycle::default(),
                GlobalTransform::from_translation(at.extend(0.0).xzy()),
            ));
        }
        world
            .run_system_once(|senses: Senses| {
                let mut machine = Machine::marching(Vec2::X, 1.3);
                let mut wary = Wariness::default();
                assert_eq!(
                    machine.advance(Vec2::ZERO, STRIDE, &senses, &mut wary),
                    (Vec2::X * STRIDE, true)
                );
            })
            .expect("the field reads");
    }

    #[test]
    fn restore_restarts_the_clock_and_clears_machines() {
        let mut app = App::new();
        app.insert_resource(WorldClock::at(27.0))
            .insert_resource(Waves {
                due: Some(90.0),
                sent: 17,
                settled: true,
            })
            .add_message::<crate::save::SaveRestored>()
            .add_systems(PostUpdate, reset_waves);
        let yard = app.world_mut().spawn(MachineYard).id();
        for hours in [27.0, 120.0] {
            let marcher = app.world_mut().spawn(Machine::marching(Vec2::X, 1.3)).id();
            let wreck = app
                .world_mut()
                .spawn((Machine::marching(Vec2::X, 0.0), Downed::new(1.0), Lies(1)))
                .id();
            app.world_mut().insert_resource(WorldClock::at(hours));
            app.world_mut().write_message(crate::save::SaveRestored);
            app.update();
            assert!(app.world().get_entity(marcher).is_err());
            assert!(app.world().get_entity(wreck).is_err());
            assert!(app.world().get::<MachineYard>(yard).is_some());
            {
                let mut waves = app.world_mut().resource_mut::<Waves>();
                assert_eq!(waves.sent, 0);
                assert_eq!(waves.due, Some(hours + WAVE_HOURS));
                assert!(!waves.due(hours));
                assert!(!waves.due(hours + WAVE_HOURS - 0.01));
                assert!(waves.due(hours + WAVE_HOURS));
                waves.sent = 1;
            }
            // No restoration signal on an ordinary frame: keep the new deadline.
            app.update();
            assert_eq!(app.world().resource::<Waves>().sent, 1);
            assert_eq!(
                app.world().resource::<Waves>().due,
                Some(hours + 2.0 * WAVE_HOURS)
            );
        }
    }

    /// Use the same system configuration as the world's PostUpdate.
    fn machine_app(terrain: Terrain) -> App {
        use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings};
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(terrain)
            .init_resource::<crate::zone::RemainsLog>()
            .add_message::<crate::zone::senses::WildlifeTaken>()
            .add_message::<CreatureSound>()
            .add_systems(PostUpdate, super::super::machine_steps())
            .edit_schedule(PostUpdate, |schedule| {
                schedule.set_build_settings(ScheduleBuildSettings {
                    ambiguity_detection: LogLevel::Error,
                    ..default()
                });
            });
        app
    }

    #[test]
    fn anomaly_judgement_wins_over_same_frame_wall_power_down() {
        use crate::zone::senses::WildlifeTaken;
        use crate::zone::{Anomaly, AnomalyKind, Cycle, RemainsLog};
        let terrain = Terrain::new();
        let start = Vec2::new(WALL_STOP - 0.25, 40.0);
        let center = Vec2::new(WALL_STOP + 4.5, 40.0);
        let motion = Wildlife::new(
            Kind::Clawdrone,
            Route {
                center: start,
                radius: Vec2::ZERO,
                phase: 0.0,
                speed: 0.0,
            },
            None,
        );
        let pose = motion.initial_pose(&terrain);
        // A previously planned leg can become unsafe when a sleeper wakes.
        // The machine crosses both the wall stop and the bald's edge in this frame.
        let mut machine = Machine::marching(Vec2::X, 2.0);
        machine.remaining = STRIDE;
        let mut app = machine_app(terrain.clone());
        app.world_mut().spawn((
            Anomaly::new(AnomalyKind::MosquitoBald, 7),
            Cycle::default(),
            GlobalTransform::from_translation(center.extend(terrain.mesh_height_at(center)).xzy()),
        ));
        let id = app.world_mut().spawn((pose, motion, machine)).id();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(250));
        app.update();
        assert!(app.world().get::<Transform>(id).unwrap().translation.x >= WALL_STOP);
        assert!(app.world().get::<Downed>(id).is_some());
        assert!(app.world().get::<Smoulder>(id).is_some());
        let log = app.world().resource::<RemainsLog>();
        let [(wreck, body)] = log.bodies().collect::<Vec<_>>()[..] else {
            panic!("one wreck in the log")
        };
        assert_eq!(body.anomaly, 7);
        assert_eq!(app.world().get::<Lies>(id), Some(&Lies(wreck)));
        assert_eq!(
            app.world_mut()
                .resource_mut::<Messages<WildlifeTaken>>()
                .drain()
                .count(),
            1
        );
    }

    #[test]
    fn an_awakened_bald_wrecks_a_boxed_in_machine_before_it_powers_down() {
        use crate::zone::{Anomaly, AnomalyKind, Cycle, RemainsLog};
        let terrain = Terrain::new();
        let start = Vec2::new(-400.0, 40.0);
        let motion = Wildlife::new(
            Kind::Clawdrone,
            Route {
                center: start,
                radius: Vec2::ZERO,
                phase: 0.0,
                speed: 0.0,
            },
            None,
        );
        let pose = motion.initial_pose(&terrain);
        let mut app = machine_app(terrain);
        // A cached eastbound leg enters the third bald, then the overlapping
        // keep-outs leave no further leg. The first half-meter must not be
        // discarded when the replan fails.
        for (index, delta) in [
            Vec2::new(4.0, 4.0),
            Vec2::new(4.0, -4.0),
            Vec2::new(4.75, 0.0),
        ]
        .into_iter()
        .enumerate()
        {
            let at = start + delta;
            app.world_mut().spawn((
                Anomaly::new(AnomalyKind::MosquitoBald, index as u16),
                Cycle::default(),
                GlobalTransform::from_translation(at.extend(pose.translation.y).xzy()),
            ));
        }
        let mut machine = Machine::marching(Vec2::X, 1.3);
        machine.remaining = STRIDE;
        let id = app.world_mut().spawn((pose, motion, machine)).id();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(500));
        app.update();
        assert!(app.world().get::<Machine>(id).unwrap().power_down.is_some());
        assert_eq!(
            app.world().get::<Transform>(id).unwrap().translation.xz(),
            start + Vec2::X * STRIDE
        );
        assert!(app.world().get::<Downed>(id).is_some());
        assert!(app.world().get::<Smoulder>(id).is_some());
        let log = app.world().resource::<RemainsLog>();
        let [(_, body)] = log.bodies().collect::<Vec<_>>()[..] else {
            panic!("one wreck in the log");
        };
        assert_eq!(body.anomaly, 2);
    }

    #[test]
    fn dormant_keep_out_is_absent_but_an_awakened_sleeper_still_wrecks() {
        use crate::zone::{Anomaly, AnomalyKind, Cycle, Sleep};
        use bevy::ecs::system::RunSystemOnce;
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        let sleeper = world
            .spawn((
                Anomaly::new(AnomalyKind::MosquitoBald, 0),
                Cycle::default(),
                GlobalTransform::IDENTITY,
                Sleep::Dormant,
            ))
            .id();
        let at = Vec2::new(-5.0, 0.0);
        let inside = world
            .run_system_once(move |senses: Senses| {
                let mut machine = Machine::marching(Vec2::X, 1.3);
                let mut wary = Wariness::default();
                wariness(&senses, at.extend(0.0).xzy(), &mut wary);
                assert!(wary.clear());
                let (inside, marching) = machine.advance(at, 2.0, &senses, &mut wary);
                assert!(marching, "dormant");
                assert!(senses.wrecks_machine(inside.extend(0.0).xzy()).is_none());
                inside
            })
            .expect("the field reads");
        world.entity_mut(sleeper).insert(Sleep::Awake);
        world
            .run_system_once(move |senses: Senses| {
                assert_eq!(
                    senses
                        .wrecks_machine(inside.extend(0.0).xzy())
                        .map(|hit| hit.entity),
                    Some(sleeper)
                );
            })
            .expect("the field reads");
    }

    #[test]
    fn a_machine_marches_straight_east_and_powers_down_at_the_wall() {
        let terrain = Terrain::new();
        let start = Vec2::new(WALL_STOP - 6.0, 40.0);
        let route = Route {
            center: start,
            radius: Vec2::ZERO,
            phase: 0.4,
            speed: 0.0,
        };
        let motion = Wildlife::new(Kind::Clawdrone, route, None);
        let machine = Machine::marching(Vec2::X, 1.5);
        let mut app = machine_app(terrain.clone());
        let pose = motion.initial_pose(&terrain);
        let id = app.world_mut().spawn((pose, motion, machine)).id();
        let mut track = Vec::new();
        for _ in 0..120 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(50));
            app.update();
            track.push(
                app.world()
                    .get::<Transform>(id)
                    .expect("machine")
                    .translation,
            );
            if app.world().get::<Downed>(id).is_some() {
                break;
            }
        }
        assert!(
            app.world().get::<Downed>(id).is_some(),
            "it never met the wall"
        );
        let end = track.last().expect("it moved").xz();
        assert!(end.x >= WALL_STOP && end.x < PERIMETER_X - 3.0);
        assert!(track.iter().all(|at| (at.z - start.y).abs() < 0.001));
        let ground = terrain.mesh_height_at(end) + 0.012;
        assert!((track.last().expect("it moved").y - ground).abs() < 0.001);
    }
}
