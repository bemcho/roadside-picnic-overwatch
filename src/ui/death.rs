//! The death splash. When the stalker dies (`Died`) the Zone stops
//! (`InGamePhase::Dead`): the view drains to gray and dims, a veil flushes dark
//! red and settles to black, the words fade in, and after `MOURNING` seconds
//! they wake at the hangar (`Respawn`).

use bevy::prelude::*;
use bevy::render::view::ColorGrading;

use crate::player::{Died, PlayerCamera, Respawn};
use crate::states::InGamePhase;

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

/// Stops the Zone when the stalker dies.
pub(super) fn die(mut died: MessageReader<Died>, mut next: ResMut<NextState<InGamePhase>>) {
    if died.read().count() > 0 {
        next.set(InGamePhase::Dead);
    }
}

pub(super) fn spawn_death_splash(
    mut commands: Commands,
    cameras: Query<Entity, With<PlayerCamera>>,
) {
    for camera in &cameras {
        commands
            .entity(camera)
            .insert_if_new(ColorGrading::default());
    }
    let words = |text: &'static str, size: f32, delay: f32, color: Color| {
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
            words(
                text::DEATH_TITLE,
                7.0,
                TITLE_AT,
                Color::srgb(0.86, 0.84, 0.80)
            ),
            words(
                text::DEATH_LINE,
                2.8,
                LINE_AT,
                Color::srgb(0.66, 0.65, 0.62)
            ),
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

/// Drains the view, darkens the veil and fades the words in, then wakes the
/// stalker at the hangar.
pub(super) fn mourn(
    time: Res<Time>,
    mut splash: Single<(&mut DeathSplash, &mut BackgroundColor)>,
    mut words: Query<(&FadeIn, &mut TextColor)>,
    mut gradings: Query<&mut ColorGrading, With<PlayerCamera>>,
    mut respawns: MessageWriter<Respawn>,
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
        respawns.write(Respawn);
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
    use crate::states::AppState;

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
    fn dying_stops_the_zone_and_wakes_the_stalker_after_mourning() {
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .insert_resource(Time::<()>::default())
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .add_message::<Died>()
            .add_message::<Respawn>()
            .add_systems(Update, die.run_if(in_state(InGamePhase::Running)))
            .add_systems(OnEnter(InGamePhase::Dead), spawn_death_splash)
            .add_systems(Update, mourn.run_if(in_state(InGamePhase::Dead)))
            .add_systems(OnExit(InGamePhase::Dead), restore_colour);
        let camera = app.world_mut().spawn(PlayerCamera).id();
        let step = |app: &mut App, seconds: f32| {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_secs_f32(seconds));
            app.update();
        };
        let phase = |app: &App| app.world().resource::<State<InGamePhase>>().get().clone();
        step(&mut app, 0.1);
        app.world_mut().write_message(Died);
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
