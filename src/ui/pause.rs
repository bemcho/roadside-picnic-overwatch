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

#[derive(Component, Clone, Copy)]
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
            GlobalZIndex(5),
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
                Button,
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
