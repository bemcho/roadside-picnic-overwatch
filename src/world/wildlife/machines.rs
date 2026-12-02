//! The Zone's machines: a mecha stag and two walker drones that set out in
//! waves from the middle of the Zone and march blindly east on the Perimeter,
//! over water, slopes and ruins alike, until a gun brings them down or they
//! walk into the wall and power down. Either way they fall, sink and are gone.
//! One an anomaly takes (`victims.rs`) stays there for good, a smouldering
//! wreck the remains log keeps (`bodies.rs`).

use std::f32::consts::TAU;

use bevy::prelude::*;

use crate::world::WorldClock;
use crate::world::cordon::PERIMETER_X;
use crate::world::explosions::Smoulder;
use crate::world::terrain::lattice_hash;
use crate::zone::remains::CreatureBody;

use super::bodies::{Lies, rest_of};
use super::downed::Downed;
use super::movement::{Wildlife, dry_ground, heading};
use super::sound::MotionSound;
use super::{
    CreatureSound, HALF_SIZE, HERD_VIEW, Kind, Route, Terrain, WildlifeModels, spawn_seen,
};

pub(super) const MODELS: [Kind; 3] = [Kind::Mechastag, Kind::Clawdrone, Kind::Discdrone];
/// In-game hours between waves (12 real minutes), and the machines in each.
const WAVE_HOURS: f32 = 12.0;
const WAVE_SIZE: u32 = 5;
/// No new machines while this many march: the time-lapse runs waves 40 times
/// faster. Wrecks, down for good, do not count.
const MOST: usize = 15;
/// The middle of the Zone, halfway from the map's west edge to the Perimeter.
pub(super) const ZONE_MIDDLE: Vec2 = Vec2::new((PERIMETER_X - HALF_SIZE) / 2.0, 0.0);
/// How far from the middle a wave scatters, and how far a heading strays from due east.
const SCATTER: f32 = 28.0;
const STRAY: f32 = 0.17;
/// Walking speeds in m/s, the slowest and the fastest.
const SPEED: (f32, f32) = (1.1, 1.5);
/// Where a machine meets the wall: its front stops short of the Perimeter's footing.
const WALL_STOP: f32 = PERIMETER_X - 4.0;

/// A machine on its march, holding one heading from start to end.
#[derive(Component, Clone, Copy, Debug)]
pub(in crate::world) struct Machine {
    heading: Vec2,
    speed: f32,
}

impl Machine {
    #[cfg(test)]
    pub(super) fn marching(heading: Vec2, speed: f32) -> Self {
        Self { heading, speed }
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
fn wave(number: u32, terrain: &Terrain) -> Vec<Marcher> {
    (0..WAVE_SIZE)
        .map(|i| {
            let roll = |salt: u32| lattice_hash(number as i32, i as i32, 0x3AC4 + salt);
            let around = Vec2::from_angle(roll(1) * TAU) * SCATTER * roll(2).sqrt();
            // On dry ground, as near the scattered spot as the middle allows.
            let start = (0..12)
                .map(|step| ZONE_MIDDLE + around * (1.0 - step as f32 / 12.0))
                .find(|&at| dry_ground(terrain, at))
                .unwrap_or(ZONE_MIDDLE);
            Marcher {
                kind: MODELS[(roll(3) * MODELS.len() as f32) as usize % MODELS.len()],
                start,
                machine: Machine {
                    heading: Vec2::from_angle((roll(4) * 2.0 - 1.0) * STRAY),
                    speed: SPEED.0 + (SPEED.1 - SPEED.0) * roll(5),
                },
                phase: roll(6) * TAU,
            }
        })
        .collect()
}

/// When the next wave is due, and how many have set out.
#[derive(Default)]
pub(in crate::world) struct Waves {
    due: Option<f32>,
    sent: u32,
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

/// Sends a wave from the middle of the Zone every `WAVE_HOURS` of the clock.
pub(in crate::world) fn launch_machines(
    mut commands: Commands,
    clock: Res<WorldClock>,
    terrain: Res<Terrain>,
    models: Option<Res<WildlifeModels>>,
    yard: Query<Entity, With<MachineYard>>,
    machines: Query<(), (With<Machine>, Without<Downed>)>,
    mut waves: Local<Waves>,
) {
    let (Some(models), Ok(yard)) = (models, yard.single()) else {
        return;
    };
    if !waves.due(clock.hours()) {
        return;
    }
    let room = MOST.saturating_sub(machines.iter().count());
    let marchers = wave(waves.sent, &terrain);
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
        Machine {
            heading: facing,
            speed: 0.0,
        },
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
        Entity,
        &'static mut Transform,
        &'static mut Wildlife,
        &'static Machine,
    ),
    Without<Downed>,
>;

/// Walks each machine straight on, blind to what lies ahead, until it meets the wall.
pub(in crate::world) fn march_machines(
    mut commands: Commands,
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut machines: Marchers,
    mut sounds: MessageWriter<CreatureSound>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    for (entity, mut pose, mut motion, machine) in &mut machines {
        let before = MotionSound::before(pose.translation, &motion);
        motion.age += dt;
        let at = pose.translation.xz() + machine.heading * machine.speed * dt;
        motion.apply_travel(&mut pose, &terrain, at, machine.heading, dt);
        before.emit(pose.translation, &motion, false, &mut sounds);
        if at.x >= WALL_STOP {
            commands
                .entity(entity)
                .try_insert(Downed::new(machine.heading.y.signum()));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::world::cordon::in_zone;
    use crate::world::turrets::guarded_span;

    #[test]
    fn waves_set_out_at_once_then_every_twelve_hours() {
        let mut waves = Waves::default();
        assert!(waves.due(6.25));
        assert!(!waves.due(6.25 + WAVE_HOURS - 0.01));
        assert!(waves.due(6.25 + WAVE_HOURS));
        assert!(!waves.due(6.25 + WAVE_HOURS + 1.0));
    }

    #[test]
    fn machines_start_dry_in_the_middle_and_head_into_the_guns() {
        let terrain = Terrain::new();
        let (south, north) = guarded_span();
        let mut kinds = Vec::new();
        for number in 0..40 {
            let marchers = wave(number, &terrain);
            assert_eq!(marchers.len(), WAVE_SIZE as usize);
            for marcher in marchers {
                let start = marcher.start;
                assert!(in_zone(start) && dry_ground(&terrain, start), "{start}");
                assert!(start.distance(ZONE_MIDDLE) <= SCATTER + 0.01);
                let Machine { heading, speed } = marcher.machine;
                assert!((SPEED.0..=SPEED.1).contains(&speed));
                // Straight on, it reaches the wall within the guns' stretch.
                let wall = start + heading * (PERIMETER_X - start.x) / heading.x;
                assert!((south..north).contains(&wall.y), "wave {number}: {wall}");
                kinds.push(marcher.kind);
            }
        }
        assert!(MODELS.iter().all(|kind| kinds.contains(kind)));
        assert!(MODELS.iter().all(|kind| kind.is_machine()));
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
        let machine = Machine {
            heading: Vec2::X,
            speed: 1.5,
        };
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(terrain.clone())
            .add_message::<CreatureSound>()
            .add_systems(Update, march_machines);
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
