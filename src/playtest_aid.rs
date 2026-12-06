//! Playtest-only scene aid, so walks no script can stage by pointer still run:
//! `--place <kind> <x> <z>` (repeatable) puts one thing down in the Zone,
//! `--orders "x,z x,z ..."` queues world-coordinate waypoints for the stalker
//! as if Shift-clicked, and `--survey-all` surveys every cell of the map, so a
//! walk can judge the whole sheet's paper, its covers and its own painted
//! marks by eye; that flag also turns the run's saves off, so the survey a
//! fixture filled can never reach a save file. Native only, like
//! `--dump-colliders`; without the flags the plugin adds nothing.
//!
//! Kinds: `mutt` and `machine` are lured to the nearest anomaly and enter it,
//! so it judges them and keeps their bodies (`zone::remains`); `gun-lock` is a
//! Mutt standing still, for a Perimeter gun to lock (put it in the guns' sight,
//! within 400 m of the wall); `galosh` moves the real Chapter 1 galosh to
//! (x, z) and seats the stalker aboard, as if F had been pressed, so a walk
//! that must show the galosh on an anomaly is one step and not a drive there.
//! A malformed flag is logged and ignored. `--stage-knockdown` enables opt-in
//! staged impacts on the normal avatar.
//!
//! The fixtures that a save's load would undo are staged after it
//! (`add_after_the_load`): `save::restore_progress` puts the save's stalker
//! back in PostUpdate, and the story re-berths its galosh on the next Update;
//! an order planned before them is planned from the hangar spawn the load is
//! about to replace, and walks the stalker home instead of to its waypoint.

mod galosh;
mod knockdown;
mod natural_impact;

use bevy::prelude::*;

use crate::player::{Player, ScriptedOrders, effort::CarryLoad, move_player, scripted_orders};
use crate::save::{RestoreProgress, SavesOff};
use crate::states::AppState;
use crate::world::{Explored, placing};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceKind {
    Mutt,
    Machine,
    GunLock,
    Galosh,
}

impl PlaceKind {
    fn parse(word: &str) -> Option<Self> {
        match word {
            "mutt" => Some(Self::Mutt),
            "machine" => Some(Self::Machine),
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
        Ok(aid)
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
        return Err("--place needs <mutt|machine|gun-lock|galosh> <x> <z>".into());
    };
    let kind = PlaceKind::parse(kind)
        .ok_or_else(|| format!("--place: '{kind}' is not mutt, machine, gun-lock or galosh"))?;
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
            // The survey is a fixture, not the run's progress: nothing it
            // fills reaches a save file (`save::SavesOff` gates every writer).
            info!("--survey-all: saves are off");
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
fn add_after_the_load(app: &mut App) {
    app.add_systems(
        PostUpdate,
        galosh::place_galosh.after(crate::save::RestoreProgress),
    )
    .add_systems(PostUpdate, scripted_orders().after(galosh::place_galosh));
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

    /// The bug this pins: `--orders` was queued in Update, before
    /// `save::restore_progress` (PostUpdate) put the save's stalker back, so
    /// the leg was planned from the hangar spawn and the walk walked home
    /// (`rpq walk -x 620 -z 92 --orders 605.5,92` ended at X 840 Z -108). The
    /// probe below records whether an order exists while the load restores.
    #[test]
    fn the_waypoints_wait_for_the_load_to_put_the_stalker_back() {
        use crate::player::{MoveOrder, Player};
        use crate::world::Terrain;

        #[derive(Resource, Default)]
        struct Probe(Vec<bool>);

        let mut app = aid_app();
        app.insert_resource(Terrain::new())
            .insert_resource(ScriptedOrders::new(vec![Vec2::new(605.5, 92.0)]))
            .insert_resource(Probe::default());
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::from_xyz(840.0, 1.0, -108.0)))
            .id();
        // The load, as `save::restore_progress` is registered: the same
        // schedule and set, putting the save's own spot back.
        app.add_systems(
            PostUpdate,
            (|mut probe: ResMut<Probe>, orders: Query<&MoveOrder>| {
                probe.0.push(orders.iter().any(MoveOrder::has_waypoints));
            })
            .in_set(crate::save::RestoreProgress),
        );
        // The plugin's own registration: the test cannot drift from it.
        add_after_the_load(&mut app);
        app.update();
        assert_eq!(
            app.world().resource::<Probe>().0,
            [false],
            "no order may be planned before the load puts the stalker back"
        );
        assert!(
            app.world()
                .get::<MoveOrder>(player)
                .is_some_and(MoveOrder::has_waypoints),
            "and the waypoint is given once the load has"
        );
    }

    /// `--place galosh` moves the real Chapter 1 galosh and seats the stalker
    /// aboard, so a walk can stand it on an anomaly instead of driving there.
    #[test]
    fn a_placed_galosh_moves_and_seats_the_stalker() {
        use crate::player::vehicle::{Driving, Seat};
        use crate::player::{DECK, Galosh, Locomotion, Player};
        use crate::story::{BERTH, ChapterGalosh};
        use crate::world::Terrain;

        let at = Vec2::new(252.0, -88.8);
        let mut app = aid_app();
        app.insert_resource(Terrain::new()).insert_resource(Aid {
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
