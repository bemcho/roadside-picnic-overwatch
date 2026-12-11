//! The story's lines on the HUD, top centre under the stats: the title of
//! the chapter under way (Chapter 1 until it is done, then Chapter 4 until
//! its walk is), what to do now and, for a while after each stage begins,
//! what Red says. On the walk, Red's line gives way to "Down! (X)" while
//! Arthur bolts, and to "on foot" when a vehicle is asked for. While a cut
//! scene plays the panel steps aside for its letterbox; with both chapters
//! done it goes.

use bevy::prelude::*;
use gt_settings::Actions;

use super::expedition::{Arthur, Leg, Walk};
use super::{Chapter, Stage};
use crate::player::controls::GameAction;
use crate::states::Expedition;
use crate::ui::text;

/// How long Red's line stays up.
const LINE_SECONDS: f32 = 9.0;
/// How long "The walk is on foot." stays up after F or H.
const ON_FOOT_SECONDS: f32 = 3.0;

#[derive(Component)]
pub(super) struct StoryHud;

#[derive(Component)]
pub(super) struct Title;

#[derive(Component)]
pub(super) struct Objective;

#[derive(Component)]
pub(super) struct RedSays;

fn line(text: &str, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(text),
        TextFont {
            font_size: FontSize::Px(size),
            ..default()
        },
        TextColor(color),
        TextShadow {
            offset: Vec2::splat(1.0),
            ..default()
        },
        TextLayout::justify(Justify::Center),
    )
}

pub(super) fn spawn_story_hud(mut commands: Commands) {
    commands
        .spawn((
            StoryHud,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(22.0),
                width: Val::Percent(56.0),
                top: Val::Px(100.0),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                row_gap: Val::Px(4.0),
                ..default()
            },
            Pickable::IGNORE,
        ))
        .with_children(|panel| {
            panel.spawn((
                Title,
                line(text::CHAPTER_ONE_TITLE, 16.0, Color::srgb(0.75, 0.75, 0.7)),
            ));
            panel.spawn((Objective, line("", 19.0, Color::srgb(0.97, 0.9, 0.66))));
            panel.spawn((RedSays, line("", 17.0, Color::srgb(0.85, 0.88, 0.95))));
        });
}

/// The chapter the panel speaks for, and where it stands.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Told {
    One(Stage),
    Four(Leg),
}

/// Chapter 1 until it is done, then Chapter 4 until its walk is; `None`
/// once both are.
fn told(stage: Stage, leg: Leg) -> Option<Told> {
    if stage != Stage::Done {
        Some(Told::One(stage))
    } else if leg != Leg::Done {
        Some(Told::Four(leg))
    } else {
        None
    }
}

/// The panel `seconds` into a stage or leg: the title, the objective and
/// Red's line.
fn panel_text(told: Told, seconds: f32) -> (&'static str, &'static str, &'static str) {
    let (title, objective, said) = match told {
        Told::One(stage) => (
            text::CHAPTER_ONE_TITLE,
            text::CHAPTER_ONE_OBJECTIVES[stage as usize],
            text::CHAPTER_ONE_LINES[stage as usize],
        ),
        Told::Four(leg) => (
            text::CHAPTER_FOUR_TITLE,
            text::CHAPTER_FOUR_OBJECTIVES[leg as usize],
            text::CHAPTER_FOUR_LINES[leg as usize],
        ),
    };
    (
        title,
        objective,
        if seconds < LINE_SECONDS { said } else { "" },
    )
}

/// Red's line, or what he has to say now: "Down!" while Arthur bolts, and
/// that the walk is on foot for a while after a vehicle was asked for
/// (`asked` seconds ago).
fn shouted(said: &'static str, bolting: bool, asked: Option<f32>) -> &'static str {
    if bolting {
        text::SHOUT_DOWN
    } else if asked.is_some_and(|ago| ago < ON_FOOT_SECONDS) {
        text::ON_FOOT
    } else {
        said
    }
}

/// When F or H was last pressed on the walk, in elapsed seconds: the
/// vehicles and the rescue helicopter stay out of it.
pub(super) fn note_ride_asked(
    time: Res<Time>,
    actions: Res<Actions<GameAction>>,
    expedition: Res<State<Expedition>>,
    mut asked: ResMut<RideAsked>,
) {
    let riding =
        actions.just_pressed(GameAction::Interact) || actions.just_pressed(GameAction::Rescue);
    if riding && *expedition.get() == Expedition::UnderWay {
        asked.0 = Some(time.elapsed_secs());
    }
}

/// When a ride was last asked for on the walk (`note_ride_asked`).
#[derive(Resource, Default)]
pub(super) struct RideAsked(Option<f32>);

/// The texts the panel shows.
type PanelTexts<'w, 's> = (
    Query<'w, 's, &'static mut Text, (With<Title>, Without<Objective>, Without<RedSays>)>,
    Query<'w, 's, &'static mut Text, (With<Objective>, Without<Title>, Without<RedSays>)>,
    Query<'w, 's, &'static mut Text, (With<RedSays>, Without<Title>, Without<Objective>)>,
);

pub(super) fn update_story_hud(
    time: Res<Time>,
    (chapter, walk, asked): (Res<Chapter>, Res<Walk>, Res<RideAsked>),
    arthurs: Query<&Arthur>,
    mut panels: Query<&mut Visibility, With<StoryHud>>,
    (mut titles, mut objectives, mut lines): PanelTexts,
) {
    let now = time.elapsed_secs();
    let shown = told(chapter.stage, walk.leg).map(|told| {
        let since = match told {
            Told::One(_) => chapter.since,
            Told::Four(_) => walk.since(),
        };
        panel_text(told, now - since)
    });
    for mut panel in &mut panels {
        panel.set_if_neq(if shown.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    let Some((title, objective, said)) = shown else {
        return;
    };
    let bolting = arthurs.iter().any(Arthur::panicking);
    let said = shouted(said, bolting, asked.0.map(|at| now - at));
    set_texts(&mut titles, title);
    set_texts(&mut objectives, objective);
    set_texts(&mut lines, said);
}

fn set_texts<'a>(texts: impl IntoIterator<Item = Mut<'a, Text>>, shown: &str) {
    for mut text in texts {
        if text.0 != shown {
            shown.clone_into(&mut text.0);
        }
    }
}

/// Steps aside for a cut scene's letterbox; `update_story_hud` brings it back.
pub(super) fn hide_story_hud(mut panels: Query<&mut Visibility, With<StoryHud>>) {
    for mut panel in &mut panels {
        panel.set_if_neq(Visibility::Hidden);
    }
}

pub(super) fn despawn_story_hud(mut commands: Commands, panels: Query<Entity, With<StoryHud>>) {
    for panel in &panels {
        commands.entity(panel).despawn();
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;
    use crate::states::InGamePhase;
    use crate::ui::tests::{displayed, hud_app};

    #[test]
    fn death_hides_story_prompts_and_restores_them_on_running() {
        let mut app = hud_app();
        app.init_resource::<Chapter>()
            .init_resource::<Walk>()
            .init_resource::<RideAsked>();
        app.world_mut().resource_mut::<Chapter>().stage = Stage::Done;
        app.world_mut().resource_mut::<Walk>().leg = Leg::Ridge;
        let mut arthur = Arthur::new();
        arthur.bolt(Vec2::X, 0.0);
        app.world_mut().spawn(arthur);
        app.world_mut()
            .run_system_once(spawn_story_hud)
            .expect("story HUD spawns");
        app.world_mut()
            .run_system_once(update_story_hud)
            .expect("story HUD updates");
        app.update();

        let world = app.world_mut();
        let (line_entity, line) = world
            .query_filtered::<(Entity, &Text), With<RedSays>>()
            .single(world)
            .expect("Red's line");
        assert_eq!(line.0, text::SHOUT_DOWN);
        assert!(displayed(world, line_entity));

        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Dead);
        app.update();
        assert!(
            !displayed(app.world(), line_entity),
            "the Down! action prompt steps aside"
        );

        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Running);
        app.update();
        assert!(displayed(app.world(), line_entity));

        app.world_mut().resource_mut::<Walk>().leg = Leg::Done;
        app.world_mut()
            .run_system_once(update_story_hud)
            .expect("finished chapters hide the story");
        app.update();
        assert!(!displayed(app.world(), line_entity));
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Dead);
        app.update();
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Running);
        app.update();
        assert!(
            !displayed(app.world(), line_entity),
            "a previously hidden story stays hidden"
        );
    }

    #[test]
    fn both_chapters_have_a_line_per_stage() {
        assert_eq!(text::CHAPTER_ONE_OBJECTIVES.len(), Stage::Done as usize + 1);
        assert_eq!(text::CHAPTER_ONE_LINES.len(), Stage::Done as usize + 1);
        assert_eq!(text::CHAPTER_FOUR_OBJECTIVES.len(), Leg::Done as usize + 1);
        assert_eq!(text::CHAPTER_FOUR_LINES.len(), Leg::Done as usize + 1);
    }

    #[test]
    fn the_panel_tells_whichever_chapter_is_under_way() {
        assert_eq!(
            told(Stage::Unmarked, Leg::Waiting),
            Some(Told::One(Stage::Unmarked))
        );
        assert_eq!(told(Stage::Done, Leg::Ridge), Some(Told::Four(Leg::Ridge)));
        assert_eq!(told(Stage::Done, Leg::Done), None);
        let (title, objective, said) = panel_text(Told::Four(Leg::Ridge), 1.0);
        assert_eq!(title, text::CHAPTER_FOUR_TITLE);
        assert_eq!(
            objective,
            text::CHAPTER_FOUR_OBJECTIVES[Leg::Ridge as usize]
        );
        assert_eq!(said, text::CHAPTER_FOUR_LINES[Leg::Ridge as usize]);
        assert_eq!(panel_text(Told::Four(Leg::Ridge), 60.0).2, "");
    }

    #[test]
    fn red_speaks_as_a_stage_begins() {
        let (title, _, said) = panel_text(Told::One(Stage::Unmarked), 1.0);
        assert_eq!(title, text::CHAPTER_ONE_TITLE);
        assert!(said.contains("nuts"));
        assert_eq!(panel_text(Told::One(Stage::Unmarked), 60.0).2, "");
    }

    #[test]
    fn red_shouts_down_while_arthur_bolts_and_says_the_walk_is_on_foot() {
        let line = text::CHAPTER_FOUR_LINES[Leg::Ridge as usize];
        assert_eq!(shouted(line, true, None), text::SHOUT_DOWN);
        assert_eq!(shouted(line, false, Some(1.0)), text::ON_FOOT);
        assert_eq!(shouted(line, false, Some(ON_FOOT_SECONDS + 0.1)), line);
        assert_eq!(shouted(line, false, None), line);
    }
}
