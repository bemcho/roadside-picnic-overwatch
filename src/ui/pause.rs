use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;

use super::{PauseMenuRoot, text};
use crate::states::{PausePage, SaveMenu};

pub(super) struct PausePlugin;

impl Plugin for PausePlugin {
    fn build(&self, app: &mut App) {
        app.add_sub_state::<PausePage>()
            .add_systems(OnEnter(PausePage::Menu), spawn_pause_menu)
            .add_systems(OnEnter(PausePage::ConfirmQuit), spawn_confirmation);
    }
}

pub(super) fn spawn_pause_menu(mut commands: Commands) {
    draw(&mut commands, PausePage::Menu);
}

fn spawn_confirmation(mut commands: Commands) {
    draw(&mut commands, PausePage::ConfirmQuit);
}

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Action {
    Open,
    Cancel,
    Quit,
}

fn draw(commands: &mut Commands, page: PausePage) {
    let root = commands
        .spawn((
            PauseMenuRoot,
            DespawnOnExit(page),
            GlobalZIndex(16),
            Node {
                position_type: PositionType::Absolute,
                width: percent(100),
                height: percent(100),
                flex_direction: FlexDirection::Column,
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                row_gap: px(12),
                ..default()
            },
            BackgroundColor(Color::srgba(0.01, 0.02, 0.025, 0.82)),
        ))
        .id();
    let (heading, buttons): (_, &[(Action, &str)]) = match page {
        PausePage::Menu => (text::PAUSE_TITLE, &[(Action::Open, text::PAUSE_QUIT)]),
        PausePage::ConfirmQuit => (
            text::PAUSE_CONFIRM,
            &[
                (Action::Cancel, text::PAUSE_CANCEL),
                (Action::Quit, text::PAUSE_QUIT),
            ],
        ),
    };
    commands.spawn((
        ChildOf(root),
        Text::new(heading),
        TextFont {
            font_size: FontSize::Px(32.0),
            ..default()
        },
        TextLayout::justify(Justify::Center),
    ));
    if page == PausePage::Menu {
        commands.spawn((
            ChildOf(root),
            Text::new(text::PAUSE_HINT),
            TextLayout::justify(Justify::Center),
            TextFont {
                font_size: FontSize::Px(18.0),
                ..default()
            },
        ));
    }
    let row = commands
        .spawn((
            ChildOf(root),
            Node {
                column_gap: px(12),
                ..default()
            },
        ))
        .id();
    for &(action, label) in buttons {
        commands
            .spawn((
                ChildOf(row),
                action,
                Node {
                    padding: UiRect::axes(px(24), px(9)),
                    border: UiRect::all(px(1)),
                    ..default()
                },
                BorderColor::all(Color::srgb(0.63, 0.65, 0.58)),
                BackgroundColor(Color::srgb(0.18, 0.21, 0.19)),
            ))
            .with_child((
                Text::new(label),
                TextFont {
                    font_size: FontSize::Px(20.0),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .observe(click);
    }
}

fn click(
    event: On<PointerClick>,
    buttons: Query<&Action>,
    page: Res<State<PausePage>>,
    save_menu: Res<State<SaveMenu>>,
    mut next: ResMut<NextState<PausePage>>,
    mut exits: MessageWriter<AppExit>,
) {
    if event.button != PointerButton::Primary || *save_menu.get() != SaveMenu::Closed {
        return;
    }
    match (page.get(), buttons.get(event.entity)) {
        (PausePage::Menu, Ok(Action::Open)) => next.set(PausePage::ConfirmQuit),
        (PausePage::ConfirmQuit, Ok(Action::Cancel)) => next.set(PausePage::Menu),
        (PausePage::ConfirmQuit, Ok(Action::Quit)) => {
            exits.write(AppExit::Success);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::states::{AppState, InGamePhase, toggle_pause};
    use bevy::camera::NormalizedRenderTarget;
    use bevy::picking::{
        backend::HitData,
        events::Pointer,
        pointer::{Location, PointerId},
    };
    use bevy::state::app::StatesPlugin;

    fn click_action(app: &mut App, action: Action, button: PointerButton) {
        let w = app.world_mut();
        let entity = w
            .query::<(Entity, &Action)>()
            .iter(w)
            .find(|(_, a)| **a == action)
            .unwrap()
            .0;
        w.trigger(PointerClick {
            entity,
            button,
            pointer: Pointer::new(
                PointerId::Mouse,
                Location {
                    target: NormalizedRenderTarget::None {
                        width: 1,
                        height: 1,
                    },
                    position: Vec2::ZERO,
                },
            ),
            hit: HitData::new(Entity::PLACEHOLDER, 0.0, None, None),
            duration: default(),
            count: 1,
        });
        app.update();
    }

    fn key(app: &mut App, code: KeyCode) {
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(code);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset_all();
        app.update();
    }

    #[test]
    fn quitting_requires_two_distinct_primary_clicks() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .init_state::<SaveMenu>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_plugins(PausePlugin)
            .add_systems(Update, toggle_pause);
        app.update();
        key(&mut app, KeyCode::Escape);
        for code in [KeyCode::KeyQ, KeyCode::Enter, KeyCode::F12] {
            key(&mut app, code);
        }
        let page = |app: &App| *app.world().resource::<State<PausePage>>().get();
        assert_eq!(page(&app), PausePage::Menu);
        click_action(&mut app, Action::Open, PointerButton::Primary);
        assert_eq!(page(&app), PausePage::ConfirmQuit);
        key(&mut app, KeyCode::Enter);
        click_action(&mut app, Action::Quit, PointerButton::Secondary);
        assert_eq!(page(&app), PausePage::ConfirmQuit);
        click_action(&mut app, Action::Cancel, PointerButton::Primary);
        assert_eq!(page(&app), PausePage::Menu);
        click_action(&mut app, Action::Open, PointerButton::Primary);
        key(&mut app, KeyCode::Escape);
        assert_eq!(page(&app), PausePage::Menu);
        click_action(&mut app, Action::Open, PointerButton::Primary);
        assert!(app.should_exit().is_none());
        click_action(&mut app, Action::Quit, PointerButton::Primary);
        assert_eq!(app.should_exit(), Some(AppExit::Success));
    }
}
