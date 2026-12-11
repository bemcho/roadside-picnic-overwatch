//! The story: Chapter 1 of *Roadside Picnic*, the run for the full empty.
//! Red takes the Institute's galosh into the Zone with Kirill Panov and the
//! lab assistant Tender, along the marked road to the Garage, past a crawling
//! shimmer and a mosquito bald, and brings the full empty home. In the Garage
//! Kirill backs into the silver cobweb; the game never says so. The chapter
//! moves through `Stage`s on what the stalker does (`next_stage`, a pure rule);
//! the crew (`crew.rs`), the Garage's props and the full empty (`scene.rs`)
//! and the HUD lines (`hud.rs`) follow the stage, and the stages that open
//! on danger, Kirill's moment and the epilogue open with a cut scene
//! (`shots.rs`, played through `cutscene.rs`). Dying starts it over; the save
//! keeps only whether it is done, and whether its epilogue is still owed
//! (`Epilogue`).

mod borscht;
pub(crate) mod crew;
#[cfg(test)]
mod crew_trace;
mod cutscene;
#[cfg(test)]
mod dump;
mod evening;
pub(crate) mod expedition;
mod hud;
mod scene;
mod shots;

use std::collections::BTreeSet;

use bevy::app::{AnimationSystems, HierarchyPropagatePlugin};
use bevy::camera::visibility::RenderLayers;
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use gt_cutscene::CutsceneSystems;
use gt_settings::Actions;

use crate::player::controls::GameAction;
use crate::player::{
    Driving, ExclusiveAvatarPose, Galosh, Player, Respawn, fly_galosh, interact_vehicle,
    spawn_galosh,
};
use crate::save::SaveRestored;
use crate::states::{AppState, CutScene, InGamePhase};
use crate::ui::EntryCurtain;
use crate::world::{Explored, SURVEY_RANGE, Terrain, WorldClock, borscht};
use crate::zone::{
    Anomaly, AnomalyKind, Condition, Fleet, ThrowNut, barring_bald, garage, markers,
};

pub struct StoryPlugin;

/// Where Chapter 1 stands.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Stage {
    /// Kirill and Tender wait by the galosh in the yard.
    #[default]
    Briefing,
    /// Flying the marked road.
    Outbound,
    /// A crawling shimmer crosses the road ahead: hold still.
    Shimmer,
    /// On along the markers.
    Markers,
    /// Past the last marker: nuts to find the bald.
    Unmarked,
    /// Near the bald barring the way: a nut shows it.
    Bald,
    /// By the Garage: set down and climb off.
    Landing,
    /// On foot in the Garage, Kirill following.
    Garage,
    /// Kirill comes round to lift the full empty, by way of the cobweb.
    Lifting,
    /// Carrying it to the galosh.
    Carry,
    /// The course recorder flies them home.
    Return,
    Done,
}

/// A stage has begun (once per stage change; a restored save raises it only
/// for the stage it starts over at, or an owed epilogue's `Done`).
#[derive(Message, Clone, Copy, Debug)]
struct StageBegan(Stage);

/// Chapter 1's progress: its stage, when it was reached, and the stage
/// whose start `enter_stage` has acted on.
#[derive(Resource, Default, Debug)]
pub struct Chapter {
    pub stage: Stage,
    since: f32,
    entered: Option<Stage>,
}

/// Every chapter the stalker has ever finished, by number; a replay never
/// clears it (the save's `finished` line).
#[derive(Resource, Default, Debug)]
pub struct Finished(pub BTreeSet<u8>);

/// Chapter 1's epilogue is cued and its reel has not ended: a save now owes it.
#[derive(Resource)]
pub(crate) struct Epilogue;

impl Chapter {
    /// A chapter starting over at `now`, in elapsed seconds.
    pub(crate) fn starting(now: f32) -> Self {
        Self {
            since: now,
            ..default()
        }
    }

    pub fn done(&self) -> bool {
        self.stage == Stage::Done
    }

    /// Under way: boarded and not yet home.
    pub fn in_progress(&self) -> bool {
        !matches!(self.stage, Stage::Briefing | Stage::Done)
    }

    /// A finished chapter whose epilogue has run, as a save restores it.
    pub fn finished() -> Self {
        Self {
            stage: Stage::Done,
            since: f32::NEG_INFINITY,
            entered: Some(Stage::Done),
        }
    }

    /// A finished chapter whose epilogue a save cut off: `enter_stage` opens
    /// it again.
    pub(crate) fn home(now: f32) -> Self {
        Self {
            stage: Stage::Done,
            since: now,
            entered: None,
        }
    }

    /// Done, with `enter_stage` still to open the epilogue.
    pub(crate) fn epilogue_ahead(&self) -> bool {
        self.done() && self.entered != Some(Stage::Done)
    }
}

/// What the stalker has done, as the stage rule sees it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Facts {
    pub aboard: bool,
    pub galosh: Vec2,
    pub stalker: Vec2,
    /// Within reach of the full empty and pressing F.
    pub lifting: bool,
    /// Kirill stands at the full empty's other side.
    pub kirill_ready: bool,
    pub homing: bool,
    /// The shimmer has drifted clear of the road.
    pub shimmer_clear: bool,
    /// Seconds in the current stage.
    pub seconds: f32,
}

/// The marker past which the shimmer crosses the road.
pub(crate) const SHIMMER_MARKER: usize = 16;
/// How near a marker or spot counts as reaching it, in meters.
const REACH: f32 = 15.0;
/// Within this of the Garage's landing spot, the stalker is at the Garage.
const AT_GARAGE: f32 = 40.0;
/// The epilogue's hours: five hours and ten minutes in the Zone.
const RUN_HOURS: f32 = 5.0 + 10.0 / 60.0;
/// "Passes at nine, out at ten": the run sets off at this hour.
const SETTING_OFF: f32 = 10.0;
/// "That evening at the Borscht": a run home by day waits until this hour.
const EVENING: f32 = 19.5;
/// The clock stops for the run only while the stalker keeps this near the
/// galosh: one who walks off and plays on has the day back.
const ON_THE_RUN: f32 = 60.0;

/// Where the galosh waits in the hangar yard, west of the hangar, bow to the gate.
pub(crate) const BERTH: Vec2 = Vec2::new(805.0, -75.0);

/// The stage the chapter moves on to, if any.
pub(crate) fn next_stage(stage: Stage, facts: Facts) -> Option<Stage> {
    let near = |a: Vec2, b: Vec2| a.distance(b) < REACH;
    let last_marker = markers::marker(markers::MARKERS).0;
    let past_markers = facts.aboard && near(facts.galosh, last_marker);
    match stage {
        Stage::Briefing if facts.aboard => Some(Stage::Outbound),
        Stage::Outbound | Stage::Shimmer | Stage::Markers if past_markers => Some(Stage::Unmarked),
        Stage::Outbound if near(facts.galosh, markers::marker(SHIMMER_MARKER).0) => {
            Some(Stage::Shimmer)
        }
        Stage::Shimmer if facts.shimmer_clear && facts.seconds > 6.0 => Some(Stage::Markers),
        Stage::Unmarked | Stage::Bald if facts.galosh.distance(garage::landing()) < AT_GARAGE => {
            Some(Stage::Landing)
        }
        Stage::Unmarked if facts.aboard && near(facts.galosh, barring_bald()) => Some(Stage::Bald),
        Stage::Landing
            if !facts.aboard && facts.stalker.distance(garage::landing()) < AT_GARAGE =>
        {
            Some(Stage::Garage)
        }
        // On foot (`claim_lift` keeps that F from boarding a galosh beside it).
        Stage::Garage if facts.lifting && !facts.aboard => Some(Stage::Lifting),
        Stage::Lifting if facts.kirill_ready && !facts.aboard => Some(Stage::Carry),
        Stage::Carry if facts.aboard && facts.seconds > 2.0 => Some(Stage::Return),
        Stage::Return if facts.aboard && !facts.homing && facts.seconds > 2.0 => Some(Stage::Done),
        _ => None,
    }
}

impl Plugin for StoryPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            cutscene::ScenesPlugin,
            expedition::ExpeditionPlugin,
            // Puts the Borscht's set, its lamps and its people on the set's layer.
            HierarchyPropagatePlugin::<RenderLayers>::new(PostUpdate),
        ))
        .init_resource::<Chapter>()
        .init_resource::<Finished>()
        .init_resource::<scene::ShimmerCrossing>()
        .init_resource::<hud::RideAsked>()
        .add_message::<StageBegan>()
        .add_message::<LiftEmpty>()
        .add_systems(Startup, crew::preload_crew)
        .add_systems(
            OnEnter(AppState::InGame),
            (
                spawn_story,
                crew::spawn_crew,
                scene::spawn_scene,
                hud::spawn_story_hud,
            )
                .chain(),
        )
        .add_systems(
            OnExit(AppState::InGame),
            (
                despawn_story,
                hud::despawn_story_hud,
                borscht::strike_evening,
            ),
        )
        .add_systems(OnEnter(CutScene::Playing), hud::hide_story_hud)
        .add_systems(OnExit(CutScene::Playing), borscht::strike_evening)
        .add_systems(
            Update,
            claim_lift
                .before(interact_vehicle)
                .run_if(in_state(InGamePhase::Running))
                .run_if(in_state(CutScene::Off)),
        )
        .add_systems(
            Update,
            (
                restart_on_respawn,
                berth_on_restore,
                advance_chapter,
                enter_stage,
                cue_cutscene,
                borscht::raise_evening,
                hold_clock,
                scene::cross_shimmer,
                // The stage seats the crew, then Kirill takes the step
                // `gt_npc` steered (after it, which comes before the stalker's
                // move), both before the anomalies' judge (see `judge_bodies`).
                crew::walk_systems(),
                (hud::note_ride_asked, hud::update_story_hud)
                    .chain()
                    .run_if(in_state(CutScene::Off)),
            )
                .chain()
                // After the stalker has boarded, left or respawned this frame.
                .after(fly_galosh)
                .run_if(in_state(InGamePhase::Running)),
        )
        .add_systems(
            Update,
            (crew::steer_systems(), crew::animate_crew).run_if(in_state(InGamePhase::Running)),
        )
        // After the reel has moved on, so the set follows this frame's clock.
        .add_systems(
            PostUpdate,
            (
                borscht::dress_set,
                borscht::follow_beats,
                borscht::light_the_set,
                borscht::animate_regulars,
            )
                .chain()
                .after(CutsceneSystems::Roll)
                .before(AnimationSystems)
                .before(TransformSystems::Propagate)
                .run_if(in_state(InGamePhase::Running)),
        )
        .add_systems(
            PostUpdate,
            (crew::seat_crew, scene::carry_full_empty)
                .before(TransformSystems::Propagate)
                .run_if(in_state(InGamePhase::Running)),
        );
    }
}

/// Root of everything the story spawns.
#[derive(Component)]
pub(crate) struct StoryRoot;

/// The galosh of Chapter 1.
#[derive(Component)]
pub(crate) struct ChapterGalosh;

/// A Chapter 1 companion seated on the galosh's deck.
#[derive(Component)]
pub(crate) struct ChapterGaloshRider;

fn spawn_story(
    mut commands: Commands,
    time: Res<Time>,
    server: Res<AssetServer>,
    terrain: Res<Terrain>,
    mut chapter: ResMut<Chapter>,
) {
    let root = commands
        .spawn((StoryRoot, Transform::default(), Visibility::default()))
        .id();
    // Red's first line shows from entering the Zone; a save restores a
    // finished chapter after this.
    *chapter = Chapter::starting(time.elapsed_secs());
    let galosh = spawn_galosh(&mut commands, &server, BERTH, 0.0, &terrain);
    commands
        .entity(galosh)
        .insert((ChapterGalosh, ChildOf(root)));
}

fn despawn_story(mut commands: Commands, roots: Query<Entity, With<StoryRoot>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
}

/// How near the full empty an F on foot lifts it.
const LIFT_REACH: f32 = 2.0;

pub(crate) fn can_lift_here(chapter: &Chapter, feet: Vec3) -> bool {
    chapter.stage == Stage::Garage && feet.xz().distance(garage::full_empty().xz()) < LIFT_REACH
}

/// An F by the full empty in the Garage (`claim_lift`).
#[derive(Message)]
struct LiftEmpty;

type OnFoot = (With<Player>, Without<Driving>, Without<ExclusiveAvatarPose>);

/// In the Garage an F on foot by the full empty lifts it: the key is taken
/// before `interact_vehicle` reads it, or a galosh parked beside the empty
/// would take the stalker aboard instead. Physical recovery owns a downed
/// stalker, so the player can lift the empty only after that owner releases.
fn claim_lift(
    mut actions: ResMut<Actions<GameAction>>,
    chapter: Res<Chapter>,
    stalkers: Query<&Transform, OnFoot>,
    mut lifts: MessageWriter<LiftEmpty>,
) {
    if !actions.just_pressed(GameAction::Interact) {
        return;
    }
    let Ok(stalker) = stalkers.single() else {
        return;
    };
    if can_lift_here(&chapter, stalker.translation) {
        actions.consume(GameAction::Interact);
        lifts.write(LiftEmpty);
    }
}

/// Moves the chapter on when the stalker has done what its stage asks.
fn advance_chapter(
    time: Res<Time>,
    mut lifts: MessageReader<LiftEmpty>,
    mut chapter: ResMut<Chapter>,
    stalkers: Query<(&Transform, Option<&Driving>), With<Player>>,
    galoshes: Query<(Entity, &Transform, &Galosh), With<ChapterGalosh>>,
    kirill: Query<&crew::Walker, With<crew::Kirill>>,
    crossing: Res<scene::ShimmerCrossing>,
) {
    let (Ok((stalker, driving)), Ok((entity, galosh_at, galosh))) =
        (stalkers.single(), galoshes.single())
    else {
        return;
    };
    let now = time.elapsed_secs();
    let facts = Facts {
        aboard: driving.is_some_and(|driving| driving.0 == entity),
        galosh: galosh_at.translation.xz(),
        stalker: stalker.translation.xz(),
        lifting: lifts.read().count() > 0,
        kirill_ready: kirill.single().is_ok_and(crew::Walker::arrived),
        homing: galosh.homing(),
        shimmer_clear: crossing.0.is_some_and(|clear| now > clear),
        seconds: now - chapter.since,
    };
    if let Some(stage) = next_stage(chapter.stage, facts) {
        chapter.stage = stage;
        chapter.since = now;
    }
}

/// What a stage does as it begins: the morning the run sets off in, setting
/// the course recorder, and the clock's jump at the end. A loaded save's
/// epilogue waits for the entry curtain to lift, so every card is seen.
fn enter_stage(
    mut chapter: ResMut<Chapter>,
    mut finished: ResMut<Finished>,
    mut clock: ResMut<WorldClock>,
    mut galoshes: Query<&mut Galosh, With<ChapterGalosh>>,
    mut began: MessageWriter<StageBegan>,
    curtains: Query<(), With<EntryCurtain>>,
) {
    let curtained = chapter.done() && !curtains.is_empty();
    if chapter.entered == Some(chapter.stage) || curtained {
        return;
    }
    chapter.entered = Some(chapter.stage);
    began.write(StageBegan(chapter.stage));
    match chapter.stage {
        // The novel's run is by day, whenever the stalker boards.
        Stage::Outbound => clock.skip_to(SETTING_OFF),
        Stage::Return => {
            for mut galosh in &mut galoshes {
                galosh.fly_home();
            }
        }
        Stage::Done => {
            finished.0.insert(1);
            let home = clock.hour() + RUN_HOURS;
            clock.release(RUN_HOURS + until_evening(home));
        }
        _ => {}
    }
}

/// Hours from `hour` to the evening, if the run came home by day.
fn until_evening(hour: f32) -> f32 {
    let hour = hour.rem_euclid(24.0);
    if (6.0..EVENING).contains(&hour) {
        EVENING - hour
    } else {
        0.0
    }
}

/// Someone in the story, and where.
type Placed<'w, 's, F> = Query<'w, 's, (Entity, &'static GlobalTransform), F>;

/// Finds the cast for a cut scene.
#[derive(SystemParam)]
struct Casting<'w, 's> {
    terrain: Res<'w, Terrain>,
    stalkers: Placed<'w, 's, With<Player>>,
    galoshes: Placed<'w, 's, With<ChapterGalosh>>,
    kirill: Placed<'w, 's, With<crew::Kirill>>,
    anomalies: Query<'w, 's, (Entity, &'static Anomaly, &'static GlobalTransform)>,
}

impl Casting<'_, '_> {
    fn cast(&self) -> Option<shots::Cast> {
        let placed = |(entity, pose): (Entity, &GlobalTransform)| (entity, pose.translation());
        let ground = |at: Vec2| at.extend(self.terrain.mesh_height_at(at)).xzy();
        let crossing = ground(markers::marker(SHIMMER_MARKER + 1).0);
        let shimmer = self
            .anomalies
            .iter()
            .filter(|(_, anomaly, _)| anomaly.kind == AnomalyKind::CrawlingShimmer)
            .map(|(entity, _, pose)| (entity, pose.translation()))
            .min_by(|(_, a), (_, b)| a.distance(crossing).total_cmp(&b.distance(crossing)));
        let (middle, junction) = borscht();
        Some(shots::Cast {
            stalker: placed(self.stalkers.single().ok()?),
            galosh: placed(self.galoshes.single().ok()?),
            kirill: placed(self.kirill.single().ok()?),
            shimmer,
            crossing,
            zone_way: ground(markers::marker(1).0),
            bald: ground(barring_bald()),
            borscht: (ground(middle), ground(junction)),
        })
    }
}

/// Opens a stage with its cut scene. At the bald, Red throws the nut; for
/// the epilogue he spends the evening at the Borscht, so it is surveyed, and
/// a save owes the epilogue until its reel ends (`cutscene::close_epilogue`).
fn cue_cutscene(
    mut commands: Commands,
    mut began: MessageReader<StageBegan>,
    casting: Casting,
    mut next: ResMut<NextState<CutScene>>,
    mut nuts: MessageWriter<ThrowNut>,
    mut explored: ResMut<Explored>,
) {
    for &StageBegan(stage) in began.read() {
        let Some(cast) = casting.cast() else {
            continue;
        };
        match stage {
            Stage::Bald => {
                nuts.write(ThrowNut {
                    from: cast.stalker.1 + Vec3::Y * 1.5,
                    to: cast.bald,
                });
            }
            Stage::Done => {
                explored.reveal_around(cast.borscht.0.xz().to_array(), SURVEY_RANGE);
                explored.reveal_around(cast.borscht.1.xz().to_array(), SURVEY_RANGE);
                commands.insert_resource(Epilogue);
            }
            _ => {}
        }
        let name = format!("chapter1 {stage:?}");
        cutscene::play(&mut commands, &mut next, name, shots::scene(stage, &cast));
    }
}

/// Holds the clock from boarding to decontamination, as the novel tells the
/// run in one breath, while the stalker stays with the galosh.
fn hold_clock(
    chapter: Res<Chapter>,
    walk: Option<Res<expedition::Walk>>,
    mut clock: ResMut<WorldClock>,
    stalkers: Query<&Transform, With<Player>>,
    galoshes: Query<&Transform, (With<ChapterGalosh>, Without<Player>)>,
) {
    let on_the_run = chapter.in_progress()
        && stalkers
            .single()
            .ok()
            .zip(galoshes.single().ok())
            .is_some_and(|(stalker, galosh)| {
                stalker.translation.xz().distance(galosh.translation.xz()) < ON_THE_RUN
            });
    if on_the_run {
        clock.hold();
    } else if !walk.is_some_and(|walk| walk.under_way()) {
        // Chapter 4's walk holds the clock leg by leg (`enter_leg`). Asked
        // of `Walk`, which is under way the frame the briefing holds the
        // clock, not of `Expedition`, which follows a frame later.
        clock.release(0.0);
    }
}

/// Dying in the chapter starts it over: everyone back in the yard.
/// A save restored with its chapter not done starts it at the berth, even
/// over a game whose chapter stood finished (which `restart_on_respawn`
/// leaves alone).
fn berth_on_restore(
    mut restored: MessageReader<SaveRestored>,
    chapter: Res<Chapter>,
    terrain: Res<Terrain>,
    mut galoshes: Query<(&mut Galosh, &mut Transform), With<ChapterGalosh>>,
    fleet: Option<ResMut<Fleet>>,
) {
    if restored.read().count() == 0 || chapter.done() {
        return;
    }
    berth(&terrain, &mut galoshes, fleet);
}

/// The chapter's galosh back in its berth, as the chapter starts it: whole,
/// should the anomalies have wrecked it.
fn berth(
    terrain: &Terrain,
    galoshes: &mut Query<(&mut Galosh, &mut Transform), With<ChapterGalosh>>,
    fleet: Option<ResMut<Fleet>>,
) {
    if let Some(mut fleet) = fleet {
        fleet.galosh = Condition::default();
    }
    for (mut galosh, mut pose) in galoshes {
        galosh.reset();
        *pose = Transform::from_translation(BERTH.extend(terrain.mesh_height_at(BERTH)).xzy())
            .with_rotation(pose.rotation);
    }
}

fn restart_on_respawn(
    time: Res<Time>,
    mut respawns: MessageReader<Respawn>,
    terrain: Res<Terrain>,
    mut chapter: ResMut<Chapter>,
    mut clock: ResMut<WorldClock>,
    mut galoshes: Query<(&mut Galosh, &mut Transform), With<ChapterGalosh>>,
    fleet: Option<ResMut<Fleet>>,
) {
    if respawns.read().count() == 0 || chapter.done() {
        return;
    }
    *chapter = Chapter::starting(time.elapsed_secs());
    clock.release(0.0);
    berth(&terrain, &mut galoshes, fleet);
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;
    use gt_cutscene::{CutsceneEnded, Outcome, SkipCutscene};

    use super::*;
    use crate::player::PlayerCamera;

    #[test]
    fn a_save_restored_before_the_chapter_ends_berths_its_galosh() {
        let mut app = App::new();
        app.add_message::<SaveRestored>()
            .insert_resource(Terrain::new())
            .insert_resource(Chapter::starting(0.0))
            .add_systems(Update, berth_on_restore);
        let flown = Vec3::new(-400.0, 30.0, 200.0);
        let galosh = app
            .world_mut()
            .spawn((
                ChapterGalosh,
                Galosh::default(),
                Transform::from_translation(flown),
            ))
            .id();
        app.update();
        let at = |app: &App| {
            app.world()
                .get::<Transform>(galosh)
                .map(|t| t.translation.xz())
        };
        assert_eq!(at(&app), Some(flown.xz()), "only a restore moves it");
        app.world_mut().write_message(SaveRestored);
        app.update();
        assert_eq!(at(&app), Some(BERTH));
        // A save with the chapter done leaves the galosh where it is.
        app.insert_resource(Chapter::finished());
        app.world_mut()
            .entity_mut(galosh)
            .insert(Transform::from_translation(flown));
        app.world_mut().write_message(SaveRestored);
        app.update();
        assert_eq!(at(&app), Some(flown.xz()));
    }

    #[test]
    fn dying_in_the_chapter_berths_a_wrecked_galosh_whole_and_a_finished_one_stays_wrecked() {
        let mut app = App::new();
        app.add_message::<Respawn>()
            .add_plugins(MinimalPlugins)
            .insert_resource(Terrain::new())
            .insert_resource(Chapter::starting(0.0))
            .insert_resource(WorldClock::default())
            .add_systems(Update, restart_on_respawn);
        let wrecked = Fleet {
            galosh: Condition { wrecked: true },
            ..default()
        };
        app.insert_resource(wrecked);
        app.world_mut().spawn((
            ChapterGalosh,
            Galosh::default(),
            Transform::from_xyz(-400.0, 0.0, 200.0),
        ));
        app.world_mut().write_message(Respawn);
        app.update();
        assert_eq!(app.world().resource::<Fleet>().galosh, Condition::default());
        app.insert_resource(Chapter::finished())
            .insert_resource(wrecked);
        app.world_mut().write_message(Respawn);
        app.update();
        assert!(
            app.world().resource::<Fleet>().galosh.wrecked,
            "no chapter to restart"
        );
    }

    #[test]
    // Kirill and Tender are required by the chapter: an anomaly taking
    // either fails the run, and the respawn after the splash starts it over
    // from the yard with them whole, never a chapter missing its crew.
    fn a_crew_death_starts_the_chapter_over_with_the_crew_whole() {
        use crate::player::{
            Cause, DeathClock, DeathOutcome, Died, Dying, Mortal, Who, recover_the_dead,
            start_dying,
        };
        use crate::zone::AnomalyKind;

        let mut app = App::new();
        app.insert_resource(Time::<()>::default())
            .insert_resource(Terrain::new())
            .insert_resource(WorldClock::at(11.0))
            .insert_resource(Chapter {
                stage: Stage::Lifting,
                ..Chapter::starting(0.0)
            })
            .init_resource::<DeathClock>()
            .add_message::<Died>()
            .add_message::<DeathOutcome>()
            .add_message::<Respawn>()
            .add_systems(
                Update,
                (start_dying, restart_on_respawn, recover_the_dead).chain(),
            );
        let kirill = app
            .world_mut()
            .spawn((
                crew::Kirill,
                Mortal(Who::Kirill),
                Transform::from_translation(garage::full_empty() + Vec3::X),
            ))
            .id();
        app.world_mut().write_message(Died {
            who: Who::Kirill,
            cause: Cause::Anomaly {
                kind: AnomalyKind::WitchsJelly,
                index: 9,
            },
            at: garage::full_empty(),
        });
        app.update();
        assert!(app.world().get::<Dying>(kirill).is_some(), "he dies");
        app.world_mut().write_message(Respawn);
        app.update();
        assert_eq!(app.world().resource::<Chapter>().stage, Stage::Briefing);
        assert!(app.world().get::<Dying>(kirill).is_none(), "whole again");
    }

    #[test]
    fn an_e_by_the_full_empty_lifts_it_and_boards_nothing() {
        let mut app = App::new();
        app.add_message::<LiftEmpty>()
            .add_plugins(crate::player::controls::test_actions())
            .insert_resource(Chapter {
                stage: Stage::Garage,
                ..Chapter::starting(0.0)
            })
            .add_systems(Update, claim_lift);
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Transform::from_translation(garage::full_empty() + Vec3::X),
                crate::player::ExclusiveAvatarPose,
            ))
            .id();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyF);
        app.update();
        assert!(
            app.world().resource::<Messages<LiftEmpty>>().is_empty(),
            "physical recovery owns the actor, so F cannot lift the full empty"
        );
        assert!(
            app.world()
                .resource::<Actions<GameAction>>()
                .just_pressed(GameAction::Interact),
            "a blocked lift must not consume the input"
        );

        // A completed physical recovery removes the exclusive marker.
        app.world_mut()
            .entity_mut(player)
            .remove::<crate::player::ExclusiveAvatarPose>();
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(KeyCode::KeyF);
        keys.clear();
        keys.press(KeyCode::KeyF);
        app.update();
        let actions = app.world().resource::<Actions<GameAction>>();
        assert!(
            !actions.just_pressed(GameAction::Interact),
            "the galosh never sees it"
        );
        let lifts = app.world().resource::<Messages<LiftEmpty>>();
        assert_eq!(lifts.len(), 1);
    }

    #[test]
    fn a_chapter_home_from_a_save_opens_the_epilogue_once_the_curtain_lifts() {
        let mut app = App::new();
        app.add_message::<StageBegan>()
            .insert_resource(Chapter::home(0.0))
            .init_resource::<Finished>()
            .insert_resource(WorldClock::at(19.5))
            .add_systems(Update, enter_stage);
        let curtain = app.world_mut().spawn(EntryCurtain::default()).id();
        let begun = |app: &mut App| {
            app.update();
            let mut began = app.world_mut().resource_mut::<Messages<StageBegan>>();
            let stages: Vec<Stage> = began.drain().map(|began| began.0).collect();
            (stages, app.world().resource::<WorldClock>().hours())
        };
        assert_eq!(begun(&mut app), (Vec::new(), 19.5), "curtain up");
        assert!(app.world().resource::<Chapter>().epilogue_ahead());
        app.world_mut().despawn(curtain);
        assert_eq!(begun(&mut app), (vec![Stage::Done], 19.5));
        assert_eq!(begun(&mut app), (Vec::new(), 19.5), "only once");
    }

    #[test]
    fn the_epilogue_marker_lives_until_its_reel_ends() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .add_message::<StageBegan>()
            .add_message::<ThrowNut>()
            .add_message::<Respawn>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<ButtonInput<MouseButton>>()
            .insert_resource(Terrain::new())
            .insert_resource(crate::world::new_survey())
            .add_plugins((
                crate::player::controls::test_actions(),
                cutscene::ScenesPlugin,
            ))
            .add_systems(Update, cue_cutscene);
        let world = app.world_mut();
        world.spawn((PlayerCamera, Transform::default()));
        world.spawn((Player::default(), GlobalTransform::default()));
        world.spawn((ChapterGalosh, GlobalTransform::default()));
        world.spawn((crew::Kirill, GlobalTransform::default()));
        world.write_message(StageBegan(Stage::Done));
        app.update();
        assert!(
            app.world().contains_resource::<Epilogue>(),
            "owed from the cue's own frame, for a save written at its end"
        );
        app.update();
        let scene = app.world().resource::<State<CutScene>>();
        assert_eq!(*scene.get(), CutScene::Playing);
        assert!(app.world().contains_resource::<Epilogue>());
        app.world_mut().write_message(CutsceneEnded {
            name: "chapter1 Bald".into(),
            outcome: Outcome::Replaced,
        });
        app.update();
        assert!(
            app.world().contains_resource::<Epilogue>(),
            "another scene's end"
        );
        // Cued again over itself, as a load can: still owed.
        app.world_mut().write_message(StageBegan(Stage::Done));
        app.update();
        app.update();
        assert!(app.world().contains_resource::<Epilogue>());
        app.world_mut().write_message(SkipCutscene);
        app.update();
        assert!(!app.world().contains_resource::<Epilogue>());
    }

    fn at(stage: Stage, facts: Facts) -> Option<Stage> {
        next_stage(stage, facts)
    }

    #[test]
    fn a_run_home_by_day_waits_for_the_evening_and_a_late_one_does_not() {
        assert_eq!(until_evening(14.0), EVENING - 14.0);
        assert_eq!(until_evening(21.0), 0.0);
        assert_eq!(until_evening(26.0), 0.0);
    }

    #[test]
    fn the_run_goes_marker_by_marker_to_the_garage_and_home() {
        let aboard = |galosh: Vec2| Facts {
            aboard: true,
            galosh,
            stalker: galosh,
            ..default()
        };
        assert_eq!(at(Stage::Briefing, Facts::default()), None);
        assert_eq!(at(Stage::Briefing, aboard(BERTH)), Some(Stage::Outbound));
        let shimmer = markers::marker(SHIMMER_MARKER).0;
        assert_eq!(at(Stage::Outbound, aboard(shimmer)), Some(Stage::Shimmer));
        let still = Facts {
            seconds: 10.0,
            ..aboard(shimmer)
        };
        assert_eq!(at(Stage::Shimmer, still), None, "until it has passed");
        let passed = Facts {
            shimmer_clear: true,
            ..still
        };
        assert_eq!(at(Stage::Shimmer, passed), Some(Stage::Markers));
        let last = markers::marker(markers::MARKERS).0;
        assert_eq!(at(Stage::Markers, aboard(last)), Some(Stage::Unmarked));
        assert_eq!(
            at(Stage::Unmarked, aboard(barring_bald())),
            Some(Stage::Bald)
        );
        let landing = garage::landing();
        assert_eq!(at(Stage::Bald, aboard(landing)), Some(Stage::Landing));
        assert_eq!(at(Stage::Unmarked, aboard(landing)), Some(Stage::Landing));
        let off = Facts {
            aboard: false,
            ..aboard(landing)
        };
        assert_eq!(at(Stage::Landing, off), Some(Stage::Garage));
        let lift = Facts {
            lifting: true,
            ..off
        };
        assert_eq!(at(Stage::Garage, lift), Some(Stage::Lifting));
        let boarding = Facts {
            aboard: true,
            ..lift
        };
        assert_eq!(
            at(Stage::Garage, boarding),
            None,
            "an F that boards lifts nothing"
        );
        let ready = Facts {
            kirill_ready: true,
            ..off
        };
        assert_eq!(at(Stage::Lifting, ready), Some(Stage::Carry));
        assert_eq!(
            at(
                Stage::Lifting,
                Facts {
                    aboard: true,
                    ..ready
                }
            ),
            None,
            "on foot"
        );
        assert_eq!(at(Stage::Carry, aboard(landing)), None, "not on the same F");
        let loaded = Facts {
            seconds: 5.0,
            ..aboard(landing)
        };
        assert_eq!(at(Stage::Carry, loaded), Some(Stage::Return));
        let flying = Facts {
            homing: true,
            seconds: 30.0,
            ..aboard(landing)
        };
        assert_eq!(at(Stage::Return, flying), None);
        let home = Facts {
            seconds: 300.0,
            ..aboard(BERTH)
        };
        assert_eq!(at(Stage::Return, home), Some(Stage::Done));
    }

    #[test]
    fn a_run_that_skips_the_shimmer_still_reaches_the_last_marker() {
        let last = markers::marker(markers::MARKERS).0;
        let facts = Facts {
            aboard: true,
            galosh: last,
            ..default()
        };
        assert_eq!(at(Stage::Outbound, facts), Some(Stage::Unmarked));
    }
}
