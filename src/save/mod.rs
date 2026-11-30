//! Saved progress: the ground the stalker has surveyed, the time of day and
//! where the stalker and their car stand, and the Institute's carrier once
//! they have taken it, the anomalies found and whether Chapter 1 is done.
//! It is saved on F5, every minute and
//! on quitting, and restored on entering the Zone; `--new` on the command line
//! starts afresh. The save is a small text file in the platform's data folder
//! (`progress_path`); the web build keeps none.

use bevy::prelude::*;

use crate::launch::LaunchOptions;
use crate::player::vehicle::{Carrier, Driving, Seat, Vehicle};
use crate::player::{Player, spawn_transform};
use crate::states::{AppState, InGamePhase};
use crate::story::Chapter;
use crate::world::{Explored, Slung, Terrain, WorldClock, drop_spot, landing_spot};
use crate::zone::Discoveries;

mod progress;
mod slots;

use progress::Progress;
use slots::Slot;

const AUTOSAVE_SECONDS: f32 = 60.0;

pub struct SavePlugin;

/// Sent when progress has been written, for the HUD to say so.
#[derive(Message)]
pub struct ProgressSaved;

impl Plugin for SavePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<ProgressSaved>()
            .add_systems(Startup, read_progress)
            .add_systems(
                Update,
                restore_progress
                    .run_if(in_state(AppState::InGame))
                    .run_if(resource_exists::<SavedProgress>),
            )
            .add_systems(
                Last,
                save_progress
                    .run_if(in_state(AppState::InGame))
                    .run_if(|launch: Res<LaunchOptions>| launch.keeps_progress())
                    .run_if(save_due),
            );
    }
}

/// Progress read at startup, waiting for the Zone to be spawned.
#[derive(Resource)]
pub(crate) struct SavedProgress(Progress);

fn read_progress(mut commands: Commands, launch: Res<LaunchOptions>) {
    if launch.new || !launch.keeps_progress() {
        return;
    }
    slots::migrate();
    if let Some(progress) = slots::newest() {
        commands.insert_resource(SavedProgress(progress));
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

/// The resources a save restores: the survey, the clock, the anomalies found
/// and the chapter.
type RestoredResources<'w> = (
    Option<ResMut<'w, Explored>>,
    Option<ResMut<'w, WorldClock>>,
    Option<ResMut<'w, Discoveries>>,
    Option<ResMut<'w, Chapter>>,
);

/// Puts the saved progress into the freshly spawned Zone.
fn restore_progress(
    mut commands: Commands,
    saved: Res<SavedProgress>,
    terrain: Res<Terrain>,
    (explored, clock, discoveries, chapter): RestoredResources,
    mut stalkers: Stalker,
    mut cars: Car,
    mut carriers: Carriers,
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
    if let (Some(left), Ok((mut carrier, mut pose))) = (progress.carrier, carriers.single_mut()) {
        carrier.leave(left, &mut pose, &terrain);
    }
    if let Some(mut discoveries) = discoveries {
        discoveries.0 = progress.found.iter().copied().collect();
    }
    if let (Some(mut chapter), true) = (chapter, progress.chapter_one) {
        *chapter = Chapter::finished();
    }
    commands.remove_resource::<SavedProgress>();
}

/// Whether to save this frame: on F5, every `AUTOSAVE_SECONDS` and when the
/// game quits, but not before a save read at startup has been restored.
fn save_due(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    mut exits: MessageReader<AppExit>,
    mut since: Local<f32>,
    pending: Option<Res<SavedProgress>>,
) -> bool {
    *since += time.delta_secs();
    let quitting = exits.read().count() > 0;
    let due = quitting || keys.just_pressed(KeyCode::F5) || *since >= AUTOSAVE_SECONDS;
    if due {
        *since = 0.0;
    }
    due && pending.is_none()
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
type SavedStalker<'w, 's> =
    Query<'w, 's, (&'static Transform, Option<&'static Driving>, Has<Slung>), With<Player>>;

/// The resources the save reads, as [`RestoredResources`] restores them.
type SavedResources<'w> = (
    Option<Res<'w, Explored>>,
    Option<Res<'w, WorldClock>>,
    Option<Res<'w, Discoveries>>,
    Option<Res<'w, Chapter>>,
);

fn save_progress(
    (terrain, phase): (Res<Terrain>, Option<Res<State<InGamePhase>>>),
    (explored, clock, discoveries, chapter): SavedResources,
    stalkers: SavedStalker,
    cars: Query<(&Transform, Has<Slung>), With<Vehicle>>,
    seats: Query<(&Transform, &Seat, Has<Slung>), Without<Player>>,
    carriers: Query<&Carrier>,
    mut saved: MessageWriter<ProgressSaved>,
) {
    let (Some(explored), Some(clock), Ok((stalker, driving, aboard)), Ok((car, slung))) =
        (explored, clock, stalkers.single(), cars.single())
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
    let dead = phase.is_some_and(|phase| *phase.get() == InGamePhase::Dead)
        || chapter
            .as_ref()
            .is_some_and(|chapter| chapter.in_progress());
    let stalker = match driving.and_then(|driving| seats.get(driving.0).ok()) {
        _ if dead => spawn_transform(&terrain).translation,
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
        finished: if chapter.is_some_and(|chapter| chapter.done()) {
            [1].into()
        } else {
            Default::default()
        },
        saved_at: now(),
        surveyed: explored.cells().collect(),
    };
    match slots::write(Slot::Autosave, &progress) {
        Ok(()) => {
            saved.write(ProgressSaved);
        }
        Err(error) => warn!("Could not save progress: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress() -> Progress {
        progress::sample()
    }

    #[test]
    fn restoring_moves_the_stalker_and_car_and_restores_the_survey() {
        let mut world = World::new();
        world.insert_resource(Terrain::new());
        world.insert_resource(Explored::default());
        world.insert_resource(WorldClock::default());
        world.insert_resource(Discoveries::default());
        world.insert_resource(Chapter::default());
        let stalker = world.spawn((Player::default(), Transform::default())).id();
        let car = world.spawn((Vehicle::default(), Transform::default())).id();
        let carrier = world.spawn((Carrier::new(), Transform::default())).id();
        let mut saved = progress();
        saved.surveyed[0] = true;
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
        assert!(world.resource::<Chapter>().done());
    }
}
