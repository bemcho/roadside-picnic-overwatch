//! On Linux the same opt-in binary can sample stock and experimental runs.
//! Process CPU includes worker and render threads. The fixed interval brackets
//! just the fixed schedules; other process threads may run concurrently.
use std::fs::File;
use std::io::{BufWriter, Write};

use avian3d::prelude::{PhysicsSystems, RigidBody};
use bevy::prelude::*;
use rustix::time::{ClockId, clock_gettime};

use super::{ground::GroundAnchor, scene::Lab};
use crate::player::Player;

pub(crate) fn install(app: &mut App) {
    let Some(path) = std::env::var_os("ROADSIDE_AVATAR_TIMING") else {
        return;
    };
    let writer = File::create(path).map(BufWriter::new).and_then(|mut file| {
        writeln!(file,"frame,real_s,phase,process_cpu_ms,fixed_ticks,fixed_process_cpu_ms,dynamic_bodies,static_proxies,kinematic_proxies,walk_pressed,dxz_m")?;
        Ok(file)
    });
    let Ok(writer) = writer else {
        error!("Could not open avatar timing CSV: {:?}", writer.err());
        return;
    };
    app.insert_resource(Samples {
        writer: Some(writer),
        frame: 0,
        last_cpu: cpu_ms(),
        tick_start: 0.,
        fixed_cpu: 0.,
        ticks: 0,
        last_position: None,
    });
    app.add_systems(FixedFirst, begin_step)
        .add_systems(FixedPostUpdate, end_step.after(PhysicsSystems::Last))
        .add_systems(Last, write_frame);
}

#[derive(Resource)]
struct Samples {
    writer: Option<BufWriter<File>>,
    frame: u64,
    last_cpu: f64,
    tick_start: f64,
    fixed_cpu: f64,
    ticks: u32,
    last_position: Option<Vec2>,
}

fn cpu_ms() -> f64 {
    let ts = clock_gettime(ClockId::ProcessCPUTime);
    ts.tv_sec as f64 * 1_000. + ts.tv_nsec as f64 * 0.000_001
}

fn begin_step(mut stats: ResMut<Samples>) {
    stats.tick_start = cpu_ms();
}
fn end_step(mut stats: ResMut<Samples>) {
    stats.fixed_cpu += cpu_ms() - stats.tick_start;
    stats.ticks += 1;
}

type Actor<'w, 's> = Query<'w, 's, &'static Transform, Or<(With<Player>, With<GroundAnchor>)>>;
fn write_frame(
    mut stats: ResMut<Samples>,
    clock: Res<Time<Real>>,
    lab: Option<Res<Lab>>,
    keys: Res<ButtonInput<KeyCode>>,
    actors: Actor,
    bodies: Query<&RigidBody>,
) {
    let now = cpu_ms();
    let frame_cpu = now - std::mem::replace(&mut stats.last_cpu, now);
    let ticks = std::mem::take(&mut stats.ticks);
    let fixed = std::mem::take(&mut stats.fixed_cpu);
    let Ok(actor) = actors.single() else { return };
    let pos = actor.translation.xz();
    let distance = stats
        .last_position
        .replace(pos)
        .map_or(0., |last| last.distance(pos));
    let phase = lab
        .as_ref()
        .map_or(if distance > 0.0001 { "moving" } else { "idle" }, |s| {
            s.sample_phase()
        });
    let mut counts = [0; 3];
    for body in &bodies {
        counts[match body {
            RigidBody::Dynamic => 0,
            RigidBody::Static => 1,
            RigidBody::Kinematic => 2,
        }] += 1;
    }
    let pressed = keys.just_pressed(KeyCode::KeyW);
    let frame = stats.frame;
    stats.frame += 1;
    if let Some(writer) = stats.writer.as_mut()
        && let Err(error) = writeln!(
            writer,
            "{frame},{:.6},{phase},{frame_cpu:.4},{ticks},{fixed:.4},{},{},{},{pressed},{distance:.5}",
            clock.elapsed_secs_f64(),
            counts[0],
            counts[1],
            counts[2]
        )
    {
        error!("Avatar timing write failed: {error}");
        stats.writer = None;
    }
}
