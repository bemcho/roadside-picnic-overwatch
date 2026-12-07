//! The death splash. When the stalker dies (`Died`) the Zone stops
//! (`InGamePhase::Dead`). The body's death motion plays to its beat first
//! (`DeathMotion::beat`), so the player sees what took them; then the view
//! drains to gray and dims, a veil flushes dark red and settles to black, the
//! words fade in, and `MOURNING` seconds after the beat they wake at the
//! hangar (`Respawn`), with a bounded wait for GPU headroom first.

use bevy::prelude::*;
use bevy::render::view::ColorGrading;

use crate::assets::gpu_scans::{GpuScans, RESPAWN_WAIT_SECONDS};
use crate::player::{Cause, DeathMotion, Died, PlayerCamera, Respawn, Who, motion};
use crate::save::{LoadSave, NewestSave, Progress, SaveSlots, retry};
use crate::states::{Expedition, InGamePhase};
use crate::world::{Explored, SitesFound};
use crate::zone::{Discoveries, RemainsLog};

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

/// The splash, how long the stalker has been dead, and the beat the death
/// motion plays before the splash begins.
#[derive(Component, Default)]
pub(super) struct DeathSplash {
    age: f32,
    beat: f32,
}

/// Text that fades in `delay` seconds after death.
#[derive(Component)]
pub(super) struct FadeIn {
    delay: f32,
    color: Color,
}

/// Who the splash mourns, and what took them: the first to die this time.
#[derive(Resource, Clone, Copy, Default)]
pub(super) struct Fallen {
    pub who: Who,
    pub cause: Cause,
}

/// Stops the Zone when the stalker, or a character the story needs, dies.
pub(super) fn die(
    mut died: MessageReader<Died>,
    mut fallen: ResMut<Fallen>,
    mut next: ResMut<NextState<InGamePhase>>,
) {
    if let Some(died) = died.read().next() {
        *fallen = Fallen {
            who: died.who,
            cause: died.cause,
        };
        next.set(InGamePhase::Dead);
    }
}

/// Seconds the death motion of `cause` plays before the splash begins.
fn beat(cause: Cause) -> f32 {
    motion(cause).beat()
}

/// The splash's title and line for `who`, killed by `cause`, and whether
/// Chapter 4's walk was under way (it is then lost, whoever died). A named
/// character is mourned by name; the stalker's title says what took them,
/// by the motion it shows, so a stopped heart reads as any other death.
fn words(who: Who, cause: Cause, walking: bool) -> (&'static str, &'static str) {
    let title = match who {
        Who::Stalker => match motion(cause) {
            DeathMotion::Bald => text::DEATH_TITLE_BALD,
            DeathMotion::Grinder => text::DEATH_TITLE_GRINDER,
            DeathMotion::Ghost => text::DEATH_TITLE_GHOST,
            DeathMotion::Lightning => text::DEATH_TITLE_LIGHTNING,
            DeathMotion::Heat => text::DEATH_TITLE_HEAT,
            DeathMotion::Shimmer => text::DEATH_TITLE_SHIMMER,
            DeathMotion::Jelly => text::DEATH_TITLE_JELLY,
            DeathMotion::Slump => text::DEATH_TITLE,
        },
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
    let (title, line) = words(fallen.who, fallen.cause, walking);
    let beat = beat(fallen.cause);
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
        DeathSplash { age: 0.0, beat },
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
            fading(title, 7.0, beat + TITLE_AT, Color::srgb(0.86, 0.84, 0.80)),
            fading(line, 2.8, beat + LINE_AT, Color::srgb(0.66, 0.65, 0.62)),
        ],
    ));
}

/// How far the view has drained toward gray, 0 to 1, `age` seconds after death.
fn drained(age: f32) -> f32 {
    let t = (age / DRAIN).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The veil's colour `age` seconds after the beat: a flush of red that
/// settles into a black veil as the colour drains; none before the beat.
fn veil(age: f32) -> Color {
    if age < 0.0 {
        return Color::NONE;
    }
    let drained = drained(age);
    let red = BLOOD * (1.0 - drained);
    let alpha = VEIL * (0.6 + 0.4 * drained);
    Color::srgba(red.x, red.y, red.z, alpha)
}

/// What a death on Chapter 4's walk knows: whether it was under way, the
/// newest save, and what the fatal try found, surveyed and left.
type WalkLost<'w> = (
    Option<Res<'w, State<Expedition>>>,
    Option<Res<'w, NewestSave>>,
    Option<Res<'w, SaveSlots>>,
    Option<Res<'w, Discoveries>>,
    Option<Res<'w, Explored>>,
    Option<Res<'w, SitesFound>>,
    Option<Res<'w, RemainsLog>>,
);

/// The save a death loads: on the walk, the newest, keeping its killer
/// marked; `None` off the walk, or with no save, and the stalker wakes at
/// the hangar instead.
fn walk_retry(
    (expedition, newest, slots, found, explored, sites, remains): WalkLost,
) -> Option<Progress> {
    let walking = expedition.is_some_and(|walk| *walk.get() == Expedition::UnderWay);
    let (found, explored) = found.zip(explored)?;
    let newest = newest
        .filter(|_| walking)
        .and_then(|newest| newest.read(slots.as_deref()))?;
    let none = RemainsLog::default();
    Some(retry(
        newest,
        &found,
        &explored,
        &sites.as_deref().cloned().unwrap_or_default(),
        remains.as_deref().unwrap_or(&none),
    ))
}

/// At the end of mourning, wait for room or the bounded timeout.
fn ready_to_wake(age: f32, room: bool) -> bool {
    age >= MOURNING && (room || age >= MOURNING + RESPAWN_WAIT_SECONDS)
}

/// Once the death motion's beat has played, drains the view, darkens the
/// veil and fades the words in, then wakes the stalker at the hangar, or, on
/// Chapter 4's walk, loads the newest save.
pub(super) fn mourn(
    time: Res<Time>,
    mut splash: Single<(&mut DeathSplash, &mut BackgroundColor)>,
    mut words: Query<(&FadeIn, &mut TextColor)>,
    mut gradings: Query<&mut ColorGrading, With<PlayerCamera>>,
    (mut respawns, mut loads): (MessageWriter<Respawn>, MessageWriter<LoadSave>),
    walk: WalkLost,
    (mut next, scans, mut waiting): (
        ResMut<NextState<InGamePhase>>,
        Option<Res<GpuScans>>,
        Local<bool>,
    ),
) {
    let (death, background) = &mut *splash;
    death.age += time.delta_secs();
    for (fade, mut color) in &mut words {
        let shown = ((death.age - fade.delay) / FADE_IN).clamp(0.0, 1.0);
        color.0 = fade.color.with_alpha(shown);
    }
    let age = death.age - death.beat;
    background.0 = veil(age);
    for mut grading in &mut gradings {
        grading.global.post_saturation = 1.0 - drained(age);
        grading.global.exposure = DIM * drained(age);
    }
    // Wake only once the driver shows room for the destination's uploads
    // and shadow allocations, or after a bounded wait.
    let room = scans.is_none_or(|scans| scans.respawn_room());
    if !ready_to_wake(age, room) {
        if age >= MOURNING && !*waiting {
            *waiting = true;
            info!("Respawn waits for free GPU memory");
        }
        return;
    }
    if std::mem::take(&mut *waiting) {
        info!("Respawn goes on");
    }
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
    use crate::save::{LoadSave, NewestSave, Progress, SaveSlots, progress_sample};
    use crate::states::AppState;
    use crate::world::Explored;
    use crate::zone::Discoveries;

    fn a_save(_: &SaveSlots) -> Option<Progress> {
        Some(progress_sample())
    }

    fn no_save(_: &SaveSlots) -> Option<Progress> {
        None
    }

    /// A Zone where the stalker can die and wake: on the walk or not, with
    /// `newest` standing in for the newest save on disk.
    fn dying_app(walking: bool, newest: fn(&SaveSlots) -> Option<Progress>) -> App {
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
            .insert_resource(crate::save::no_saves())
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
    fn wake_gate_checks_mourning_room_and_timeout() {
        assert!(!ready_to_wake(MOURNING - 0.1, true));
        assert!(!ready_to_wake(MOURNING, false));
        assert!(ready_to_wake(MOURNING, true));
        assert!(!ready_to_wake(MOURNING + 4.9, false));
        assert!(ready_to_wake(MOURNING + 5.0, false));
    }

    fn start_mourning(walking: bool, usage: Option<u64>) -> App {
        let mut app = dying_app(walking, a_save);
        let mut scans = GpuScans::new(1 << 30);
        if let Some(usage) = usage {
            scans.note_usage(usage, 6 << 30);
        }
        app.insert_resource(scans);
        step(&mut app, 0.0);
        app.world_mut().write_message(died(Who::Stalker));
        step(&mut app, 0.0);
        step(&mut app, 0.0);
        assert_eq!(phase(&app), InGamePhase::Dead);
        app
    }

    fn assert_no_wake(app: &App) {
        assert!(app.world().resource::<Messages<Respawn>>().is_empty());
        assert!(app.world().resource::<Messages<LoadSave>>().is_empty());
        assert_eq!(phase(app), InGamePhase::Dead);
    }

    fn assert_wake(app: &App, walking: bool) {
        assert_eq!(
            app.world().resource::<Messages<Respawn>>().is_empty(),
            walking
        );
        assert_ne!(
            app.world().resource::<Messages<LoadSave>>().is_empty(),
            walking
        );
    }

    #[test]
    fn a_short_reading_delays_both_respawn_and_retry_until_room_shows() {
        for walking in [false, true] {
            let mut app = start_mourning(walking, Some(6 << 30));
            step(&mut app, beat(Cause::Other) + MOURNING + 0.1);
            assert_no_wake(&app);
            app.world_mut()
                .resource_mut::<GpuScans>()
                .note_usage(5 << 30, 6 << 30);
            step(&mut app, 0.0);
            assert_wake(&app, walking);
            step(&mut app, 0.0);
            assert_eq!(phase(&app), InGamePhase::Running);
        }
    }

    #[test]
    fn a_short_reading_releases_both_respawn_and_retry_at_the_timeout() {
        for walking in [false, true] {
            let mut app = start_mourning(walking, Some(6 << 30));
            step(&mut app, beat(Cause::Other) + MOURNING + 4.9);
            assert_no_wake(&app);
            step(&mut app, 0.2);
            assert_wake(&app, walking);
            step(&mut app, 0.0);
            assert_eq!(phase(&app), InGamePhase::Running);
        }
    }

    #[test]
    fn a_sufficient_or_missing_reading_never_delays_respawn_or_retry() {
        for walking in [false, true] {
            for usage in [Some(5 << 30), None] {
                let mut app = start_mourning(walking, usage);
                step(&mut app, beat(Cause::Other) + MOURNING + 0.1);
                assert_wake(&app, walking);
                step(&mut app, 0.0);
                assert_eq!(phase(&app), InGamePhase::Running);
            }
        }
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
    fn a_death_on_the_walk_keeps_its_remains_once_across_the_retry() {
        let mut app = dying_app(true, a_save);
        let mut live = RemainsLog::default();
        let newest_count = progress_sample().remains.records().len();
        live.insert(crate::zone::remains::sample_record(0));
        app.insert_resource(live);
        die_and_mourn(&mut app);
        let loads = app.world().resource::<Messages<LoadSave>>();
        let mut reader = loads.get_cursor();
        let LoadSave(progress) = reader.read(loads).next().expect("a load");
        assert_eq!(progress.remains.records().len(), newest_count + 1);
        let laid = progress.remains.records().last().expect("the record");
        assert_eq!(laid.at, crate::zone::remains::sample_record(0).at);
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
            words(Who::Arthur, Cause::Other, true),
            (text::DEATH_TITLE_ARTHUR, text::DEATH_LINE_WALK)
        );
        assert_eq!(
            words(Who::Stalker, Cause::Other, false),
            (text::DEATH_TITLE, text::DEATH_LINE)
        );
        assert_eq!(
            words(Who::Stalker, Cause::Other, true),
            (text::DEATH_TITLE, text::DEATH_LINE_WALK)
        );
    }

    #[test]
    fn each_kind_titles_the_stalker_s_death_in_its_own_words() {
        use crate::zone::AnomalyKind::*;

        let kinds = [
            MosquitoBald,
            MeatGrinder,
            MerryGhost,
            Lightning,
            HeatPatch,
            CrawlingShimmer,
            WitchsJelly,
        ];
        let titles: Vec<&str> = kinds
            .iter()
            .map(|&kind| words(Who::Stalker, Cause::Anomaly { kind, index: 1 }, false).0)
            .collect();
        for (i, title) in titles.iter().enumerate() {
            assert_ne!(*title, text::DEATH_TITLE, "{:?}", kinds[i]);
            assert!(!titles[..i].contains(title), "{title} twice");
        }
        // A heart failure, the cobweb's or none, reads as any other death.
        let heart = Cause::HeartFailure { index: 10 };
        assert_eq!(words(Who::Stalker, heart, false).0, text::DEATH_TITLE);
        // A named character's death names them, whatever took them.
        let grinder = Cause::Anomaly {
            kind: MeatGrinder,
            index: 1,
        };
        assert_eq!(
            words(Who::Kirill, grinder, false).0,
            text::DEATH_TITLE_KIRILL
        );
    }

    #[test]
    fn the_view_holds_its_colour_until_the_motion_has_shown_the_death() {
        use crate::zone::AnomalyKind;

        let mut app = dying_app(false, no_save);
        let camera = app.world_mut().spawn(PlayerCamera).id();
        step(&mut app, 0.1);
        app.world_mut().write_message(Died {
            who: Who::Stalker,
            cause: Cause::Anomaly {
                kind: AnomalyKind::MeatGrinder,
                index: 2,
            },
            at: Vec3::ZERO,
        });
        step(&mut app, 0.1);
        step(&mut app, 0.1);
        assert_eq!(phase(&app), InGamePhase::Dead);
        // The grinder's beat is 2.4 s: nothing drains before it.
        let mut age = 0.1;
        while age < 2.3 {
            step(&mut app, 0.1);
            age += 0.1;
            let grading = app.world().get::<ColorGrading>(camera).expect("graded");
            assert_eq!(grading.global.post_saturation, 1.0, "at {age}");
            let veil = app
                .world_mut()
                .query::<(&DeathSplash, &BackgroundColor)>()
                .single(app.world())
                .expect("the splash")
                .1
                .0;
            assert_eq!(veil.alpha(), 0.0, "no veil at {age}");
        }
        step(&mut app, 0.3 + DRAIN);
        let grading = app.world().get::<ColorGrading>(camera).expect("graded");
        assert!(grading.global.post_saturation < 0.01, "gray after the beat");
        // Mourning starts at the beat, so the wake is that much later.
        let mut woke = 0.0;
        for _ in 0..100 {
            step(&mut app, 0.1);
            woke += 0.1;
            if phase(&app) == InGamePhase::Running {
                break;
            }
        }
        let since = 2.4 + DRAIN + woke;
        assert!(since + 0.25 >= 2.4 + MOURNING, "woke {since} s after death");
        assert!(since <= 2.4 + MOURNING + 0.35, "woke {since} s after death");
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
        assert_eq!(
            words(Who::Kirill, Cause::Other, false).0,
            text::DEATH_TITLE_KIRILL
        );
        assert_eq!(
            words(Who::Tender, Cause::Other, false).0,
            text::DEATH_TITLE_TENDER
        );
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
        assert_eq!(app.world().resource::<Fallen>().who, Who::Arthur);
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
        step(&mut app, beat(Cause::Other) + DRAIN);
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
