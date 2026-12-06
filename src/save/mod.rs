//! Saved progress: the ground the stalker has surveyed, the time of day and
//! where the stalker and their car stand, and the Institute's carrier once
//! they have taken it, the anomalies found, the remains the Zone keeps
//! (`zone/remains.rs`) and the chapters finished.
//! Seven slots (`slots.rs`): the autosave, written every minute, after
//! danger (`autosave.rs`) and on quitting, and six the player saves into
//! from the F5 list (`ui/saves.rs`). A save is restored on entering the
//! Zone from the splash's load list, or loaded in place over the Zone under
//! way. Each is a small text file (`progress.rs`) in the platform's data
//! folder; the web build keeps none.

use bevy::prelude::*;
use bevy::state::state::StateTransitionSystems;

use crate::launch::LaunchOptions;
use crate::player::vehicle::{Carrier, Driving, Seat, Vehicle};
use crate::player::{Dying, ExclusiveAvatarPose, Player, Respawn, spawn_transform};
use crate::states::{AppState, CutScene, Expedition, InGamePhase};
use crate::story::expedition::{Leg, MORNING, Walk, WalkScene, borscht_door};
use crate::story::{Chapter, Finished};
use crate::world::{
    Collider, Explored, Helicopter, MapMarks, MapStrokes, SitesFound, Slung, Terrain, Unclimbable,
    Weight, WorldClock, drop_spot, landing_spot, parked_car,
};
use crate::zone::carry::PlacedProps;
use crate::zone::collect::Claimed;
use crate::zone::dropped::Dropped;
use crate::zone::inventory::Inventory;
use crate::zone::locker::Stored;
use crate::zone::{BaldImpacts, Discoveries, Fleet, NutPouch, RemainsLog, WreckLog};

mod autosave;
mod progress;
pub(crate) mod slots;

pub(crate) use progress::Progress;
#[cfg(test)]
pub(crate) use progress::sample as progress_sample;
pub(crate) use slots::{PLAYER_SLOTS, Slot, SlotInfo};

const AUTOSAVE_SECONDS: f32 = 60.0;

pub struct SavePlugin;

/// Sent when progress has been written, for the HUD to say so.
#[derive(Message)]
pub struct ProgressSaved;

/// Saving is off for this run: the `--survey-all` playtest aid
/// (`src/playtest_aid.rs`) inserts this, so the artificial survey it fills
/// never reaches a save file, whether the autosave, an F5 slot or F12 writes
/// it. Loading is untouched: the run still reads the scratch save it starts
/// from.
#[derive(Resource)]
pub(crate) struct SavesOff;

/// A save has been put back into the Zone (`restore_progress`), for what
/// the save does not record to settle: the rescue helicopter lets go and
/// flies home, a chapter started over berths its galosh.
#[derive(Message)]
pub(crate) struct SaveRestored;

/// Systems that restore the saved world before visual reconciliation.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct RestoreProgress;

/// Save the game into this slot at the end of the frame.
#[derive(Message, Clone, Copy)]
pub(crate) struct SaveTo(pub Slot);

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<NewestSave>()
            .add_message::<ProgressSaved>()
            .add_message::<LoadSave>()
            .add_message::<SaveTo>()
            .add_message::<SaveRestored>()
            .add_systems(Startup, prepare_saves);
        add_load_systems(app);
        autosave::add_autosave_systems(app);
        add_progress_writers(app);
    }
}

/// Every write of a save file: the autosave's minute, danger and quit
/// requests and the F5 and F12 slots all arrive as a `SaveTo` that
/// `save_progress` drains into `slots::write`. One registration, so a gate at
/// its edge cannot miss a writer: `SavesOff` keeps `--survey-all`'s artificial
/// survey out of every file.
fn add_progress_writers(app: &mut App) {
    app.add_systems(
        Last,
        (request_autosave, save_progress.run_if(on_message::<SaveTo>))
            .chain()
            .run_if(in_state(AppState::InGame))
            .run_if(|launch: Res<LaunchOptions>| launch.keeps_progress())
            .run_if(not(resource_exists::<SavedProgress>))
            .run_if(not(resource_exists::<PendingLoad>))
            .run_if(not(resource_exists::<SavesOff>)),
    );
}

/// Load this progress over the Zone under way (from the pause menu, or
/// after a death).
#[derive(Message)]
pub(crate) struct LoadSave(pub Progress);

/// Where a death on Chapter 4's walk finds the save it loads: the newest on
/// disk (tests stand one in).
#[derive(Resource)]
pub(crate) struct NewestSave(pub fn() -> Option<Progress>);

impl Default for NewestSave {
    fn default() -> Self {
        Self(slots::newest)
    }
}

/// The walk tried again after a death: `newest`, keeping what the fatal try
/// found, came near and surveyed, so the anomaly that killed stays marked, and the
/// remains it left (`RemainsLog::merged`), so the death stays in sight.
pub(crate) fn retry(
    newest: Progress,
    found: &Discoveries,
    explored: &Explored,
    sites: &SitesFound,
    remains: &RemainsLog,
) -> Progress {
    let mut marked: std::collections::BTreeSet<u16> = newest.found.iter().copied().collect();
    marked.extend(found.0.iter().copied());
    let saved = newest
        .surveyed
        .iter()
        .copied()
        .chain(std::iter::repeat(false));
    let surveyed = explored
        .cells()
        .zip(saved)
        .map(|(live, saved)| live || saved)
        .collect();
    Progress {
        found: marked.into_iter().collect(),
        sites: SitesFound(newest.sites.0.union(&sites.0).copied().collect()),
        surveyed,
        remains: RemainsLog::merged(&newest.remains, remains),
        ..newest
    }
}

/// A load waiting for the game to run again, so that every `Respawn`
/// reader (most run only in `InGamePhase::Running`) clears what the load
/// replaces in the same frame.
#[derive(Resource)]
struct PendingLoad(Progress);

/// A load is a respawn with the save put back on top: `begin_load`
/// (PostUpdate, so it takes a load the frame it is chosen) asks the game to
/// resume; `apply_load` sends `Respawn` once it runs again, in
/// `StateTransition` right after the resume and before Update, so the old
/// game never runs a frame in between; the `Respawn` readers all run in
/// Update, and `restore_progress` (PostUpdate) then puts the save back after
/// them, so the respawn's hangar spot never wins.
fn add_load_systems(app: &mut App) {
    app.add_systems(
        PostUpdate,
        begin_load
            .run_if(in_state(AppState::InGame))
            .run_if(on_message::<LoadSave>),
    )
    .add_systems(
        StateTransition,
        apply_load
            .after(StateTransitionSystems::EnterSchedules)
            .run_if(in_state(InGamePhase::Running))
            .run_if(resource_exists::<PendingLoad>),
    )
    .add_systems(
        PostUpdate,
        restore_progress
            .in_set(RestoreProgress)
            .before(TransformSystems::Propagate)
            .run_if(in_state(AppState::InGame))
            .run_if(resource_exists::<SavedProgress>),
    );
}

fn begin_load(
    mut commands: Commands,
    mut loads: MessageReader<LoadSave>,
    phase: Res<State<InGamePhase>>,
    mut next: ResMut<NextState<InGamePhase>>,
) {
    let Some(LoadSave(progress)) = loads.read().last() else {
        return;
    };
    commands.insert_resource(PendingLoad(progress.clone()));
    if *phase.get() != InGamePhase::Running {
        next.set(InGamePhase::Running);
    }
}

fn apply_load(
    mut commands: Commands,
    pending: Res<PendingLoad>,
    mut respawns: MessageWriter<Respawn>,
) {
    respawns.write(Respawn);
    commands.insert_resource(SavedProgress(pending.0.clone()));
    commands.remove_resource::<PendingLoad>();
}

/// Progress to put into the Zone: picked in the save menu, it waits for the
/// Zone to be spawned, or for a load's respawn to run.
#[derive(Resource)]
pub(crate) struct SavedProgress(pub Progress);

/// Moves a save from before the slots into the autosave. The save menu,
/// not startup, picks what to load.
fn prepare_saves(launch: Res<LaunchOptions>) {
    if launch.keeps_progress() {
        slots::migrate();
    }
}

type Stalker<'w, 's> = Query<'w, 's, (&'static mut Transform, Has<Driving>), With<Player>>;
type Car<'w, 's> = Query<'w, 's, &'static mut Transform, (With<Vehicle>, Without<Player>)>;
type Carriers<'w, 's> = Query<
    'w,
    's,
    (&'static mut Carrier, &'static mut Transform),
    (Without<Player>, Without<Vehicle>),
>;

/// The resources a save restores: the survey, the clock, the anomalies found,
/// the chapter and the chapters ever finished.
type RestoredResources<'w> = (
    Option<ResMut<'w, Explored>>,
    Option<ResMut<'w, WorldClock>>,
    Option<ResMut<'w, Discoveries>>,
    Option<ResMut<'w, Chapter>>,
    Option<ResMut<'w, Finished>>,
    Option<ResMut<'w, Walk>>,
    Option<ResMut<'w, RemainsLog>>,
    Option<ResMut<'w, Claimed>>,
    (
        Option<ResMut<'w, WreckLog>>,
        Option<ResMut<'w, Fleet>>,
        Option<ResMut<'w, Inventory>>,
        Option<ResMut<'w, BaldImpacts>>,
        Option<ResMut<'w, NutPouch>>,
        Option<ResMut<'w, PlacedProps>>,
        Option<ResMut<'w, MapMarks>>,
        Option<ResMut<'w, MapStrokes>>,
        Option<ResMut<'w, Dropped>>,
        Option<ResMut<'w, Stored>>,
        Option<ResMut<'w, SitesFound>>,
    ),
);

/// Puts the saved progress into the Zone: everything the save holds is set,
/// not only what differs from a fresh game, so it also loads over a game
/// under way.
fn restore_progress(
    mut commands: Commands,
    (saved, terrain, time): (Res<SavedProgress>, Res<Terrain>, Res<Time>),
    (
        explored,
        clock,
        discoveries,
        chapter,
        finished,
        walk,
        remains,
        claimed,
        (
            wrecks,
            fleet,
            carried,
            bald_impacts,
            nuts,
            placed,
            map_marks,
            map_strokes,
            dropped,
            stashed,
            sites,
        ),
    ): RestoredResources,
    mut stalkers: Stalker,
    mut cars: Car,
    mut carriers: Carriers,
    mut restored: MessageWriter<SaveRestored>,
) {
    let (Some(mut explored), Some(mut clock), Ok((mut stalker, _)), Ok(mut car)) =
        (explored, clock, stalkers.single_mut(), cars.single_mut())
    else {
        return;
    };
    let progress = &saved.0;
    if let Some(survey) = Explored::from_cells(progress.surveyed.clone()) {
        *explored = survey;
    }
    *clock = WorldClock::at(progress.hours);
    stalker.translation = progress.stalker;
    car.translation = progress.car;
    car.rotation = Quat::from_rotation_y(progress.car_yaw);
    if let Ok((mut carrier, mut pose)) = carriers.single_mut() {
        match progress.carrier {
            Some(left) => carrier.leave(left, &mut pose, &terrain),
            None => carrier.park(&mut pose, &terrain),
        }
    }
    if let Some(mut discoveries) = discoveries {
        discoveries.0 = progress.found.iter().copied().collect();
    }
    if let Some(mut chapter) = chapter {
        *chapter = if progress.chapter_one {
            Chapter::finished()
        } else {
            Chapter::starting(time.elapsed_secs())
        };
    }
    if let Some(mut finished) = finished {
        finished.0 = progress.finished.clone();
    }
    // A walk is never saved under way: it waits at the Borscht's door again.
    if let Some(mut walk) = walk {
        *walk = if progress.chapter_four {
            Walk::finished()
        } else {
            Walk::starting()
        };
    }
    if let Some(mut remains) = remains {
        *remains = progress.remains.clone();
    }
    if let Some(mut marks) = bald_impacts {
        *marks = progress.bald_impacts.clone();
    }
    if let Some(mut pouch) = nuts {
        *pouch = progress.nuts;
    }
    // `hide_claimed` shows again what was taken after this save.
    if let Some(mut claimed) = claimed {
        *claimed = progress.claimed.clone();
    }
    if let Some(mut carried) = carried {
        *carried = progress.carried.clone();
    }
    if let Some(mut stashed) = stashed {
        *stashed = progress.stashed.clone();
    }
    // `dressing::moved` puts the props where this save left them.
    if let Some(mut placed) = placed {
        *placed = progress.placed.clone();
    }
    // `dropped::place_dropped` lays the artifacts and loot where it left them.
    if let Some(mut dropped) = dropped {
        *dropped = progress.dropped.clone();
    }
    // The wrecks and the vehicles' damage come back together: the car the
    // save describes is the one `Vehicle`, a placeholder if it was wrecked.
    if let Some(mut wrecks) = wrecks {
        *wrecks = progress.wrecks.clone();
    }
    if let Some(mut fleet) = fleet {
        *fleet = progress.fleet;
    }
    if let Some(mut sites) = sites {
        *sites = progress.sites.clone();
    }
    if let Some(mut map_marks) = map_marks {
        *map_marks = progress.marks.clone();
    }
    if let Some(mut map_strokes) = map_strokes {
        *map_strokes = progress.strokes.clone();
    }
    restored.write(SaveRestored);
    commands.remove_resource::<SavedProgress>();
}

/// Asks for the autosave every `AUTOSAVE_SECONDS`, after danger (held
/// while the stalker is dead or a cut scene plays) and when the game
/// quits (the plugin holds it back until a save being loaded is restored).
fn request_autosave(
    time: Res<Time>,
    mut exits: MessageReader<AppExit>,
    mut since: Local<f32>,
    mut danger: ResMut<autosave::Autosave>,
    phase: Option<Res<State<InGamePhase>>>,
    scene: Option<Res<State<CutScene>>>,
    mut saves: MessageWriter<SaveTo>,
) {
    *since += time.delta_secs();
    let quitting = exits.read().count() > 0;
    let allowed = match (phase, scene) {
        (Some(phase), Some(scene)) => {
            autosave::autosave_allowed(&danger, phase.get().clone(), scene.get().clone())
        }
        _ => false,
    };
    if quitting || allowed || *since >= AUTOSAVE_SECONDS {
        // Any write restarts the minute; only one the moment allows pays a
        // held trigger (written mid-scene, it still owes one after).
        *since = 0.0;
        if allowed {
            danger.written();
        }
        saves.write(SaveTo(Slot::Autosave));
    }
}

/// A replay of `chapter` from its start: the stalker and car back in the
/// yard and the carrier at the Institute, keeping the ground surveyed, the
/// anomalies found, the remains and the chapters finished in `newest`.
/// Chapter 4 starts at the Borscht's door in the evening, with Chapter 1
/// behind it.
pub(crate) fn chapter_start(chapter: u8, newest: &Progress, terrain: &Terrain) -> Progress {
    /// The hour Chapter 1 begins at: the run passes the Perimeter at nine.
    const CHAPTER_ONE_HOUR: f32 = 9.0;
    /// The hour Chapter 4 begins at: Arthur waits at the door before the
    /// briefing at eleven.
    const CHAPTER_FOUR_HOUR: f32 = 22.5;
    debug_assert!(matches!(chapter, 1 | 4), "only Chapters 1 and 4 replay");
    let start = new_game(terrain);
    let start = match chapter {
        4 => Progress {
            hours: CHAPTER_FOUR_HOUR,
            stalker: at_the_door(terrain),
            chapter_one: true,
            ..start
        },
        _ => Progress {
            hours: CHAPTER_ONE_HOUR,
            chapter_one: false,
            ..start
        },
    };
    start.keeping(newest)
}

/// The ground before the Borscht's door, where Chapter 4's walk begins.
fn at_the_door(terrain: &Terrain) -> Vec3 {
    let door = borscht_door();
    door.extend(terrain.height_at(door.x, door.y)).xzy()
}

/// Progress saved while the walk is under way: the walk is lost if the game
/// stops, so the stalker comes back at the Borscht's door, the walk not done.
fn on_the_walk(progress: Progress, terrain: &Terrain) -> Progress {
    Progress {
        stalker: at_the_door(terrain),
        chapter_four: false,
        ..progress
    }
}

/// Progress saved while Red's last words play: as the scene leaves it, Red
/// waking at the hangar the next morning, never on the crater floor the
/// walk has done with.
fn woken_after_the_walk(progress: Progress, terrain: &Terrain) -> Progress {
    let mut clock = WorldClock::at(progress.hours);
    clock.skip_to(MORNING);
    Progress {
        hours: clock.hours(),
        stalker: spawn_transform(terrain).translation,
        ..progress
    }
}

/// A game from the beginning: nothing surveyed, found, left or finished.
pub(crate) fn new_game(terrain: &Terrain) -> Progress {
    let car = parked_car(terrain);
    let forward = car.rotation * Vec3::Z;
    Progress {
        hours: WorldClock::default().hours(),
        stalker: spawn_transform(terrain).translation,
        car: car.translation,
        car_yaw: forward.x.atan2(forward.z),
        carrier: None,
        found: Vec::new(),
        chapter_one: false,
        chapter_four: false,
        finished: Default::default(),
        saved_at: 0,
        surveyed: Explored::default().cells().collect(),
        remains: RemainsLog::default(),
        bald_impacts: BaldImpacts::default(),
        nuts: NutPouch::default(),
        claimed: Claimed::default(),
        carried: Inventory::default(),
        stashed: Stored::default(),
        placed: PlacedProps::default(),
        dropped: Dropped::default(),
        wrecks: Default::default(),
        fleet: Default::default(),
        marks: MapMarks::default(),
        strokes: MapStrokes::default(),
        sites: SitesFound::default(),
    }
}

impl Progress {
    /// This progress with what a replay keeps from `newest`.
    fn keeping(self, newest: &Progress) -> Self {
        Self {
            found: newest.found.clone(),
            finished: newest.finished.clone(),
            surveyed: newest.surveyed.clone(),
            remains: newest.remains.clone(),
            bald_impacts: newest.bald_impacts.clone(),
            nuts: newest.nuts,
            claimed: newest.claimed.clone(),
            carried: newest.carried.clone(),
            stashed: newest.stashed.clone(),
            placed: newest.placed.clone(),
            dropped: newest.dropped.clone(),
            wrecks: newest.wrecks.clone(),
            marks: newest.marks.clone(),
            strokes: newest.strokes.clone(),
            sites: newest.sites.clone(),
            ..self
        }
    }
}

/// Seconds since 1970, by the wall clock; 0 on the web, which keeps no saves.
fn now() -> u64 {
    #[cfg(not(target_arch = "wasm32"))]
    {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs())
    }
    #[cfg(target_arch = "wasm32")]
    {
        0
    }
}

/// The stalker as saved: at the wheel, or in the rescue helicopter's hands.
type SavedStalker<'w, 's> = Query<
    'w,
    's,
    (
        &'static Transform,
        Option<&'static Driving>,
        Has<Slung>,
        Has<ExclusiveAvatarPose>,
        Has<Dying>,
    ),
    With<Player>,
>;

type SavedSolids<'w, 's> = Query<
    'w,
    's,
    (
        &'static Collider,
        &'static GlobalTransform,
        Has<Unclimbable>,
        Has<Seat>,
        Has<Helicopter>,
        Option<&'static Weight>,
    ),
>;

/// The resources the save reads, as [`RestoredResources`] restores them.
type SavedResources<'w> = (
    Option<Res<'w, Explored>>,
    Option<Res<'w, WorldClock>>,
    Option<Res<'w, Discoveries>>,
    Option<Res<'w, Chapter>>,
    Option<Res<'w, Finished>>,
    Option<Res<'w, Walk>>,
    Option<Res<'w, RemainsLog>>,
    Option<Res<'w, Claimed>>,
    (
        Option<Res<'w, WreckLog>>,
        Option<Res<'w, Fleet>>,
        Option<Res<'w, Inventory>>,
        Option<Res<'w, BaldImpacts>>,
        Option<Res<'w, NutPouch>>,
        Option<Res<'w, PlacedProps>>,
        Option<Res<'w, MapMarks>>,
        Option<Res<'w, MapStrokes>>,
        Option<Res<'w, Dropped>>,
        Option<Res<'w, Stored>>,
        Option<Res<'w, SitesFound>>,
    ),
);

/// The states the save reads, and the checkpoint a lost walk would retry.
type SavedStates<'w> = (
    Option<Res<'w, State<InGamePhase>>>,
    Option<Res<'w, State<Expedition>>>,
    Option<Res<'w, WalkScene>>,
    Option<Res<'w, NewestSave>>,
);

fn save_progress(
    (terrain, (phase, expedition, walk_scene, newest)): (Res<Terrain>, SavedStates),
    (
        explored,
        clock,
        discoveries,
        chapter,
        finished,
        walk,
        remains,
        claimed,
        (
            wrecks,
            fleet,
            carried,
            bald_impacts,
            nuts,
            placed,
            map_marks,
            map_strokes,
            dropped,
            stashed,
            sites,
        ),
    ): SavedResources,
    (stalkers, _solids): (SavedStalker, SavedSolids),
    cars: Query<(&Transform, Has<Slung>), With<Vehicle>>,
    seats: Query<(&Transform, &Seat, Has<Slung>), Without<Player>>,
    carriers: Query<&Carrier>,
    (mut requests, mut saved): (MessageReader<SaveTo>, MessageWriter<ProgressSaved>),
) {
    let (
        Some(explored),
        Some(clock),
        Ok((stalker, driving, aboard, _physical_pose, dying)),
        Ok((car, slung)),
    ) = (explored, clock, stalkers.single(), cars.single())
    else {
        return;
    };
    // Whatever the rescue helicopter has in hand is saved where it brings it.
    let car_at = if slung {
        drop_spot(&terrain)
    } else {
        car.translation
    };
    // Saved while dead, the stalker comes back where they wake: at the
    // hangar; so too mid-chapter, which is not saved and starts over in the
    // yard. Saved at the wheel, they come back standing beside what they
    // drove.
    let dead = dying || phase.is_some_and(|phase| *phase.get() == InGamePhase::Dead);
    let walking = expedition.is_some_and(|walk| *walk.get() == Expedition::UnderWay);
    let retrying_walk = dead
        && walking
        && discoveries.is_some()
        && newest.is_some_and(|newest| (newest.0)().is_some());
    let stalker_returns = dead
        || chapter
            .as_ref()
            .is_some_and(|chapter| chapter.in_progress());
    let stalker = match driving.and_then(|driving| seats.get(driving.0).ok()) {
        _ if stalker_returns => spawn_transform(&terrain).translation,
        Some((at, seat, slung)) => {
            // At the wheel of the car on the rescue helicopter's cable: where it sets it down.
            let at = if slung {
                Transform {
                    translation: car_at,
                    ..*at
                }
            } else {
                *at
            };
            let beside = seat.beside(&at);
            beside
                .xz()
                .extend(terrain.height_at(beside.x, beside.z))
                .xzy()
        }
        None if aboard => landing_spot(&terrain),
        #[cfg(not(target_arch = "wasm32"))]
        None if _physical_pose => {
            crate::player::ragdoll::safe_save_point(&terrain, stalker.translation, _solids.iter())
        }
        None => stalker.translation,
    };
    let forward = car.rotation * Vec3::Z;
    let progress = Progress {
        hours: clock.hours(),
        stalker,
        car: car_at,
        car_yaw: forward.x.atan2(forward.z),
        carrier: carriers.single().ok().and_then(Carrier::left_at),
        found: discoveries
            .map(|found| found.0.iter().copied().collect())
            .unwrap_or_default(),
        chapter_one: chapter.as_ref().is_some_and(|chapter| chapter.done()),
        chapter_four: walk.is_some_and(|walk| walk.leg == Leg::Done),
        finished: finished
            .map(|finished| finished.0.clone())
            .unwrap_or_default(),
        saved_at: now(),
        surveyed: explored.cells().collect(),
        remains: remains.map(|log| log.clone()).unwrap_or_default(),
        bald_impacts: bald_impacts.map(|log| log.clone()).unwrap_or_default(),
        nuts: nuts.map(|pouch| *pouch).unwrap_or_default(),
        claimed: claimed.map(|claimed| claimed.clone()).unwrap_or_default(),
        carried: carried.map(|carried| carried.clone()).unwrap_or_default(),
        stashed: stashed.map(|stashed| stashed.clone()).unwrap_or_default(),
        placed: placed.map(|placed| placed.clone()).unwrap_or_default(),
        dropped: dropped.map(|dropped| dropped.clone()).unwrap_or_default(),
        wrecks: wrecks.map(|log| log.clone()).unwrap_or_default(),
        fleet: fleet.map(|fleet| *fleet).unwrap_or_default(),
        marks: map_marks.map(|marks| marks.clone()).unwrap_or_default(),
        strokes: map_strokes
            .map(|strokes| strokes.clone())
            .unwrap_or_default(),
        sites: sites.map(|sites| sites.clone()).unwrap_or_default(),
    };
    let last_words = walk_scene.is_some_and(|scene| scene.0 == Leg::Done);
    let mut progress = if walking {
        on_the_walk(progress, &terrain)
    } else if last_words {
        woken_after_the_walk(progress, &terrain)
    } else {
        progress
    };
    // A normal respawn replaces the placeholder but keeps its logged wreck.
    // A walk with a retry save loads that instead of a hangar respawn.
    if dead && !retrying_walk && progress.fleet.car.wrecked {
        let parked = parked_car(&terrain);
        let forward = parked.rotation * Vec3::Z;
        progress.car = parked.translation;
        progress.car_yaw = forward.x.atan2(forward.z);
        progress.fleet.car = Default::default();
    }
    let mut slots_asked: Vec<Slot> = requests.read().map(|SaveTo(slot)| *slot).collect();
    slots_asked.dedup();
    for slot in slots_asked {
        match slots::write(slot, &progress) {
            Ok(()) => {
                saved.write(ProgressSaved);
            }
            Err(error) => warn!("Could not save progress: {error}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone::collect::{Collectible, Hoard};

    /// The tests that write real saves share one folder per process
    /// (`slots::data_folder`), so they take turns.
    #[cfg(not(target_arch = "wasm32"))]
    static SAVES_FOLDER: std::sync::Mutex<()> = std::sync::Mutex::new(());

    #[cfg(not(target_arch = "wasm32"))]
    fn saves_folder() -> std::sync::MutexGuard<'static, ()> {
        SAVES_FOLDER
            .lock()
            .unwrap_or_else(|poison| poison.into_inner())
    }

    /// Where `slots.rs` writes a real save in tests.
    #[cfg(not(target_arch = "wasm32"))]
    fn test_folder() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("rp-test-data-{}", std::process::id()))
    }

    /// Wipes the shared test folder when the test ends.
    #[cfg(not(target_arch = "wasm32"))]
    struct TestSaves(std::path::PathBuf);

    #[cfg(not(target_arch = "wasm32"))]
    impl Drop for TestSaves {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn a_timer_save_in_a_cut_scene_keeps_the_danger_save_owed() {
        use std::time::Duration;

        use bevy::state::app::StatesPlugin;
        use bevy::time::TimeUpdateStrategy;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<AppState>()
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .add_message::<SaveTo>()
            .init_resource::<autosave::Autosave>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs(61)))
            .add_systems(Update, request_autosave);
        app.world_mut()
            .resource_mut::<Time<Virtual>>()
            .set_max_delta(Duration::from_secs(120));
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::InGame);
        app.update();
        app.world_mut().resource_mut::<autosave::Autosave>().pending = true;
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Playing);
        app.update();
        app.update();
        let writes = |app: &App| app.world().resource::<Messages<SaveTo>>().len();
        assert!(writes(&app) > 0, "the minute still saves");
        assert!(app.world().resource::<autosave::Autosave>().pending);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            16,
        )));
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Off);
        app.update();
        assert!(!app.world().resource::<autosave::Autosave>().pending);
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn quitting_during_death_saves_the_replacement_car_and_keeps_the_wreck() {
        use bevy::state::app::StatesPlugin;

        use crate::story::Stage;
        use crate::zone::{AnomalyKind, Condition, HullKind, Stranded, WreckRecord, Wrecked};

        let _turn = saves_folder();
        let folder = test_folder();
        let _ = std::fs::remove_dir_all(&folder);
        let _saves = TestSaves(folder);
        let mut fixture = progress();
        fixture.surveyed = Explored::default().cells().collect();
        fixture.surveyed[7] = true;
        fixture.fleet.carrier = Condition { wrecked: true };
        fixture.claimed = [(Hoard::Artifact, 2), (Hoard::Stash, 3)]
            .into_iter()
            .collect();
        fixture.carried = [Collectible {
            hoard: Hoard::Stash,
            id: 3,
        }]
        .into_iter()
        .collect();
        let stone = (0..crate::world::dressing_row_count())
            .find(|&id| crate::world::carryable(id).is_some())
            .expect("a carryable prop");
        fixture.placed = [crate::zone::carry::Placed {
            row: stone,
            at: Vec2::new(-310.5, 42.25),
            yaw: 0.75,
        }]
        .into_iter()
        .collect();
        fixture.dropped = [(
            Collectible {
                hoard: Hoard::Artifact,
                id: 5,
            },
            Vec2::new(-120.5, 33.25),
        )]
        .into_iter()
        .collect();
        let mut wrecks = WreckLog::default();
        for record in fixture.wrecks.records() {
            let mut record = record.clone();
            if record.hull == HullKind::Car {
                record.kind = AnomalyKind::WitchsJelly;
            }
            wrecks.insert(record);
        }
        wrecks.insert(WreckRecord {
            id: 9,
            hull: HullKind::Carrier,
            ..crate::zone::sample_wreck(9)
        });
        fixture.wrecks = wrecks;

        let terrain = Terrain::new();
        let wreck = fixture
            .wrecks
            .records()
            .iter()
            .find(|record| record.hull == HullKind::Car)
            .expect("the wrecked car is logged");
        fixture.car = wreck.at.extend(terrain.mesh_height_at(wreck.at)).xzy();
        fixture.car_yaw = wreck.yaw;
        let car_pose = Transform::from_translation(fixture.car)
            .with_rotation(Quat::from_rotation_y(wreck.yaw));
        let mut carrier = Carrier::new();
        let mut carrier_pose = Transform::default();
        carrier.leave(
            fixture.carrier.expect("the carrier was taken"),
            &mut carrier_pose,
            &terrain,
        );

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .add_sub_state::<Expedition>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<autosave::Autosave>()
            .add_message::<SaveTo>()
            .add_message::<ProgressSaved>()
            .insert_resource(terrain)
            .insert_resource(Explored::from_cells(fixture.surveyed.clone()).expect("a survey"))
            .insert_resource(WorldClock::at(fixture.hours))
            .insert_resource(Discoveries(fixture.found.iter().copied().collect()))
            .insert_resource(Chapter::finished())
            .insert_resource(Finished(fixture.finished.clone()))
            .insert_resource(Walk::starting())
            .insert_resource(fixture.remains.clone())
            .insert_resource(fixture.claimed.clone())
            .insert_resource(fixture.carried.clone())
            .insert_resource(fixture.placed.clone())
            .insert_resource(fixture.dropped.clone())
            .insert_resource(fixture.wrecks.clone())
            .insert_resource(fixture.fleet)
            .add_systems(
                Last,
                (request_autosave, save_progress.run_if(on_message::<SaveTo>)).chain(),
            );
        let car = app
            .world_mut()
            .spawn((
                Vehicle::default(),
                car_pose,
                Wrecked,
                Stranded(AnomalyKind::WitchsJelly),
                Visibility::Hidden,
            ))
            .id();
        app.world_mut().entity_mut(car).remove::<Seat>();
        app.world_mut().spawn((
            Player::default(),
            Transform::from_translation(fixture.stalker),
            Driving(car),
            Visibility::Hidden,
        ));
        app.world_mut().spawn((carrier, carrier_pose));
        app.update();

        // A living save during Chapter 1 must not replace the wrecked car.
        app.world_mut().resource_mut::<Chapter>().stage = Stage::Outbound;
        app.world_mut().write_message(SaveTo(Slot::Autosave));
        app.update();
        let alive = slots::list()
            .into_iter()
            .find(|info| info.slot == Slot::Autosave)
            .and_then(|info| info.progress)
            .expect("the living save was written");
        assert_eq!(alive.car, fixture.car);
        assert!(alive.fleet.car.wrecked);
        assert_eq!(alive.wrecks, fixture.wrecks);

        app.insert_resource(Chapter::finished());
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Dead);
        app.update();
        app.world_mut().write_message(AppExit::Success);
        app.update();
        let saved = slots::list()
            .into_iter()
            .find(|info| info.slot == Slot::Autosave)
            .and_then(|info| info.progress)
            .expect("quitting wrote the autosave");

        // An intact car on the rescue cable still saves where it is set down.
        app.world_mut().resource_mut::<Fleet>().car = Condition::default();
        app.world_mut()
            .entity_mut(car)
            .remove::<(Wrecked, Stranded)>()
            .insert((Seat::CAR, Slung, Visibility::Inherited));
        app.world_mut().write_message(AppExit::Success);
        app.update();
        let intact = slots::newest().expect("the intact car was saved");
        assert_eq!(intact.car, drop_spot(app.world().resource::<Terrain>()));
        assert!(!intact.fleet.car.wrecked);
        assert_eq!(intact.wrecks, fixture.wrecks);

        // A Chapter 4 death with a checkpoint loads it instead of sending
        // the ordinary hangar respawn; keep the walk's existing save policy.
        app.world_mut().resource_mut::<Fleet>().car = Condition { wrecked: true };
        app.world_mut()
            .entity_mut(car)
            .remove::<(Seat, Slung)>()
            .insert((Wrecked, Stranded(AnomalyKind::WitchsJelly)));
        app.insert_resource(NewestSave(|| Some(progress())));
        app.world_mut()
            .resource_mut::<NextState<Expedition>>()
            .set(Expedition::UnderWay);
        app.world_mut().write_message(AppExit::Success);
        app.update();
        let checkpointed = slots::newest().expect("the walk was saved");
        assert!(checkpointed.fleet.car.wrecked);
        assert_eq!(checkpointed.car, fixture.car);
        assert_eq!(checkpointed.carried, fixture.carried);
        assert_eq!(checkpointed.wrecks, fixture.wrecks);
        assert!(checkpointed.stalker.xz().distance(borscht_door()) < 1e-3);

        // With no checkpoint, the walk's death falls back to a normal respawn.
        app.insert_resource(NewestSave(|| None));
        app.world_mut().write_message(AppExit::Success);
        app.update();
        let no_checkpoint = slots::newest().expect("the fallback was saved");
        assert!(
            !saved.fleet.car.wrecked && !no_checkpoint.fleet.car.wrecked,
            "normal death wrecked={}, walk fallback wrecked={}",
            saved.fleet.car.wrecked,
            no_checkpoint.fleet.car.wrecked
        );
        assert_eq!(saved.wrecks, fixture.wrecks, "the Zone keeps its wrecks");
        let yard = parked_car(app.world().resource::<Terrain>());
        assert_eq!(no_checkpoint.car, yard.translation);
        assert_eq!(no_checkpoint.wrecks, fixture.wrecks);
        assert!(no_checkpoint.stalker.xz().distance(borscht_door()) < 1e-3);
        let forward = yard.rotation * Vec3::Z;
        let mut expected = fixture;
        expected.stalker = spawn_transform(app.world().resource::<Terrain>()).translation;
        expected.car = yard.translation;
        expected.car_yaw = forward.x.atan2(forward.z);
        expected.fleet.car = Condition::default();
        assert_eq!(saved.hours, expected.hours);
        assert_eq!(saved.stalker, expected.stalker);
        assert_eq!(saved.car, expected.car);
        assert_eq!(saved.car_yaw, expected.car_yaw);
        assert_eq!(saved.carrier, expected.carrier);
        assert_eq!(saved.found, expected.found);
        assert_eq!(saved.chapter_one, expected.chapter_one);
        assert_eq!(saved.chapter_four, expected.chapter_four);
        assert_eq!(saved.finished, expected.finished);
        assert!(saved.surveyed == expected.surveyed, "the survey is kept");
        assert_eq!(saved.remains, expected.remains);
        assert_eq!(saved.claimed, expected.claimed);
        assert_eq!(saved.carried, expected.carried);
        assert_eq!(saved.placed, expected.placed);
        assert_eq!(saved.dropped, expected.dropped);
        assert_eq!(saved.fleet, expected.fleet);

        let mut loaded = restorable();
        loaded.insert_resource(Fleet::default());
        loaded.insert_resource(WreckLog::default());
        loaded.insert_resource(Claimed::default());
        loaded.insert_resource(Inventory::default());
        loaded.insert_resource(PlacedProps::default());
        loaded.insert_resource(Dropped::default());
        restore(&mut loaded, saved);
        assert_eq!(*loaded.resource::<WreckLog>(), expected.wrecks);
        assert_eq!(*loaded.resource::<PlacedProps>(), expected.placed);
        assert_eq!(*loaded.resource::<Dropped>(), expected.dropped);
        assert_eq!(*loaded.resource::<Fleet>(), expected.fleet);
        assert_eq!(*loaded.resource::<Inventory>(), expected.carried);
        let mut cars = loaded.query_filtered::<(&Transform, Option<&Seat>), With<Vehicle>>();
        let cars: Vec<_> = cars.iter(&loaded).collect();
        assert_eq!(cars.len(), 1, "there is only one driveable car");
        assert_eq!(cars[0].0.translation, yard.translation);
        assert!(cars[0].1.is_some(), "the replacement has its seat");
    }

    /// The writer chain as `SavePlugin` registers it, over the least the
    /// world needs to write a save: a stalker, the car, the survey and the
    /// clock.
    #[cfg(not(target_arch = "wasm32"))]
    fn saving_app() -> App {
        use bevy::state::app::StatesPlugin;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .add_sub_state::<Expedition>()
            .init_resource::<autosave::Autosave>()
            .insert_resource(LaunchOptions::default())
            .add_message::<SaveTo>()
            .add_message::<ProgressSaved>()
            .insert_resource(Terrain::new())
            .insert_resource(Explored::default())
            .insert_resource(WorldClock::default());
        app.world_mut()
            .spawn((Player::default(), Transform::default()));
        app.world_mut()
            .spawn((Vehicle::default(), Transform::default()));
        // The plugin's own registration: the test cannot drift from it.
        add_progress_writers(&mut app);
        app
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn admitting_seeded_remains_keeps_the_save_unchanged() {
        let _turn = saves_folder();
        let folder = test_folder();
        let _ = std::fs::remove_dir_all(&folder);
        let _saves = TestSaves(folder.clone());
        let slot = Slot::Player(6);
        let file = folder.join("saves").join(slot.file_name());

        let mut app = saving_app();
        let mut log = progress_sample().remains;
        log.fall(17);
        app.insert_resource(log.clone());
        app.world_mut().write_message(SaveTo(slot));
        app.update();
        let before = std::fs::read_to_string(&file).expect("baseline save");
        assert_eq!(
            Progress::from_text(&before)
                .expect("baseline progress")
                .remains,
            log
        );

        // Admit through the union loader (models, particles and seeded remains).
        let tile = crate::world::dressing::stage_seeded_tile(&mut app);
        app.world_mut()
            .resource_mut::<Messages<ProgressSaved>>()
            .clear();
        app.world_mut().write_message(SaveTo(slot));
        app.update();
        crate::world::dressing::assert_seeded_tile_inert(app.world_mut(), tile);
        assert!(
            !app.world().resource::<Messages<ProgressSaved>>().is_empty(),
            "save written after admission"
        );
        assert_eq!(*app.world().resource::<RemainsLog>(), log);
        let after = std::fs::read_to_string(&file).expect("save after streaming");
        // The writer stamps wall-clock seconds; every other byte must match.
        let without_timestamp = |text: &str| {
            text.split_inclusive('\n')
                .filter(|line| !line.starts_with("saved "))
                .collect::<String>()
        };
        assert_eq!(without_timestamp(&before), without_timestamp(&after));
        assert_eq!(
            Progress::from_text(&after)
                .expect("streamed progress")
                .remains,
            log
        );
    }

    #[test]
    #[cfg(not(target_arch = "wasm32"))]
    fn saves_off_writes_no_file_until_the_aid_is_gone() {
        let _turn = saves_folder();
        let folder = test_folder();
        let _ = std::fs::remove_dir_all(&folder);
        let _saves = TestSaves(folder.clone());
        let slot = Slot::Player(6);
        let file = folder.join("saves").join(slot.file_name());

        let mut app = saving_app();
        // What `--survey-all` leaves behind: the survey a fixture, no writer
        // may persist it.
        app.insert_resource(SavesOff);
        app.world_mut().write_message(SaveTo(slot));
        app.update();
        assert!(!file.exists(), "--survey-all writes no save file");
        assert!(
            app.world().resource::<Messages<ProgressSaved>>().is_empty(),
            "and nothing reports a save"
        );

        // The same registration without the aid's resource writes as before:
        // the gate, not a broken writer, is what the test above sees.
        app.world_mut().remove_resource::<SavesOff>();
        app.world_mut().write_message(SaveTo(slot));
        app.update();
        assert!(file.exists(), "an ordinary run still saves");
        assert!(
            !app.world().resource::<Messages<ProgressSaved>>().is_empty(),
            "and reports the save"
        );
    }

    fn progress() -> Progress {
        progress::sample()
    }

    #[test]
    fn restoring_moves_the_stalker_and_car_and_restores_the_survey() {
        let mut world = World::new();
        world.insert_resource(Terrain::new());
        world.insert_resource(Time::<()>::default());
        world.insert_resource(Explored::default());
        world.insert_resource(WorldClock::default());
        world.insert_resource(Discoveries::default());
        world.insert_resource(Chapter::default());
        world.insert_resource(RemainsLog::default());
        world.insert_resource([(Hoard::Artifact, 40)].into_iter().collect::<Claimed>());
        world.insert_resource(
            [Collectible {
                hoard: Hoard::Artifact,
                id: 40,
            }]
            .into_iter()
            .collect::<Inventory>(),
        );
        // A stale stash from the game before the load.
        world.insert_resource(
            [Collectible {
                hoard: Hoard::Artifact,
                id: 41,
            }]
            .into_iter()
            .collect::<Stored>(),
        );
        world.init_resource::<Messages<SaveRestored>>();
        let stalker = world.spawn((Player::default(), Transform::default())).id();
        let car = world.spawn((Vehicle::default(), Transform::default())).id();
        let carrier = world.spawn((Carrier::new(), Transform::default())).id();
        let mut saved = progress();
        saved.surveyed[0] = true;
        saved.carried = [Collectible {
            hoard: Hoard::Stash,
            id: 1,
        }]
        .into_iter()
        .collect();
        saved.stashed = [Collectible {
            hoard: Hoard::Stash,
            id: 2,
        }]
        .into_iter()
        .collect();
        world.insert_resource(SavedProgress(saved.clone()));
        world
            .run_system_cached(restore_progress)
            .expect("the system runs");
        world.flush();
        assert!(!world.contains_resource::<SavedProgress>());
        assert_eq!(world.resource::<WorldClock>().hours(), saved.hours);
        assert!(world.resource::<Explored>().cells().next() == Some(true));
        assert_eq!(
            world.get::<Transform>(stalker).map(|t| t.translation),
            Some(saved.stalker)
        );
        let parked = world.get::<Transform>(car).copied().unwrap_or_default();
        assert_eq!(parked.translation, saved.car);
        let heading = Vec3::new(saved.car_yaw.sin(), 0.0, saved.car_yaw.cos());
        assert!((parked.rotation * Vec3::Z).distance(heading) < 1e-5);
        let left = world.get::<Carrier>(carrier).and_then(Carrier::left_at);
        assert_eq!(left, saved.carrier);
        let pose = world.get::<Transform>(carrier).copied().unwrap_or_default();
        assert_eq!(pose.translation.xz(), Vec2::new(-356.0, -588.5));
        let found: Vec<u16> = world.resource::<Discoveries>().0.iter().copied().collect();
        assert_eq!(found, saved.found);
        assert_eq!(*world.resource::<RemainsLog>(), saved.remains);
        assert_eq!(*world.resource::<Claimed>(), saved.claimed);
        assert_eq!(
            *world.resource::<Inventory>(),
            saved.carried,
            "what was carried then"
        );
        assert_eq!(
            *world.resource::<Stored>(),
            saved.stashed,
            "the locker holds what it held then, not what the last game left"
        );
        assert!(world.resource::<Chapter>().done());
        assert_eq!(world.resource::<Messages<SaveRestored>>().len(), 1);
    }

    /// A world with every resource `restore_progress` reads, a stalker and a car.
    fn restorable() -> World {
        let mut world = World::new();
        world.insert_resource(Terrain::new());
        world.insert_resource(Time::<()>::default());
        world.insert_resource(Explored::default());
        world.insert_resource(WorldClock::default());
        world.insert_resource(Discoveries::default());
        world.insert_resource(Chapter::default());
        world.insert_resource(Finished::default());
        world.init_resource::<Messages<SaveRestored>>();
        world.spawn((Player::default(), Transform::default()));
        world.spawn((Vehicle::default(), Transform::default()));
        world
    }

    fn restore(world: &mut World, progress: Progress) {
        world.insert_resource(SavedProgress(progress));
        world
            .run_system_cached(restore_progress)
            .expect("the system runs");
        world.flush();
    }

    #[test]
    fn avatar_actions_restore_under_ceiling_keeps_saved_feet() {
        use crate::player::{Gait, Locomotion, actions::Posture, move_player, respawn_player};
        use crate::world::{Collider, Pillar};

        let mut world = restorable();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<Messages<Respawn>>();
        let stalker = world
            .query_filtered::<Entity, With<Player>>()
            .single(&world)
            .expect("stalker");
        let mut saved = progress();
        saved.stalker = Vec3::new(
            0.0,
            world.resource::<Terrain>().mesh_height_at(Vec2::ZERO),
            0.0,
        );
        const ROOF: &[Pillar] = &[Pillar {
            x: 0.0,
            z: 0.0,
            radius: 1.0,
            bottom: 1.3,
            top: 1.5,
        }];
        let roof = world
            .spawn((
                Collider(ROOF),
                GlobalTransform::from_translation(saved.stalker),
            ))
            .id();
        // The real load's respawn first clears every transient action, then
        // restore_progress copies the saved feet back over its hangar spot.
        world.write_message(Respawn);
        world.run_system_cached(respawn_player).expect("respawn");
        world.flush();
        restore(&mut world, saved.clone());
        world.run_system_cached(move_player).expect("movement");
        let pose = world.get::<Transform>(stalker).expect("pose");
        let motion = world.get::<Locomotion>(stalker).expect("motion");
        assert_eq!(pose.translation, saved.stalker);
        assert_eq!(motion.posture, Posture::Crouching);
        assert_eq!(motion.gait, Gait::CrouchIdle);
        // The same feet in an old/new save without that obstruction restore
        // the default standing stance. No persistent posture field needed.
        world.despawn(roof);
        world.write_message(Respawn);
        world.run_system_cached(respawn_player).expect("respawn");
        world.flush();
        restore(&mut world, saved.clone());
        world.run_system_cached(move_player).expect("movement");
        assert_eq!(
            world.get::<Transform>(stalker).expect("pose").translation,
            saved.stalker
        );
        assert_eq!(
            world.get::<Locomotion>(stalker).expect("motion").posture,
            Posture::Standing
        );
        // If the tile's collider arrived after the saved position, the next
        // update still lowers at the feet rather than pushing them out.
        world.spawn((
            Collider(ROOF),
            GlobalTransform::from_translation(saved.stalker),
        ));
        world.run_system_cached(move_player).expect("movement");
        assert_eq!(
            world.get::<Transform>(stalker).expect("pose").translation,
            saved.stalker
        );
        assert_eq!(
            world.get::<Locomotion>(stalker).expect("motion").posture,
            Posture::Crouching
        );
    }

    /// A playtest walk's scratch save (`walk.sh`'s v1 file) is taken as it
    /// says, however far the line's feet are above or below the ground there:
    /// no clamp, no snap and no walk back to the hangar. `pwq walk -x 620 -z 92`
    /// was thought refused; it is not, and its HUD showed the hangar only
    /// because the walk itself brought the stalker home.
    #[test]
    fn a_walks_scratch_save_puts_the_stalker_where_its_line_says() {
        use crate::player::move_player;

        let scratch = "roadside-picnic progress 1\nhours 12\nstalker 620 1 92\ncar 848.5 0.45 -104.5 0.3\nsurveyed \n";
        let saved = Progress::from_text(scratch).expect("the walk's save parses");
        assert_eq!(saved.stalker, Vec3::new(620.0, 1.0, 92.0));
        let mut world = restorable();
        world.init_resource::<ButtonInput<KeyCode>>();
        world.init_resource::<Messages<Respawn>>();
        let stalker = world
            .query_filtered::<Entity, With<Player>>()
            .single(&world)
            .expect("stalker");
        let hangar = crate::player::spawn_transform(world.resource::<Terrain>()).translation;
        restore(&mut world, saved.clone());
        assert_eq!(
            world.get::<Transform>(stalker).expect("pose").translation,
            saved.stalker,
            "the line's own point, as saved"
        );
        // The next update sets the feet on the ground there, not at the hangar.
        world.run_system_cached(move_player).expect("movement");
        let at = world.get::<Transform>(stalker).expect("pose").translation;
        let ground = world
            .resource::<Terrain>()
            .mesh_height_at(Vec2::new(620.0, 92.0));
        assert!(
            (at.x - 620.0).abs() < 0.01 && (at.z - 92.0).abs() < 0.01,
            "put where the line says, not at the hangar {hangar}: {at}"
        );
        assert!((at.y - ground).abs() < 0.01, "on the ground there: {at}");
    }

    #[test]
    fn restoring_an_unfinished_chapter_starts_it_over() {
        let mut world = restorable();
        world.insert_resource(Chapter::finished());
        restore(
            &mut world,
            Progress {
                chapter_one: false,
                ..progress()
            },
        );
        let chapter = world.resource::<Chapter>();
        assert!(!chapter.done() && !chapter.in_progress());
    }

    #[test]
    fn a_save_without_the_carrier_puts_a_taken_one_back_in_its_bay() {
        let mut world = restorable();
        let terrain = Terrain::new();
        let mut taken = Carrier::new();
        let mut pose = Transform::default();
        taken.leave((Vec2::new(-356.0, -588.5), 1.0), &mut pose, &terrain);
        let carrier = world.spawn((taken, pose)).id();
        restore(
            &mut world,
            Progress {
                carrier: None,
                ..progress()
            },
        );
        let carrier_now = world.get::<Carrier>(carrier);
        assert_eq!(carrier_now.and_then(Carrier::left_at), None);
        assert!(carrier_now.is_some_and(|carrier| !carrier.on_expedition()));
        let at = world
            .get::<Transform>(carrier)
            .map(|pose| pose.translation.xz());
        assert!(at.is_some_and(|at| at.distance(Vec2::new(-356.0, -588.5)) > 10.0));
    }

    #[test]
    fn restoring_replaces_the_found_anomalies() {
        let mut world = restorable();
        world.insert_resource(Discoveries([3, 4].into()));
        restore(
            &mut world,
            Progress {
                found: vec![3],
                ..progress()
            },
        );
        assert_eq!(world.resource::<Discoveries>().0, [3].into());
    }

    #[test]
    fn restoring_sets_the_finished_chapters() {
        let mut world = restorable();
        world.insert_resource(Finished([1, 4].into()));
        restore(
            &mut world,
            Progress {
                chapter_one: false,
                finished: [1].into(),
                ..progress()
            },
        );
        assert_eq!(world.resource::<Finished>().0, [1].into());
    }

    #[test]
    fn a_chapter_start_keeps_the_survey_and_resets_the_rest() {
        let terrain = Terrain::new();
        let mut newest = progress();
        newest.surveyed[5] = true;
        let start = chapter_start(1, &newest, &terrain);
        assert_eq!(start.surveyed, newest.surveyed);
        assert_eq!(start.found, newest.found);
        assert_eq!(start.finished, newest.finished);
        assert_eq!(start.remains, newest.remains, "the Zone remembers");
        assert_eq!(start.claimed, newest.claimed, "what was taken stays taken");
        assert_eq!(start.carried, newest.carried, "and what was carried");
        assert_eq!(start.stashed, newest.stashed, "and what was stashed");
        assert!(!start.chapter_one);
        assert_eq!(start.carrier, None);
        assert_eq!(start.hours, 9.0);
        assert_eq!(start.stalker, spawn_transform(&terrain).translation);
        assert_eq!(start.car, parked_car(&terrain).translation);
    }

    #[test]
    fn a_new_game_starts_from_nothing() {
        let terrain = Terrain::new();
        let fresh = new_game(&terrain);
        assert!(fresh.found.is_empty() && fresh.finished.is_empty() && !fresh.chapter_one);
        assert!(fresh.remains.records().is_empty());
        assert_eq!(fresh.claimed, Claimed::default());
        assert_eq!(fresh.stashed, Stored::default(), "the locker starts empty");
        // Only Harmont is known; the Zone's corner cell is not.
        assert!(
            fresh
                .surveyed
                .iter()
                .copied()
                .eq(Explored::default().cells())
        );
        assert!(!fresh.surveyed[0]);
        assert_eq!(fresh.hours, WorldClock::default().hours());
        assert_eq!(fresh.stalker, spawn_transform(&terrain).translation);
    }

    #[test]
    fn a_save_mid_walk_puts_red_at_the_borscht_door() {
        let terrain = Terrain::new();
        let saved = on_the_walk(
            Progress {
                chapter_four: true,
                ..progress()
            },
            &terrain,
        );
        let door = borscht_door();
        assert!(
            saved.stalker.xz().distance(door) < 1e-3,
            "{}",
            saved.stalker
        );
        assert!((saved.stalker.y - terrain.height_at(door.x, door.y)).abs() < 1e-3);
        assert!(!saved.chapter_four, "a walk saved under way is not done");
        assert_eq!(saved.found, progress().found);
    }

    #[test]
    // An autosave while Red's last words play (the minute's, or quitting)
    // saves what the scene leaves: Red at the hangar the next morning.
    fn a_save_during_the_last_words_wakes_red_at_the_hangar() {
        let terrain = Terrain::new();
        let at_the_sphere = Progress {
            hours: 24.0 * 3.0 + 13.5,
            stalker: Vec3::new(-1200.0, 60.0, 90.0),
            chapter_four: true,
            ..progress()
        };
        let saved = woken_after_the_walk(at_the_sphere.clone(), &terrain);
        assert_eq!(saved.stalker, spawn_transform(&terrain).translation);
        assert_eq!(saved.hours, 24.0 * 4.0 + MORNING, "the next morning");
        assert!(saved.chapter_four);
        assert_eq!(saved.found, at_the_sphere.found);
    }

    #[test]
    fn a_retry_keeps_what_the_fatal_walk_found() {
        let mut newest = progress();
        newest.found = vec![3, 9];
        newest.surveyed[5] = true;
        let mut explored: Vec<bool> = progress().surveyed;
        explored[8] = true;
        let explored = Explored::from_cells(explored).expect("a survey");
        // The fatal try left a carcass the newest save never saw.
        let mut live = newest.remains.clone();
        let body = crate::zone::remains::CreatureBody {
            species: crate::world::CreatureKind::Mutt,
            anomaly: 9,
            at: Vec2::new(-40.0, 12.5),
            yaw: 0.5,
            side: 1.0,
            pose: crate::zone::remains::Pose::Felled,
            slot: Some(6),
        };
        live.lay(body);
        let found = Discoveries([9, 27].into());
        // The fatal try came near a site the newest save never reached.
        newest.sites = SitesFound([2].into());
        let near = SitesFound([7].into());
        let retried = retry(newest.clone(), &found, &explored, &near, &live);
        assert_eq!(
            retried.sites,
            SitesFound([2, 7].into()),
            "the sites stay shown"
        );
        assert_eq!(retried.found, vec![3, 9, 27], "the killer stays marked");
        assert_eq!(retried.remains, live, "the death stays in sight");
        // Dying again on the retry merges the same log: nothing doubles.
        let again = retry(retried.clone(), &found, &explored, &near, &live);
        assert_eq!(again.remains, live);
        assert!(retried.surveyed[5] && retried.surveyed[8]);
        assert_eq!(retried.stalker, newest.stalker);
        assert_eq!(retried.hours, newest.hours);
        // What the fatal walk took lies there again: the newest save's set.
        assert_eq!(retried.claimed, newest.claimed);
    }

    #[test]
    fn a_chapter_four_replay_starts_at_the_borscht_door_at_night() {
        let terrain = Terrain::new();
        let newest = Progress {
            chapter_four: true,
            finished: [1, 4].into(),
            ..progress()
        };
        let start = chapter_start(4, &newest, &terrain);
        assert!(start.stalker.xz().distance(borscht_door()) < 1e-3);
        assert_eq!(start.hours, 22.5);
        assert!(start.chapter_one && !start.chapter_four);
        assert_eq!(start.finished, newest.finished);
        assert_eq!(start.found, newest.found);
    }

    #[test]
    fn restoring_sets_the_walk_done_or_waiting() {
        let mut world = restorable();
        world.insert_resource(Walk::default());
        restore(
            &mut world,
            Progress {
                chapter_four: true,
                ..progress()
            },
        );
        assert_eq!(world.resource::<Walk>().leg, Leg::Done);
        world.resource_mut::<Walk>().leg = Leg::Ridge;
        restore(&mut world, progress());
        assert_eq!(world.resource::<Walk>().leg, Leg::Waiting);
    }

    /// Each frame the game runs, whether it is the respawn's.
    #[derive(Resource, Default)]
    struct RunningFrames(Vec<bool>);

    fn note_running_frame(mut respawns: MessageReader<Respawn>, mut frames: ResMut<RunningFrames>) {
        frames.0.push(respawns.read().count() > 0);
    }

    /// Stands in for the death splash's end (`mourn`): a load, and the game
    /// told to run again in the same frame.
    fn end_mourning(mut loads: MessageWriter<LoadSave>, mut next: ResMut<NextState<InGamePhase>>) {
        loads.write(LoadSave(progress()));
        next.set(InGamePhase::Running);
    }

    /// The load systems in the Zone, stopped in `phase`, noting each frame
    /// the game runs.
    fn stopped_zone(phase: InGamePhase) -> App {
        use bevy::state::app::StatesPlugin;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .add_message::<Respawn>()
            .add_message::<LoadSave>()
            .add_message::<SaveRestored>()
            .insert_resource(Terrain::new())
            .init_resource::<RunningFrames>()
            .add_systems(
                Update,
                note_running_frame.run_if(in_state(InGamePhase::Running)),
            );
        add_load_systems(&mut app);
        app.update();
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(phase);
        app.update();
        app.world_mut().resource_mut::<RunningFrames>().0.clear();
        app
    }

    #[test]
    fn a_load_runs_no_frame_of_the_old_game() {
        // From the pause menu's load list.
        let mut app = stopped_zone(InGamePhase::Paused);
        app.world_mut().write_message(LoadSave(progress()));
        for _ in 0..3 {
            app.update();
        }
        let frames = &app.world().resource::<RunningFrames>().0;
        assert_eq!(frames.first(), Some(&true), "{frames:?}");
        // From the death splash, which resumes the game itself.
        let mut app = stopped_zone(InGamePhase::Dead);
        app.add_systems(Update, end_mourning.run_if(in_state(InGamePhase::Dead)));
        for _ in 0..3 {
            app.update();
        }
        let frames = &app.world().resource::<RunningFrames>().0;
        assert_eq!(frames.first(), Some(&true), "{frames:?}");
    }

    #[test]
    fn loading_in_place_puts_the_saved_moment_back() {
        use bevy::state::app::StatesPlugin;

        use crate::player::{
            Gait, Locomotion,
            actions::{AvatarAction, PickupState},
            respawn_player,
        };

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .add_message::<Respawn>()
            .add_message::<LoadSave>()
            .add_message::<SaveRestored>()
            .insert_resource(Terrain::new())
            .insert_resource(Explored::default())
            .insert_resource(WorldClock::at(22.0))
            .insert_resource(Discoveries([1, 2].into()))
            .insert_resource(Chapter::starting(0.0))
            .init_resource::<Finished>()
            // The real respawn, as `PlayerPlugin` runs it: only while running.
            .add_systems(
                Update,
                respawn_player.run_if(in_state(InGamePhase::Running)),
            );
        add_load_systems(&mut app);
        let stalker = app
            .world_mut()
            .spawn((Player::default(), Transform::default()))
            .id();
        app.world_mut()
            .spawn((Vehicle::default(), Transform::default()));
        app.update();
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Dead);
        app.update();
        // Dead on their belly: only the respawn stands them up again.
        if let Some(mut locomotion) = app.world_mut().get_mut::<Locomotion>(stalker) {
            locomotion.gait = Gait::Crawl;
            locomotion.action = AvatarAction::Pickup;
            locomotion.pickup = Some(PickupState {
                target: crate::zone::collect::Collectible {
                    hoard: crate::zone::collect::Hoard::Artifact,
                    id: 3,
                },
                at: Vec3::ZERO,
                feet: Vec3::ZERO,
                elapsed: 0.2,
                committed: false,
            });
        }
        app.world_mut().write_message(LoadSave(progress()));
        for _ in 0..3 {
            app.update();
        }
        let at = app.world().get::<Transform>(stalker).map(|t| t.translation);
        assert_eq!(at, Some(progress().stalker));
        let gait = app.world().get::<Locomotion>(stalker).map(|l| l.gait);
        assert_eq!(gait, Some(Gait::Idle), "the respawn ran");
        let motion = app.world().get::<Locomotion>(stalker).expect("motion");
        assert!(motion.pickup.is_none(), "loading clears pending reach");
        assert_eq!(motion.action, AvatarAction::Free);
        assert!(app.world().resource::<Chapter>().done());
        assert_eq!(app.world().resource::<Discoveries>().0, [3, 9, 12].into());
        assert_eq!(app.world().resource::<WorldClock>().hours(), 31.25);
        assert_eq!(
            *app.world().resource::<State<InGamePhase>>().get(),
            InGamePhase::Running
        );
        assert!(!app.world().contains_resource::<SavedProgress>());
    }
}
