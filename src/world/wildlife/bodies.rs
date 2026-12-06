//! The bodies the anomalies keep (`zone::remains`): mutants lying where they
//! were taken, the Zone's machines as wrecks. The remains log decides what
//! lies; these systems keep the creatures in step with it whenever it
//! changes (a take, a cap letting the oldest go, a load, a retry) or the
//! wildlife is spawned afresh: a body the log keeps lies at its record, one
//! it let go sinks out, a mutant it names fallen never walks again, and one
//! a load brings back from before its fall stands on its route again.

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;

use super::downed::{Downed, rise};
use super::machines::{Machine, MachineYard, spawn_wreck};
use super::movement::Wildlife;
use super::mutants::{Mutant, MutantSlot, PackMember, PackPatrol};
use super::{Kind, Route, Swarm, Terrain, WildlifeModels};
use crate::states::AppState;
use crate::zone::RemainsLog;
use crate::zone::remains::CreatureBody;

/// A creature, or the flies over it, lying as remains record `0`.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::world) struct Lies(pub u64);

/// The flies over carcass `id` at `at`: they stay as long as it lies.
pub(super) fn flies(id: u64, at: Vec3) -> impl Bundle {
    (
        Swarm::FOREVER,
        Transform::from_translation(at),
        Lies(id),
        DespawnOnExit(AppState::InGame),
    )
}

/// Where `body` of `kind` stood when taken: on the ground at its record,
/// facing as it did, at its kind's size.
pub(super) fn rest_of(body: &CreatureBody, kind: Kind, terrain: &Terrain) -> Transform {
    let spot = Route {
        center: body.at,
        radius: Vec2::ZERO,
        phase: 0.0,
        speed: 0.0,
    };
    Wildlife::new(kind, spot, None)
        .initial_pose(terrain)
        .with_rotation(Quat::from_rotation_y(body.yaw))
}

/// What the log wants of one mutant.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fate {
    Alive,
    Lying(u64, CreatureBody),
    /// Taken, its body no longer kept.
    Gone,
}

fn fate(log: &RemainsLog, carcasses: &HashMap<u16, (u64, CreatureBody)>, slot: u16) -> Fate {
    match carcasses.get(&slot) {
        Some(&(id, body)) => Fate::Lying(id, body),
        None if log.fallen().contains(&slot) => Fate::Gone,
        None => Fate::Alive,
    }
}

type Mutants<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static MutantSlot,
        &'static mut Wildlife,
        Option<&'static mut Mutant>,
        Option<&'static PackMember>,
        Option<&'static Lies>,
        Option<&'static mut Downed>,
        &'static mut Transform,
        &'static mut Visibility,
    ),
>;

/// Lays, lets go, hides or raises each slotted creature as the log says.
pub(in crate::world) fn keep_mutants(
    mut commands: Commands,
    log: Res<RemainsLog>,
    terrain: Res<Terrain>,
    fresh: Query<(), Added<MutantSlot>>,
    mut mutants: Mutants,
    packs: Query<&PackPatrol>,
) {
    if !log.is_changed() && fresh.is_empty() {
        return;
    }
    let carcasses: HashMap<u16, (u64, CreatureBody)> = log
        .bodies()
        .filter_map(|(id, body)| Some((body.slot?, (id, body))))
        .collect();
    for (entity, slot, mut motion, mut mutant, member, lies, down, mut pose, mut shown) in
        &mut mutants
    {
        let gone = lies.is_none() && down.as_ref().is_some_and(|down| down.for_good());
        match fate(&log, &carcasses, slot.0) {
            Fate::Lying(id, _) if lies == Some(&Lies(id)) => {}
            Fate::Lying(id, body) => {
                let rest = rest_of(&body, motion.kind, &terrain);
                *pose = rest;
                *shown = Visibility::Inherited;
                commands
                    .entity(entity)
                    .insert((Downed::laid(body.side, body.pose, rest), Lies(id)));
            }
            Fate::Gone => match (lies, down) {
                (Some(_), Some(mut down)) => {
                    down.sink_out();
                    commands.entity(entity).remove::<Lies>();
                }
                _ if gone => {}
                _ => {
                    commands
                        .entity(entity)
                        .remove::<Lies>()
                        .insert(Downed::gone());
                }
            },
            Fate::Alive if lies.is_some() || gone => {
                let time = member
                    .and_then(|member| packs.get(member.0).ok())
                    .map_or(0.0, PackPatrol::time);
                rise(
                    &mut motion,
                    mutant.as_deref_mut(),
                    &mut pose,
                    &terrain,
                    time,
                );
                *shown = Visibility::Inherited;
                commands.entity(entity).remove::<(Downed, Lies)>();
            }
            Fate::Alive => {}
        }
    }
}

/// Lets go the wrecks the log no longer keeps (they sink out and are gone)
/// and puts back those it keeps that are missing, after a load or once the
/// machines' yard is there.
pub(in crate::world) fn keep_wrecks(
    mut commands: Commands,
    log: Res<RemainsLog>,
    terrain: Res<Terrain>,
    models: Option<Res<WildlifeModels>>,
    yard: Query<(Entity, Ref<MachineYard>)>,
    mut wrecks: Query<(Entity, &Lies, &mut Downed), With<Machine>>,
) {
    let fresh_yard = yard.iter().any(|(_, yard)| yard.is_added());
    if !log.is_changed() && !fresh_yard {
        return;
    }
    let kept: HashMap<u64, CreatureBody> = log
        .bodies()
        .filter(|(_, body)| body.slot.is_none() && body.species.is_machine())
        .collect();
    let mut lying = HashSet::new();
    for (entity, lies, mut down) in &mut wrecks {
        if kept.contains_key(&lies.0) {
            lying.insert(lies.0);
        } else {
            down.sink_out();
            commands.entity(entity).remove::<Lies>();
        }
    }
    let (Some(models), Ok((yard, _))) = (models, yard.single()) else {
        return;
    };
    commands.entity(yard).with_children(|yard| {
        for (&id, body) in kept.iter().filter(|(id, _)| !lying.contains(id)) {
            spawn_wreck(yard, &models, &terrain, id, body);
        }
    });
}

/// Keeps flies over every carcass the log keeps, and only those.
pub(in crate::world) fn keep_flies(
    mut commands: Commands,
    log: Res<RemainsLog>,
    terrain: Res<Terrain>,
    fresh: Query<(), Added<MutantSlot>>,
    swarms: Query<(Entity, &Lies), With<Swarm>>,
) {
    if !log.is_changed() && fresh.is_empty() {
        return;
    }
    let carcasses: HashMap<u64, Vec2> = log
        .bodies()
        .filter(|(_, body)| body.slot.is_some())
        .map(|(id, body)| (id, body.at))
        .collect();
    let mut buzzing = HashSet::new();
    for (entity, lies) in &swarms {
        if carcasses.contains_key(&lies.0) {
            buzzing.insert(lies.0);
        } else {
            commands.entity(entity).despawn();
        }
    }
    for (&id, at) in carcasses.iter().filter(|(id, _)| !buzzing.contains(id)) {
        let ground = at.extend(terrain.mesh_height_at(*at)).xzy();
        commands.spawn(flies(id, ground));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone::remains::Pose;

    fn mutt(slot: u16) -> CreatureBody {
        CreatureBody {
            species: Kind::Mutt,
            anomaly: 7,
            at: Vec2::new(-400.0, 300.0),
            yaw: 0.5,
            side: 1.0,
            pose: Pose::HalfSunk,
            slot: Some(slot),
        }
    }

    /// An app with mutants in slots 0 to 2 on their routes and the bodies
    /// kept in step with the log.
    fn zone() -> (App, [Entity; 3]) {
        let terrain = Terrain::new();
        let mut app = App::new();
        app.insert_resource(terrain.clone())
            .init_resource::<RemainsLog>()
            .add_systems(Update, (keep_mutants, keep_flies));
        let mutants = [0_u16, 1, 2].map(|slot| {
            let home = Route {
                center: Vec2::new(-380.0 + 10.0 * f32::from(slot), 280.0),
                radius: Vec2::new(4.0, 3.0),
                phase: 0.1,
                speed: 0.2,
            };
            let motion = Wildlife::new(Kind::Mutt, home, None);
            let pose = motion.initial_pose(&terrain);
            app.world_mut()
                .spawn((
                    Mutant::new(Kind::Mutt, home),
                    MutantSlot(slot),
                    motion,
                    pose,
                    Visibility::default(),
                ))
                .id()
        });
        app.update();
        (app, mutants)
    }

    fn swarms(app: &mut App) -> Vec<u64> {
        let world = app.world_mut();
        let mut ids: Vec<u64> = world
            .query_filtered::<&Lies, With<Swarm>>()
            .iter(world)
            .map(|lies| lies.0)
            .collect();
        ids.sort_unstable();
        ids
    }

    #[test]
    // A save that keeps a carcass lays the mutant in its slot there, under
    // flies, once; it does not walk again however often the log changes.
    fn a_loaded_carcass_lies_once_where_its_record_says() {
        let (mut app, [first, second, _]) = zone();
        let mut loaded = RemainsLog::default();
        let id = loaded.lay(mutt(1));
        *app.world_mut().resource_mut::<RemainsLog>() = loaded;
        app.update();
        app.world_mut().resource_mut::<RemainsLog>().set_changed();
        app.update();
        let world = app.world();
        assert!(world.get::<Downed>(first).is_none(), "the others walk on");
        assert_eq!(world.get::<Lies>(second), Some(&Lies(id)));
        let lies_at = world.get::<Transform>(second).unwrap().translation.xz();
        assert!(lies_at.distance(mutt(1).at) < 1e-3);
        assert_eq!(swarms(&mut app), [id], "one swarm, not two");
    }

    #[test]
    // A body the log lets go sinks out with its flies; the mutant stays
    // fallen. A load from before its fall raises it on its route again.
    fn a_let_go_body_sinks_out_and_a_load_from_before_raises_it() {
        let (mut app, [_, second, third]) = zone();
        let mut log = RemainsLog::default();
        log.lay(mutt(1));
        log.fall(2);
        let before = log.clone();
        *app.world_mut().resource_mut::<RemainsLog>() = log;
        app.update();
        assert!(
            app.world()
                .get::<Downed>(third)
                .is_some_and(Downed::for_good)
        );
        let mut emptied = RemainsLog::default();
        emptied.fall(1);
        emptied.fall(2);
        *app.world_mut().resource_mut::<RemainsLog>() = emptied;
        app.update();
        assert!(app.world().get::<Lies>(second).is_none());
        assert!(app.world().get::<Downed>(second).is_some(), "sinking out");
        assert!(swarms(&mut app).is_empty());
        *app.world_mut().resource_mut::<RemainsLog>() = RemainsLog::default();
        app.update();
        for mutant in [second, third] {
            assert!(app.world().get::<Downed>(mutant).is_none(), "raised");
            assert_eq!(
                app.world().get::<Visibility>(mutant),
                Some(&Visibility::Inherited)
            );
        }
        *app.world_mut().resource_mut::<RemainsLog>() = before;
        app.update();
        assert!(app.world().get::<Lies>(second).is_some());
    }

    #[test]
    // A mutant just taken already lies as its record: nothing moves it.
    fn a_fresh_take_is_left_as_it_falls() {
        let (mut app, [first, ..]) = zone();
        let rest = *app.world().get::<Transform>(first).unwrap();
        let id = app
            .world_mut()
            .resource_mut::<RemainsLog>()
            .lay(CreatureBody {
                at: rest.translation.xz() + Vec2::X,
                ..mutt(0)
            });
        app.world_mut()
            .entity_mut(first)
            .insert((Downed::remains(1.0, Pose::HalfSunk), Lies(id)));
        app.update();
        assert_eq!(app.world().get::<Transform>(first), Some(&rest));
    }
}
