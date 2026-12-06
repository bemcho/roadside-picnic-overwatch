//! Creatures put down by the playtest aid (`--place`, see `playtest_aid`):
//! a Mutt or a machine set where a scripted walk needs one. A lured body
//! walks straight to the nearest anomaly's centre so the anomaly judges it
//! (`victims.rs`); a still one stays put, for a gun to lock. Native only, off
//! the shipping path: nothing here runs without the flags.

use bevy::ecs::{schedule::ScheduleConfigs, system::ScheduleSystem};
use bevy::prelude::*;

use super::bodies::Lies;
use super::downed::Downed;
use super::machines::{Machine, MachineYard};
use super::movement::Wildlife;
use super::mutants::{Mutant, MutantSlot, Placed};
use super::{HERD_VIEW, Kind, Route, Terrain, WildlifeModels, spawn_seen};
use crate::playtest_aid::{Aid, PlaceKind};
use crate::zone::field::AnomalyField;
use crate::zone::{Anomaly, RemainsLog};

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

/// The spawn slot of the `number`th placed Mutt: counted down from the top of
/// the range, above every slot `spawn_routes` hands out, so an anomaly's take
/// of it is a carcass the log keeps (and `fallen` remembers) like a Zone Mutt's.
fn spare_slot(number: usize) -> u16 {
    u16::MAX.saturating_sub(u16::try_from(number).unwrap_or(u16::MAX))
}

/// A creature the aid put down, numbered in the order asked for, so the log
/// can say how its lure ended.
#[derive(Component)]
struct Aided {
    number: usize,
    kind: PlaceKind,
}

/// A lured Mutt that reached its anomaly's centre alive (reported once).
#[derive(Component)]
struct Arrived;

/// The aid's systems: put down what was asked for, walk the lured, then say
/// how each lure ended.
pub(crate) fn placing() -> ScheduleConfigs<ScheduleSystem> {
    // Restoration clears marchers; stage new fixtures only after the save lands.
    (place_requested, walk_placed, report_lures)
        .chain()
        .run_if(not(resource_exists::<crate::save::SavedProgress>))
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
        for (number, placement) in aid.places.iter().enumerate() {
            // The galosh is no creature of the Zone: `playtest_aid::galosh`
            // stages it, with the stalker aboard.
            if placement.kind == PlaceKind::Galosh {
                continue;
            }
            let at = placement.at;
            let aided = Aided {
                number,
                kind: placement.kind,
            };
            let ground = terrain.mesh_height_at(at);
            let lure = if placement.kind == PlaceKind::MachineMarch {
                None
            } else {
                nearest_anomaly(&field, at, ground)
            };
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
                    .insert((
                        Mutant::new(Kind::Mutt, route),
                        Placed(lure),
                        MutantSlot(spare_slot(number)),
                        aided,
                    ));
                }
                PlaceKind::Machine | PlaceKind::MachineMarch => {
                    let heading = lure
                        .and_then(|lure| (lure - at).try_normalize())
                        .unwrap_or(Vec2::X);
                    let machine = if placement.kind == PlaceKind::Machine {
                        Machine::lured(heading, MACHINE_SPEED)
                    } else {
                        Machine::marching(heading, MACHINE_SPEED)
                    };
                    spawn_seen(
                        yard,
                        &models,
                        &terrain,
                        (Kind::Clawdrone, route, None),
                        HERD_VIEW,
                    )
                    .insert((machine, aided));
                }
                // Skipped above: no creature to put down.
                PlaceKind::Galosh => {}
            }
        }
    });
}

/// Lured Mutts still on their feet and not yet at their anomaly.
type Walking<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Placed,
        &'static mut Wildlife,
        &'static mut Transform,
        Option<&'static Aided>,
    ),
    (Without<Downed>, Without<Arrived>),
>;

/// Walks each lured Mutt straight toward its anomaly's centre.
fn walk_placed(mut commands: Commands, time: Res<Time>, terrain: Res<Terrain>, mut mutts: Walking) {
    let dt = time.delta_secs();
    if dt <= 0.0 {
        return;
    }
    for (entity, placed, mut motion, mut pose, aided) in &mut mutts {
        let from = pose.translation.xz();
        let (at, facing) = match placed.0 {
            Some(lure) if from.distance(lure) > 0.05 => {
                let delta = (lure - from).clamp_length_max(MUTT_SPEED * dt);
                (from + delta, delta)
            }
            Some(_) => {
                commands.entity(entity).insert(Arrived);
                if let Some(aided) = aided {
                    info!(
                        "Playtest aid: #{} {:?} reached its anomaly's centre alive: not taken, no body kept",
                        aided.number, aided.kind
                    );
                }
                (from, Vec2::ZERO)
            }
            None => (from, Vec2::ZERO),
        };
        motion.age += dt;
        motion.apply_travel(&mut pose, &terrain, at, facing, dt);
    }
}

/// Says how a lure ended: the anomaly that took the creature (its kind and
/// row) and the body its remains log keeps, or that it was downed with none.
fn report_lures(
    log: Res<RemainsLog>,
    anomalies: Query<&Anomaly>,
    downed: Query<(&Aided, &Transform, Option<&Lies>), Added<Downed>>,
) {
    for (aided, pose, lies) in &downed {
        let at = pose.translation.xz();
        let kept = lies.and_then(|Lies(id)| log.bodies().find(|(kept, _)| kept == id));
        let Some((id, body)) = kept else {
            info!(
                "Playtest aid: #{} {:?} downed at {at}, no body kept",
                aided.number, aided.kind
            );
            continue;
        };
        let by = anomalies
            .iter()
            .find(|anomaly| anomaly.index == body.anomaly);
        info!(
            "Playtest aid: #{} {:?} taken by {:?} #{} at {at}, body kept as remains {id} ({:?})",
            aided.number,
            aided.kind,
            by.map(|anomaly| anomaly.kind),
            body.anomaly,
            body.pose
        );
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::ecs::system::RunSystemOnce;

    use super::super::mutants::MutantSlot;
    use super::super::victims::take_mutants;
    use super::super::{CreatureSound, Wildlife};
    use super::*;
    use crate::player::Player;
    use crate::save::{Progress, progress_sample};
    use crate::zone::remains::{CreatureBody, Pose};
    use crate::zone::senses::WildlifeTaken;
    use crate::zone::{Anomaly, AnomalyKind, Cycle, RemainsLog};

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

    /// What a lured creature is: a Mutt as the aid puts it down (its spare
    /// slot), a Mutt of the Zone (slot 3) or a machine.
    #[derive(Clone, Copy, Debug)]
    enum Lured {
        PlacedMutt,
        SlottedMutt,
        Machine,
    }

    const SPOT: Vec2 = Vec2::new(-400.0, 300.0);

    /// A creature put down 12 m west of an anomaly of `kind` and lured to
    /// its centre as `place_requested` does, run until it has been taken or
    /// 40 s have passed; the stalker stands 20 m east. Returns the log.
    fn lure_into(kind: AnomalyKind, creature: Lured) -> RemainsLog {
        let terrain = Terrain::new();
        let ground = |at: Vec2| at.extend(terrain.mesh_height_at(at)).xzy();
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(terrain.clone())
            .init_resource::<RemainsLog>()
            .add_message::<WildlifeTaken>()
            .add_message::<CreatureSound>()
            .add_systems(
                Update,
                (walk_placed, take_mutants, super::super::machine_steps()).chain(),
            );
        app.world_mut().spawn((
            Anomaly::new(kind, 7),
            Cycle::default(),
            GlobalTransform::from_translation(ground(SPOT)),
        ));
        app.world_mut().spawn((
            Player::default(),
            Transform::from_translation(ground(SPOT + Vec2::X * 20.0)),
        ));
        let at = SPOT - Vec2::X * 12.0;
        let lure = app
            .world_mut()
            .run_system_once(move |field: AnomalyField| nearest_anomaly(&field, at, 0.0))
            .expect("the field reads");
        assert_eq!(lure.map(|lure| lure.round()), Some(SPOT));
        let route = Route {
            center: at,
            radius: Vec2::ZERO,
            phase: 0.0,
            speed: 0.0,
        };
        let spawn = |app: &mut App, kind: Kind| {
            let motion = Wildlife::new(kind, route, None);
            let pose = motion.initial_pose(&terrain);
            app.world_mut().spawn((motion, pose)).id()
        };
        match creature {
            Lured::PlacedMutt | Lured::SlottedMutt => {
                let mutt = spawn(&mut app, Kind::Mutt);
                app.world_mut()
                    .entity_mut(mutt)
                    .insert((Mutant::new(Kind::Mutt, route), Placed(lure)));
                let slot = match creature {
                    Lured::SlottedMutt => 3,
                    _ => spare_slot(0),
                };
                app.world_mut().entity_mut(mutt).insert(MutantSlot(slot));
            }
            Lured::Machine => {
                let heading = lure.and_then(|lure| (lure - at).try_normalize());
                let machine = spawn(&mut app, Kind::Clawdrone);
                app.world_mut()
                    .entity_mut(machine)
                    .insert(Machine::lured(heading.expect("a heading"), MACHINE_SPEED));
            }
        }
        for _ in 0..800 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(50));
            app.update();
            if !app.world().resource::<RemainsLog>().records().is_empty() {
                break;
            }
        }
        app.world_mut()
            .remove_resource::<RemainsLog>()
            .expect("the log")
    }

    const CASES: [(AnomalyKind, Pose); 3] = [
        (AnomalyKind::MosquitoBald, Pose::Flattened),
        (AnomalyKind::WitchsJelly, Pose::HalfSunk),
        (AnomalyKind::MeatGrinder, Pose::Wrung),
    ];

    #[test]
    fn a_lured_mutt_ends_as_a_body_of_its_anomalys_pose() {
        for (kind, pose) in CASES {
            for creature in [Lured::PlacedMutt, Lured::SlottedMutt] {
                let log = lure_into(kind, creature);
                let [(_, body)] = log.bodies().collect::<Vec<_>>()[..] else {
                    panic!("{kind:?} {creature:?}: one body in the log, got {log:?}")
                };
                assert_eq!(
                    (body.species, body.anomaly, body.pose),
                    (Kind::Mutt, 7, pose)
                );
                let slot = match creature {
                    Lured::SlottedMutt => 3,
                    _ => spare_slot(0),
                };
                assert_eq!(body.slot, Some(slot), "{kind:?} {creature:?}: a carcass");
                assert!(body.at.distance(SPOT) < kind.radius() + 0.5, "{body:?}");
            }
        }
    }

    #[test]
    fn spare_slots_count_down_and_stay_clear_of_the_zones() {
        assert_eq!(spare_slot(0), u16::MAX);
        assert_eq!(spare_slot(2), u16::MAX - 2);
        assert!(spare_slot(0) > 5000, "above every spawn_routes slot");
    }

    #[test]
    fn a_lured_machine_ends_as_a_wreck_of_its_anomalys_pose() {
        for (kind, pose) in CASES {
            let log = lure_into(kind, Lured::Machine);
            let [(_, body)] = log.bodies().collect::<Vec<_>>()[..] else {
                panic!("{kind:?}: one wreck in the log, got {log:?}")
            };
            assert_eq!(
                (body.species, body.anomaly, body.pose, body.slot),
                (Kind::Clawdrone, 7, pose, None)
            );
            assert!(body.at.distance(SPOT) < kind.radius() + 0.5, "{body:?}");
        }
    }

    #[test]
    fn the_bodies_are_restored_once_by_a_save_and_a_load() {
        let mut log = RemainsLog::default();
        let mut laid = Vec::new();
        for (kind, _) in CASES {
            for creature in [Lured::PlacedMutt, Lured::SlottedMutt, Lured::Machine] {
                let one = lure_into(kind, creature);
                let (_, body) = one.bodies().next().expect("a body");
                // Each anomaly's own index, so the caps keep every one.
                let body = CreatureBody {
                    anomaly: body.anomaly + kind as u16 * 10,
                    slot: body.slot.map(|slot| slot + kind as u16),
                    ..body
                };
                log.lay(body);
                laid.push(body);
            }
        }
        let mut progress = progress_sample();
        progress.remains = log.clone();
        let text = progress.to_text();
        assert_eq!(text.matches("\nremains ").count(), laid.len());
        let restored = Progress::from_text(&text).expect("it reads back").remains;
        assert_eq!(restored, log);
        let bodies: Vec<_> = restored.bodies().map(|(_, body)| body).collect();
        assert_eq!(bodies, laid);
    }
}
