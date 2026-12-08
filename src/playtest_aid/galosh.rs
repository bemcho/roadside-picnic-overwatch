//! `--place galosh <x> <z>`: the real Chapter 1 galosh put down where a walk
//! needs it, **standing** (its keel on the ground, as it settles when still,
//! not at its flying altitude), with the stalker seated aboard as if F had
//! been pressed, so a walk that must show the galosh on an anomaly is one step
//! instead of a drive through the Zone. Native only, off the shipping path:
//! nothing here runs without the flag.
//!
//! The fixture is not the run's progress: a galosh it stages turns the run's
//! saves off (`save::SavesOff`), so a direct run with the player's own save
//! folder never autosaves or F12-saves it.
//!
//! Staged after a load has settled (`playtest_aid::add_after_the_load`, only in
//! `AppState::InGame` and only while the game runs, `InGamePhase::Running`,
//! as the story's re-berth does): the save's galosh is re-berthed by the story
//! on the Update after `save::restore_progress`, and a galosh moved before that
//! goes back. It also waits while a `save::SavedProgress` is pending, so a
//! restore that could not finish (it returns early) does not let the fixture
//! burn its frames; a pause spends none of them either, since the re-berthing
//! is suspended while paused.
//!
//! Boarding in an unfinished Chapter 1 fires the story's Outbound step and its
//! cut scene a frame or two later; a walk that boards should put
//! `chapter1 done` in its scratch save (`--extra 'chapter1 done|finished 1'`)
//! or wait the cut scene out. The camera is not turned onto the galosh as a
//! real boarding does: the camera's yaw assist is `player::vehicle`'s own, so
//! the walk frames the galosh with its own drag.

use bevy::prelude::*;

use crate::player::vehicle::{Driving, Seat, grounded_idle};
use crate::player::{DECK, Dying, Locomotion, Player};
use crate::playtest_aid::{Aid, PlaceKind};
use crate::save::SavedProgress;
use crate::states::CutScene;
use crate::story::ChapterGalosh;
use crate::world::Terrain;

/// Frames to wait after a load before the fixture is staged: the restore runs
/// in PostUpdate, and the story re-berths its galosh on the Update that
/// follows, so a fixture staged sooner is undone.
const SETTLE_FRAMES: u8 = 3;

/// The staging is done: the fixture is laid once, and a refusal is final too,
/// so a walk's log gets one line and not one per frame.
const STAGED: u8 = u8::MAX;

/// The load being restored and the run's scene, as the fixture reads them: a
/// load withholds staging, and a dying stalker or a cut scene refuses it. The
/// game's own phase is the run condition (`add_after_the_load`), so a paused
/// or dead frame never reaches it.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Staging<'w> {
    saved: Option<Res<'w, SavedProgress>>,
    scene: Option<Res<'w, State<CutScene>>>,
}

/// The stalker, aboard or not. `Without<ChapterGalosh>` keeps it disjoint from
/// [`Berth`]: both want the same `Transform`, and Bevy rejects a system whose
/// two queries could reach one entity.
type Seatable<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Transform,
        &'static mut Locomotion,
        &'static mut Visibility,
        Option<&'static Dying>,
    ),
    (With<Player>, Without<ChapterGalosh>),
>;

/// The chapter's galosh, berthed or already flown, and its seat.
type Berth<'w, 's> = Query<
    'w,
    's,
    (Entity, &'static mut Transform, &'static mut Seat),
    (With<ChapterGalosh>, Without<Player>),
>;

/// The `--place galosh` fixture: the galosh at (x, z), standing, with the
/// stalker aboard at its deck. Where the galosh cannot be put down (the story
/// has not spawned it yet) or the stalker cannot be seated (dying, in a cut
/// scene), it logs why and leaves the game alone.
pub(super) fn place_galosh(
    mut commands: Commands,
    aid: Res<Aid>,
    staging: Staging,
    terrain: Res<Terrain>,
    mut progress: Local<u8>,
    mut galoshes: Berth,
    mut players: Seatable,
) {
    let Some(placement) = aid
        .places
        .iter()
        .find(|place| place.kind == PlaceKind::Galosh)
    else {
        return;
    };
    if *progress == STAGED {
        return;
    }
    // A load is due or could not finish (`restore_progress` returns early and
    // leaves `SavedProgress` in place): stage nothing from the world it is
    // about to replace, and start the wait over when it has.
    if staging.saved.is_some() {
        *progress = 0;
        return;
    }
    *progress = progress.saturating_add(1);
    if *progress < SETTLE_FRAMES {
        return;
    }
    *progress = STAGED;
    let Ok((galosh_entity, mut hull, mut seat)) = galoshes.single_mut() else {
        error!(
            "Playtest aid: --place galosh: no Chapter 1 galosh to place (before its setup?); ignored"
        );
        return;
    };
    let Ok((player, mut feet, mut locomotion, mut visibility, dying)) = players.single_mut() else {
        error!("Playtest aid: --place galosh: no stalker to seat; ignored");
        return;
    };
    let dead = dying.is_some();
    let in_a_scene = staging
        .scene
        .as_ref()
        .is_some_and(|scene| *scene.get() != CutScene::Off);
    if dead || in_a_scene {
        error!(
            "Playtest aid: --place galosh: the stalker is {}; ignored",
            if dead { "dead" } else { "in a cut scene" }
        );
        return;
    }
    let at = placement.at;
    // The height the galosh already stands at over the ground it was berthed
    // on: the aid keeps the game's own settle height instead of copying it
    // (standing, not flying: `fly_galosh` re-derives it from the altitude).
    let lift = hull.translation.y - terrain.mesh_height_at(hull.translation.xz());
    let ground = terrain.mesh_height_at(at);
    hull.translation = at.extend(ground + lift).xzy();
    // Standing and still: the seat is open, so the walk's own F steps off.
    seat.open = true;
    feet.translation = hull.translation + Vec3::Y * DECK;
    *locomotion = grounded_idle();
    // Aboard, the platform carries them and the rig is not drawn walking.
    *visibility = Visibility::Hidden;
    commands.entity(player).insert(Driving(galosh_entity));
    info!("Playtest aid: galosh at {at} ({lift:.2} m over the ground), the stalker aboard");
}
