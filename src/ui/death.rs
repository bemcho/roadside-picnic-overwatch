//! The death splash. When the stalker dies (`Died`) the Zone stops
//! (`InGamePhase::Dead`): the view drains to gray and dims, a veil flushes dark
//! red and settles to black, the words fade in, and after `MOURNING` seconds
//! they wake at the hangar (`Respawn`).

use bevy::prelude::*;
use bevy::render::view::ColorGrading;

#[cfg(test)]
use crate::player::Cause;
use crate::player::{Died, PlayerCamera, Respawn, Who};
use crate::save::{LoadSave, NewestSave, Progress, retry};
use crate::states::{Expedition, InGamePhase};
use crate::world::Explored;
use crate::zone::Discoveries;

use super::text;

/// Seconds for the colour to drain, and before the stalker wakes at the hangar.
const DRAIN: f32 = 1.4;
const MOURNING: f32 = 4.5;
/// How far the view dims once drained, in stops.
const DIM: f32 = -1.2;
/// The veil's opacity once settled, and the red it flushes at the moment of death.
const VEIL: f32 = 0.45;
const BLOOD: Vec3 = Vec3::new(0.45, 0.02, 0.01);
/// When the title and the line under it have faded in, in seconds.
const TITLE_AT: f32 = 0.6;
const LINE_AT: f32 = 1.8;
const FADE_IN: f32 = 0.8;

/// The splash, and how long the stalker has been dead.
#[derive(Component, Default)]
pub(super) struct DeathSplash {
    age: f32,
}

/// Text that fades in `delay` seconds after death.
#[derive(Component)]
pub(super) struct FadeIn {
    delay: f32,
    color: Color,
}

/// Who the splash mourns: the first to die this time.
#[derive(Resource, Clone, Copy, Default)]
pub(super) struct Fallen(pub Who);

/// Stops the Zone when the stalker, or Arthur, dies.
pub(super) fn die(
    mut died: MessageReader<Died>,
    mut fallen: ResMut<Fallen>,
    mut next: ResMut<NextState<InGamePhase>>,
) {
    if let Some(died) = died.read().next() {
        fallen.0 = died.who;
        next.set(InGamePhase::Dead);
    }
}

/// The splash's title and line for `who`, and whether Chapter 4's walk was
/// under way (it is then lost, whoever died).
fn words(who: Who, walking: bool) -> (&'static str, &'static str) {
    let title = match who {
        Who::Stalker => text::DEATH_TITLE,
        Who::Arthur => text::DEATH_TITLE_ARTHUR,
        Who::Kirill => text::DEATH_TITLE_KIRILL,
        Who::Tender => text::DEATH_TITLE_TENDER,
    };
    let line = if walking {
        text::DEATH_LINE_WALK
    } else {
        text::DEATH_LINE
    };
    (title, line)
}

pub(super) fn spawn_death_splash(
    mut commands: Commands,
    fallen: Res<Fallen>,
    expedition: Option<Res<State<Expedition>>>,
    cameras: Query<Entity, With<PlayerCamera>>,
) {
    let walking = expedition.is_some_and(|state| *state.get() == Expedition::UnderWay);
    let (title, line) = words(fallen.0, walking);
    for camera in &cameras {
        commands
            .entity(camera)
            .insert_if_new(ColorGrading::default());
    }
    let fading = |text: &'static str, size: f32, delay: f32, color: Color| {
        (
            Text::new(text),
            TextFont {
                font_size: FontSize::VMin(size),
                ..default()
            },
            TextColor(color.with_alpha(0.0)),
            FadeIn { delay, color },
        )
    };
    commands.spawn((
        DeathSplash::default(),
        Node {
            width: Val::Percent(100.0),
            height: Val::Percent(100.0),
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            justify_content: JustifyContent::Center,
            row_gap: Val::VMin(3.0),
            ..default()
        },
        BackgroundColor(Color::NONE),
        GlobalZIndex(i32::MAX - 1),
        DespawnOnExit(InGamePhase::Dead),
        children![
            fading(title, 7.0, TITLE_AT, Color::srgb(0.86, 0.84, 0.80)),
            fading(line, 2.8, LINE_AT, Color::srgb(0.66, 0.65, 0.62)),
        ],
    ));
}

/// How far the view has drained toward gray, 0 to 1, `age` seconds after death.
fn drained(age: f32) -> f32 {
    let t = (age / DRAIN).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The veil's colour `age` seconds after death: a flush of red that settles
/// into a black veil as the colour drains.
fn veil(age: f32) -> Color {
    let drained = drained(age);
    let red = BLOOD * (1.0 - drained);
    let alpha = VEIL * (0.6 + 0.4 * drained);
    Color::srgba(red.x, red.y, red.z, alpha)
}

/// What a death on Chapter 4's walk knows: whether it was under way, the
/// newest save, and what the fatal try found and surveyed.
type WalkLost<'w> = (
    Option<Res<'w, State<Expedition>>>,
    Option<Res<'w, NewestSave>>,
    Option<Res<'w, Discoveries>>,
    Option<Res<'w, Explored>>,
);

/// The save a death loads: on the walk, the newest, keeping its killer
/// marked; `None` off the walk, or with no save, and the stalker wakes at
/// the hangar instead.
fn walk_retry((expedition, newest, found, explored): WalkLost) -> Option<Progress> {
    let walking = expedition.is_some_and(|walk| *walk.get() == Expedition::UnderWay);
    let (found, explored) = found.zip(explored)?;
    let newest = newest.filter(|_| walking).and_then(|newest| (newest.0)())?;
    Some(retry(newest, &found, &explored))
}

/// Drains the view, darkens the veil and fades the words in, then wakes the
/// stalker at the hangar, or, on Chapter 4's walk, loads the newest save.
pub(super) fn mourn(
    time: Res<Time>,
    mut splash: Single<(&mut DeathSplash, &mut BackgroundColor)>,
    mut words: Query<(&FadeIn, &mut TextColor)>,
    mut gradings: Query<&mut ColorGrading, With<PlayerCamera>>,
    (mut respawns, mut loads): (MessageWriter<Respawn>, MessageWriter<LoadSave>),
    walk: WalkLost,
    mut next: ResMut<NextState<InGamePhase>>,
) {
    let (death, background) = &mut *splash;
    death.age += time.delta_secs();
    let age = death.age;
    background.0 = veil(age);
    for (fade, mut color) in &mut words {
        let shown = ((age - fade.delay) / FADE_IN).clamp(0.0, 1.0);
        color.0 = fade.color.with_alpha(shown);
    }
    for mut grading in &mut gradings {
        grading.global.post_saturation = 1.0 - drained(age);
        grading.global.exposure = DIM * drained(age);
    }
    if age >= MOURNING {
        match walk_retry(walk) {
            Some(progress) => {
                loads.write(LoadSave(progress));
            }
            None => {
                respawns.write(Respawn);
            }
        }
        next.set(InGamePhase::Running);
    }
}

/// Gives the view its colour back.
pub(super) fn restore_colour(mut gradings: Query<&mut ColorGrading, With<PlayerCamera>>) {
    for mut grading in &mut gradings {
        grading.global.post_saturation = 1.0;
        grading.global.exposure = 0.0;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::state::app::StatesPlugin;

    use super::*;
    use crate::save::{LoadSave, NewestSave, Progress, progress_sample};
    use crate::states::AppState;
    use crate::world::Explored;
    use crate::zone::Discoveries;

    fn a_save() -> Option<Progress> {
        Some(progress_sample())
    }

    fn no_save() -> Option<Progress> {
        None
    }

    /// A Zone where the stalker can die and wake: on the walk or not, with
    /// `newest` standing in for the newest save on disk.
    fn dying_app(walking: bool, newest: fn() -> Option<Progress>) -> App {
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .insert_resource(Time::<()>::default())
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<Expedition>()
            .add_message::<Died>()
            .init_resource::<Fallen>()
            .add_message::<Respawn>()
            .add_message::<LoadSave>()
            .insert_resource(NewestSave(newest))
            .insert_resource(Discoveries([27].into()))
            .insert_resource(Explored::default())
            .add_systems(Update, die.run_if(in_state(InGamePhase::Running)))
            .add_systems(OnEnter(InGamePhase::Dead), spawn_death_splash)
            .add_systems(Update, mourn.run_if(in_state(InGamePhase::Dead)))
            .add_systems(OnExit(InGamePhase::Dead), restore_colour);
        app.update();
        if walking {
            app.world_mut()
                .resource_mut::<NextState<Expedition>>()
                .set(Expedition::UnderWay);
        }
        app
    }

    fn step(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f32(seconds));
        app.update();
    }

    /// A death of no particular cause.
    fn died(who: Who) -> Died {
        Died {
            who,
            cause: Cause::Other,
            at: Vec3::ZERO,
        }
    }

    fn phase(app: &App) -> InGamePhase {
        app.world().resource::<State<InGamePhase>>().get().clone()
    }

    /// The stalker dies, and the splash mourns until the Zone runs again.
    fn die_and_mourn(app: &mut App) {
        step(app, 0.1);
        app.world_mut().write_message(died(Who::Stalker));
        step(app, 0.1);
        step(app, 0.1);
        assert_eq!(phase(app), InGamePhase::Dead);
        for _ in 0..80 {
            step(app, 0.1);
            if phase(app) == InGamePhase::Running {
                break;
            }
        }
        assert_eq!(phase(app), InGamePhase::Running);
    }

    #[test]
    fn a_death_on_the_walk_loads_the_newest_save_keeping_its_killer() {
        let mut app = dying_app(true, a_save);
        die_and_mourn(&mut app);
        assert!(app.world().resource::<Messages<Respawn>>().is_empty());
        let loads = app.world().resource::<Messages<LoadSave>>();
        let mut reader = loads.get_cursor();
        let loaded: Vec<&LoadSave> = reader.read(loads).collect();
        assert_eq!(loaded.len(), 1);
        let LoadSave(progress) = loaded[0];
        assert_eq!(progress.stalker, progress_sample().stalker);
        assert!(progress.found.contains(&27), "{:?}", progress.found);
    }

    #[test]
    fn a_death_on_the_walk_without_a_save_respawns() {
        let mut app = dying_app(true, no_save);
        die_and_mourn(&mut app);
        assert!(!app.world().resource::<Messages<Respawn>>().is_empty());
        assert!(app.world().resource::<Messages<LoadSave>>().is_empty());
    }

    #[test]
    fn a_death_off_the_walk_respawns_whatever_is_saved() {
        let mut app = dying_app(false, a_save);
        die_and_mourn(&mut app);
        assert!(!app.world().resource::<Messages<Respawn>>().is_empty());
        assert!(app.world().resource::<Messages<LoadSave>>().is_empty());
    }

    // The words are in before the stalker wakes.
    const _: () = assert!(TITLE_AT < LINE_AT && LINE_AT + FADE_IN < MOURNING);

    #[test]
    fn the_view_drains_to_gray_under_a_red_flush_that_settles_to_black() {
        assert_eq!(drained(0.0), 0.0);
        assert_eq!(drained(DRAIN), 1.0);
        assert!(drained(DRAIN * 0.25) < drained(DRAIN * 0.75));
        let flush = veil(0.0).to_srgba();
        assert!(flush.red > 0.3 && flush.green < 0.05);
        let settled = veil(DRAIN).to_srgba();
        assert_eq!((settled.red, settled.green, settled.blue), (0.0, 0.0, 0.0));
        assert!((settled.alpha - VEIL).abs() < 1e-6);
    }

    #[test]
    fn the_splash_line_says_the_walk_is_lost_while_under_way() {
        assert_eq!(
            words(Who::Arthur, true),
            (text::DEATH_TITLE_ARTHUR, text::DEATH_LINE_WALK)
        );
        assert_eq!(
            words(Who::Stalker, false),
            (text::DEATH_TITLE, text::DEATH_LINE)
        );
        assert_eq!(
            words(Who::Stalker, true),
            (text::DEATH_TITLE, text::DEATH_LINE_WALK)
        );
    }

    /// Everything the splash says after a death of `cause`.
    fn splash_words(cause: Cause) -> Vec<String> {
        let mut app = dying_app(false, no_save);
        step(&mut app, 0.1);
        app.world_mut().write_message(Died {
            who: Who::Stalker,
            cause,
            at: Vec3::new(-400.0, 3.0, 120.0),
        });
        step(&mut app, 0.1);
        step(&mut app, 0.1);
        assert_eq!(phase(&app), InGamePhase::Dead);
        let world = app.world_mut();
        let mut words: Vec<String> = world
            .query::<&Text>()
            .iter(world)
            .map(|text| text.0.clone())
            .collect();
        words.sort();
        words
    }

    #[test]
    // The game keeps which cobweb stopped the heart; the player is never told.
    fn a_heart_stopped_by_a_cobweb_reads_like_any_other_death() {
        let hidden = splash_words(Cause::HeartFailure { index: 37 });
        assert!(!hidden.is_empty());
        assert_eq!(hidden, splash_words(Cause::Other));
        for line in &hidden {
            let lower = line.to_lowercase();
            assert!(!lower.contains("37") && !lower.contains("cobweb"), "{line}");
            assert!(!lower.contains("heart") && !lower.contains("web"), "{line}");
        }
    }

    #[test]
    fn named_story_characters_are_mourned_by_name() {
        assert_eq!(words(Who::Kirill, false).0, text::DEATH_TITLE_KIRILL);
        assert_eq!(words(Who::Tender, false).0, text::DEATH_TITLE_TENDER);
    }

    #[test]
    fn an_arthur_death_titles_the_splash_with_his_name() {
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .init_resource::<Fallen>()
            .add_message::<Died>()
            .add_systems(Update, die);
        app.update();
        app.world_mut().write_message(died(Who::Arthur));
        app.update();
        app.update();
        assert_eq!(app.world().resource::<Fallen>().0, Who::Arthur);
        assert_eq!(
            *app.world().resource::<State<InGamePhase>>().get(),
            InGamePhase::Dead
        );
    }

    #[test]
    fn dying_stops_the_zone_and_wakes_the_stalker_after_mourning() {
        let mut app = dying_app(false, no_save);
        let camera = app.world_mut().spawn(PlayerCamera).id();
        step(&mut app, 0.1);
        app.world_mut().write_message(died(Who::Stalker));
        step(&mut app, 0.1);
        step(&mut app, 0.1);
        assert_eq!(phase(&app), InGamePhase::Dead);
        step(&mut app, DRAIN);
        let grading = app.world().get::<ColorGrading>(camera).expect("graded");
        assert!(grading.global.post_saturation < 0.01, "gray");
        assert!(app.world().resource::<Messages<Respawn>>().is_empty());
        for _ in 0..40 {
            if phase(&app) == InGamePhase::Running {
                break;
            }
            step(&mut app, 0.1);
        }
        assert_eq!(phase(&app), InGamePhase::Running);
        assert!(!app.world().resource::<Messages<Respawn>>().is_empty());
        let grading = app.world().get::<ColorGrading>(camera).expect("graded");
        assert_eq!(grading.global.post_saturation, 1.0);
        let splashes = app
            .world_mut()
            .query::<&DeathSplash>()
            .iter(app.world())
            .count();
        assert_eq!(splashes, 0);
    }
}
