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

use std::collections::HashSet;

use bevy::gizmos::config::{GizmoConfig, GizmoConfigGroup, GizmoLineConfig};
use bevy::prelude::*;

use super::anomalies::{Anomaly, Link};
use super::footprint_outline;
use super::nuts::lies_within;
use crate::player::Player;
use crate::states::{AppState, CutScene, InGamePhase};
use crate::world::Terrain;

/// The trace holds at full strength this long, then fades over
/// `FADE_SECONDS`. The estimate (no test can time a human): three small
/// things thrown round an anomaly with J take about five seconds, one second
/// to aim and 0.8 s of flight each; the ring must outlast that so the stalker
/// can see where the first one fell against the edge. Six seconds held and two
/// of fade leave the margin, and any new interaction starts the clock over.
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
        .add_systems(
            Update,
            (reveal_entered, age_reveals)
                .chain()
                .run_if(in_state(InGamePhase::Running))
                .run_if(in_state(CutScene::Off)),
        )
        .add_systems(Update, draw_reveals.run_if(in_state(AppState::InGame)));
    }
}

/// The stalker, or the car they drive, comes into an anomaly's footprint:
/// it activates. It is the act that does it, so standing in one and leaving
/// and entering again start it afresh.
fn reveal_entered(
    mut commands: Commands,
    stalker: Query<&Transform, With<Player>>,
    anomalies: Query<(Entity, &Anomaly, &GlobalTransform, Option<&Link>)>,
    mut inside: Local<HashSet<Entity>>,
) {
    let Ok(stalker) = stalker.single() else {
        return;
    };
    let now: HashSet<Entity> = anomalies
        .iter()
        .filter(|(_, anomaly, center, link)| {
            lies_within(anomaly, center, *link, stalker.translation)
        })
        .map(|(entity, ..)| entity)
        .collect();
    for &entity in now.difference(&inside) {
        commands.entity(entity).insert(Reveal::new());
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

    /// An app with the entry rule, one stalker and one bald 10 m along +X.
    fn entry_app() -> (App, Entity, Entity) {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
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

    #[test]
    fn entering_reveals_once_per_entry_and_standing_beside_the_edge_nothing() {
        let (mut app, stalker, bald) = entry_app();
        let radius = Anomaly::new(AnomalyKind::MosquitoBald, 3).radius;
        walk_to(&mut app, stalker, 10.0 - radius - 0.5);
        assert!(app.world().get::<Reveal>(bald).is_none(), "beside the edge");
        walk_to(&mut app, stalker, 10.0 - radius + 0.5);
        assert!(app.world().get::<Reveal>(bald).is_some(), "entered");
        // Aged by hand: staying in does not start it over.
        app.world_mut().entity_mut(bald).insert(aged(3.0));
        walk_to(&mut app, stalker, 10.0);
        assert_eq!(app.world().get::<Reveal>(bald), Some(&aged(3.0)));
        // Out and in again does.
        walk_to(&mut app, stalker, 10.0 + radius + 5.0);
        walk_to(&mut app, stalker, 10.0);
        assert_eq!(app.world().get::<Reveal>(bald), Some(&Reveal::new()));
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
