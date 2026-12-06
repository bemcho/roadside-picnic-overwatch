//! Playtest-only scene aid, so walks no script can stage by pointer still run:
//! `--place <kind> <x> <z>` (repeatable) puts one thing down in the Zone,
//! `--orders "x,z x,z ..."` queues world-coordinate waypoints for the stalker
//! as if Shift-clicked, and `--survey-all` surveys every cell of the map, so a
//! walk can judge the whole sheet's paper, its covers and its own painted
//! marks by eye. The fixtures that fill or stage such a thing turn the run's
//! saves off, so none of it can reach a save file. Native only, like
//! `--dump-colliders`; without the flags the plugin adds nothing.
//!
//! Kinds: `mutt` and `machine` are lured to the nearest anomaly and enter it,
//! so it judges them and keeps their bodies (`zone::remains`); `machine-march`
//! starts an ordinary eastbound machine (saves off) to show its avoidance; `gun-lock` is a
//! Mutt standing still, for a Perimeter gun to lock (put it in the guns' sight,
//! within 400 m of the wall); `galosh` moves the real Chapter 1 galosh to
//! (x, z) **standing** (not at its flying altitude) and seats the stalker
//! aboard, as if F had been pressed, so a walk that must show the galosh on an
//! anomaly is one step and not a drive there. `--orders` cannot ride with
//! `--place galosh`: boarding drops the stalker's order, so the refusal names
//! it. A malformed flag is logged and ignored. `--stage-knockdown` enables
//! opt-in staged impacts on the normal avatar.
//!
//! The fixtures that a save's load would undo are staged after it
//! (`add_after_the_load`), in `AppState::InGame` and only while no
//! `save::SavedProgress` is pending: `save::restore_progress` puts the save's
//! stalker back in PostUpdate (and leaves `SavedProgress` in place when it
//! cannot finish), and the story re-berths its galosh on the next Update. An
//! order planned before them is planned from the hangar spawn the load is
//! about to replace, and walks the stalker home instead of to its waypoint.
//!
//! What a fixture fills or stages is not the run's progress: `--survey-all`
//! and `--place galosh` insert `save::SavesOff`, so no writer (the autosave, an
//! F5 slot, F12) saves it.

mod galosh;
mod knockdown;
mod natural_impact;

use bevy::prelude::*;

use crate::player::{Player, ScriptedOrders, effort::CarryLoad, move_player, scripted_orders};
use crate::save::{RestoreProgress, SavedProgress, SavesOff};
use crate::states::{AppState, InGamePhase};
use crate::world::{Explored, placing};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Mutt,
    Machine,
    MachineMarch,
    GunLock,
    Galosh,
}

impl PlaceKind {
    fn parse(word: &str) -> Option<Self> {
        match word {
            "mutt" => Some(Self::Mutt),
            "machine" => Some(Self::Machine),
            "machine-march" => Some(Self::MachineMarch),
            "gun-lock" => Some(Self::GunLock),
            "galosh" => Some(Self::Galosh),
            _ => None,
        }
    }
}

/// One `--place`: what, and where (world x, z).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    pub kind: PlaceKind,
    pub at: Vec2,
}

/// What the flags asked for.
#[derive(Resource, Clone, Debug, Default, PartialEq)]
pub struct Aid {
    pub places: Vec<Placement>,
    pub orders: Vec<Vec2>,
    /// `--survey-all`: every map cell surveyed.
    pub survey_all: bool,
    pub carry_load: Option<f32>,
    pub stage_knockdown: bool,
    pub stage_natural_impact: bool,
}

impl Aid {
    /// Reads `--place` and `--orders` out of `args`, ignoring other arguments.
    /// The first malformed one is an error naming it.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Self, String> {
        let mut aid = Self::default();
        let mut args = args.into_iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--place" => {
                    let words: Vec<_> = args.by_ref().take(3).collect();
                    aid.places.push(place(&words)?);
                }
                "--orders" => {
                    let list = args.next().ok_or("--orders needs \"x,z x,z ...\"")?;
                    for pair in list.split_whitespace() {
                        aid.orders.push(
                            point(pair).ok_or_else(|| {
                                format!("--orders: '{pair}' is not x,z in meters")
                            })?,
                        );
                    }
                }
                "--carry-load" => {
                    let value = args.next().ok_or("--carry-load needs 0..1")?;
                    aid.carry_load = Some(
                        value
                            .parse::<f32>()
                            .ok()
                            .filter(|v| (0.0..=1.0).contains(v))
                            .ok_or("--carry-load needs a finite value in 0..1")?,
                    );
                }
                "--stage-knockdown" => aid.stage_knockdown = true,
                "--stage-natural-impact" => aid.stage_natural_impact = true,
                "--survey-all" => aid.survey_all = true,
                _ => {}
            }
        }
        // Boarding the galosh drops the stalker's order
        // (`player/orders.rs` `sync_order_markers` cancels it on the frame the
        // `Driving` appears), so a route asked for with it would be lost.
        if aid.stages_galosh() && !aid.orders.is_empty() {
            return Err(
                "--orders cannot ride with --place galosh: boarding the galosh drops the \
                 stalker's order, so the waypoints would be lost"
                    .into(),
            );
        }
        Ok(aid)
    }

    /// `--place galosh`: this run stages the galosh fixture.
    fn stages_galosh(&self) -> bool {
        self.places
            .iter()
            .any(|place| place.kind == PlaceKind::Galosh)
    }

    /// Whether the run's saves must stay off: what a fixture fills or stages is
    /// not the run's progress, so no writer may save it (`save::SavesOff`).
    fn turns_saves_off(&self) -> bool {
        self.survey_all
            || self.stages_galosh()
            || self
                .places
                .iter()
                .any(|place| place.kind == PlaceKind::MachineMarch)
    }

    fn is_empty(&self) -> bool {
        self.places.is_empty()
            && self.orders.is_empty()
            && !self.survey_all
            && self.carry_load.is_none()
            && !self.stage_knockdown
            && !self.stage_natural_impact
    }
}

fn place(words: &[String]) -> Result<Placement, String> {
    let [kind, x, z] = words else {
        return Err("--place needs <mutt|machine|machine-march|gun-lock|galosh> <x> <z>".into());
    };
    let kind = PlaceKind::parse(kind).ok_or_else(|| {
        format!("--place: '{kind}' is not mutt, machine, machine-march, gun-lock or galosh")
    })?;
    let at = point(&format!("{x},{z}"))
        .ok_or_else(|| format!("--place: '{x} {z}' is not a position in meters"))?;
    Ok(Placement { kind, at })
}

/// `x,z` as two finite numbers.
fn point(pair: &str) -> Option<Vec2> {
    let (x, z) = pair.split_once(',')?;
    let at = Vec2::new(x.trim().parse().ok()?, z.trim().parse().ok()?);
    at.is_finite().then_some(at)
}

/// A development fixture, not an inventory provider or a saved field.
fn apply_carry_load(
    mut commands: Commands,
    aid: Res<Aid>,
    players: Query<Entity, (With<Player>, Without<CarryLoad>)>,
) {
    let Some(load) = aid.carry_load else {
        return;
    };
    for player in &players {
        commands.entity(player).insert(CarryLoad(load));
        info!("Playtest aid: carry load {load}");
    }
}

/// Every map cell surveyed (`--survey-all`), so a walk sees the whole sheet:
/// the smoke lifts from it, and its own painted marks and the covers left over
/// the Zone sites can be judged by eye. The site covers follow `SitesFound`,
/// which this never writes, so the sites the stalker has not come near stay
/// covered, as the map shows until they walk there.
fn survey_all_cells(explored: Option<ResMut<Explored>>) {
    let Some(mut explored) = explored else {
        return;
    };
    if explored.cells().all(|seen| seen) {
        return;
    }
    explored.survey_all();
}

/// The fill as the plugin registers it, and as its schedule test registers it:
/// after a load has put the save's survey back (`RestoreProgress`), and again
/// whenever a load in place replaces it. One `run_if` for the survey and the
/// change: Bevy evaluates every condition without short-circuiting, so
/// `resource_exists` and `resource_changed` side by side would still panic on
/// `resource_changed` while the game is Loading and the survey does not exist,
/// which is what `resource_exists_and_changed` alone avoids.
fn add_survey_all_systems(app: &mut App) {
    app.add_systems(
        PostUpdate,
        survey_all_cells
            .after(RestoreProgress)
            .run_if(in_state(AppState::InGame))
            .run_if(resource_exists_and_changed::<Explored>),
    );
}

pub struct PlaytestAidPlugin;

impl Plugin for PlaytestAidPlugin {
    fn build(&self, app: &mut App) {
        if std::env::args().any(|arg| arg == "--agent-playtest") {
            info!("Agent playtest quit shortcut: F12");
            app.add_systems(Update, agent_quit.run_if(in_state(AppState::InGame)));
        }
        let aid = match Aid::parse(std::env::args().skip(1)) {
            Ok(aid) => aid,
            Err(reason) => {
                error!("Playtest aid off: {reason}");
                return;
            }
        };
        if aid.is_empty() {
            return;
        }
        info!("Playtest aid: {aid:?}");
        if aid.stage_knockdown {
            knockdown::install(app);
        }
        if aid.stage_natural_impact {
            natural_impact::install(app);
        }
        if aid.survey_all {
            // Filled after a load has put the save's survey back
            // (`save::restore_progress`, PostUpdate), so `--continue`'s load
            // cannot undo it, and again whenever `Explored` is replaced by a
            // load in place: the stalker's own surveying only ever adds cells.
            add_survey_all_systems(app);
        }
        if aid.turns_saves_off() {
            // A fixture is not the run's progress: nothing it fills or stages
            // reaches a save file (`save::SavesOff` gates every writer), so a
            // direct run in the player's own save folder neither autosaves nor
            // F12-saves a surveyed map or a staged galosh.
            info!("Playtest aid: saves are off (a staged fixture is not this run's progress)");
            app.insert_resource(SavesOff);
        }
        app.insert_resource(ScriptedOrders::new(aid.orders.clone()))
            .insert_resource(aid)
            .add_systems(
                Update,
                (placing(), apply_carry_load.before(move_player))
                    .run_if(in_state(AppState::InGame)),
            );
        add_after_the_load(app);
    }
}

/// The fixtures a save's load would undo, registered after it: the waypoints
/// of `--orders` are planned from where the save puts the stalker, and the
/// `--place galosh` fixture is staged once the story has re-berthed its galosh
/// (`story::berth_on_restore`, the Update after `save::restore_progress`).
/// Staged sooner, the order came from the hangar spawn the load replaced (the
/// walk then walked home instead of to its waypoint) and the galosh went back
/// to its berth.
///
/// Both wait for the load to finish: `save::SavedProgress` is removed as the
/// restore completes and stays when `restore_progress` returns early because
/// the game cannot take the save yet. Both also run only in `AppState::InGame`
/// (as the other aids do): registered without it, the galosh fixture burned
/// its settle frames while the game was still `Loading` and then refused for
/// the rest of the run. The galosh fixture counts its settle frames only where
/// the game runs (`InGamePhase::Running`, as the story's re-berth does): a
/// pause must not spend the wait while that re-berthing is suspended.
fn add_after_the_load(app: &mut App) {
    app.add_systems(
        PostUpdate,
        galosh::place_galosh
            .after(RestoreProgress)
            .run_if(in_state(AppState::InGame))
            .run_if(in_state(InGamePhase::Running)),
    )
    .add_systems(
        PostUpdate,
        scripted_orders()
            .after(galosh::place_galosh)
            .run_if(in_state(AppState::InGame))
            .run_if(not(resource_exists::<SavedProgress>)),
    );
}

fn agent_quit(
    mut keyboard: MessageReader<bevy::input::keyboard::KeyboardInput>,
    mut exits: MessageWriter<AppExit>,
) {
    // Listen to the hardware events so a map note can still consume normal gameplay keys.
    if keyboard
        .read()
        .any(|key| key.key_code == KeyCode::F12 && key.state.is_pressed() && !key.repeat)
    {
        exits.write(AppExit::Success);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::SitesFound;

    fn parse(args: &[&str]) -> Result<Aid, String> {
        Aid::parse(args.iter().map(|arg| arg.to_string()))
    }

    #[test]
    fn the_aid_is_absent_without_flags() {
        assert!(parse(&[]).expect("no flags").is_empty());
        assert!(
            parse(&["--continue", "--vram", "6"])
                .expect("other flags")
                .is_empty()
        );
    }

    #[test]
    fn a_place_names_a_kind_and_a_position() {
        let aid = parse(&["--place", "mutt", "-17.5", "11"]).expect("valid");
        assert_eq!(
            aid.places,
            [Placement {
                kind: PlaceKind::Mutt,
                at: Vec2::new(-17.5, 11.0)
            }]
        );
        // The galosh is staged alike; the walk's own F steps the stalker off.
        let aid = parse(&["--place", "galosh", "252", "-88.8"]).expect("valid");
        assert_eq!(
            aid.places,
            [Placement {
                kind: PlaceKind::Galosh,
                at: Vec2::new(252.0, -88.8)
            }]
        );
    }

    /// An app with the states the aid's systems ask for, in the Zone.
    fn aid_app() -> App {
        use bevy::state::app::StatesPlugin;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<AppState>()
            .add_sub_state::<crate::states::InGamePhase>();
        let mut next = app.world_mut().resource_mut::<NextState<AppState>>();
        next.set(AppState::InGame);
        app.update();
        app
    }

    /// The bug this pins: `--orders` was planned before `save::restore_progress`
    /// (PostUpdate) put the save's stalker back, so the leg came from the
    /// hangar spawn the load replaced (`pwq walk -x 620 -z 92 --orders
    /// 605.5,92` walked off toward the hangar instead). The probe here walks
    /// one frame of the real `move_player` and reads the pace the plan asked
    /// for: `MoveOrder::give` makes any leg past 9 m a run, so a waypoint 6.5 m
    /// from the restored spot is walked and the same waypoint 311 m from the
    /// hangar spawn is run. The waypoint is chosen for that alone; the order's
    /// own waypoints are private to `player`.
    #[test]
    fn the_waypoints_are_planned_from_where_the_load_put_the_stalker() {
        use std::time::Duration;

        use crate::player::{Gait, Locomotion, MoveOrder, Player, move_player};
        use crate::world::Terrain;

        let saved = Vec2::new(620.0, 92.0);
        let hangar = Vec2::new(840.0, -108.0);
        let waypoint = Vec2::new(613.5, 92.0);

        let mut app = aid_app();
        app.insert_resource(Terrain::new())
            // Everything `add_after_the_load` registers reads these: the galosh
            // fixture its `Aid`, the scripted orders their waypoints.
            .insert_resource(Aid::default())
            .insert_resource(ScriptedOrders::new(vec![waypoint]))
            .insert_resource(ButtonInput::<KeyCode>::default());
        let terrain = app.world().resource::<Terrain>();
        let (spawn_ground, saved_ground) = (
            terrain.mesh_height_at(hangar),
            terrain.mesh_height_at(saved),
        );
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                crate::player::vehicle::grounded_idle(),
                Transform::from_xyz(hangar.x, spawn_ground, hangar.y),
            ))
            .id();
        // The load, as `save::restore_progress` is registered: the same
        // schedule and set, putting the save's own spot back.
        app.add_systems(
            PostUpdate,
            (move |mut stalkers: Query<&mut Transform, With<Player>>| {
                if let Ok(mut feet) = stalkers.single_mut() {
                    feet.translation = Vec3::new(saved.x, saved_ground, saved.y);
                }
            })
            .in_set(crate::save::RestoreProgress),
        );
        // The plugin's own registration: the test cannot drift from it.
        add_after_the_load(&mut app);
        app.update();
        assert!(
            app.world()
                .get::<MoveOrder>(player)
                .is_some_and(MoveOrder::has_waypoints),
            "the waypoint is given once the load has put the stalker back"
        );
        // One frame of the walker: a short leg is walked, a 311 m one run.
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_millis(100));
        app.world_mut()
            .run_system_cached(move_player)
            .expect("the stalker walks");
        assert_eq!(
            app.world()
                .get::<Locomotion>(player)
                .expect("locomotion")
                .gait,
            Gait::Walk,
            "the leg was planned from the restored spot, not the hangar spawn"
        );
        let feet = app
            .world()
            .get::<Transform>(player)
            .expect("the stalker")
            .translation;
        assert!(
            feet.xz().distance(saved) > 0.01,
            "and the order sets it moving: {feet}"
        );
    }

    /// `restore_progress` returns early when the game cannot take the save
    /// (no survey, clock, stalker or car), leaving `SavedProgress` behind: the
    /// waypoints must stay queued for the restore that does finish, and not be
    /// spent on the world it was about to replace.
    #[test]
    fn the_waypoints_wait_while_a_save_is_still_pending() {
        use crate::player::{MoveOrder, Player};
        use crate::save::SavedProgress;
        use crate::world::Terrain;

        let mut app = aid_app();
        app.insert_resource(Terrain::new())
            .insert_resource(Aid::default())
            // Short enough to route anywhere the ground is clear; this test
            // reads whether the waypoint is given, not where the leg goes.
            .insert_resource(ScriptedOrders::new(vec![Vec2::new(832.0, -108.0)]))
            .insert_resource(SavedProgress(crate::save::progress_sample()));
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::from_xyz(840.0, 1.0, -108.0)))
            .id();
        add_after_the_load(&mut app);
        for _ in 0..3 {
            app.update();
        }
        assert!(
            !app.world()
                .get::<MoveOrder>(player)
                .is_some_and(MoveOrder::has_waypoints),
            "a pending save withholds the waypoints"
        );
        // The restore that does finish removes it, and the waypoints follow.
        app.world_mut().remove_resource::<SavedProgress>();
        app.update();
        assert!(
            app.world()
                .get::<MoveOrder>(player)
                .is_some_and(MoveOrder::has_waypoints),
            "and they are given once the load has"
        );
    }

    /// `--place galosh` moves the real Chapter 1 galosh and seats the stalker
    /// aboard, so a walk can stand it on an anomaly instead of driving there.
    #[test]
    fn a_placed_galosh_moves_and_seats_the_stalker() {
        use std::time::Duration;

        use crate::player::vehicle::{Driving, Seat};
        use crate::player::{DECK, Galosh, Locomotion, Player, fly_galosh};
        use crate::story::{BERTH, ChapterGalosh};
        use crate::world::Terrain;

        let at = Vec2::new(252.0, -88.8);
        let mut app = aid_app();
        app.insert_resource(Terrain::new())
            // Everything `add_after_the_load` registers reads these: the galosh
            // fixture its `Aid`, the scripted orders their waypoints (none
            // here), and the flight update below its keys.
            .insert_resource(ScriptedOrders::new(Vec::new()))
            .insert_resource(ButtonInput::<KeyCode>::default())
            .insert_resource(Aid {
                places: vec![Placement {
                    kind: PlaceKind::Galosh,
                    at,
                }],
                ..default()
            });
        let ground = app.world().resource::<Terrain>().mesh_height_at(BERTH);
        let galosh = app
            .world_mut()
            .spawn((
                ChapterGalosh,
                Galosh::default(),
                Seat::new(Vec2::new(1.0, 3.5), DECK),
                Transform::from_xyz(BERTH.x, ground + 0.6, BERTH.y),
            ))
            .id();
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Locomotion::default(),
                Visibility::Inherited,
                Transform::from_xyz(840.0, ground, -108.0),
            ))
            .id();
        // The plugin's own registration: the test cannot drift from it.
        add_after_the_load(&mut app);
        for _ in 0..4 {
            app.update();
        }
        let hull = app
            .world()
            .get::<Transform>(galosh)
            .expect("the galosh stands")
            .translation;
        assert!(
            (hull.x - at.x).abs() < 0.01 && (hull.z - at.y).abs() < 0.01,
            "the galosh stands where asked: {hull}"
        );
        let there = app.world().resource::<Terrain>().mesh_height_at(at);
        assert!(
            (hull.y - (there + 0.6)).abs() < 0.05,
            "at the height it stood at over the ground: {hull} over {there}"
        );
        assert_eq!(
            app.world().get::<Driving>(player).map(|driving| driving.0),
            Some(galosh),
            "the stalker is aboard"
        );
        let feet = app
            .world()
            .get::<Transform>(player)
            .expect("the stalker")
            .translation;
        assert!(
            (feet.y - (hull.y + DECK)).abs() < 1e-3,
            "on its deck: {feet} over {hull}"
        );
        assert_eq!(
            app.world().get::<Visibility>(player),
            Some(&Visibility::Hidden),
            "aboard, the rig is not drawn walking"
        );
        // The next frame is the galosh's own: `fly_galosh` re-derives its pose
        // from its altitude, so the staging has to survive it. (The story's
        // re-berth, `story::berth_on_restore`, is private and not in this app;
        // the fixture's `SETTLE_FRAMES` wait is what the walk proves.)
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs(1));
        app.world_mut()
            .run_system_cached(fly_galosh)
            .expect("the galosh flies");
        let flown = app
            .world()
            .get::<Transform>(galosh)
            .expect("the galosh stands")
            .translation;
        assert!(
            (flown.x - at.x).abs() < 0.01 && (flown.z - at.y).abs() < 0.01,
            "still where asked after a frame of its own: {flown}"
        );
        assert_eq!(
            app.world().get::<Driving>(player).map(|driving| driving.0),
            Some(galosh),
            "and the stalker still aboard"
        );
        let seat = app
            .world()
            .get::<Transform>(player)
            .expect("the stalker")
            .translation;
        assert!(
            (seat.y - (flown.y + DECK)).abs() < 1e-3,
            "seated on the deck the flight update put it at: {seat} over {flown}"
        );
    }

    /// The fixture's settle wait counts frames where the game runs, as the
    /// story's re-berth does (`InGamePhase::Running`): a pause right after
    /// entering the Zone must not spend the wait while the re-berthing is
    /// suspended and leave the galosh berthed back under the staged one.
    #[test]
    fn paused_frames_do_not_spend_the_galosh_settle_wait() {
        use crate::player::vehicle::{Driving, Seat};
        use crate::player::{DECK, Galosh, Locomotion, Player};
        use crate::states::InGamePhase;
        use crate::story::{BERTH, ChapterGalosh};
        use crate::world::Terrain;

        let at = Vec2::new(252.0, -88.8);
        let mut app = aid_app();
        app.insert_resource(Terrain::new())
            .insert_resource(ScriptedOrders::new(Vec::new()))
            .insert_resource(ButtonInput::<KeyCode>::default())
            .insert_resource(Aid {
                places: vec![Placement {
                    kind: PlaceKind::Galosh,
                    at,
                }],
                ..default()
            });
        let ground = app.world().resource::<Terrain>().mesh_height_at(BERTH);
        let galosh = app
            .world_mut()
            .spawn((
                ChapterGalosh,
                Galosh::default(),
                Seat::new(Vec2::new(1.0, 3.5), DECK),
                Transform::from_xyz(BERTH.x, ground + 0.6, BERTH.y),
            ))
            .id();
        let player = app
            .world_mut()
            .spawn((
                Player::default(),
                Locomotion::default(),
                Visibility::Inherited,
                Transform::from_xyz(840.0, ground, -108.0),
            ))
            .id();
        // The plugin's own registration: the test cannot drift from it.
        add_after_the_load(&mut app);
        // Ten paused frames are none of the three the wait asks for.
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Paused);
        for _ in 0..10 {
            app.update();
        }
        let berthed = app
            .world()
            .get::<Transform>(galosh)
            .expect("the galosh stands")
            .translation;
        assert!(
            (berthed.x - BERTH.x).abs() < 0.01 && (berthed.z - BERTH.y).abs() < 0.01,
            "paused frames spend none of the wait: still berthed at {berthed}"
        );
        assert!(
            app.world().get::<Driving>(player).is_none(),
            "and the stalker stays off a galosh that is not staged"
        );
        // Running again, the count starts at one: two frames are short of the
        // wait the ten paused ones would have finished on their own.
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Running);
        for _ in 0..2 {
            app.update();
        }
        let berthed = app
            .world()
            .get::<Transform>(galosh)
            .expect("the galosh stands")
            .translation;
        assert!(
            berthed.xz().distance(BERTH) < 0.01,
            "two running frames are short of the three-frame wait: {berthed}"
        );
        assert!(
            app.world().get::<Driving>(player).is_none(),
            "and the stalker is still off it"
        );
        app.update();
        let staged = app
            .world()
            .get::<Transform>(galosh)
            .expect("the galosh stands")
            .translation;
        assert!(
            staged.xz().distance(at) < 0.01,
            "the third running frame stages it where asked: {staged}"
        );
        assert_eq!(
            app.world().get::<Driving>(player).map(|driving| driving.0),
            Some(galosh),
            "with the stalker aboard"
        );
    }

    #[test]
    fn place_repeats_and_mixes_with_other_flags() {
        let aid = parse(&[
            "--continue",
            "--place",
            "machine",
            "1",
            "2",
            "--place",
            "gun-lock",
            "-300",
            "40",
            "--orders",
            "5,6 7.5,-8",
        ])
        .expect("valid");
        let kinds: Vec<_> = aid.places.iter().map(|place| place.kind).collect();
        assert_eq!(kinds, [PlaceKind::Machine, PlaceKind::GunLock]);
        assert_eq!(aid.orders, [Vec2::new(5.0, 6.0), Vec2::new(7.5, -8.0)]);
    }

    #[test]
    fn orders_keep_their_order_across_repeats() {
        let aid = parse(&["--orders", "1,1 2,2", "--orders", "3,3"]).expect("valid");
        assert_eq!(aid.orders, [Vec2::ONE, Vec2::splat(2.0), Vec2::splat(3.0)]);
    }

    /// Boarding the galosh drops the stalker's order (`player/orders.rs`
    /// `sync_order_markers` cancels it the frame `Driving` appears), so a route
    /// asked for with the fixture would be lost: the flag pair is refused.
    #[test]
    fn orders_are_refused_with_a_staged_galosh() {
        for args in [
            &["--place", "galosh", "252", "-88.8", "--orders", "5,6"][..],
            &["--orders", "5,6", "--place", "galosh", "252", "-88.8"],
        ] {
            let err = parse(args).expect_err("boarding drops the order");
            assert!(err.contains("--orders") && err.contains("galosh"), "{err}");
        }
        // Either alone is asked for.
        assert!(parse(&["--place", "galosh", "252", "-88.8"]).is_ok());
        assert!(parse(&["--orders", "5,6"]).is_ok());
    }

    /// What a fixture fills or stages is not the run's progress: the plugin
    /// inserts `save::SavesOff` for the survey and the staged galosh, so no
    /// writer (the autosave, an F5 slot, F12) saves it, even in the player's
    /// own save folder.
    #[test]
    fn a_staged_fixture_turns_the_saves_off() {
        assert!(parse(&["--survey-all"]).expect("opt-in").turns_saves_off());
        let galosh = parse(&["--place", "galosh", "252", "-88.8"]).expect("valid");
        assert!(galosh.turns_saves_off());
        let marcher = parse(&["--place", "machine-march", "-200", "10"]).expect("valid");
        assert_eq!(marcher.places[0].kind, PlaceKind::MachineMarch);
        assert!(marcher.turns_saves_off());
        assert!(
            !parse(&["--orders", "5,6"])
                .expect("valid")
                .turns_saves_off()
        );
    }

    #[test]
    fn avatar_effort_playtest_load_is_explicit_and_bounded() {
        assert_eq!(parse(&[]).expect("no flags").carry_load, None);
        for value in ["0", "0.5", "1"] {
            let aid = parse(&["--carry-load", value]).expect("normalized fixture");
            assert!(!aid.is_empty());
            assert_eq!(aid.carry_load, value.parse().ok());
        }
        for value in ["-0.1", "1.1", "nan", "inf"] {
            assert!(parse(&["--carry-load", value]).is_err());
        }
    }

    #[test]
    fn staged_knockdown_is_opt_in() {
        assert!(!parse(&[]).expect("no flags").stage_knockdown);
        let aid = parse(&["--stage-knockdown"]).expect("opt-in");
        assert!(aid.stage_knockdown);
        assert!(!aid.is_empty());
    }

    #[test]
    fn survey_all_is_a_bare_opt_in_flag() {
        let none = parse(&[]).expect("no flags");
        assert!(!none.survey_all);
        assert!(none.is_empty());
        let aid = parse(&["--continue", "--survey-all"]).expect("opt-in");
        assert!(aid.survey_all);
        assert!(!aid.is_empty());
        // A bare flag: it asks for no placements, waypoints or load fixture.
        assert!(aid.places.is_empty() && aid.orders.is_empty());
        assert_eq!(aid.carry_load, None);
    }

    #[test]
    fn the_survey_fills_every_cell_and_leaves_the_sites_found_alone() {
        let mut world = World::new();
        world.insert_resource(Explored::default());
        world.insert_resource(SitesFound::default());
        let covered = |world: &World| world.resource::<SitesFound>().covered().count();
        let untouched = covered(&world);
        assert!(untouched > 0, "a fresh game covers every Zone site");
        assert!(
            world.resource::<Explored>().cells().any(|seen| !seen),
            "a fresh game leaves the Zone unsurveyed"
        );
        world
            .run_system_cached(survey_all_cells)
            .expect("the aid surveys");
        assert!(world.resource::<Explored>().cells().all(|seen| seen));
        // The covers stay: the aid never derives `SitesFound` from the survey,
        // though a filled survey would uncover every site if it did.
        assert_eq!(covered(&world), untouched);
        assert!(
            SitesFound::surveyed(world.resource::<Explored>())
                .covered()
                .count()
                < untouched
        );
    }

    #[test]
    fn the_survey_fills_on_entering_the_zone_and_on_a_load_in_place() {
        use bevy::state::app::StatesPlugin;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_state::<AppState>()
            .insert_resource(Aid {
                survey_all: true,
                ..default()
            })
            .insert_resource(SitesFound::default());
        // The plugin's own registration: the test cannot drift from it.
        add_survey_all_systems(&mut app);
        // The startup regression: no `Explored` yet and the state not InGame.
        // Bevy runs every `run_if`, so the change condition must tolerate the
        // missing resource; two conditions (`resource_exists` and
        // `resource_changed`) panicked here.
        assert!(!app.world().contains_resource::<Explored>());
        assert_eq!(
            app.world().resource::<State<AppState>>().get(),
            &AppState::Loading
        );
        app.update();
        let covered = app.world().resource::<SitesFound>().covered().count();
        assert!(covered > 0, "a fresh game covers every Zone site");

        // Entering the Zone inserts the survey; the fill takes it whole.
        app.world_mut().insert_resource(Explored::default());
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::InGame);
        app.update();
        assert!(app.world().resource::<Explored>().cells().all(|seen| seen));
        assert_eq!(
            app.world().resource::<SitesFound>().covered().count(),
            covered,
            "the aid never uncovers a site"
        );

        // A load in place replaces the survey with the save's own, in the same
        // resource: a change, not an insert, so the fill runs again.
        *app.world_mut().resource_mut::<Explored>() = Explored::default();
        app.update();
        assert!(
            app.world().resource::<Explored>().cells().all(|seen| seen),
            "a load in place cannot undo the survey"
        );
        assert_eq!(
            app.world().resource::<SitesFound>().covered().count(),
            covered
        );
    }

    #[test]
    fn malformed_flags_are_errors_not_panics() {
        for args in [
            &["--place"][..],
            &["--place", "mutt"],
            &["--place", "mutt", "1"],
            &["--place", "dragon", "1", "2"],
            &["--place", "mutt", "one", "2"],
            &["--place", "mutt", "inf", "2"],
            &["--orders"],
            &["--orders", "1,2 3"],
            &["--orders", "a,b"],
            &["--orders", "1,nan"],
            &["--carry-load"],
        ] {
            assert!(parse(args).is_err(), "{args:?}");
        }
    }
}
