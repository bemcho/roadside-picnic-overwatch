//! Walking wildlife, mutants and machines the anomalies take. A mutant is judged as the
//! stalker would be (`Senses::takes`), a machine as a hull
//! (`Senses::wrecks_machine`). Either lies there for good, posed as its
//! anomaly leaves it (`zone::remains::Pose`): a mutant as a carcass under
//! flies that stay by day, a machine as smouldering scrap. Each is laid in
//! the remains log (`bodies.rs` keeps them in step with it across caps,
//! saves and retries), and the Zone hears of it (`WildlifeTaken`, which
//! `zone::senses::feed_on_wildlife` feeds the anomaly on). The novel's bait,
//! from the other side.

use bevy::prelude::*;

use super::bodies::{Lies, flies};
use super::downed::Downed;
use super::machines::Machine;
use super::movement::Wildlife;
use super::mutants::{Mutant, MutantSlot, PackMember, PackPatrol, ROAM};
use crate::player::Player;
use crate::world::explosions::Smoulder;
use crate::zone::RemainsLog;
use crate::zone::field::FieldHit;
use crate::zone::remains::CreatureBody;
use crate::zone::senses::{Senses, WildlifeTaken};

/// Mutants and slotted Zone walking animals still on their feet.
type Standing<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Wildlife,
        &'static Transform,
        Option<&'static PackMember>,
        Option<&'static MutantSlot>,
    ),
    (
        Or<(With<Mutant>, With<MutantSlot>)>,
        Without<Downed>,
        Without<Player>,
    ),
>;

/// Lays down for good every active walking animal or mutant that an anomaly takes.
pub(in crate::world) fn take_mutants(
    mut commands: Commands,
    senses: Senses,
    player: Query<&Transform, With<Player>>,
    mutants: Standing,
    packs: Query<&PackPatrol>,
    mut remains: ResMut<RemainsLog>,
    mut taken: MessageWriter<WildlifeTaken>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    for (entity, motion, pose, member, slot) in &mutants {
        let at = pose.translation;
        let active = member.map_or_else(
            || at.xz().distance_squared(player.translation.xz()) <= ROAM * ROAM,
            |member| packs.get(member.0).is_ok_and(PackPatrol::active),
        );
        if !active {
            continue;
        }
        let Some(hit) = senses.takes(at, motion.pace > 0.05) else {
            continue;
        };
        let (meal, body) = taken_body(&hit, motion, pose);
        let body = CreatureBody {
            slot: slot.map(|slot| slot.0),
            ..body
        };
        let id = remains.lay(body);
        commands
            .entity(entity)
            .try_insert((Downed::remains(body.side, body.pose), Lies(id)));
        commands.spawn(flies(id, at));
        taken.write(meal);
    }
}

/// Marching machines: not one already down.
type Marching<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static Wildlife, &'static Transform),
    (With<Machine>, Without<Downed>),
>;

/// Wrecks for good every marching machine an anomaly takes, as it would a
/// hull: it lies where it was taken, smouldering.
pub(in crate::world) fn take_machines(
    mut commands: Commands,
    senses: Senses,
    machines: Marching,
    mut remains: ResMut<RemainsLog>,
    mut taken: MessageWriter<WildlifeTaken>,
) {
    for (entity, motion, pose) in &machines {
        let Some(hit) = senses.wrecks_machine(pose.translation) else {
            continue;
        };
        let (meal, body) = taken_body(&hit, motion, pose);
        let id = remains.lay(body);
        commands.entity(entity).try_insert((
            Downed::remains(body.side, body.pose),
            Lies(id),
            Smoulder::new(id),
        ));
        taken.write(meal);
    }
}

/// What the Zone hears of a creature `hit` took, and the body it leaves:
/// fallen away from the anomaly's middle, facing as it stood.
fn taken_body(
    hit: &FieldHit,
    motion: &Wildlife,
    pose: &Transform,
) -> (WildlifeTaken, CreatureBody) {
    let meal = WildlifeTaken {
        index: hit.index,
        kind: hit.kind,
        species: motion.kind,
        at: pose.translation,
    };
    let body = CreatureBody {
        side: if hit.offset.x < 0.0 { -1.0 } else { 1.0 },
        yaw: pose.rotation.to_euler(EulerRot::YXZ).0,
        ..CreatureBody::taken(&meal)
    };
    (meal, body)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::super::movement::Wildlife;
    use super::super::mutants::Mutant;
    use super::super::{Downed, Kind, Route, Swarm, Terrain};
    use super::*;
    use crate::player::Player;
    use crate::zone::senses::WildlifeTaken;
    use crate::zone::{Anomaly, AnomalyKind, Cycle};

    /// A Chimera standing in `anomaly` (its cycle as given), the stalker
    /// 20 m off; two frames run.
    fn chimera_in(anomaly: AnomalyKind, cycle: Cycle) -> (App, Entity) {
        let terrain = Terrain::new();
        let at = Vec2::new(-400.0, 300.0);
        let ground = |at: Vec2| at.extend(terrain.mesh_height_at(at)).xzy();
        let home = Route {
            center: at,
            radius: Vec2::ZERO,
            phase: 0.0,
            speed: 0.0,
        };
        let motion = Wildlife::new(Kind::Chimera, home, None);
        let pose = motion.initial_pose(&terrain);
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .init_resource::<RemainsLog>()
            .add_message::<WildlifeTaken>()
            .add_systems(Update, take_mutants);
        app.world_mut().spawn((
            Anomaly::new(anomaly, 7),
            cycle,
            GlobalTransform::from_translation(ground(at)),
        ));
        app.world_mut().spawn((
            Player::default(),
            Transform::from_translation(ground(at + Vec2::X * 20.0)),
        ));
        let chimera = app
            .world_mut()
            .spawn((Mutant::new(Kind::Chimera, home), motion, pose))
            .id();
        for _ in 0..2 {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_millis(25));
            app.update();
        }
        (app, chimera)
    }

    #[test]
    // A bald takes a mutant once: it falls where it stood, flies gather
    // over it, and the Zone hears which anomaly took which creature.
    fn an_anomaly_takes_a_mutant_once_and_leaves_its_carcass_under_flies() {
        let (mut app, chimera) = chimera_in(AnomalyKind::MosquitoBald, Cycle::default());
        assert!(app.world().get::<Downed>(chimera).is_some());
        let taken: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<WildlifeTaken>>()
            .drain()
            .collect();
        assert_eq!(taken.len(), 1, "{taken:?}");
        assert_eq!(
            (taken[0].index, taken[0].kind, taken[0].species),
            (7, AnomalyKind::MosquitoBald, Kind::Chimera)
        );
        let at = app.world().get::<Transform>(chimera).unwrap().translation;
        let world = app.world_mut();
        let swarms: Vec<_> = world
            .query_filtered::<&Transform, With<Swarm>>()
            .iter(world)
            .map(|pose| pose.translation)
            .collect();
        assert_eq!(swarms.len(), 1);
        assert!(swarms[0].xz().distance(at.xz()) < 0.01);
        // It lies for good as the log's carcass, flattened, its flies with it.
        let log = app.world().resource::<RemainsLog>();
        let [(id, body)] = log.bodies().collect::<Vec<_>>()[..] else {
            panic!("one body in the log")
        };
        assert_eq!((body.species, body.anomaly), (Kind::Chimera, 7));
        assert_eq!(body.pose, crate::zone::remains::Pose::Flattened);
        assert_eq!(app.world().get::<Lies>(chimera), Some(&Lies(id)));
        let world = app.world_mut();
        let lies: Vec<_> = world
            .query_filtered::<&Lies, With<Swarm>>()
            .iter(world)
            .copied()
            .collect();
        assert_eq!(lies, [Lies(id)]);
    }

    /// A marching disc walker standing in `anomaly`; one frame runs.
    fn walker_in(anomaly: AnomalyKind) -> (App, Entity) {
        let terrain = Terrain::new();
        let at = Vec2::new(-400.0, 300.0);
        let spot = Route {
            center: at,
            radius: Vec2::ZERO,
            phase: 0.0,
            speed: 0.0,
        };
        let motion = Wildlife::new(Kind::Discdrone, spot, None);
        let pose = motion.initial_pose(&terrain);
        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .init_resource::<RemainsLog>()
            .add_message::<WildlifeTaken>()
            .add_systems(Update, take_machines);
        app.world_mut().spawn((
            Anomaly::new(anomaly, 9),
            Cycle::default(),
            GlobalTransform::from_translation(pose.translation),
        ));
        let walker = app
            .world_mut()
            .spawn((motion, pose, Machine::marching(Vec2::X, 1.2)))
            .id();
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(25));
        app.update();
        (app, walker)
    }

    #[test]
    // A machine is judged as a hull: a jelly sinks it for good, as scrap
    // that smoulders, and the Zone hears of it; a cobweb lets it walk on.
    fn an_anomaly_wrecks_a_machine_for_good_as_it_would_a_hull() {
        let (mut app, walker) = walker_in(AnomalyKind::WitchsJelly);
        assert!(app.world().get::<Downed>(walker).is_some());
        assert!(app.world().get::<Smoulder>(walker).is_some());
        let log = app.world().resource::<RemainsLog>();
        let [(id, body)] = log.bodies().collect::<Vec<_>>()[..] else {
            panic!("one wreck in the log")
        };
        assert_eq!((body.species, body.slot), (Kind::Discdrone, None));
        assert_eq!(body.pose, crate::zone::remains::Pose::HalfSunk);
        assert_eq!(app.world().get::<Lies>(walker), Some(&Lies(id)));
        let heard = app
            .world_mut()
            .resource_mut::<Messages<WildlifeTaken>>()
            .drain()
            .count();
        assert_eq!(heard, 1);
        let (app, walker) = walker_in(AnomalyKind::SilverCobweb);
        assert!(app.world().get::<Downed>(walker).is_none());
        assert!(app.world().resource::<RemainsLog>().records().is_empty());
    }

    #[test]
    fn a_spent_grinder_spares_a_mutant() {
        let spent = Cycle {
            calm_until: 1000.0,
            next_strike: 0.0,
        };
        let (app, chimera) = chimera_in(AnomalyKind::MeatGrinder, spent);
        assert!(app.world().get::<Downed>(chimera).is_none());
        let (app, chimera) = chimera_in(AnomalyKind::MeatGrinder, Cycle::default());
        assert!(app.world().get::<Downed>(chimera).is_some());
    }
}
