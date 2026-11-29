//! Chapter 1's lines on the HUD, top centre under the stats: the chapter's
//! title, what to do now and, for a while after each stage begins, what Red
//! says. While a cut scene plays the panel steps aside for its letterbox;
//! once the galosh is home (the epilogue is a cut scene) it goes.

use bevy::prelude::*;

use super::{Chapter, Stage};
use crate::ui::text;

/// How long Red's line stays up.
const LINE_SECONDS: f32 = 9.0;

#[derive(Component)]
pub(super) struct StoryHud;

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
            panel.spawn(line(
                text::CHAPTER_ONE_TITLE,
                16.0,
                Color::srgb(0.75, 0.75, 0.7),
            ));
            panel.spawn((Objective, line("", 19.0, Color::srgb(0.97, 0.9, 0.66))));
            panel.spawn((RedSays, line("", 17.0, Color::srgb(0.85, 0.88, 0.95))));
        });
}

/// What the panel shows `seconds` into a stage: the objective and Red's
/// line; nothing once the chapter is done.
fn panel_text(stage: Stage, seconds: f32) -> Option<(&'static str, &'static str)> {
    if stage == Stage::Done {
        return None;
    }
    let index = stage as usize;
    let said = if seconds < LINE_SECONDS {
        text::CHAPTER_ONE_LINES[index]
    } else {
        ""
    };
    Some((text::CHAPTER_ONE_OBJECTIVES[index], said))
}

pub(super) fn update_story_hud(
    time: Res<Time>,
    chapter: Res<Chapter>,
    mut panels: Query<&mut Visibility, With<StoryHud>>,
    mut objectives: Query<&mut Text, (With<Objective>, Without<RedSays>)>,
    mut lines: Query<&mut Text, (With<RedSays>, Without<Objective>)>,
) {
    let shown = panel_text(chapter.stage, time.elapsed_secs() - chapter.since);
    for mut panel in &mut panels {
        panel.set_if_neq(if shown.is_some() {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
    let Some((objective, said)) = shown else {
        return;
    };
    for mut text in &mut objectives {
        if text.0 != objective {
            objective.clone_into(&mut text.0);
        }
    }
    for mut text in &mut lines {
        if text.0 != said {
            said.clone_into(&mut text.0);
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
    use super::*;

    #[test]
    fn red_speaks_as_a_stage_begins_and_the_panel_goes_when_done() {
        let Some((_, said)) = panel_text(Stage::Unmarked, 1.0) else {
            panic!("shown");
        };
        assert!(said.contains("nuts"));
        assert_eq!(
            panel_text(Stage::Unmarked, 60.0).map(|(_, said)| said),
            Some("")
        );
        assert!(panel_text(Stage::Done, 0.0).is_none());
    }

    #[test]
    fn every_stage_has_an_objective() {
        assert_eq!(text::CHAPTER_ONE_OBJECTIVES.len(), Stage::Done as usize + 1);
        assert_eq!(text::CHAPTER_ONE_LINES.len(), Stage::Done as usize + 1);
    }
}
