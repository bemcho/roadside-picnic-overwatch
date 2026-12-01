//! The autosave after danger: an anomaly passed close, the Perimeter
//! crossed, a chapter finished. A trigger the moment cannot take (the
//! stalker dead, a cut scene playing) is held until it can. A stalker put
//! somewhere (a respawn, a load) passed nothing on the way.

use std::collections::BTreeSet;

use bevy::prelude::*;

use crate::player::Player;
use crate::player::vehicle::Driving;
use crate::states::{AppState, CutScene, Expedition, InGamePhase};
use crate::story::Chapter;
use crate::world::in_zone;
use crate::zone::Anomaly;
#[cfg(test)]
use crate::zone::AnomalyKind;

/// An anomaly is passed close within this many radii of it...
const CLOSE_RADII: f32 = 2.0;
/// ...and left behind this far beyond its radius.
const CLEAR_METERS: f32 = 30.0;
/// Farther than this in one frame, the stalker was put there (a respawn, a
/// load) and the watch starts over. The fastest mover, the rescue
/// helicopter, covers about 11 m in the longest frame (250 ms).
const TELEPORT_METERS: f32 = 50.0;

/// What the danger watch remembers between frames, and whether it owes
/// the autosave a write.
#[derive(Resource, Default)]
pub(crate) struct Autosave {
    /// A trigger fired; the autosave writes once the moment allows.
    pub pending: bool,
    /// The anomalies passed close and not yet left behind, by index.
    near: BTreeSet<u16>,
    /// Which side of the Perimeter the stalker was on; none until looked.
    was_in_zone: Option<bool>,
    /// Where the stalker was last frame; none until looked.
    was_at: Option<Vec2>,
    /// Whether the chapter stood finished; none until looked.
    was_done: Option<bool>,
}

impl Autosave {
    /// Written: nothing owed until the next trigger.
    pub fn written(&mut self) {
        self.pending = false;
    }
}

pub(super) fn add_autosave_systems(app: &mut App) {
    app.init_resource::<Autosave>().add_systems(
        Update,
        watch_danger
            .run_if(in_state(AppState::InGame))
            .run_if(in_state(InGamePhase::Running)),
    );
}

/// Tracks the anomalies within `CLOSE_RADII` of the stalker in `near`, each
/// as (index, position, radius), until they are `CLEAR_METERS` beyond it.
/// True on the frame the last of them is left behind: a cluster passed in
/// one stretch counts once.
fn close_pass(
    near: &mut BTreeSet<u16>,
    stalker: Vec2,
    anomalies: impl Iterator<Item = (u16, Vec2, f32)>,
) -> bool {
    let held = !near.is_empty();
    for (index, at, radius) in anomalies {
        let distance = stalker.distance(at);
        if distance <= CLOSE_RADII * radius {
            near.insert(index);
        } else if distance > CLEAR_METERS + radius {
            near.remove(&index);
        }
    }
    held && near.is_empty()
}

/// True when `now` differs from the side last seen in `was`; the first
/// look only remembers it.
fn crossed(was: &mut Option<bool>, now: bool) -> bool {
    let changed = was.is_some_and(|was| was != now);
    *was = Some(now);
    changed
}

/// Whether a held trigger may write now: the stalker alive and no cut
/// scene playing.
pub(crate) fn autosave_allowed(autosave: &Autosave, phase: InGamePhase, scene: CutScene) -> bool {
    autosave.pending && phase != InGamePhase::Dead && scene == CutScene::Off
}

/// Sets `pending` on an anomaly passed close or the Perimeter crossed (not
/// while a chapter is under way: a save then restarts it), and on a
/// chapter finishing.
fn watch_danger(
    mut autosave: ResMut<Autosave>,
    stalkers: Query<(&Transform, Option<&Driving>), With<Player>>,
    driven: Query<&Transform, Without<Player>>,
    anomalies: Query<(&Anomaly, &Transform), Without<Player>>,
    chapter: Option<Res<Chapter>>,
    expedition: Option<Res<State<Expedition>>>,
) {
    let Ok((stalker, driving)) = stalkers.single() else {
        return;
    };
    let at = driving
        .and_then(|driving| driven.get(driving.0).ok())
        .unwrap_or(stalker)
        .translation
        .xz();
    let autosave = &mut *autosave;
    // By position rather than by the Respawn message: a load restores the
    // stalker in PostUpdate, after this has looked at where they were.
    if autosave
        .was_at
        .replace(at)
        .is_some_and(|was| was.distance(at) > TELEPORT_METERS)
    {
        autosave.near.clear();
        autosave.was_in_zone = None;
    }
    let passed = close_pass(
        &mut autosave.near,
        at,
        anomalies
            .iter()
            .map(|(anomaly, place)| (anomaly.index, place.translation.xz(), anomaly.radius)),
    );
    let crossed = crossed(&mut autosave.was_in_zone, in_zone(at));
    let under_way = chapter
        .as_ref()
        .is_some_and(|chapter| chapter.in_progress())
        || expedition.is_some_and(|state| *state.get() == Expedition::UnderWay);
    let done = chapter.as_ref().is_some_and(|chapter| chapter.done());
    let finished = autosave.was_done.replace(done) == Some(false) && done;
    if finished || ((passed || crossed) && !under_way) {
        autosave.pending = true;
    }
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;
    use crate::player::Respawn;
    use crate::story::Stage;

    #[test]
    fn passing_an_anomaly_closely_and_leaving_it_is_a_close_pass() {
        let mut near = BTreeSet::new();
        let anomaly = || [(7, Vec2::ZERO, 3.0)].into_iter();
        // Within twice its radius, then still near, then 30 m clear of it.
        assert!(!close_pass(&mut near, Vec2::new(5.0, 0.0), anomaly()));
        assert!(!close_pass(&mut near, Vec2::new(20.0, 0.0), anomaly()));
        assert!(close_pass(&mut near, Vec2::new(34.0, 0.0), anomaly()));
        assert!(!close_pass(&mut near, Vec2::new(40.0, 0.0), anomaly()));
    }

    #[test]
    fn a_cluster_counts_once() {
        let mut near = BTreeSet::new();
        let cluster = || [(1, Vec2::ZERO, 2.0), (2, Vec2::new(10.0, 0.0), 2.0)].into_iter();
        assert!(!close_pass(&mut near, Vec2::new(1.0, 0.0), cluster()));
        assert!(!close_pass(&mut near, Vec2::new(11.0, 0.0), cluster()));
        // Clear of the first, not yet of the second.
        assert!(!close_pass(&mut near, Vec2::new(35.0, 0.0), cluster()));
        assert!(close_pass(&mut near, Vec2::new(45.0, 0.0), cluster()));
    }

    #[test]
    fn staying_far_from_anomalies_is_no_pass() {
        let mut near = BTreeSet::new();
        let anomaly = || [(3, Vec2::ZERO, 4.5)].into_iter();
        for x in [9.5, 20.0, 40.0, 9.1] {
            assert!(!close_pass(&mut near, Vec2::new(x, 0.0), anomaly()));
        }
        assert!(near.is_empty());
    }

    #[test]
    fn crossing_the_perimeter_either_way_counts() {
        let mut was = None;
        assert!(!crossed(&mut was, false), "the first look is no crossing");
        assert!(!crossed(&mut was, false));
        assert!(crossed(&mut was, true), "into the Zone");
        assert!(!crossed(&mut was, true));
        assert!(crossed(&mut was, false), "back from the Zone");
    }

    #[test]
    fn a_blocked_trigger_is_held_until_allowed() {
        let mut autosave = Autosave {
            pending: true,
            ..default()
        };
        assert!(!autosave_allowed(
            &autosave,
            InGamePhase::Dead,
            CutScene::Off
        ));
        assert!(!autosave_allowed(
            &autosave,
            InGamePhase::Running,
            CutScene::Playing
        ));
        assert!(autosave_allowed(
            &autosave,
            InGamePhase::Running,
            CutScene::Off
        ));
        assert!(autosave_allowed(
            &autosave,
            InGamePhase::Paused,
            CutScene::Off
        ));
        autosave.pending = false;
        assert!(!autosave_allowed(
            &autosave,
            InGamePhase::Running,
            CutScene::Off
        ));
    }

    /// The watch in the Zone, the stalker at `at` and one anomaly of
    /// radius 4.5 at the origin.
    fn zone(at: Vec2) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<AppState>()
            .add_sub_state::<InGamePhase>()
            .add_message::<Respawn>()
            .init_resource::<Autosave>()
            .add_systems(Update, watch_danger);
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::InGame);
        app.world_mut()
            .spawn((Player::default(), Transform::from_xyz(at.x, 0.0, at.y)));
        app.world_mut().spawn((
            Anomaly::new(AnomalyKind::MosquitoBald, 0),
            Transform::default(),
        ));
        app.update();
        app
    }

    fn walk_to(app: &mut App, at: Vec2) {
        let mut stalkers = app
            .world_mut()
            .query_filtered::<&mut Transform, With<Player>>();
        for mut transform in stalkers.iter_mut(app.world_mut()) {
            transform.translation = Vec3::new(at.x, 0.0, at.y);
        }
        app.update();
    }

    fn pending(app: &App) -> bool {
        app.world().resource::<Autosave>().pending
    }

    #[test]
    fn a_close_pass_in_the_zone_sets_pending() {
        let mut app = zone(Vec2::new(-5.0, 0.0));
        walk_to(&mut app, Vec2::new(-50.0, 0.0));
        assert!(pending(&app));
    }

    #[test]
    fn no_danger_autosave_mid_chapter() {
        let mut app = zone(Vec2::new(-5.0, 0.0));
        let mut chapter = Chapter::starting(0.0);
        chapter.stage = Stage::Markers;
        app.insert_resource(chapter);
        walk_to(&mut app, Vec2::new(-50.0, 0.0));
        walk_to(&mut app, Vec2::new(500.0, 0.0));
        assert!(!pending(&app));
    }

    #[test]
    fn finishing_the_chapter_sets_pending() {
        let mut app = zone(Vec2::new(500.0, 0.0));
        let mut chapter = Chapter::starting(0.0);
        chapter.stage = Stage::Return;
        app.insert_resource(chapter);
        app.update();
        assert!(!pending(&app));
        app.world_mut().resource_mut::<Chapter>().stage = Stage::Done;
        app.update();
        assert!(pending(&app));
    }

    #[test]
    fn a_respawn_is_no_crossing() {
        let mut app = zone(Vec2::new(-500.0, 0.0));
        app.world_mut().write_message(Respawn);
        walk_to(&mut app, Vec2::new(840.0, -113.0));
        assert!(!pending(&app));
    }

    #[test]
    fn a_load_that_moves_the_stalker_after_the_watch_is_no_crossing() {
        // A load writes Respawn before Update but restores the stalker in
        // PostUpdate: the watch first sees them where they were.
        let mut app = zone(Vec2::new(840.0, -113.0));
        app.world_mut().write_message(Respawn);
        app.update();
        walk_to(&mut app, Vec2::new(-500.0, 0.0));
        walk_to(&mut app, Vec2::new(-505.0, 0.0));
        assert!(!pending(&app));
    }
}
