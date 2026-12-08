//! Chapter 4: the last walk, to the Golden Sphere with Arthur. Red meets
//! Arthur at the Borscht's door at night and walks the Chapter 4 track
//! through the breach, the suburbs, over the embankment, along the marsh
//! and over the ridge to the quarry. The walk moves through `Leg`s on how far
//! Red has come (`legs.rs`, a pure rule); each leg sets the night's hour and
//! holds the clock, and while it is under way (`Expedition::UnderWay`) the
//! vehicles and the rescue helicopter stay out of it. Four legs open with a
//! cut scene (`shots.rs`): the briefing, the dawn card, the sacrifice at the
//! rim (once Red nears the grinder) and Red's last words, after which he
//! wakes at the hangar the next morning.

mod arthur;
#[cfg(test)]
mod arthur_trace;
mod legs;
mod sacrifice;
mod shots;

pub(crate) use arthur::Arthur;
pub(crate) use legs::{Leg, Walk, borscht_door};

use bevy::ecs::system::SystemParam;
use bevy::gizmos::AppGizmoBuilder;
use bevy::gizmos::config::{GizmoConfig, GizmoLineConfig};
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use gt_npc::Follow;

use crate::player::{DeathPoseSystems, Player, Respawn};
use crate::save::SaveRestored;
use crate::states::{AppState, CutScene, Expedition, InGamePhase};
use crate::world::{Terrain, WorldClock, golden_sphere_spot};
use crate::zone::chapter_four::ramp_grinder;
use crate::zone::{Anomaly, Cycle, GRINDER_REST, Spared};

use super::{Chapter, Finished, cutscene};
use legs::{WalkFacts, hour, next_leg};

pub(crate) struct ExpeditionPlugin;

/// A leg has begun (once per leg change, never for a restored save).
#[derive(Message, Clone, Copy, Debug)]
pub(crate) struct LegBegan(pub Leg);

/// Seconds a leg's cut scene has to start before the leg counts it over.
const SCENE_START: f32 = 1.0;
/// How near the ramp grinder Red comes on the rim before Arthur runs for it,
/// in metres: the ring lies across the only way down.
const SACRIFICE_REACH: f32 = 25.0;
/// The hour Red wakes at the hangar, the morning after the walk.
pub(crate) const MORNING: f32 = 8.0;
/// The trail line's width in pixels, and its pull toward the camera so a
/// shallow view does not bury it (as the order route's).
const TRAIL_WIDTH: f32 = 1.5;
const TRAIL_DEPTH_BIAS: f32 = -0.01;

impl Plugin for ExpeditionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Walk>()
            .add_message::<LegBegan>()
            .add_message::<sacrifice::Sacrifice>()
            .insert_gizmo_config(
                arthur::TrailGizmos,
                GizmoConfig {
                    line: GizmoLineConfig {
                        width: TRAIL_WIDTH,
                        ..default()
                    },
                    depth_bias: TRAIL_DEPTH_BIAS,
                    ..default()
                },
            )
            .add_systems(Startup, arthur::preload_arthur)
            // His walking is `add_arthur`'s, held with the walk's own systems.
            .configure_sets(
                Update,
                arthur::ArthurOrders.run_if(in_state(InGamePhase::Running)),
            )
            .configure_sets(
                Update,
                arthur::ArthurMotion.run_if(in_state(InGamePhase::Running)),
            )
            .add_systems(
                OnExit(CutScene::Playing),
                (sacrifice::end_sacrifice, close_walk_scene).chain(),
            )
            .add_systems(
                Update,
                (end_on_restore, advance_walk, enter_leg, arthur::keep_arthur)
                    .chain()
                    .before(arthur::ArthurOrders)
                    .run_if(in_state(InGamePhase::Running)),
            )
            .add_systems(
                Update,
                (
                    cue_leg_scene,
                    cue_sacrifice,
                    sacrifice::reach_grinder,
                    sacrifice::take_sacrifice,
                )
                    .chain()
                    .after(arthur::ArthurMotion)
                    .run_if(in_state(InGamePhase::Running)),
            )
            // Not only while running: under the pause menu he keeps his pose
            // and the trail its line.
            .add_systems(
                Update,
                (arthur::animate_arthur, arthur::draw_trail).run_if(in_state(AppState::InGame)),
            )
            .add_systems(
                PostUpdate,
                arthur::pose_arthur
                    .before(DeathPoseSystems)
                    .before(TransformSystems::Propagate)
                    .run_if(in_state(AppState::InGame)),
            );
        arthur::add_arthur(app);
    }
}

/// Moves the walk on to its next leg when Red has earned it.
fn advance_walk(
    time: Res<Time>,
    (chapter, finished): (Res<Chapter>, Res<Finished>),
    scene: Res<State<CutScene>>,
    mut walk: ResMut<Walk>,
    stalkers: Query<&Transform, With<Player>>,
    arthurs: Query<&Transform, With<Arthur>>,
) {
    let Ok(red) = stalkers.single() else {
        return;
    };
    let now = time.elapsed_secs();
    let seconds = now - walk.since;
    let facts = WalkFacts {
        red: red.translation.xz(),
        arthur: arthurs.single().ok().map(|arthur| arthur.translation.xz()),
        chapter_one_done: chapter.done() || finished.0.contains(&1),
        scene_over: seconds > SCENE_START && *scene.get() == CutScene::Off,
    };
    if let Some(leg) = next_leg(walk.leg, &facts) {
        walk.leg = leg;
        walk.since = now;
    }
}

/// Acts once on a leg's start: tells the story, sets the night's hour and
/// holds it there, and puts the walk under way or ends it.
fn enter_leg(
    mut walk: ResMut<Walk>,
    mut clock: ResMut<WorldClock>,
    mut finished: ResMut<Finished>,
    mut next: ResMut<NextState<Expedition>>,
    mut began: MessageWriter<LegBegan>,
) {
    if walk.entered == Some(walk.leg) {
        return;
    }
    let leg = walk.leg;
    walk.entered = Some(leg);
    began.write(LegBegan(leg));
    if let Some(hour) = hour(leg) {
        clock.skip_to(hour);
        clock.hold();
    }
    match leg {
        Leg::Staging => next.set(Expedition::UnderWay),
        Leg::Sphere => clock.release(0.0),
        Leg::Done => {
            finished.0.insert(4);
            clock.release(0.0);
            next.set(Expedition::Off);
        }
        _ => {}
    }
}

/// A load in place or a respawn ends a walk under way, and cuts the trail:
/// the save says where the walk stands; a respawn with no save to load (the
/// web, or none yet) starts it over from the door.
fn end_on_restore(
    (mut restored, mut respawns): (MessageReader<SaveRestored>, MessageReader<Respawn>),
    mut walk: ResMut<Walk>,
    mut commands: Commands,
    arthurs: Query<Entity, With<Arthur>>,
    mut next: ResMut<NextState<Expedition>>,
) {
    let respawned = respawns.read().count() > 0;
    if restored.read().count() == 0 && !respawned {
        return;
    }
    if respawned && walk.under_way() {
        *walk = Walk::starting();
    }
    // The trail goes with the follow: a load drops it, and `keep_follow` gives
    // him a fresh one when the walk is followed again.
    for arthur in &arthurs {
        commands.entity(arthur).remove::<Follow>();
    }
    next.set(Expedition::Off);
}

/// The walk's cut scene playing, by the leg it tells: what its end does.
/// `Leg::Done`'s is Red's last words, which a save skips to their end.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub(crate) struct WalkScene(pub(crate) Leg);

/// Finds the cast for a walk scene.
#[derive(SystemParam)]
struct WalkCasting<'w, 's> {
    terrain: Res<'w, Terrain>,
    stalkers: Query<'w, 's, (Entity, &'static Transform), With<Player>>,
    arthurs: Query<'w, 's, (Entity, &'static Transform), With<Arthur>>,
}

impl WalkCasting<'_, '_> {
    fn cast(&self) -> Option<shots::WalkCast> {
        let placed = |(entity, pose): (Entity, &Transform)| (entity, pose.translation);
        let ground = |at: Vec2| at.extend(self.terrain.mesh_height_at(at)).xzy();
        Some(shots::WalkCast {
            red: placed(self.stalkers.single().ok()?),
            arthur: self.arthurs.single().ok().map(placed),
            grinder: ground(ramp_grinder()),
            sphere: ground(golden_sphere_spot()),
        })
    }
}

fn play_walk_scene(
    commands: &mut Commands,
    next: &mut NextState<CutScene>,
    leg: Leg,
    cast: &shots::WalkCast,
) {
    let shots = shots::scene(leg, cast);
    if !shots.is_empty() {
        commands.insert_resource(WalkScene(leg));
        cutscene::play(commands, next, format!("chapter4 {leg:?}"), shots);
    }
}

/// Opens a leg with its cut scene; the rim's waits for `cue_sacrifice`.
fn cue_leg_scene(
    mut commands: Commands,
    mut began: MessageReader<LegBegan>,
    casting: WalkCasting,
    mut next: ResMut<NextState<CutScene>>,
) {
    for &LegBegan(leg) in began.read() {
        if leg == Leg::Rim {
            continue;
        }
        if let Some(cast) = casting.cast() {
            play_walk_scene(&mut commands, &mut next, leg, &cast);
        }
    }
}

/// On the rim, once Red nears the grinder, Arthur sees the Sphere and runs
/// for it: the anomalies spare him until the scene ends.
fn cue_sacrifice(
    mut commands: Commands,
    time: Res<Time>,
    walk: Res<Walk>,
    casting: WalkCasting,
    mut next: ResMut<NextState<CutScene>>,
    mut arthurs: Query<(Entity, &mut Arthur), Without<Spared>>,
) {
    if walk.leg != Leg::Rim {
        return;
    }
    let (Some(cast), Ok((entity, mut arthur))) = (casting.cast(), arthurs.single_mut()) else {
        return;
    };
    if cast.red.1.xz().distance(ramp_grinder()) > SACRIFICE_REACH {
        return;
    }
    commands.entity(entity).insert(Spared);
    arthur.bolt(ramp_grinder(), time.elapsed_secs());
    play_walk_scene(&mut commands, &mut next, Leg::Rim, &cast);
}

/// What a walk scene leaves behind as it ends, or is skipped: after the
/// sacrifice (`sacrifice::end_sacrifice` has handed him over) Arthur is gone
/// and the grinder rests, so Red can pass; after
/// the last words Red wakes at the hangar the next morning.
fn close_walk_scene(
    mut commands: Commands,
    scene: Option<Res<WalkScene>>,
    time: Res<Time>,
    mut clock: ResMut<WorldClock>,
    mut respawns: MessageWriter<Respawn>,
    arthurs: Query<Entity, With<Arthur>>,
    mut grinders: Query<(&Anomaly, &Transform, &mut Cycle)>,
) {
    let Some(&WalkScene(leg)) = scene.as_deref() else {
        return;
    };
    commands.remove_resource::<WalkScene>();
    match leg {
        Leg::Rim => {
            for arthur in &arthurs {
                commands.entity(arthur).despawn();
            }
            let ramp = grinders
                .iter_mut()
                .find(|(anomaly, place, _)| sacrifice::is_ramp_grinder(anomaly, place));
            if let Some((_, _, mut cycle)) = ramp {
                cycle.calm_until = time.elapsed_secs() + GRINDER_REST;
            }
        }
        Leg::Done => {
            respawns.write(Respawn);
            clock.skip_to(MORNING);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::state::app::StatesPlugin;
    use bevy::time::TimeUpdateStrategy;

    use super::arthur::Arthur;
    use super::*;
    use crate::player::{
        Cause, DeathClock, DeathMotion, DeathOutcome, Died, Dying, Respawn, Who, report_deaths,
        tick_death_clock,
    };
    use crate::states::AppState;
    use crate::world::{Terrain, golden_sphere_spot};
    use crate::zone::AnomalyDischarged;
    use crate::zone::chapter_four::ramp_grinder;
    use crate::zone::remains::{RemainsKind, RemainsLog, RemainsRecord, Victim, record_deaths};
    use crate::zone::{Anomaly, AnomalyKind, Cycle, GRINDER_REST, Spared};

    /// The walk on `leg`, with what its scenes read.
    fn walk_app(leg: Leg) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                500,
            )))
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .add_sub_state::<Expedition>()
            .insert_resource(Terrain::new())
            .insert_resource(Walk {
                leg,
                since: 0.0,
                entered: Some(leg),
            })
            .insert_resource(Chapter::finished())
            .init_resource::<Finished>()
            .insert_resource(WorldClock::at(11.0))
            .add_message::<LegBegan>()
            .add_message::<Respawn>()
            .add_message::<Died>()
            .add_message::<DeathOutcome>()
            .add_message::<AnomalyDischarged>()
            .add_message::<sacrifice::Sacrifice>()
            .init_resource::<DeathClock>()
            .init_resource::<RemainsLog>()
            .add_systems(PreUpdate, tick_death_clock)
            .add_systems(
                Update,
                (
                    advance_walk,
                    enter_leg,
                    cue_leg_scene,
                    cue_sacrifice,
                    sacrifice::reach_grinder,
                    sacrifice::take_sacrifice,
                    report_deaths,
                    record_deaths,
                )
                    .chain(),
            )
            .add_systems(
                OnExit(CutScene::Playing),
                (sacrifice::end_sacrifice, close_walk_scene).chain(),
            );
        app
    }

    /// What a run of the walk wrote: deaths, outcomes and discharges.
    #[derive(Default)]
    struct Written {
        died: Vec<Died>,
        outcomes: Vec<DeathOutcome>,
        discharges: Vec<AnomalyDischarged>,
    }

    impl Written {
        fn gather(&mut self, app: &mut App) {
            let world = app.world_mut();
            self.died
                .extend(world.resource_mut::<Messages<Died>>().drain());
            self.outcomes
                .extend(world.resource_mut::<Messages<DeathOutcome>>().drain());
            self.discharges
                .extend(world.resource_mut::<Messages<AnomalyDischarged>>().drain());
        }

        fn update(&mut self, app: &mut App, times: usize) {
            for _ in 0..times {
                app.update();
                self.gather(app);
            }
        }
    }

    const RAMP_INDEX: u16 = 26;

    /// The rim with its scene rolling: Red near the ramp grinder, Arthur
    /// bolting for it from 30 m.
    fn rim_scene() -> (App, Entity, Entity) {
        let mut app = walk_app(Leg::Rim);
        let grinder = ramp_grinder();
        let red = placed(&app, grinder + Vec2::X * 20.0);
        let him = placed(&app, grinder + Vec2::X * 30.0);
        let pit = placed(&app, grinder);
        app.world_mut().spawn((Player::default(), red));
        let arthur = app.world_mut().spawn((Arthur::new(), him)).id();
        let anomaly = Anomaly {
            radius: 4.8,
            ..Anomaly::new(AnomalyKind::MeatGrinder, RAMP_INDEX)
        };
        let pit = app.world_mut().spawn((anomaly, Cycle::default(), pit)).id();
        app.update();
        app.update();
        assert_eq!(scene_state(&app), CutScene::Playing);
        (app, arthur, pit)
    }

    /// Arthur's one handoff: the ramp grinder's, at the grinder, and no
    /// `Died` (so no splash and no retry); it lays his one candle there.
    fn handed_over_once(app: &App, written: &Written) {
        assert!(written.died.is_empty(), "{:?}", written.died);
        let ramp = Cause::Anomaly {
            kind: AnomalyKind::MeatGrinder,
            index: RAMP_INDEX,
        };
        assert_eq!(written.outcomes.len(), 1, "{:?}", written.outcomes);
        let outcome = written.outcomes[0];
        assert_eq!((outcome.who, outcome.cause), (Who::Arthur, ramp));
        assert_eq!(outcome.anomaly_index, Some(RAMP_INDEX));
        assert_eq!(outcome.pose, DeathMotion::Grinder);
        assert!(
            outcome.at.xz().distance(ramp_grinder()) < 4.8,
            "{outcome:?}"
        );
        assert_eq!(written.discharges.len(), 1, "{:?}", written.discharges);
        assert_eq!(written.discharges[0].index, RAMP_INDEX);
        let candle = RemainsRecord {
            id: 0,
            kind: RemainsKind::Candle,
            anomaly: usize::from(RAMP_INDEX),
            of: Victim::Arthur,
            at: outcome.position.xz(),
            yaw: outcome.yaw,
            shape: Vec::new(),
        };
        let log = app.world().resource::<RemainsLog>();
        assert_eq!(log.records(), [candle], "one candle, however it came");
    }

    #[test]
    fn the_grinder_takes_arthur_on_screen_and_hands_him_over_once() {
        let (mut app, arthur, pit) = rim_scene();
        let mut written = Written::default();
        written.gather(&mut app);
        let inside = placed(&app, ramp_grinder() + Vec2::X * 3.0);
        app.world_mut().entity_mut(arthur).insert(inside);
        written.update(&mut app, 1);
        let dying = app
            .world()
            .get::<Dying>(arthur)
            .expect("the grinder has him");
        assert_eq!(dying.motion, DeathMotion::Grinder);
        assert!(written.outcomes.is_empty(), "not before the beat");
        assert_eq!(written.discharges.len(), 1, "it went off once");
        // The motion plays out (2.4 s; game time steps at most 0.25 s a
        // frame) while the scene still rolls.
        written.update(&mut app, 12);
        assert_eq!(written.outcomes.len(), 1);
        end_scene(&mut app);
        written.gather(&mut app);
        written.update(&mut app, 4);
        assert!(app.world().get_entity(arthur).is_err(), "gone");
        handed_over_once(&app, &written);
        let calm = app.world().get::<Cycle>(pit).map_or(0.0, |c| c.calm_until);
        assert!(
            calm > app.world().resource::<Time>().elapsed_secs(),
            "spent"
        );
    }

    #[test]
    fn a_sacrifice_skipped_before_the_grinder_still_hands_him_over_once() {
        let (mut app, arthur, _) = rim_scene();
        let mut written = Written::default();
        written.gather(&mut app);
        end_scene(&mut app);
        written.gather(&mut app);
        written.update(&mut app, 6);
        assert!(app.world().get_entity(arthur).is_err(), "gone");
        handed_over_once(&app, &written);
    }

    #[test]
    // A death or a load that cuts the scene short undoes the walk to a save
    // made before it; Arthur comes back, so nothing of his death is handed on.
    fn a_respawn_cutting_the_sacrifice_hands_nothing_over() {
        let (mut app, arthur, _) = rim_scene();
        let mut written = Written::default();
        written.gather(&mut app);
        let inside = placed(&app, ramp_grinder() + Vec2::X * 3.0);
        app.world_mut().entity_mut(arthur).insert(inside);
        written.update(&mut app, 1);
        written.outcomes.clear();
        app.world_mut().write_message(Respawn);
        end_scene(&mut app);
        written.gather(&mut app);
        assert!(written.outcomes.is_empty(), "{:?}", written.outcomes);
        let log = app.world().resource::<RemainsLog>();
        assert!(log.records().is_empty(), "{:?}", log.records());
    }

    #[test]
    fn a_sacrifice_skipped_mid_motion_hands_him_over_once() {
        let (mut app, arthur, _) = rim_scene();
        let mut written = Written::default();
        written.gather(&mut app);
        let inside = placed(&app, ramp_grinder() + Vec2::X * 3.0);
        app.world_mut().entity_mut(arthur).insert(inside);
        written.update(&mut app, 1);
        assert!(app.world().get::<Dying>(arthur).is_some());
        end_scene(&mut app);
        written.gather(&mut app);
        written.update(&mut app, 8);
        assert!(app.world().get_entity(arthur).is_err(), "gone");
        handed_over_once(&app, &written);
    }

    fn placed(app: &App, at: Vec2) -> Transform {
        let terrain = app.world().resource::<Terrain>();
        Transform::from_translation(at.extend(terrain.mesh_height_at(at)).xzy())
    }

    fn scene_state(app: &App) -> CutScene {
        app.world().resource::<State<CutScene>>().get().clone()
    }

    /// The reel runs out (or is skipped).
    fn end_scene(app: &mut App) {
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Off);
        app.update();
    }

    #[test]
    // The briefing holds the clock the frame Red reaches the door, while
    // `Expedition` still reads Off; Chapter 1's `hold_clock`, run after it,
    // must not release it again.
    fn the_briefing_keeps_its_clock_held_whatever_runs_after_it() {
        let mut app = walk_app(Leg::Waiting);
        app.insert_resource(Walk::starting())
            .add_systems(Update, crate::story::hold_clock.after(enter_leg));
        let red = placed(&app, borscht_door());
        app.world_mut().spawn((Player::default(), red));
        app.update();
        assert_eq!(app.world().resource::<Walk>().leg, Leg::Staging);
        assert!(
            app.world().resource::<WorldClock>().held(),
            "on the first frame"
        );
        for _ in 0..4 {
            app.update();
        }
        assert!(app.world().resource::<WorldClock>().held(), "and after");
    }

    #[test]
    fn the_rim_scene_spares_arthur_until_the_grinder_takes_him() {
        let mut app = walk_app(Leg::Rim);
        let grinder = ramp_grinder();
        let red = placed(&app, grinder + Vec2::X * 20.0);
        let him = placed(&app, grinder + Vec2::X * 30.0);
        let pit = placed(&app, grinder);
        app.world_mut().spawn((Player::default(), red));
        let arthur = app.world_mut().spawn((Arthur::new(), him)).id();
        let anomaly = Anomaly {
            radius: 5.0,
            ..Anomaly::new(AnomalyKind::MeatGrinder, 26)
        };
        let pit = app.world_mut().spawn((anomaly, Cycle::default(), pit)).id();
        app.update();
        app.update();
        assert_eq!(scene_state(&app), CutScene::Playing);
        assert!(app.world().get::<Spared>(arthur).is_some());
        let bolting = app
            .world()
            .get::<Arthur>(arthur)
            .is_some_and(Arthur::panicking);
        assert!(bolting, "he runs for the grinder");
        assert_eq!(app.world().resource::<Walk>().leg, Leg::Rim);
        end_scene(&mut app);
        assert!(
            app.world().get_entity(arthur).is_err(),
            "the grinder took him"
        );
        let now = app.world().resource::<Time>().elapsed_secs();
        let calm = app
            .world()
            .get::<Cycle>(pit)
            .map_or(0.0, |cycle| cycle.calm_until);
        assert!(
            (calm - now - GRINDER_REST).abs() < 1.0,
            "rests until {calm}"
        );
        for _ in 0..8 {
            app.update();
        }
        assert_eq!(app.world().resource::<Walk>().leg, Leg::Sphere);
    }

    #[test]
    fn finishing_records_chapter_four_and_wakes_red_at_the_hangar() {
        let mut app = walk_app(Leg::Sphere);
        let red = placed(&app, golden_sphere_spot() + Vec2::X * 4.0);
        app.world_mut().spawn((Player::default(), red));
        app.world_mut()
            .resource_mut::<NextState<Expedition>>()
            .set(Expedition::UnderWay);
        app.update();
        app.update();
        assert!(app.world().resource::<Finished>().0.contains(&4));
        assert_eq!(
            *app.world().resource::<State<Expedition>>().get(),
            Expedition::Off
        );
        assert_eq!(scene_state(&app), CutScene::Playing);
        assert!(app.world().resource::<Messages<Respawn>>().is_empty());
        let before = app.world().resource::<WorldClock>().hours();
        end_scene(&mut app);
        assert!(!app.world().resource::<Messages<Respawn>>().is_empty());
        let clock = app.world().resource::<WorldClock>();
        assert_eq!(clock.hour(), 8.0);
        assert!(clock.hours() > before, "the next morning");
    }
}
