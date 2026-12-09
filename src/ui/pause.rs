//! The pause menu: a list moved through with the arrows (Resume, Save, Load,
//! Quit) and the question Quit asks first. The mouse picks too. Esc is
//! `states::toggle_pause`'s: back from the question, else back to the Zone.

use bevy::camera::visibility::VisibilitySystems;
use bevy::ecs::system::SystemParam;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;

use gt_settings::{MenuKey, menu_keys, step};

use super::saves::{LIT_BACKGROUND, quit};
use super::{PauseMenuRoot, text};
use crate::states::{CutScene, InGamePhase, PausePage, SaveMenu};

pub(super) struct PausePlugin;

impl Plugin for PausePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<gt_settings::OpenSettings>()
            .add_message::<PausePointer>()
            .add_sub_state::<PausePage>()
            .init_resource::<PauseCursor>()
            .add_systems(OnEnter(InGamePhase::Paused), reset_menu_cursor)
            .add_systems(OnEnter(PausePage::Menu), spawn_pause_menu)
            .add_systems(
                OnEnter(PausePage::ConfirmQuit),
                (reset_question_cursor, spawn_confirmation),
            )
            .add_systems(
                Update,
                (
                    // The pointer's presses come before the keys of the frame.
                    act_on_pause_pointer,
                    // A save or load list over the pause has the keys, and so
                    // does the settings screen, which covers the window.
                    read_pause_keys
                        .run_if(in_state(SaveMenu::Closed))
                        .run_if(gt_hud::keys_on_world()),
                    style_pause_items,
                )
                    .chain()
                    .run_if(in_state(InGamePhase::Paused)),
            )
            .add_systems(
                // `gt_settings` opens and closes its screen with `Commands` in
                // `Update`, so `SettingsOpen` is there for a reader only once
                // `Update` has finished; read before visibility propagates in
                // `PostUpdate`, the list goes on the frame the panel is drawn,
                // not a frame later.
                PostUpdate,
                hide_pause_contents
                    .before(VisibilitySystems::VisibilityPropagate)
                    .run_if(in_state(InGamePhase::Paused)),
            );
    }
}

/// One button of the pause list or of the quit question.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PauseItem {
    Resume,
    Save,
    Load,
    Settings,
    Quit,
    Cancel,
    Exit,
}

impl PauseItem {
    fn label(self) -> &'static str {
        match self {
            PauseItem::Resume => text::PAUSE_RESUME,
            PauseItem::Save => text::PAUSE_SAVE,
            PauseItem::Load => text::PAUSE_LOAD,
            PauseItem::Settings => text::PAUSE_SETTINGS,
            PauseItem::Quit | PauseItem::Exit => text::PAUSE_QUIT,
            PauseItem::Cancel => text::PAUSE_CANCEL,
        }
    }
}

/// The list's heading, hint and buttons, as one thing to hide: the settings
/// screen covers the window around its own small panel, so the list under it
/// would show at the edges.
#[derive(Component)]
pub(super) struct PauseContents;

/// A page's buttons in the order the keys move through them.
pub(super) fn items(page: PausePage) -> Vec<PauseItem> {
    match page {
        PausePage::Menu => {
            let mut items = vec![PauseItem::Resume];
            // The web build keeps no saves: no lists to open.
            if cfg!(not(target_arch = "wasm32")) {
                items.extend([PauseItem::Save, PauseItem::Load]);
            }
            items.extend([PauseItem::Settings, PauseItem::Quit]);
            items
        }
        PausePage::ConfirmQuit => vec![PauseItem::Cancel, PauseItem::Exit],
    }
}

/// The lit button of each page, by its place in [`items`].
#[derive(Resource, Default)]
pub(super) struct PauseCursor {
    pub menu: usize,
    pub question: usize,
}

impl PauseCursor {
    fn lit(&self, page: PausePage) -> Option<PauseItem> {
        let at = match page {
            PausePage::Menu => self.menu,
            PausePage::ConfirmQuit => self.question,
        };
        items(page).get(at).copied()
    }

    /// Lights `item`; false, and nothing moves, if `page` does not have it.
    fn light(&mut self, page: PausePage, item: PauseItem) -> bool {
        let Some(index) = items(page).iter().position(|&other| other == item) else {
            return false;
        };
        match page {
            PausePage::Menu => self.menu = index,
            PausePage::ConfirmQuit => self.question = index,
        }
        true
    }
}

fn reset_menu_cursor(mut cursor: ResMut<PauseCursor>) {
    cursor.menu = 0;
}

/// The question starts on Cancel, so a second Enter does not quit.
fn reset_question_cursor(mut cursor: ResMut<PauseCursor>) {
    cursor.question = 0;
}

/// What a pause button can change.
#[derive(SystemParam)]
struct PauseEffects<'w> {
    phase: ResMut<'w, NextState<InGamePhase>>,
    page: ResMut<'w, NextState<PausePage>>,
    save_menu: ResMut<'w, NextState<SaveMenu>>,
    scene: Option<Res<'w, State<CutScene>>>,
    opens_settings: MessageWriter<'w, gt_settings::OpenSettings>,
    exits: MessageWriter<'w, AppExit>,
}

impl PauseEffects<'_> {
    fn act(&mut self, item: PauseItem) {
        // A save cannot hold a cut scene's moment: F5 and L refuse there too.
        let in_scene = self
            .scene
            .as_ref()
            .is_some_and(|scene| *scene.get() == CutScene::Playing);
        match item {
            PauseItem::Resume => self.phase.set(InGamePhase::Running),
            PauseItem::Save | PauseItem::Load if in_scene => {}
            PauseItem::Save => self.save_menu.set(SaveMenu::Save),
            PauseItem::Load => self.save_menu.set(SaveMenu::Load),
            // The screen has the keys while it is up; the Esc that closes it
            // is not a resume (`gt_hud::keys_on_world`).
            PauseItem::Settings => {
                self.opens_settings.write(gt_settings::OpenSettings);
            }
            PauseItem::Quit => self.page.set(PausePage::ConfirmQuit),
            PauseItem::Cancel => self.page.set(PausePage::Menu),
            PauseItem::Exit => quit("the pause menu", &mut self.exits),
        }
    }
}

/// What the pointer did to a button: observers say it, `act_on_pause_pointer`
/// acts on it in `Update`, like the settings screen's pointer.
#[derive(Message, Clone, Copy, Debug)]
enum PausePointer {
    Hover(PauseItem),
    Click(PauseItem),
}

/// Reads every pointer message of the frame, so none is left for a later one.
/// While a save or load list is over the pause the list holds still: it acts
/// on none, hovers included.
fn act_on_pause_pointer(
    mut pointer: MessageReader<PausePointer>,
    page: Res<State<PausePage>>,
    save_menu: Res<State<SaveMenu>>,
    mut cursor: ResMut<PauseCursor>,
    mut effects: PauseEffects,
) {
    let held = *save_menu.get() != SaveMenu::Closed;
    for &event in pointer.read() {
        if held {
            continue;
        }
        match event {
            PausePointer::Hover(item) => {
                cursor.light(*page.get(), item);
            }
            PausePointer::Click(item) => {
                if cursor.light(*page.get(), item) {
                    effects.act(item);
                }
            }
        }
    }
}

fn read_pause_keys(
    keys: Res<ButtonInput<KeyCode>>,
    page: Res<State<PausePage>>,
    mut cursor: ResMut<PauseCursor>,
    mut effects: PauseEffects,
) {
    let page = *page.get();
    for key in menu_keys(&keys) {
        match (page, key) {
            (PausePage::Menu, MenuKey::Up | MenuKey::Down) => {
                cursor.menu = step(cursor.menu, items(page).len(), key == MenuKey::Down);
            }
            (PausePage::ConfirmQuit, MenuKey::Left | MenuKey::Up) => {
                cursor.light(page, PauseItem::Cancel);
            }
            (PausePage::ConfirmQuit, MenuKey::Right | MenuKey::Down) => {
                cursor.light(page, PauseItem::Exit);
            }
            (_, MenuKey::Confirm) => {
                if let Some(item) = cursor.lit(page) {
                    effects.act(item);
                }
            }
            _ => {}
        }
    }
}

const ITEM_BACKGROUND: Color = Color::srgb(0.18, 0.21, 0.19);

fn style_pause_items(
    page: Res<State<PausePage>>,
    cursor: Res<PauseCursor>,
    mut buttons: Query<(&PauseItem, &mut BackgroundColor)>,
) {
    let lit = cursor.lit(*page.get());
    for (&item, mut background) in &mut buttons {
        let color = if lit == Some(item) {
            LIT_BACKGROUND
        } else {
            ITEM_BACKGROUND
        };
        background.set_if_neq(BackgroundColor(color));
    }
}

/// The settings screen's panel is small and the pause list's root is a dim
/// backdrop, not a covering panel: the list's words and buttons are hidden
/// while the screen is up and come back as they were, the same cursor lit
/// (Settings, which opened it), once it closes. In `PostUpdate`, before
/// visibility propagates: see its registration.
fn hide_pause_contents(
    settings: Option<Res<gt_settings::SettingsOpen>>,
    mut contents: Query<&mut Visibility, With<PauseContents>>,
) {
    let wanted = if settings.is_some() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut visibility in &mut contents {
        visibility.set_if_neq(wanted);
    }
}

pub(super) fn spawn_pause_menu(mut commands: Commands) {
    draw(&mut commands, PausePage::Menu);
}

fn spawn_confirmation(mut commands: Commands) {
    draw(&mut commands, PausePage::ConfirmQuit);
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
    // The list stacks its buttons; the question sets its two side by side.
    let (heading, direction, min_width) = match page {
        PausePage::Menu => (text::PAUSE_TITLE, FlexDirection::Column, Val::VMin(24.0)),
        PausePage::ConfirmQuit => (text::PAUSE_CONFIRM, FlexDirection::Row, Val::Auto),
    };
    commands.spawn((
        ChildOf(root),
        PauseContents,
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
            PauseContents,
            Text::new(text::PAUSE_HINT),
            TextLayout::justify(Justify::Center),
            TextFont {
                font_size: FontSize::Px(18.0),
                ..default()
            },
        ));
    }
    let list = commands
        .spawn((
            ChildOf(root),
            PauseContents,
            Node {
                flex_direction: direction,
                row_gap: px(8),
                column_gap: px(12),
                ..default()
            },
        ))
        .id();
    for item in items(page) {
        commands
            .spawn((
                ChildOf(list),
                item,
                Node {
                    min_width,
                    justify_content: JustifyContent::Center,
                    padding: UiRect::axes(px(24), px(9)),
                    border: UiRect::all(px(1)),
                    ..default()
                },
                BorderColor::all(Color::srgb(0.63, 0.65, 0.58)),
                BackgroundColor(ITEM_BACKGROUND),
            ))
            .with_child((
                Text::new(item.label()),
                TextFont {
                    font_size: FontSize::Px(20.0),
                    ..default()
                },
                Pickable::IGNORE,
            ))
            .observe(click)
            .observe(hover);
    }
}

fn click(
    event: On<PointerClick>,
    buttons: Query<&PauseItem>,
    mut pointer: MessageWriter<PausePointer>,
) {
    if event.button != PointerButton::Primary {
        return;
    }
    if let Ok(&item) = buttons.get(event.entity) {
        pointer.write(PausePointer::Click(item));
    }
}

/// On moving, not on entering: a button drawn under a resting pointer must not
/// take the cursor from the keys.
fn hover(
    event: On<PointerMove>,
    buttons: Query<&PauseItem>,
    mut pointer: MessageWriter<PausePointer>,
) {
    if let Ok(&item) = buttons.get(event.entity) {
        pointer.write(PausePointer::Hover(item));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::states::{AppState, toggle_pause};
    use crate::ui::pointer_test;
    use bevy::state::app::StatesPlugin;

    /// The pause plugin in the running Zone, with the pause toggle.
    fn zone() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .insert_state(AppState::InGame)
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .init_state::<SaveMenu>()
            .init_resource::<ButtonInput<KeyCode>>()
            // The settings screen's focus condition (`keys_on_world`); the HUD
            // plugin that keeps it current is not part of this app.
            .init_resource::<gt_hud::WorldInput>()
            .add_plugins(PausePlugin)
            .add_systems(Update, toggle_pause);
        app.update();
        app
    }

    /// The same, paused: the list is up.
    fn paused() -> App {
        let mut app = zone();
        key(&mut app, KeyCode::Escape);
        app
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

    /// A click of `button` on the item's node, not yet run.
    fn press_item(app: &mut App, item: PauseItem, button: PointerButton) {
        let w = app.world_mut();
        let entity = w
            .query::<(Entity, &PauseItem)>()
            .iter(w)
            .find(|(_, other)| **other == item)
            .expect("the page shows it")
            .0;
        pointer_test::click(w, entity, button);
    }

    fn click_item(app: &mut App, item: PauseItem, button: PointerButton) {
        press_item(app, item, button);
        app.update();
        // The click acts in `Update`, so the page moves in the next frame's
        // transition.
        app.update();
    }

    fn phase(app: &App) -> InGamePhase {
        app.world().resource::<State<InGamePhase>>().get().clone()
    }

    fn page(app: &App) -> PausePage {
        *app.world().resource::<State<PausePage>>().get()
    }

    fn save_menu(app: &App) -> SaveMenu {
        *app.world().resource::<State<SaveMenu>>().get()
    }

    fn cursor(app: &App) -> &PauseCursor {
        app.world().resource::<PauseCursor>()
    }

    #[test]
    fn the_list_wraps_and_enter_resumes() {
        let mut app = paused();
        assert_eq!(phase(&app), InGamePhase::Paused);
        assert_eq!(cursor(&app).menu, 0);
        key(&mut app, KeyCode::ArrowUp);
        assert_eq!(cursor(&app).menu, 4);
        key(&mut app, KeyCode::ArrowDown);
        assert_eq!(cursor(&app).menu, 0);
        key(&mut app, KeyCode::Enter);
        assert_eq!(phase(&app), InGamePhase::Running);
    }

    #[test]
    fn quit_asks_first_and_starts_on_cancel() {
        let mut app = paused();
        key(&mut app, KeyCode::ArrowUp);
        key(&mut app, KeyCode::Enter);
        assert_eq!(page(&app), PausePage::ConfirmQuit);
        assert_eq!(cursor(&app).question, 0);
        key(&mut app, KeyCode::Enter);
        assert_eq!(page(&app), PausePage::Menu);
        assert_eq!(cursor(&app).menu, 4);
        key(&mut app, KeyCode::Enter);
        for (code, lit) in [
            (KeyCode::ArrowRight, 1),
            (KeyCode::ArrowLeft, 0),
            (KeyCode::ArrowDown, 1),
        ] {
            key(&mut app, code);
            assert_eq!(cursor(&app).question, lit, "{code:?}");
        }
        assert!(app.should_exit().is_none());
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.should_exit(), Some(AppExit::Success));
    }

    #[test]
    fn escape_on_the_question_goes_back_to_the_list() {
        let mut app = paused();
        key(&mut app, KeyCode::ArrowUp);
        key(&mut app, KeyCode::Enter);
        key(&mut app, KeyCode::Escape);
        assert_eq!(page(&app), PausePage::Menu);
        assert_eq!(phase(&app), InGamePhase::Paused);
    }

    #[test]
    fn save_and_load_open_their_lists_over_the_pause() {
        let mut app = paused();
        key(&mut app, KeyCode::ArrowDown);
        key(&mut app, KeyCode::Enter);
        assert_eq!(save_menu(&app), SaveMenu::Save);
        assert_eq!(phase(&app), InGamePhase::Paused);
        key(&mut app, KeyCode::ArrowDown);
        assert_eq!(cursor(&app).menu, 1, "the save list has the keys");
        app.world_mut()
            .resource_mut::<NextState<SaveMenu>>()
            .set(SaveMenu::Closed);
        app.update();
        key(&mut app, KeyCode::ArrowDown);
        key(&mut app, KeyCode::Enter);
        assert_eq!(save_menu(&app), SaveMenu::Load);
    }

    #[test]
    fn the_lists_stay_shut_in_a_cut_scene() {
        let mut app = paused();
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Playing);
        app.update();
        key(&mut app, KeyCode::ArrowDown);
        for _ in [PauseItem::Save, PauseItem::Load] {
            key(&mut app, KeyCode::Enter);
            assert_eq!(save_menu(&app), SaveMenu::Closed);
            key(&mut app, KeyCode::ArrowDown);
        }
    }

    #[test]
    fn clicks_pick_items_as_before() {
        let mut app = paused();
        click_item(&mut app, PauseItem::Quit, PointerButton::Primary);
        assert_eq!(page(&app), PausePage::ConfirmQuit);
        click_item(&mut app, PauseItem::Exit, PointerButton::Secondary);
        assert_eq!(page(&app), PausePage::ConfirmQuit);
        assert!(app.should_exit().is_none());
        click_item(&mut app, PauseItem::Cancel, PointerButton::Primary);
        assert_eq!(page(&app), PausePage::Menu);
        click_item(&mut app, PauseItem::Quit, PointerButton::Primary);
        key(&mut app, KeyCode::Escape);
        assert_eq!(page(&app), PausePage::Menu);
        click_item(&mut app, PauseItem::Quit, PointerButton::Primary);
        assert!(app.should_exit().is_none());
        click_item(&mut app, PauseItem::Exit, PointerButton::Primary);
        assert_eq!(app.should_exit(), Some(AppExit::Success));
    }

    #[test]
    fn a_click_moves_the_page_one_frame_after_it() {
        let mut app = paused();
        press_item(&mut app, PauseItem::Quit, PointerButton::Primary);
        app.update();
        assert_eq!(page(&app), PausePage::Menu);
        app.update();
        assert_eq!(page(&app), PausePage::ConfirmQuit);
    }

    #[test]
    fn the_pause_list_holds_still_under_the_save_list() {
        let mut app = paused();
        app.world_mut()
            .resource_mut::<NextState<SaveMenu>>()
            .set(SaveMenu::Save);
        app.update();
        let w = app.world_mut();
        let settings = w
            .query::<(Entity, &PauseItem)>()
            .iter(w)
            .find(|(_, item)| **item == PauseItem::Settings)
            .expect("the list shows Settings")
            .0;
        pointer_test::hover(w, settings);
        app.update();
        press_item(&mut app, PauseItem::Quit, PointerButton::Primary);
        app.update();
        app.update();
        assert_eq!(cursor(&app).menu, 0, "no hover or click moved the cursor");
        assert_eq!(page(&app), PausePage::Menu);
        // The messages were read and dropped: none acts once the list closes.
        app.world_mut()
            .resource_mut::<NextState<SaveMenu>>()
            .set(SaveMenu::Closed);
        app.update();
        app.update();
        assert_eq!(cursor(&app).menu, 0);
        assert_eq!(page(&app), PausePage::Menu);
    }
}
