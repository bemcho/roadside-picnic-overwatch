//! An interaction briefly shows an anomaly's limits. When the stalker acts on
//! one (a nut, stone or other thing they threw or laid comes down in it, they
//! die in it, or they, or the car they drive, enter it) it activates for a
//! moment: its true footprint is traced over the ground, hidden kinds and
//! visible ones alike, so the stalker can outline the place for themself with
//! pins, a hand-drawn stroke or things put down round it.
//!
//! The trace is the `Footprint` outline the K highlight draws, never a
//! radius of its own. It is for the player's eyes only: no component of it is
//! saved, it pencils nothing on the map (`Found` does that, and only for the
//! acts that find an anomaly), and nothing a creature does starts it.
//!
//! Entering is judged like every other body: at the stalker's height, by
//! their own step. A jump over a low anomaly is no entry, the rescue
//! helicopter's flight home (they are `Slung` under it) judges nothing, and a
//! shimmer that drifts or is sent over a standing stalker sweeps them rather
//! than being entered. A load in place, a death's respawn and the save going
//! back into the Zone clear every trace the save they came from left, and the
//! place they land is where they start, not a step.
//!
//! The trace holds `HOLD_SECONDS` and fades over `FADE_SECONDS`, and only a
//! thing coming down inside an anomaly or the stalker's own step into one
//! restarts that clock. Stones put down with R or U are laid outside the
//! footprint on purpose (they outline the edge; `thrown::find_by_landing`
//! fires only for a landing inside), so they start nothing: a ring of three
//! stones round a large anomaly takes longer to lay than the trace lasts and
//! outlasts it. The duration is therefore a ruling to confirm with the
//! player, not a measurement; a longer hold goes in `HOLD_SECONDS`.

use std::collections::HashSet;

use bevy::gizmos::config::{GizmoConfig, GizmoConfigGroup, GizmoLineConfig};
use bevy::prelude::*;

use super::anomalies::{Anomaly, Link};
use super::field::AnomalyField;
use super::footprint_outline;
use crate::player::{Player, Respawn};
use crate::save::{LoadSave, SaveRestored};
use crate::states::{AppState, CutScene, InGamePhase};
use crate::world::{Slung, Terrain};

/// The trace holds at full strength this long, then fades over
/// `FADE_SECONDS`. The estimate (no test can time a human): three small
/// things thrown round an anomaly with J take about five seconds, one second
/// to aim and 0.8 s of flight each; the ring must outlast that so the stalker
/// can see where the first one fell against the edge. Six seconds held and two
/// of fade leave the margin, and any new interaction starts the clock over.
/// Stones put down with R or U start no clock (see the module comment), so a
/// ring made that way is the one case the hold does not cover.
pub(crate) const HOLD_SECONDS: f32 = 6.0;
pub(crate) const FADE_SECONDS: f32 = 2.0;
/// Points on the traced outline, and how far over the ground it runs.
const OUTLINE_POINTS: usize = 96;
const OUTLINE_LIFT: f32 = 0.15;
/// Bright cyan-white that blooms, apart from the K highlight's magenta; the
/// alpha is the fade.
const GLOW: [f32; 3] = [1.2, 3.2, 4.0];

/// The anomaly is showing its limits: seconds since the last interaction.
/// Inserting a new one refreshes it.
#[derive(Component, Debug, PartialEq)]
pub(crate) struct Reveal(f32);

impl Reveal {
    /// Just now.
    pub(crate) fn new() -> Self {
        Self(0.0)
    }

    /// Full strength while held, then fading to nothing.
    fn strength(&self) -> f32 {
        ((HOLD_SECONDS + FADE_SECONDS - self.0) / FADE_SECONDS).clamp(0.0, 1.0)
    }

    fn spent(&self) -> bool {
        self.0 >= HOLD_SECONDS + FADE_SECONDS
    }
}

/// The gizmo group the traces are drawn with: at the near plane like the K
/// highlight, so they show through hills and the weather. Lines are a fixed
/// number of screen pixels wide, so they stay readable at any zoom; the
/// outline itself is never enlarged, as it must be the true edge.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct RevealGizmos;

pub(super) struct RevealPlugin;

impl Plugin for RevealPlugin {
    fn build(&self, app: &mut App) {
        app.insert_gizmo_config(
            RevealGizmos,
            GizmoConfig {
                line: GizmoLineConfig {
                    width: 4.0,
                    ..default()
                },
                depth_bias: -1.0,
                ..default()
            },
        )
        // Every frame in the Zone: a load and a respawn must be seen
        // whichever phase the game is in when they land.
        .add_systems(Update, reveal_entered.run_if(in_state(AppState::InGame)))
        .add_systems(
            Update,
            age_reveals
                .after(reveal_entered)
                .run_if(in_state(InGamePhase::Running))
                .run_if(in_state(CutScene::Off)),
        )
        .add_systems(
            Update,
            draw_reveals
                .after(reveal_entered)
                .run_if(in_state(AppState::InGame)),
        );
    }
}

/// The stalker, or the car they drive, comes into an anomaly's footprint:
/// it activates. It is their own step that does it, so standing in one and
/// leaving and entering again start it afresh, while a shimmer drifting over
/// a standing stalker does not. The field judges them at their height, as it
/// judges every other body, and nothing is judged while the helicopter has
/// them slung. A load, a respawn or the save going back into the Zone moves
/// them where no step of theirs took them: the trace stays behind and the
/// place they land is where they start.
#[allow(clippy::too_many_arguments)]
fn reveal_entered(
    mut commands: Commands,
    (phase, cut_scene): (Res<State<InGamePhase>>, Res<State<CutScene>>),
    (mut loads, mut respawns, mut restored): (
        MessageReader<LoadSave>,
        MessageReader<Respawn>,
        MessageReader<SaveRestored>,
    ),
    stalker: Query<&Transform, (With<Player>, Without<Slung>)>,
    field: AnomalyField,
    revealed: Query<Entity, With<Reveal>>,
    mut inside: Local<HashSet<Entity>>,
    mut stood_at: Local<Option<Vec3>>,
) {
    let moved_by_the_game =
        loads.read().count() + respawns.read().count() + restored.read().count() > 0;
    if moved_by_the_game {
        for entity in &revealed {
            commands.entity(entity).remove::<Reveal>();
        }
    }
    let Ok(pose) = stalker.single() else {
        inside.clear();
        *stood_at = None;
        return;
    };
    let here = pose.translation;
    let now: HashSet<Entity> = field.near(here, 0.0).map(|hit| hit.entity).collect();
    let stepped = stood_at.is_none_or(|was| was != here);
    *stood_at = Some(here);
    if moved_by_the_game {
        *inside = now;
        return;
    }
    let running = *phase.get() == InGamePhase::Running && *cut_scene.get() == CutScene::Off;
    if running && stepped {
        for &entity in now.difference(&inside) {
            commands.entity(entity).insert(Reveal::new());
        }
    }
    *inside = now;
}

/// Runs the clock of every trace and ends the spent ones.
fn age_reveals(mut commands: Commands, time: Res<Time>, mut reveals: Query<(Entity, &mut Reveal)>) {
    for (entity, mut reveal) in &mut reveals {
        reveal.0 += time.delta_secs();
        if reveal.spent() {
            commands.entity(entity).remove::<Reveal>();
        }
    }
}

/// The outline of `anomaly`, centred at `centre` (world XZ): its footprint's
/// own edge, or round a linked bolt's whole gap.
fn trace(anomaly: &Anomaly, centre: Vec2, link: Option<&Link>) -> Vec<Vec2> {
    footprint_outline(anomaly, link.map(|link| link.0 - centre), OUTLINE_POINTS)
        .into_iter()
        .map(|offset| centre + offset)
        .collect()
}

/// Traces every revealed anomaly's limits over the rendered ground.
fn draw_reveals(
    mut gizmos: Gizmos<RevealGizmos>,
    terrain: Res<Terrain>,
    revealed: Query<(&Anomaly, &Transform, Option<&Link>, &Reveal)>,
) {
    for (anomaly, pose, link, reveal) in &revealed {
        let color = LinearRgba::new(GLOW[0], GLOW[1], GLOW[2], reveal.strength());
        let outline = trace(anomaly, pose.translation.xz(), link);
        let over_ground = |at: &Vec2| at.extend(terrain.mesh_height_at(*at) + OUTLINE_LIFT).xzy();
        gizmos.linestrip(
            outline.iter().chain(outline.first()).map(over_ground),
            color,
        );
    }
}

#[cfg(test)]
mod tests {
    use bevy::time::TimeUpdateStrategy;

    use super::*;
    use crate::zone::AnomalyKind;
    use crate::zone::Found;
    use crate::zone::footprint::FOOTPRINTS;

    fn aged(seconds: f32) -> Reveal {
        Reveal(seconds)
    }

    #[test]
    fn a_trace_holds_then_fades_then_ends() {
        assert_eq!(aged(0.0).strength(), 1.0);
        assert_eq!(
            aged(HOLD_SECONDS).strength(),
            1.0,
            "held to the end of the hold"
        );
        let half = aged(HOLD_SECONDS + FADE_SECONDS / 2.0).strength();
        assert!((half - 0.5).abs() < 1e-5, "half faded: {half}");
        assert!(!aged(HOLD_SECONDS + FADE_SECONDS - 0.1).spent());
        assert!(aged(HOLD_SECONDS + FADE_SECONDS).spent());
        assert_eq!(aged(HOLD_SECONDS + FADE_SECONDS).strength(), 0.0);
        // About five seconds, as the item asks, and the fade is short of it.
        assert!((5.0..=8.0).contains(&HOLD_SECONDS));
    }

    /// An app that runs `age_reveals` one second a frame.
    fn ageing_app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(TimeUpdateStrategy::ManualDuration(
                std::time::Duration::from_secs(1),
            ))
            .add_systems(Update, age_reveals);
        // Virtual time clamps a frame to a quarter second by default.
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .set_max_delta(std::time::Duration::from_secs(10));
        // The first frame has no delta.
        app.update();
        app
    }

    #[test]
    fn the_clock_ends_a_trace_and_a_new_interaction_refreshes_it() {
        let mut app = ageing_app();
        let anomaly = app
            .world_mut()
            .spawn((Anomaly::new(AnomalyKind::SilverCobweb, 60), Reveal::new()))
            .id();
        for _ in 0..7 {
            app.update();
        }
        let age = app.world().get::<Reveal>(anomaly).map(|reveal| reveal.0);
        assert_eq!(age, Some(7.0), "still showing after seven seconds");
        // A thrown nut comes down in it again.
        app.world_mut().entity_mut(anomaly).insert(Reveal::new());
        for _ in 0..5 {
            app.update();
        }
        assert_eq!(
            app.world().get::<Reveal>(anomaly).map(|reveal| reveal.0),
            Some(5.0),
            "the clock started over"
        );
        for _ in 0..3 {
            app.update();
        }
        assert!(
            app.world().get::<Reveal>(anomaly).is_none(),
            "gone after hold and fade"
        );
    }

    /// An app with the entry rule, one stalker, one bald 10 m along +X and
    /// the states a load or a respawn is reported through.
    fn entry_app() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(State::new(InGamePhase::Running))
            .insert_resource(State::new(CutScene::Off))
            .add_message::<LoadSave>()
            .add_message::<Respawn>()
            .add_message::<SaveRestored>()
            .add_systems(Update, reveal_entered);
        let world = app.world_mut();
        let stalker = world
            .spawn((Player::default(), Transform::from_xyz(0.0, 0.0, 0.0)))
            .id();
        let bald = world
            .spawn((
                Anomaly::new(AnomalyKind::MosquitoBald, 3),
                GlobalTransform::from_xyz(10.0, 0.0, 0.0),
            ))
            .id();
        (app, stalker, bald)
    }

    fn walk_to(app: &mut App, stalker: Entity, x: f32) {
        app.world_mut()
            .entity_mut(stalker)
            .insert(Transform::from_xyz(x, 0.0, 0.0));
        app.update();
    }

    fn revealed(app: &App, anomaly: Entity) -> bool {
        app.world().get::<Reveal>(anomaly).is_some()
    }

    #[test]
    fn entering_reveals_once_per_entry_and_standing_beside_the_edge_nothing() {
        let (mut app, stalker, bald) = entry_app();
        let radius = Anomaly::new(AnomalyKind::MosquitoBald, 3).radius;
        walk_to(&mut app, stalker, 10.0 - radius - 0.5);
        assert!(!revealed(&app, bald), "beside the edge");
        walk_to(&mut app, stalker, 10.0 - radius + 0.5);
        assert!(revealed(&app, bald), "entered");
        // Aged by hand: staying in does not start it over.
        app.world_mut().entity_mut(bald).insert(aged(3.0));
        walk_to(&mut app, stalker, 10.0);
        assert_eq!(app.world().get::<Reveal>(bald), Some(&aged(3.0)));
        // Out and in again does.
        walk_to(&mut app, stalker, 10.0 + radius + 5.0);
        walk_to(&mut app, stalker, 10.0);
        assert_eq!(app.world().get::<Reveal>(bald), Some(&Reveal::new()));
        // The trace alone: the act that enters pencils nothing.
        assert!(
            app.world().get::<Found>(bald).is_none(),
            "entering never pencils the map"
        );
    }

    #[test]
    // The field judges the stalker at their height, as it judges every body,
    // and the helicopter's flight home is no act of theirs.
    fn entering_is_judged_at_the_stalkers_height_and_never_while_slung() {
        let (mut app, stalker, bald) = entry_app();
        let at = |app: &mut App, x: f32, y: f32| {
            app.world_mut()
                .entity_mut(stalker)
                .insert(Transform::from_xyz(x, y, 0.0));
            app.update();
        };
        // 40 m up over the bald: over its 25 m reach, as a jump or a bolt's
        // gap would be.
        at(&mut app, 10.0, 40.0);
        assert!(!revealed(&app, bald), "40 m up");
        // Down on the ground inside it, the same place does.
        at(&mut app, 10.0, 0.0);
        assert!(revealed(&app, bald), "on the ground inside");
        // Slung under the rescue helicopter nothing is judged, and a step
        // along the flight is no entry.
        app.world_mut().entity_mut(bald).remove::<Reveal>();
        app.world_mut().entity_mut(stalker).insert(Slung);
        at(&mut app, 11.0, 0.0);
        assert!(!revealed(&app, bald), "slung");
        assert!(app.world().get::<Found>(bald).is_none(), "and unpencilled");
    }

    #[test]
    // A drifting or sent shimmer that sweeps a standing stalker is not their
    // act; their own step into it, after leaving, is.
    fn an_anomaly_that_moves_onto_a_standing_stalker_reveals_nothing() {
        let (mut app, stalker, bald) = entry_app();
        let radius = Anomaly::new(AnomalyKind::MosquitoBald, 3).radius;
        let beside = 10.0 + radius + 1.0;
        walk_to(&mut app, stalker, beside);
        assert!(!revealed(&app, bald));
        // The anomaly comes to them.
        app.world_mut()
            .entity_mut(bald)
            .insert(GlobalTransform::from_xyz(beside, 0.0, 0.0));
        app.update();
        assert!(!revealed(&app, bald), "the drift is not their step");
        // They leave and walk back in: that is.
        walk_to(&mut app, stalker, 200.0);
        assert!(!revealed(&app, bald));
        walk_to(&mut app, stalker, beside);
        assert!(revealed(&app, bald), "their own step in");
    }

    #[test]
    // Another save, or a death's respawn, must not hang the trace they left
    // over the place they come back to.
    fn a_load_or_a_respawn_clears_the_trace_it_left() {
        let (mut app, stalker, bald) = entry_app();
        let messages = |app: &mut App, load: bool| {
            if load {
                app.world_mut()
                    .write_message(LoadSave(crate::save::progress_sample()));
            } else {
                app.world_mut().write_message(Respawn);
            }
            app.update();
        };
        // A live trace: the stalker steps into the bald.
        walk_to(&mut app, stalker, 10.0);
        assert!(revealed(&app, bald), "a live trace to clear");
        messages(&mut app, false);
        assert!(!revealed(&app, bald), "a respawn leaves no trace behind");
        // And a load in place, on a trace refreshed in between.
        walk_to(&mut app, stalker, 30.0);
        walk_to(&mut app, stalker, 10.0);
        assert!(revealed(&app, bald));
        messages(&mut app, true);
        assert!(!revealed(&app, bald), "a load leaves none either");
    }

    #[test]
    fn a_trace_is_the_footprints_edge_for_every_baked_shape() {
        for (row, footprint) in FOOTPRINTS.iter().enumerate() {
            let anomaly = Anomaly {
                radius: footprint.radius,
                shape: footprint.shape,
                ..Anomaly::new(AnomalyKind::HeatPatch, row as u16)
            };
            let centre = Vec2::new(-300.0, 120.0);
            for point in trace(&anomaly, centre, None) {
                let edge = anomaly.footprint().edge(point - centre);
                assert!(edge.abs() < 0.5, "row {row}: {edge} m off the edge");
            }
        }
    }

    #[test]
    fn a_linked_bolts_trace_goes_round_both_poles() {
        let bolt = Anomaly::new(AnomalyKind::Lightning, 20);
        let (centre, partner) = (Vec2::ZERO, Vec2::new(0.0, 9.0));
        let points = trace(&bolt, centre, Some(&Link(partner)));
        let reach = bolt.footprint().bound();
        assert!(points.iter().any(|point| point.y > partner.y + reach * 0.9));
        assert!(points.iter().any(|point| point.y < -reach * 0.9));
    }
}
