//! Creatures put down by the playtest aid (`--place`, see `playtest_aid`):
//! a Mutt or a machine set where a scripted walk needs one. A lured body
//! walks straight to the nearest anomaly's centre so the anomaly judges it
//! (`victims.rs`); a still one stays put, for a gun to lock. Native only, off
//! the shipping path: nothing here runs without the flags.

use bevy::ecs::{schedule::ScheduleConfigs, system::ScheduleSystem};
use bevy::prelude::*;

use super::downed::Downed;
use super::machines::{Machine, MachineYard};
use super::movement::Wildlife;
use super::mutants::{Mutant, Placed};
use super::{HERD_VIEW, Kind, Route, Terrain, WildlifeModels, spawn_seen};
use crate::playtest_aid::{Aid, PlaceKind};
use crate::zone::field::AnomalyField;

/// How fast a lured Mutt trots to its anomaly, and a lured machine marches.
const MUTT_SPEED: f32 = 1.4;
const MACHINE_SPEED: f32 = 1.3;
/// Frames to wait after the wildlife and anomalies exist before placing.
const SETTLE_FRAMES: u32 = 30;

/// The centre of the anomaly whose edge is nearest `at`, if the Zone has any.
fn nearest_anomaly(field: &AnomalyField, at: Vec2, ground: f32) -> Option<Vec2> {
    let hit = field.edge_distance(Vec3::new(at.x, ground, at.y))?;
    info!(
        "Playtest aid: nearest anomaly {:?} #{}, edge {:.1} m",
        hit.kind, hit.index, hit.edge
    );
    Some(at - hit.offset)
}

/// The aid's systems: put down what was asked for, then walk the lured.
pub(crate) fn placing() -> ScheduleConfigs<ScheduleSystem> {
    (place_requested, walk_placed).chain()
}

/// Puts down what `--place` asked for, once, when the wildlife and the
/// anomalies are there.
fn place_requested(
    mut commands: Commands,
    aid: Res<Aid>,
    terrain: Res<Terrain>,
    models: Option<Res<WildlifeModels>>,
    yard: Query<Entity, With<MachineYard>>,
    field: AnomalyField,
    mut progress: Local<(bool, u32)>,
) {
    let (Some(models), Ok(yard)) = (models, yard.single()) else {
        return;
    };
    let (done, waited) = &mut *progress;
    if *done || field.edge_distance(Vec3::ZERO).is_none() {
        return;
    }
    // Let the anomalies' transforms propagate before reading their centres.
    *waited += 1;
    if *waited < SETTLE_FRAMES {
        return;
    }
    *done = true;
    commands.entity(yard).with_children(|yard| {
        for placement in &aid.places {
            let at = placement.at;
            let ground = terrain.mesh_height_at(at);
            let lure = nearest_anomaly(&field, at, ground);
            let route = Route {
                center: at,
                radius: Vec2::ZERO,
                phase: 0.0,
                speed: 0.0,
            };
            info!(
                "Playtest aid: {:?} at {at}, lured to {lure:?}",
                placement.kind
            );
            match placement.kind {
                PlaceKind::Mutt | PlaceKind::GunLock => {
                    let lure = lure.filter(|_| placement.kind == PlaceKind::Mutt);
                    spawn_seen(
                        yard,
                        &models,
                        &terrain,
                        (Kind::Mutt, route, None),
                        super::mutants::VIEW_DISTANCE,
                    )
                    .insert((Mutant::new(Kind::Mutt, route), Placed(lure)));
                }
                PlaceKind::Machine => {
                    let heading = lure
                        .and_then(|lure| (lure - at).try_normalize())
                        .unwrap_or(Vec2::X);
                    let machine = Machine::marching(heading, MACHINE_SPEED);
                    spawn_seen(
                        yard,
                        &models,
                        &terrain,
                        (Kind::Clawdrone, route, None),
                        HERD_VIEW,
                    )
                    .insert(machine);
                }
            }
        }
    });
}

/// Walks each lured Mutt straight toward its anomaly's centre.
fn walk_placed(
    time: Res<Time>,
    terrain: Res<Terrain>,
    mut mutts: Query<(&Placed, &mut Wildlife, &mut Transform), Without<Downed>>,
) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    for (placed, mut motion, mut pose) in &mut mutts {
        let from = pose.translation.xz();
        let (at, facing) = match placed.0 {
            Some(lure) if from.distance(lure) > 0.05 => {
                let delta = (lure - from).clamp_length_max(MUTT_SPEED * dt);
                (from + delta, delta)
            }
            _ => (from, Vec2::ZERO),
        };
        motion.age += dt;
        motion.apply_travel(&mut pose, &terrain, at, facing, dt);
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::zone::{Anomaly, AnomalyKind};

    #[test]
    fn the_lure_is_the_centre_of_the_nearest_anomaly() {
        let mut world = World::new();
        for (index, at) in [
            (1, Vec3::new(100.0, 0.0, 0.0)),
            (2, Vec3::new(-20.0, 0.0, 30.0)),
        ] {
            world.spawn((
                Anomaly::new(AnomalyKind::MosquitoBald, index),
                GlobalTransform::from_translation(at),
            ));
        }
        let mut lure = |at: Vec2| {
            world
                .run_system_once(move |field: AnomalyField| nearest_anomaly(&field, at, 0.0))
                .expect("the field reads")
        };
        assert_eq!(lure(Vec2::new(60.0, 5.0)), Some(Vec2::new(100.0, 0.0)));
        assert_eq!(lure(Vec2::new(-5.0, 20.0)), Some(Vec2::new(-20.0, 30.0)));
    }

    #[test]
    fn a_zone_with_no_anomaly_gives_no_lure() {
        let mut world = World::new();
        let lure = world
            .run_system_once(|field: AnomalyField| nearest_anomaly(&field, Vec2::ZERO, 0.0))
            .expect("the field reads");
        assert_eq!(lure, None);
    }
}
