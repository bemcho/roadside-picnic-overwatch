//! A per-frame trace of every cut scene over one fixed world, to prove the
//! engine that takes over from `cutscene_legacy` shows what it showed. No
//! stored fixtures: both engines are run side by side.

use std::sync::LazyLock;
use std::time::Duration;

use bevy::prelude::*;
use bevy::render::view::ColorGrading;
use bevy::state::app::StatesPlugin;
use bevy::time::TimeUpdateStrategy;
use gt_cutscene::CutscenePlaying;

use crate::player::{Player, PlayerCamera, Respawn};
use crate::states::{AppState, CutScene, InGamePhase};
use crate::world::{Indoors, Terrain, ViewFocus, borscht, golden_sphere_spot};
use crate::zone::chapter_four::ramp_grinder;
use crate::zone::{barring_bald, garage, markers};

use super::cutscene::{self, Mark, Shot};
use super::cutscene_legacy as legacy;
use super::expedition::Leg;
use super::expedition::shots::{self as walk_shots, WalkCast};
use super::shots::{self, Cast};
use super::{BERTH, SHIMMER_MARKER, Stage};

/// The letterbox's global z index in both engines, which is how a trace
/// finds it.
const LETTERBOX_Z: i32 = 40;
/// One frame at 60 fps.
const FRAME: Duration = Duration::from_nanos(16_666_667);

/// One ground for every trace: its clones share the sampled tiles.
static GROUND: LazyLock<Terrain> = LazyLock::new(Terrain::new);

/// What a frame shows of a scene.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Row {
    pub camera: Transform,
    pub saturation: f32,
    pub exposure: f32,
    pub indoors: bool,
    pub focus: Vec3,
    pub letterbox: bool,
    pub card: f32,
    pub subtitle: (String, f32),
    pub card_text: (String, f32),
    pub hint: bool,
    /// `State<CutScene>` is `Playing`.
    pub playing: bool,
    /// The reel's clock, which the evening's set follows.
    pub elapsed: Option<f32>,
}

/// What a trace does to the scene as it plays, by frame.
#[derive(Clone, Copy, Debug)]
pub(super) enum Poke {
    None,
    SkipAt(usize),
    DieAt { dead: usize, respawn: usize },
}

pub(super) struct Cue {
    pub name: &'static str,
    pub shots: Vec<Shot>,
}

/// The galosh's speed along +X, so a mark has someone moving to follow.
#[derive(Resource)]
struct Cruise(f32);

#[derive(Component)]
struct Cruising;

fn cruise(
    time: Res<Time>,
    speed: Res<Cruise>,
    mut galoshes: Query<&mut Transform, With<Cruising>>,
) {
    for mut galosh in &mut galoshes {
        galosh.translation.x += speed.0 * time.delta_secs();
    }
}

fn actor(world: &mut World, at: Vec3) -> (Entity, Vec3) {
    (world.spawn(Transform::from_translation(at)).id(), at)
}

/// The camera, the view's focus and both chapters' casts.
pub(super) fn fixture(app: &mut App) -> (Cast, WalkCast) {
    let ground = |at: Vec2| at.extend(GROUND.mesh_height_at(at)).xzy();
    let (middle, junction) = borscht();
    let crossing = markers::marker(SHIMMER_MARKER + 1).0;
    let world = app.world_mut();
    world.spawn((PlayerCamera, Transform::from_xyz(0.0, 5.0, 10.0)));
    world.spawn((ViewFocus, Transform::default()));
    let stalker = ground(BERTH + Vec2::X);
    let stalker = (
        world
            .spawn((Player::default(), Transform::from_translation(stalker)))
            .id(),
        stalker,
    );
    let galosh = actor(world, ground(BERTH));
    world.entity_mut(galosh.0).insert(Cruising);
    let cast = Cast {
        stalker,
        galosh,
        kirill: actor(world, garage::full_empty() + Vec3::X),
        shimmer: Some(actor(world, ground(crossing + Vec2::X * 6.0))),
        crossing: ground(crossing),
        zone_way: ground(markers::marker(1).0),
        bald: ground(barring_bald()),
        borscht: (ground(middle), ground(junction)),
    };
    let grinder = ramp_grinder();
    let walk = WalkCast {
        red: actor(world, ground(grinder + Vec2::X * 20.0)),
        arthur: Some(actor(world, ground(grinder + Vec2::X * 30.0))),
        grinder: ground(grinder),
        sphere: ground(golden_sphere_spot()),
    };
    (cast, walk)
}

/// The production shot as the copy of the old engine takes it.
fn to_legacy(shot: &Shot) -> legacy::Shot {
    let mark = |mark: Mark| match mark.on {
        Some(entity) => legacy::Mark::on(entity, mark.offset),
        None => legacy::Mark::at(mark.offset),
    };
    let (eye, look) = (shot.eye.map(mark), shot.look.map(mark));
    // The old engine's captions were constants; a test may leak its copies.
    let caption: &'static str = shot.caption.clone().leak();
    let built = if shot.card {
        // Built by the copy's own card, so its framing is compared too.
        legacy::Shot::card(shot.seconds, caption, shot.look[0].offset)
    } else if eye[0] == eye[1] && look[0] == look[1] {
        legacy::Shot::held(shot.seconds, eye[0], look[0])
    } else {
        legacy::Shot::moving(shot.seconds, eye, look)
    };
    let built = built.saying(caption).drained(shot.drain);
    match shot.indoors {
        Some(set) => built.inside(set),
        None => built,
    }
}

/// The ten scenes, and the shimmer's with no shimmer about.
pub(super) fn cues(cast: &Cast, walk: &WalkCast) -> Vec<Cue> {
    let cue = |name, shots| Cue { name, shots };
    let dry = Cast {
        shimmer: None,
        ..*cast
    };
    let one = |name, stage| cue(name, shots::scene(stage, cast));
    let four = |name, leg| cue(name, walk_shots::scene(leg, walk));
    vec![
        one("chapter1 Outbound", Stage::Outbound),
        one("chapter1 Shimmer", Stage::Shimmer),
        cue(
            "chapter1 Shimmer, none about",
            shots::scene(Stage::Shimmer, &dry),
        ),
        one("chapter1 Bald", Stage::Bald),
        one("chapter1 Garage", Stage::Garage),
        one("chapter1 Lifting", Stage::Lifting),
        one("chapter1 Done", Stage::Done),
        four("chapter4 Staging", Leg::Staging),
        four("chapter4 Marsh", Leg::Marsh),
        four("chapter4 Rim", Leg::Rim),
        four("chapter4 Done", Leg::Done),
    ]
}

/// A world with the states a scene needs and the cast in it, no engine yet.
fn base_app(galosh_speed: f32) -> (App, Cast, WalkCast) {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin, TransformPlugin))
        .insert_state(AppState::InGame)
        .add_sub_state::<InGamePhase>()
        .add_sub_state::<CutScene>()
        .insert_resource(GROUND.clone())
        .insert_resource(Cruise(galosh_speed))
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        .add_message::<Respawn>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
        .add_systems(Update, cruise);
    let (cast, walk) = fixture(&mut app);
    (app, cast, walk)
}

fn cue_named(name: &str, cast: &Cast, walk: &WalkCast) -> Cue {
    cues(cast, walk)
        .into_iter()
        .find(|cue| cue.name == name)
        .expect("a scene by that name")
}

/// Every cue's name and how long its shots run.
fn catalogue() -> Vec<(&'static str, f32)> {
    let (_, cast, walk) = base_app(0.0);
    cues(&cast, &walk)
        .iter()
        .map(|cue| {
            let seconds = cue.shots.iter().map(|shot| shot.seconds).sum();
            (cue.name, seconds)
        })
        .collect()
}

/// A caption's words and how opaque they are.
fn words(world: &World, entity: Entity) -> (String, f32) {
    let text = world.get::<Text>(entity).expect("a caption's text");
    let colour = world.get::<TextColor>(entity).expect("a caption's colour");
    (text.0.clone(), colour.0.alpha())
}

fn children(world: &World, entity: Entity) -> &[Entity] {
    world.get::<Children>(entity).map_or(&[], |all| &all[..])
}

/// The frame as it stands. The letterbox is read by its layout, which both
/// engines share: the card, the top bar, the bottom bar with its captions.
fn row(app: &mut App, elapsed: Option<f32>) -> Row {
    let world = app.world_mut();
    let (camera, grading, indoors) = world
        .query_filtered::<(&Transform, Option<&ColorGrading>, Has<Indoors>), With<PlayerCamera>>()
        .single(world)
        .map(|(camera, grading, indoors)| {
            let grading = grading.map_or((1.0, 0.0), |grading| {
                (grading.global.post_saturation, grading.global.exposure)
            });
            (*camera, grading, indoors)
        })
        .expect("one camera");
    let focus = world
        .query_filtered::<&Transform, With<ViewFocus>>()
        .single(world)
        .expect("one view focus")
        .translation;
    let letterbox = world
        .query::<(Entity, &GlobalZIndex)>()
        .iter(world)
        .find_map(|(entity, z)| (z.0 == LETTERBOX_Z).then_some(entity));
    let playing = world
        .get_resource::<State<CutScene>>()
        .is_some_and(|scene| *scene.get() == CutScene::Playing);
    let mut row = Row {
        camera,
        saturation: grading.0,
        exposure: grading.1,
        indoors,
        focus,
        letterbox: letterbox.is_some(),
        card: 0.0,
        subtitle: default(),
        card_text: default(),
        hint: false,
        playing,
        elapsed,
    };
    if let Some(frame) = letterbox {
        let [card, _, bottom] = children(world, frame)[..] else {
            panic!("a letterbox of a card and two bars");
        };
        row.card = world
            .get::<BackgroundColor>(card)
            .expect("the card's colour")
            .0
            .alpha();
        row.card_text = words(world, children(world, card)[0]);
        let under = children(world, bottom);
        row.subtitle = words(world, under[0]);
        row.hint = under
            .get(1)
            .is_some_and(|&hint| words(world, hint).0 == crate::ui::text::SCENE_SKIP);
    }
    row
}

/// One row a frame from the cue's own until two frames after the scene ends.
fn record(app: &mut App, seconds: f32, poke: Poke, elapsed: fn(&World) -> Option<f32>) -> Vec<Row> {
    // A death holds the reel for a while on top of its length.
    let limit = (seconds * 60.0) as usize + 600;
    let (mut rows, mut played, mut after) = (Vec::new(), false, 0);
    for frame in 0.. {
        assert!(frame < limit, "the scene never ended");
        let world = app.world_mut();
        match poke {
            Poke::SkipAt(at) if frame == at => {
                world
                    .resource_mut::<ButtonInput<KeyCode>>()
                    .press(KeyCode::Escape);
            }
            Poke::DieAt { dead, .. } if frame == dead => {
                world
                    .resource_mut::<NextState<InGamePhase>>()
                    .set(InGamePhase::Dead);
            }
            Poke::DieAt { respawn, .. } if frame == respawn => {
                world
                    .resource_mut::<NextState<InGamePhase>>()
                    .set(InGamePhase::Running);
                world.write_message(Respawn);
            }
            _ => {}
        }
        app.update();
        let clock = elapsed(app.world());
        let row = row(app, clock);
        let over = played && !row.playing;
        played |= row.playing;
        rows.push(row);
        if over {
            after += 1;
            if after > 2 {
                break;
            }
        }
    }
    rows
}

/// Shots waiting for the `Update` in which they are cued, for the engine
/// whose shots they are.
#[derive(Resource)]
struct Cued<S>(Option<Vec<S>>);

fn cue_crate(
    mut cued: ResMut<Cued<Shot>>,
    mut commands: Commands,
    mut next: ResMut<NextState<CutScene>>,
) {
    if let Some(shots) = cued.0.take() {
        cutscene::play(&mut commands, &mut next, "traced", shots);
    }
}

fn cue_legacy(
    mut cued: ResMut<Cued<legacy::Shot>>,
    mut commands: Commands,
    mut next: ResMut<NextState<CutScene>>,
) {
    if let Some(shots) = cued.0.take() {
        legacy::play(&mut commands, &mut next, shots);
    }
}

/// The named scene through the copy of the old engine.
pub(super) fn trace_legacy(name: &str, poke: Poke, galosh_speed: f32) -> Vec<Row> {
    let (mut app, cast, walk) = base_app(galosh_speed);
    let cue = cue_named(name, &cast, &walk);
    let seconds: f32 = cue.shots.iter().map(|shot| shot.seconds).sum();
    let shots: Vec<legacy::Shot> = cue.shots.iter().map(to_legacy).collect();
    app.add_plugins(legacy::CutscenePlugin)
        .insert_resource(Cued::<legacy::Shot>(None))
        .add_systems(Update, cue_legacy);
    // Bevy's first update only starts the clock.
    app.update();
    app.update();
    app.insert_resource(Cued(Some(shots)));
    record(&mut app, seconds, poke, |world| {
        world
            .get_resource::<legacy::Reel>()
            .map(legacy::Reel::elapsed)
    })
}

/// The named scene through `gt_cutscene` and the game's glue.
pub(super) fn trace_crate(name: &str, poke: Poke, galosh_speed: f32) -> Vec<Row> {
    let (mut app, cast, walk) = base_app(galosh_speed);
    let cue = cue_named(name, &cast, &walk);
    let seconds: f32 = cue.shots.iter().map(|shot| shot.seconds).sum();
    app.add_plugins(cutscene::ScenesPlugin)
        .insert_resource(Cued::<Shot>(None))
        .add_systems(Update, cue_crate);
    // Bevy's first update only starts the clock.
    app.update();
    app.update();
    app.insert_resource(Cued(Some(cue.shots)));
    record(&mut app, seconds, poke, |world| {
        world
            .get_resource::<CutscenePlaying>()
            .map(|playing| playing.elapsed)
    })
}

/// The first frame after the scene's last, as `CutScene` tells it.
fn ends_at(rows: &[Row]) -> usize {
    let began = rows
        .iter()
        .position(|row| row.playing)
        .expect("the scene plays");
    began
        + rows[began..]
            .iter()
            .position(|row| !row.playing)
            .expect("the scene ends")
}

#[test]
fn legacy_traces_end() {
    for (name, seconds) in catalogue() {
        let rows = trace_legacy(name, Poke::None, 0.0);
        let ends = ends_at(&rows);
        assert!(
            ends <= (seconds * 60.0) as usize + 5,
            "{name} ends at frame {ends} of {seconds} s"
        );
    }
    let skipped = trace_legacy("chapter1 Outbound", Poke::SkipAt(120), 5.0);
    assert_eq!(ends_at(&skipped), 121);
    let died = Poke::DieAt {
        dead: 120,
        respawn: 240,
    };
    assert_eq!(ends_at(&trace_legacy("chapter1 Outbound", died, 0.0)), 241);
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 1e-5
}

/// What differs between two frames that both show a scene, if anything.
fn difference(old: &Row, new: &Row) -> Option<&'static str> {
    let camera = (old.camera.translation, new.camera.translation);
    // By component: an arc cosine cannot tell equal rotations apart finely.
    let turned = !old.camera.rotation.abs_diff_eq(new.camera.rotation, 1e-5);
    [
        (camera.0.distance(camera.1) > 1e-4, "camera place"),
        (turned, "camera turn"),
        (!close(old.saturation, new.saturation), "saturation"),
        (!close(old.exposure, new.exposure), "exposure"),
        (old.indoors != new.indoors, "indoors"),
        (old.focus.distance(new.focus) > 1e-4, "view focus"),
        (!close(old.card, new.card), "card"),
        (old.subtitle.0 != new.subtitle.0, "subtitle"),
        (!close(old.subtitle.1, new.subtitle.1), "subtitle alpha"),
        (old.card_text.0 != new.card_text.0, "card text"),
        (!close(old.card_text.1, new.card_text.1), "card text alpha"),
        (old.hint != new.hint, "skip hint"),
        (old.elapsed != new.elapsed, "reel clock"),
    ]
    .into_iter()
    .find_map(|(differs, what)| differs.then_some(what))
}

/// The same start and end, the same picture on every frame both draw, and
/// the old letterbox alone only on the end frame, which the reel no longer
/// draws (after a death, that is the respawn's).
fn assert_plays_alike(name: &str, poke: Poke, galosh_speed: f32) {
    let old = trace_legacy(name, poke, galosh_speed);
    let new = trace_crate(name, poke, galosh_speed);
    let case = format!("{name}, {poke:?}, {galosh_speed} m/s");
    let playing = |rows: &[Row]| rows.iter().map(|row| row.playing).collect::<Vec<_>>();
    assert_eq!(playing(&old), playing(&new), "{case}: start and end");
    let end = ends_at(&old) - 1;
    for (frame, (old, new)) in old.iter().zip(&new).enumerate() {
        match (old.letterbox, new.letterbox) {
            (true, true) => assert_eq!(
                difference(old, new),
                None,
                "{case}, frame {frame}:\n{old:?}\n{new:?}"
            ),
            (true, false) => assert_eq!(frame, end, "{case}: letterbox gone early"),
            (false, true) => panic!("{case}, frame {frame}: a letterbox of its own"),
            (false, false) => {}
        }
    }
}

#[test]
fn every_scene_plays_as_before() {
    for (name, _) in catalogue() {
        assert_plays_alike(name, Poke::None, 0.0);
    }
    assert_plays_alike("chapter1 Outbound", Poke::None, 5.0);
    assert_plays_alike("chapter1 Outbound", Poke::SkipAt(120), 0.0);
    let died = Poke::DieAt {
        dead: 120,
        respawn: 240,
    };
    assert_plays_alike("chapter1 Outbound", died, 0.0);
}
