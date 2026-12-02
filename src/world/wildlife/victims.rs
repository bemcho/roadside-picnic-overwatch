//! Mutants the anomalies take, as they would take a stalker: a bald presses
//! one flat, any other kills it where it stands. It lies as a carcass
//! (`Downed::carcass`) under a swarm of flies, and the Zone hears of it
//! (`WildlifeTaken`, which `zone::senses::feed_on_wildlife` feeds the
//! anomaly on). The novel's bait, from the other side.

use bevy::prelude::*;

use super::Swarm;
use super::downed::{CARCASS, Downed};
use super::movement::Wildlife;
use super::mutants::{Mutant, PackMember, PackPatrol, ROAM};
use crate::player::Player;
use crate::states::AppState;
use crate::zone::AnomalyKind;
use crate::zone::senses::{Senses, WildlifeTaken};

/// Mutants still on their feet.
type Standing<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Wildlife,
        &'static Transform,
        Option<&'static PackMember>,
    ),
    (With<Mutant>, Without<Downed>, Without<Player>),
>;

/// Lays down every active mutant that an anomaly takes.
pub(in crate::world) fn take_mutants(
    mut commands: Commands,
    senses: Senses,
    player: Query<&Transform, With<Player>>,
    mutants: Standing,
    packs: Query<&PackPatrol>,
    mut taken: MessageWriter<WildlifeTaken>,
) {
    let Ok(player) = player.single() else {
        return;
    };
    for (entity, motion, pose, member) in &mutants {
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
        let crushed = hit.kind == AnomalyKind::MosquitoBald;
        let side = if hit.offset.x < 0.0 { -1.0 } else { 1.0 };
        commands
            .entity(entity)
            .try_insert(Downed::carcass(side, crushed));
        commands.spawn((
            Swarm::lasting(CARCASS),
            Transform::from_translation(at),
            DespawnOnExit(AppState::InGame),
        ));
        taken.write(WildlifeTaken {
            index: hit.index,
            kind: hit.kind,
            species: motion.kind,
            at,
        });
    }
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
