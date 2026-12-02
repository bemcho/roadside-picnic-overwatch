//! What follows a death in the Zone: the body's death motion ([`Dying`]),
//! timed on a clock that stops under the pause menu, with its clips frozen;
//! the [`DeathOutcome`] handed on once the motion's beat has played (the
//! remains are made from it elsewhere); and the soft leg a witch's jelly
//! leaves ([`Maimed`]).

use bevy::prelude::*;

use super::animation::{DeathClock, DeathMotion, Dying, StalkerAnimator};
use super::{Cause, Died, Mortal, Respawn, Who};
use crate::states::InGamePhase;
use crate::world::inside_yard;
use crate::zone::AnomalyKind;

/// One leg gone soft in a witch's jelly: half the walking pace, no running
/// or jumping, until the next respawn (or load) or the hangar yard, where
/// the Institute's people see to it.
#[derive(Component, Clone, Copy, Debug, Default)]
pub struct Maimed;

/// A death, once its motion has shown it: who died of what, where, and how
/// the body lies. Written once per death, the scripted ones included
/// (Arthur's sacrifice, which writes no `Died`); the remains are made from it.
#[derive(Message, Clone, Copy, Debug, PartialEq)]
pub struct DeathOutcome {
    pub who: Who,
    pub cause: Cause,
    /// Where it died, as `Died::at`: its feet, or the galosh it rode.
    pub at: Vec3,
    /// The placement row of the anomaly that took the body, or of the
    /// cobweb behind a stopped heart (for the game's own books only).
    pub anomaly_index: Option<u16>,
    /// Where the body came to rest: its hips at the end of the motion.
    pub position: Vec3,
    /// The heading the motion threw or drew the body along, about +Y.
    pub yaw: f32,
    /// The motion it died in; its `final_pose()` is how it lies.
    pub pose: DeathMotion,
}

/// A dying body's outcome, held until its beat has played.
#[derive(Component, Clone, Copy, Debug)]
pub(crate) struct Unreported(pub DeathOutcome);

/// The motion a death of `cause` plays. Deaths the anomalies did not
/// cause, and a stopped heart (whose cobweb is never given away), slump.
pub(crate) fn motion(cause: Cause) -> DeathMotion {
    let Cause::Anomaly { kind, .. } = cause else {
        return DeathMotion::Slump;
    };
    match kind {
        AnomalyKind::MosquitoBald => DeathMotion::Bald,
        AnomalyKind::MeatGrinder => DeathMotion::Grinder,
        AnomalyKind::MerryGhost => DeathMotion::Ghost,
        AnomalyKind::Lightning => DeathMotion::Lightning,
        AnomalyKind::HeatPatch => DeathMotion::Heat,
        AnomalyKind::CrawlingShimmer => DeathMotion::Shimmer,
        AnomalyKind::WitchsJelly => DeathMotion::Jelly,
        // These never kill (`effect`); a death put down to one slumps.
        AnomalyKind::SilverCobweb | AnomalyKind::BurningFluff | AnomalyKind::Shadow => {
            DeathMotion::Slump
        }
    }
}

/// The death `motion` of a body standing as `body`, starting at `now` on
/// the [`DeathClock`], along the way it faces.
pub(crate) fn dying(motion: DeathMotion, body: &Transform, now: f32) -> Dying {
    let (yaw, _, _) = body.rotation.to_euler(EulerRot::YXZ);
    Dying {
        motion,
        t0: now,
        at: body.translation,
        yaw,
    }
}

/// What `dying` hands on: `who` died of `cause` at `at`.
pub(crate) fn outcome(who: Who, cause: Cause, at: Vec3, dying: &Dying) -> DeathOutcome {
    let anomaly_index = match cause {
        Cause::Anomaly { index, .. } | Cause::HeartFailure { index } => Some(index),
        Cause::Mutant | Cause::Gun | Cause::Other => None,
    };
    let rest = Quat::from_rotation_y(dying.yaw) * dying.motion.final_pose().hips();
    DeathOutcome {
        who,
        cause,
        at,
        anomaly_index,
        position: dying.at + rest,
        yaw: dying.yaw,
        pose: dying.motion,
    }
}

/// Starts the death `motion` of `who` (the entity `body`, standing as
/// `pose`), killed by `cause` at `at`, and holds its outcome until its beat.
pub(crate) fn begin_dying(
    commands: &mut Commands,
    (body, pose): (Entity, &Transform),
    motion: DeathMotion,
    (who, cause, at): (Who, Cause, Vec3),
    now: f32,
) {
    let dying = dying(motion, pose, now);
    let outcome = outcome(who, cause, at, &dying);
    commands.entity(body).insert((dying, Unreported(outcome)));
}

/// The death clock runs in the Zone, but not under the pause menu.
pub(super) fn clock_runs(phase: Option<Res<State<InGamePhase>>>) -> bool {
    phase.is_some_and(|phase| *phase.get() != InGamePhase::Paused)
}

pub(crate) fn tick_death_clock(time: Res<Time>, mut clock: ResMut<DeathClock>) {
    clock.0 += time.delta_secs();
}

/// Starts the death motion of whoever a `Died` names, on their own body.
pub(crate) fn start_dying(
    mut commands: Commands,
    clock: Res<DeathClock>,
    mut died: MessageReader<Died>,
    bodies: Query<(Entity, &Mortal, &Transform), Without<Dying>>,
) {
    for died in died.read() {
        let Some((body, _, pose)) = bodies.iter().find(|(_, mortal, _)| mortal.0 == died.who)
        else {
            continue;
        };
        let death = (died.who, died.cause, died.at);
        let motion = motion(died.cause);
        begin_dying(&mut commands, (body, pose), motion, death, clock.0);
    }
}

/// Hands on each death's outcome once its motion has played to its beat.
pub(crate) fn report_deaths(
    mut commands: Commands,
    clock: Res<DeathClock>,
    mut outcomes: MessageWriter<DeathOutcome>,
    bodies: Query<(Entity, &Dying, &Unreported)>,
) {
    for (body, dying, unreported) in &bodies {
        if dying.age(clock.0) >= dying.motion.beat() {
            outcomes.write(unreported.0);
            commands.entity(body).remove::<Unreported>();
        }
    }
}

/// The bodies a respawn stands up: the dying, with any outcome still held,
/// and the limping.
type Recovering<'w, 's> = Query<'w, 's, Entity, Or<(With<Dying>, With<Maimed>)>>;

/// A respawn (or a load, which sends one) stands the dead up whole: their
/// rigs get their pose back and their legs are sound. An outcome still held
/// is dropped: the death splash outlasts every beat, so only a death the
/// respawn undoes (a sacrifice cut short by Red's death) is still held.
pub(crate) fn recover_the_dead(
    mut commands: Commands,
    mut respawns: MessageReader<Respawn>,
    bodies: Recovering,
) {
    if respawns.read().count() == 0 {
        return;
    }
    for body in &bodies {
        commands
            .entity(body)
            .remove::<(Dying, Unreported, Maimed)>();
    }
}

/// The hangar yard sees to a soft leg.
pub(super) fn cure_in_yard(
    mut commands: Commands,
    limping: Query<(Entity, &Transform), With<Maimed>>,
) {
    for (body, pose) in &limping {
        if inside_yard(pose.translation.xz()) {
            commands.entity(body).remove::<Maimed>();
        }
    }
}

/// A dying body's clips stop where they are: the death pose goes over a
/// still frame, not a stride.
pub(super) fn freeze_dying_clips(
    died: On<Add<Dying>>,
    children: Query<&Children>,
    mut players: Query<&mut AnimationPlayer>,
) {
    for entity in children.iter_descendants(died.entity) {
        if let Ok(mut player) = players.get_mut(entity) {
            player.pause_all();
        }
    }
}

/// A body that dies no more (a respawn) plays its clips again.
pub(super) fn thaw_dying_clips(
    recovered: On<Remove<Dying>>,
    children: Query<&Children>,
    phase: Option<Res<State<InGamePhase>>>,
    mut players: Query<(&mut AnimationPlayer, Has<StalkerAnimator>)>,
) {
    for entity in children.iter_descendants(recovered.entity) {
        if let Ok((mut player, stalker)) = players.get_mut(entity) {
            let paused = phase
                .as_ref()
                .is_some_and(|phase| *phase.get() != InGamePhase::Running);
            if !stalker || !paused {
                player.resume_all();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;
    use crate::states::{AppState, InGamePhase};
    use crate::zone::AnomalyKind;

    fn grinder(index: u16) -> Cause {
        Cause::Anomaly {
            kind: AnomalyKind::MeatGrinder,
            index,
        }
    }

    #[test]
    fn each_cause_dies_its_own_way_and_the_rest_slump() {
        let by = |kind| motion(Cause::Anomaly { kind, index: 3 });
        assert_eq!(by(AnomalyKind::MosquitoBald), DeathMotion::Bald);
        assert_eq!(by(AnomalyKind::MeatGrinder), DeathMotion::Grinder);
        assert_eq!(by(AnomalyKind::MerryGhost), DeathMotion::Ghost);
        assert_eq!(by(AnomalyKind::Lightning), DeathMotion::Lightning);
        assert_eq!(by(AnomalyKind::HeatPatch), DeathMotion::Heat);
        assert_eq!(by(AnomalyKind::CrawlingShimmer), DeathMotion::Shimmer);
        assert_eq!(by(AnomalyKind::WitchsJelly), DeathMotion::Jelly);
        // A stopped heart, and every death the anomalies did not cause.
        for cause in [
            Cause::HeartFailure { index: 10 },
            Cause::Mutant,
            Cause::Gun,
            Cause::Other,
        ] {
            assert_eq!(motion(cause), DeathMotion::Slump, "{cause:?}");
        }
    }

    #[test]
    fn the_outcome_names_its_anomaly_and_where_the_body_came_to_rest() {
        let body = Transform::from_xyz(4.0, 1.0, -2.0).with_rotation(Quat::from_rotation_y(0.7));
        let at = Vec3::new(4.0, 1.0, -2.0);
        let wrung = dying(DeathMotion::Grinder, &body, 0.0);
        let outcome = outcome(Who::Arthur, grinder(26), at, &wrung);
        assert_eq!(outcome.who, Who::Arthur);
        assert_eq!(outcome.anomaly_index, Some(26));
        assert_eq!(outcome.pose, DeathMotion::Grinder);
        assert!((outcome.yaw - 0.7).abs() < 1e-5);
        let rest = at + Quat::from_rotation_y(0.7) * DeathMotion::Grinder.final_pose().hips();
        assert!(outcome.position.distance(rest) < 1e-4, "{outcome:?}");
        // A stopped heart keeps its cobweb, for the game's own books.
        let slump = dying(DeathMotion::Slump, &body, 0.0);
        let heart = super::outcome(Who::Stalker, Cause::HeartFailure { index: 10 }, at, &slump);
        assert_eq!(heart.anomaly_index, Some(10));
        let shot = super::outcome(Who::Stalker, Cause::Gun, at, &slump);
        assert_eq!(shot.anomaly_index, None);
    }

    /// A Zone where bodies die: the clock, the messages and the systems that
    /// start a death, report it at its beat and clear it on a respawn.
    fn mortal_app() -> App {
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .insert_resource(Time::<()>::default())
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .init_resource::<DeathClock>()
            .add_message::<Died>()
            .add_message::<DeathOutcome>()
            .add_message::<Respawn>()
            .add_systems(PreUpdate, tick_death_clock.run_if(clock_runs))
            .add_systems(
                Update,
                (start_dying, report_deaths, recover_the_dead).chain(),
            );
        app.update();
        app
    }

    fn step(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    fn outcomes(app: &mut App) -> Vec<DeathOutcome> {
        app.world_mut()
            .resource_mut::<Messages<DeathOutcome>>()
            .drain()
            .collect()
    }

    #[test]
    fn a_death_moves_its_own_body_and_is_reported_once_at_its_beat() {
        let mut app = mortal_app();
        let red = app
            .world_mut()
            .spawn((Mortal(Who::Stalker), Transform::default()))
            .id();
        let kirill = app
            .world_mut()
            .spawn((Mortal(Who::Kirill), Transform::from_xyz(3.0, 0.0, 0.0)))
            .id();
        app.world_mut().write_message(Died {
            who: Who::Kirill,
            cause: grinder(4),
            at: Vec3::new(3.0, 0.0, 0.0),
        });
        step(&mut app, 0.1);
        let dying = app.world().get::<Dying>(kirill).expect("Kirill dies");
        assert_eq!(dying.motion, DeathMotion::Grinder);
        assert!(app.world().get::<Dying>(red).is_none(), "not Red");

        let mut reported = Vec::new();
        let mut when = 0.0;
        for _ in 0..40 {
            step(&mut app, 0.1);
            when += 0.1;
            let now = outcomes(&mut app);
            if !now.is_empty() && reported.is_empty() {
                assert!(when + 1e-3 >= DeathMotion::Grinder.beat(), "at {when}");
            }
            reported.extend(now);
        }
        assert_eq!(reported.len(), 1, "{reported:?}");
        assert_eq!(reported[0].who, Who::Kirill);
        assert_eq!(reported[0].anomaly_index, Some(4));
    }

    #[test]
    fn the_death_clock_stops_under_the_pause_menu() {
        let mut app = mortal_app();
        step(&mut app, 0.5);
        let running = app.world().resource::<DeathClock>().0;
        assert!(running > 0.4);
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Paused);
        step(&mut app, 0.1);
        let paused = app.world().resource::<DeathClock>().0;
        step(&mut app, 2.0);
        assert_eq!(app.world().resource::<DeathClock>().0, paused);
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Dead);
        step(&mut app, 0.1);
        step(&mut app, 0.5);
        assert!(
            app.world().resource::<DeathClock>().0 > paused + 0.4,
            "on in Dead"
        );
    }

    #[test]
    fn a_respawn_ends_the_death_and_heals_the_limp() {
        let mut app = mortal_app();
        let red = app
            .world_mut()
            .spawn((Mortal(Who::Stalker), Maimed, Transform::default()))
            .id();
        app.world_mut().write_message(Died {
            who: Who::Stalker,
            cause: Cause::Other,
            at: Vec3::ZERO,
        });
        step(&mut app, 0.1);
        assert!(app.world().get::<Dying>(red).is_some());
        app.world_mut().write_message(Respawn);
        step(&mut app, 0.1);
        assert!(app.world().get::<Dying>(red).is_none());
        assert!(
            app.world().get::<Maimed>(red).is_none(),
            "a respawn heals it"
        );
        // Cut short before its beat, the death was undone: nothing to hand on.
        let outcomes = app.world().resource::<Messages<DeathOutcome>>();
        assert!(outcomes.is_empty(), "{outcomes:?}");
    }

    #[test]
    fn the_hangar_yard_heals_the_limp() {
        let mut world = World::new();
        let (bx, bz) = crate::world::SPAWN;
        let home = world.spawn((Maimed, Transform::from_xyz(bx, 0.0, bz))).id();
        let out = world
            .spawn((Maimed, Transform::from_xyz(-400.0, 0.0, 100.0)))
            .id();
        world.run_system_cached(cure_in_yard).expect("runs");
        world.flush();
        assert!(world.get::<Maimed>(home).is_none());
        assert!(world.get::<Maimed>(out).is_some());
    }

    #[test]
    fn a_dying_body_stops_its_clips_and_gets_them_back() {
        let mut world = World::new();
        world.add_observer(freeze_dying_clips);
        world.add_observer(thaw_dying_clips);
        let body = world.spawn(Transform::default()).id();
        let model = world.spawn(ChildOf(body)).id();
        let mut clip = AnimationPlayer::default();
        clip.play(AnimationNodeIndex::new(1));
        let rig = world.spawn((clip, ChildOf(model))).id();
        assert!(
            !world
                .get::<AnimationPlayer>(rig)
                .expect("player")
                .all_paused()
        );
        world.entity_mut(body).insert(Dying {
            motion: DeathMotion::Slump,
            t0: 0.0,
            at: Vec3::ZERO,
            yaw: 0.0,
        });
        world.flush();
        assert!(
            world
                .get::<AnimationPlayer>(rig)
                .expect("player")
                .all_paused()
        );
        world.entity_mut(body).remove::<Dying>();
        world.flush();
        assert!(
            !world
                .get::<AnimationPlayer>(rig)
                .expect("player")
                .all_paused()
        );
    }
}
