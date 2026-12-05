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
//! Entering is judged like every other body: at the stalker's height, and
//! only when their own step crosses the current footprint's edge (the
//! previous and current positions are judged against the same footprint).
//! A jump over a low anomaly is no entry, the rescue helicopter's
//! flight home (they are `Slung` under it) judges nothing, and a shimmer that
//! drifts or is sent over a stalker standing still or stepping away sweeps
//! them rather than being entered. A load in place, a death's respawn and the
//! save going back into the Zone take them where no step of theirs did:
//! every trace the save they came from left goes in the frame the message
//! lands, before anything is drawn, and the place they are put is where
//! they start.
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

use bevy::diagnostic::FrameCount;
use bevy::gizmos::config::{GizmoConfig, GizmoConfigGroup, GizmoLineConfig};
use bevy::prelude::*;
use bevy::transform::TransformSystems;

use super::anomalies::{Anomaly, Link, Mounts, Passage, Wanderers, passage_of};
use super::field::AnomalyField;
use super::footprint_outline;
use crate::player::Respawn;
use crate::save::{LoadSave, SaveRestored};
use crate::states::{AppState, CutScene, InGamePhase};
use crate::world::Terrain;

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
        );
        add_reveal_systems(app);
    }
}

/// Run after Update's reveal and reset writers, and after save restoration
/// (which writes SaveRestored before transform propagation in PostUpdate).
/// This also samples the actual current footprint of a drifting anomaly and
/// draws only after clearing, before Bevy prepares the gizmo mesh in Last.
/// Resets must be seen even while paused or on the death splash.
fn add_reveal_systems(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (
            reveal_entered,
            age_reveals
                .run_if(in_state(InGamePhase::Running))
                .run_if(in_state(CutScene::Off)),
            draw_reveals,
        )
            .chain()
            .after(TransformSystems::Propagate)
            .run_if(in_state(AppState::InGame)),
    );
}

/// The last position and overlaps. Without a previous position the next
/// sample is a baseline, never an entry (first spawn, sling or reset).
#[derive(Default)]
struct Entered {
    inside: HashSet<Entity>,
    passage: Option<Passage>,
}

/// The stalker, or the car they drive, comes into an anomaly's footprint:
/// it activates. Their own step must cross the edge of the current footprint,
/// so leaving and entering again starts it afresh, while a shimmer drifting
/// over a stalker standing still or walking away does not. The field judges
/// them at their height, as it judges every other body, and nothing is
/// judged while the helicopter has them slung. A load, a respawn or the
/// save going back into the Zone
/// takes them where no step of theirs did: every trace goes in that frame,
/// before anything is drawn, and the place they are put is where they start.
#[allow(clippy::too_many_arguments)]
fn reveal_entered(
    mut commands: Commands,
    (phase, cut_scene): (Res<State<InGamePhase>>, Res<State<CutScene>>),
    (mut loads, mut respawns, mut restored): (
        MessageReader<LoadSave>,
        MessageReader<Respawn>,
        MessageReader<SaveRestored>,
    ),
    (stalkers, mounts): (Wanderers, Mounts),
    frames: Res<FrameCount>,
    field: AnomalyField,
    revealed: Query<Entity, With<Reveal>>,
    mut entered: Local<Entered>,
) {
    let reset = loads.read().count() + respawns.read().count() > 0;
    let restored = restored.read().count() > 0;
    let passage = passage_of(&stalkers, &mounts, frames.0);
    if reset || restored {
        // The trace belongs to the save it came from, and it goes now, after
        // every system that could set one off this frame and before the
        // drawing: one frame of a stale ring is one frame of a disclosure.
        for entity in &revealed {
            commands.entity(entity).remove::<Reveal>();
        }
        *entered = Entered::default();
        // A request can arrive before relocation. SaveRestored says the new
        // position is already in place and can serve as the next baseline.
        if restored && let Some(here) = passage {
            entered.inside = field.near(here.at, 0.0).map(|hit| hit.entity).collect();
            entered.passage = Some(here);
        }
        return;
    }
    let Some(here) = passage else {
        *entered = Entered::default();
        return;
    };
    let previous = entered.passage.replace(here);
    let running = *phase.get() == InGamePhase::Running && *cut_scene.get() == CutScene::Off;
    if running && let Some(from) = here.travel_from(previous) {
        for hit in field.swept(from, here.at) {
            // Previous overlap and current containment distinguish entering
            // from being swept by an anomaly that moved under the stalker.
            if !entered.inside.contains(&hit.entity) && !field.contains(hit.entity, from) {
                commands.entity(hit.entity).insert(Reveal::new());
            }
        }
    }
    entered.inside = field.near(here.at, 0.0).map(|hit| hit.entity).collect();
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
    use crate::player::Player;
    use crate::world::Slung;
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
        walk_to(&mut app, stalker, 10.0 + radius + 1.0);
        walk_to(&mut app, stalker, 10.0);
        assert_eq!(app.world().get::<Reveal>(bald), Some(&Reveal::new()));
        // The trace alone: the act that enters pencils nothing.
        assert!(
            app.world().get::<Found>(bald).is_none(),
            "entering never pencils the map"
        );
    }

    #[test]
    fn a_driven_hull_can_cross_the_whole_footprint_while_braking() {
        use crate::player::{Driving, Galosh};

        let (mut app, stalker, bald) = entry_app();
        app.world_mut().entity_mut(bald).insert((
            Anomaly::new(AnomalyKind::Shadow, 1),
            GlobalTransform::default(),
        ));
        let hull = app
            .world_mut()
            .spawn((Galosh::default(), Transform::from_xyz(-3.0, 0.0, 0.0)))
            .id();
        app.world_mut().entity_mut(stalker).insert(Driving(hull));
        walk_to(&mut app, stalker, 20.0);
        walk_to(&mut app, hull, 3.0);
        assert!(!revealed(&app, bald), "a parked hull does not enter");

        app.world_mut().get_mut::<Galosh>(hull).unwrap().under_way = true;
        walk_to(&mut app, hull, 3.0);
        app.world_mut().get_mut::<Galosh>(hull).unwrap().under_way = false;
        walk_to(&mut app, hull, -3.0);
        assert!(
            revealed(&app, bald),
            "the braking step crosses the footprint"
        );
    }

    #[test]
    // The field judges the stalker at their height, as it judges every body:
    // 40 m up is over even the highest reach.
    fn entering_is_judged_at_the_stalkers_height() {
        let (mut app, stalker, bald) = entry_app();
        let at = |app: &mut App, x: f32, y: f32| {
            app.world_mut()
                .entity_mut(stalker)
                .insert(Transform::from_xyz(x, y, 0.0));
            app.update();
        };
        at(&mut app, 10.0, 40.0);
        assert!(!revealed(&app, bald), "40 m up");
        for height in (0..=35).rev().step_by(5) {
            at(&mut app, 10.0, height as f32);
        }
        assert!(revealed(&app, bald), "on the ground inside");
        assert!(app.world().get::<Found>(bald).is_none(), "and unpencilled");
    }

    #[test]
    // The rescue helicopter's flight home judges nothing: crossing the edge
    // in under it is no entry.
    fn a_slung_stalker_crossing_in_reveals_nothing() {
        let (mut app, stalker, bald) = entry_app();
        let radius = Anomaly::new(AnomalyKind::MosquitoBald, 3).radius;
        let outside = 10.0 - radius - 2.0;
        walk_to(&mut app, stalker, outside);
        assert!(!revealed(&app, bald), "beside the edge");
        app.world_mut().entity_mut(stalker).insert(Slung);
        walk_to(&mut app, stalker, 10.0);
        assert!(!revealed(&app, bald), "slung, crossing the edge in");
        assert!(app.world().get::<Found>(bald).is_none(), "and unpencilled");
        // The same crossing on foot is an entry, so what the last step lost
        // was the sling and not the test's teeth.
        app.world_mut().entity_mut(stalker).remove::<Slung>();
        walk_to(&mut app, stalker, outside);
        walk_to(&mut app, stalker, 10.0);
        assert!(revealed(&app, bald), "on foot, the same way in");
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
        walk_to(&mut app, stalker, beside + radius + 1.0);
        assert!(!revealed(&app, bald));
        walk_to(&mut app, stalker, beside);
        assert!(revealed(&app, bald), "their own step in");
    }

    #[test]
    fn drifting_onto_a_stalker_stepping_away_is_not_an_entry() {
        let (mut app, stalker, bald) = entry_app();
        let radius = Anomaly::new(AnomalyKind::MosquitoBald, 3).radius;
        let beside = 10.0 + radius + 0.5;
        walk_to(&mut app, stalker, beside);
        assert!(!revealed(&app, bald));
        // The bald moves farther than the stalker's step away from it.
        app.world_mut()
            .entity_mut(bald)
            .insert(GlobalTransform::from_xyz(11.0, 0.0, 0.0));
        walk_to(&mut app, stalker, beside + 0.1);
        assert!(
            !revealed(&app, bald),
            "the anomaly crossed the edge, not the stalker"
        );
        walk_to(&mut app, stalker, beside + 1.0);
        walk_to(&mut app, stalker, 11.0);
        assert!(revealed(&app, bald), "a genuine step in still counts");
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
        walk_to(&mut app, stalker, 0.0);
        walk_to(&mut app, stalker, 10.0);
        assert!(revealed(&app, bald), "a live trace to clear");
        messages(&mut app, false);
        assert!(!revealed(&app, bald), "a respawn leaves no trace behind");
        // And a load in place, on a trace refreshed in between.
        walk_to(
            &mut app,
            stalker,
            10.0 + Anomaly::new(AnomalyKind::MosquitoBald, 3).radius + 1.0,
        );
        walk_to(&mut app, stalker, 10.0);
        assert!(revealed(&app, bald));
        messages(&mut app, true);
        assert!(!revealed(&app, bald), "a load leaves none either");
    }

    #[test]
    // A respawn's move home comes a frame after the message: the death splash
    // writes it where the body fell, and `respawn_player` puts them at the
    // hangar in a later frame. Where it puts them is where they start, not a
    // step, even when that is inside an anomaly (a save restored onto such a
    // point takes the same way).
    fn where_a_respawn_puts_them_a_frame_later_is_where_they_start() {
        let (mut app, stalker, bald) = entry_app();
        walk_to(&mut app, stalker, 200.0);
        app.world_mut().write_message(Respawn);
        app.update();
        assert!(!revealed(&app, bald));
        // The game moves them, a frame later, to a place inside the bald.
        walk_to(&mut app, stalker, 10.0);
        assert!(
            !revealed(&app, bald),
            "the game's move is no step of theirs"
        );
        // Their own step in, from outside, still traces it.
        walk_to(
            &mut app,
            stalker,
            10.0 + Anomaly::new(AnomalyKind::MosquitoBald, 3).radius + 1.0,
        );
        walk_to(&mut app, stalker, 10.0);
        assert!(revealed(&app, bald), "their own step in still counts");
    }

    /// The actual gizmo preparation in Last creates a handle only for a
    /// group that drew vertices this frame. This app has only RevealGizmos.
    fn ring_in_view(app: &App) -> bool {
        app.world()
            .resource::<bevy::gizmos::GizmoHandles>()
            .handles()
            .values()
            .any(Option::is_some)
    }

    fn load_this_frame(mut loads: MessageWriter<LoadSave>) {
        loads.write(LoadSave(crate::save::progress_sample()));
    }

    /// An app with the trace's own systems, in the plugin's order, and the
    /// nut's flight: the plugin is added first, as `ZonePlugin` adds it.
    fn nut_app() -> (App, Entity) {
        use std::time::Duration;

        use bevy::time::TimeUpdateStrategy;

        use super::super::anomalies::Cycle;
        use super::super::nuts::impact::BaldHit;
        use super::super::nuts::{NutLanded, ThrowNut, fly_nuts, prepare_nuts, throw_asked_nuts};
        use super::super::{AnomalyDischarged, ZoneRoot};

        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            bevy::transform::TransformPlugin,
        ))
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<bevy::gizmos::GizmoAsset>()
        .add_plugins(RevealPlugin)
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            16,
        )))
        .insert_resource(State::new(AppState::InGame))
        .insert_resource(State::new(InGamePhase::Running))
        .insert_resource(State::new(CutScene::Off))
        .insert_resource(Terrain::new())
        .add_message::<LoadSave>()
        .add_message::<Respawn>()
        .add_message::<SaveRestored>()
        .add_message::<ThrowNut>()
        .add_message::<NutLanded>()
        .add_message::<AnomalyDischarged>()
        .add_message::<BaldHit>()
        .add_systems(Startup, prepare_nuts)
        .add_systems(Update, (throw_asked_nuts, fly_nuts).chain());
        let centre = Vec2::new(-300.0, 40.0);
        let ground = |app: &App, at: Vec2| {
            let height = app.world().resource::<Terrain>().mesh_height_at(at);
            at.extend(height).xzy()
        };
        let target = ground(&app, centre);
        app.world_mut()
            .spawn((ZoneRoot, Transform::default(), Visibility::default()));
        let bald = app
            .world_mut()
            .spawn((
                Anomaly::new(AnomalyKind::MosquitoBald, 0),
                Cycle::default(),
                Transform::from_translation(target),
                GlobalTransform::from_translation(target),
            ))
            .id();
        app.world_mut().write_message(ThrowNut {
            from: target + Vec3::new(6.0, 1.5, 0.0),
            to: target,
        });
        (app, bald)
    }

    #[test]
    // A nut still in the air when another save is loaded comes down in a
    // hidden bald on the load's own frame: the trace it sets off belongs to
    // the game being replaced and must not reach the screen, not even for the
    // frame it lands in.
    fn a_nut_landing_on_the_frames_a_load_lands_draws_nothing() {
        let (mut app, bald) = nut_app();
        app.add_systems(Update, load_this_frame);
        let mut landed = false;
        for _ in 0..200 {
            // A scheduled writer sends a load every frame, including the landing.
            app.update();
            if app.world().get::<Found>(bald).is_some() {
                landed = true;
                break;
            }
        }
        // The nut set it off this frame: the same call marked it found.
        assert!(landed, "the nut comes down in the bald or crosses it");
        assert!(
            app.world().get::<Reveal>(bald).is_none(),
            "no trace outlives the save it came from"
        );
        assert!(!ring_in_view(&app), "no gizmo vertices reach Last");
    }

    #[test]
    fn a_nut_without_a_reset_draws_a_ring_until_a_scheduled_restore() {
        let (mut app, bald) = nut_app();
        for _ in 0..200 {
            app.update();
            if app.world().get::<Found>(bald).is_some() {
                break;
            }
        }
        assert!(revealed(&app, bald), "the nut activates the bald");
        assert!(ring_in_view(&app), "the same fixture really draws a ring");
        // As restore_progress does, announce the reset in PostUpdate.
        app.add_systems(
            PostUpdate,
            (|mut restored: MessageWriter<SaveRestored>| {
                restored.write(SaveRestored);
            })
            .before(bevy::transform::TransformSystems::Propagate),
        );
        app.update();
        assert!(
            !revealed(&app, bald),
            "the restored frame has no old component"
        );
        assert!(!ring_in_view(&app), "the restored frame draws no ring");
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
