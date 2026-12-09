//! The pause menu: a list moved through with the arrows (Resume, Save, Load,
//! Settings, Quit) and the question Quit asks first, both `gt_settings`'
//! dialogs in Roadside's look. The mouse picks too. Esc is
//! `states::toggle_pause`'s: back from the question, else back to the Zone.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;

use gt_settings::{
    Dialog, DialogChoice, DialogChosen, DialogCursor, DialogDirection, DialogRow, DialogStyle,
    DialogSystems, TextLook,
};

use super::saves::{LIT_BACKGROUND, quit};
use super::{PauseMenuRoot, text};
use crate::states::{CutScene, InGamePhase, PausePage, SaveMenu};

pub(super) struct PausePlugin;

impl Plugin for PausePlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<gt_settings::OpenSettings>()
            .add_sub_state::<PausePage>()
            .init_resource::<PauseLit>()
            .add_systems(OnExit(InGamePhase::Paused), reset_lit)
            .add_systems(OnEnter(InGamePhase::Paused), light_resume)
            .add_systems(OnEnter(PausePage::Menu), spawn_pause_menu)
            .add_systems(OnEnter(PausePage::ConfirmQuit), spawn_confirmation)
            .add_systems(
                Update,
                // What the dialog chose acts in the frame it was chosen.
                act_on_pause
                    .after(DialogSystems::Input)
                    .before(DialogSystems::Draw)
                    .run_if(in_state(InGamePhase::Paused)),
            );
    }
}

/// One button of the pause list or of the quit question.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

/// Which page a pause dialog is: what its rows pick.
#[derive(Component)]
struct PauseDialog(PausePage);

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

/// The list's last picked row, so it comes back lit when the question is
/// answered with Cancel.
#[derive(Resource, Default)]
pub(super) struct PauseLit(usize);

fn reset_lit(mut lit: ResMut<PauseLit>) {
    lit.0 = 0;
}

/// Entering the pause again while paused (F5, or a save made from its list, sets
/// the phase to `Paused` over `Paused`) runs `OnEnter` but does not respawn the
/// list, so the live cursor goes back to Resume here, as `PauseLit` does on
/// `OnExit`. A first entry finds no list yet: it spawns on `PauseLit`.
fn light_resume(mut dialogs: Query<(&PauseDialog, &mut DialogCursor)>) {
    for (&PauseDialog(page), mut cursor) in &mut dialogs {
        if page == PausePage::Menu {
            *cursor = DialogCursor::at(0);
        }
    }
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

/// What a pause dialog picked, acted on. Esc is not ours: `toggle_pause` takes
/// the question back to the list and the list back to the Zone.
fn act_on_pause(
    mut chosen: MessageReader<DialogChosen>,
    dialogs: Query<&PauseDialog>,
    mut lit: ResMut<PauseLit>,
    mut effects: PauseEffects,
) {
    for &DialogChosen { dialog, choice } in chosen.read() {
        let (Ok(&PauseDialog(page)), DialogChoice::Row(row)) = (dialogs.get(dialog), choice) else {
            continue;
        };
        if page == PausePage::Menu {
            lit.0 = row;
        }
        if let Some(&item) = items(page).get(row) {
            effects.act(item);
        }
    }
}

pub(super) fn spawn_pause_menu(mut commands: Commands, lit: Res<PauseLit>) {
    let rows = items(PausePage::Menu).into_iter().map(label_row).collect();
    commands.spawn((
        Dialog {
            title: text::PAUSE_TITLE.to_owned(),
            hint: text::PAUSE_HINT.to_owned(),
            rows,
            direction: DialogDirection::Column,
            delete_button: None,
        },
        pause_style(Val::VMin(24.0)),
        DialogCursor::at(lit.0),
        PauseDialog(PausePage::Menu),
        PauseMenuRoot,
        DespawnOnExit(PausePage::Menu),
    ));
}

fn spawn_confirmation(mut commands: Commands) {
    let rows = items(PausePage::ConfirmQuit)
        .into_iter()
        .map(label_row)
        .collect();
    commands.spawn((
        Dialog {
            title: text::PAUSE_CONFIRM.to_owned(),
            hint: String::new(),
            rows,
            direction: DialogDirection::Row,
            delete_button: None,
        },
        pause_style(Val::Auto),
        // On Cancel, so a second Enter does not quit.
        DialogCursor::at(0),
        PauseDialog(PausePage::ConfirmQuit),
        PauseMenuRoot,
        DespawnOnExit(PausePage::ConfirmQuit),
    ));
}

fn label_row(item: PauseItem) -> DialogRow {
    DialogRow::new(item.label())
}

/// The pause list's look: a dim backdrop over the game, the words and the
/// bordered buttons in the middle of it. `min_width` is the buttons': the list
/// sets them wide, the question lets them fit their words.
pub(super) fn pause_style(min_width: Val) -> DialogStyle {
    let look = |size: f32, layout: TextLayout| TextLook {
        size: FontSize::Px(size),
        color: Color::WHITE,
        layout,
    };
    DialogStyle {
        z: 16,
        backdrop: Color::srgba(0.01, 0.02, 0.025, 0.82),
        panel: Node {
            flex_direction: FlexDirection::Column,
            align_items: AlignItems::Center,
            row_gap: px(12),
            ..default()
        },
        panel_border: Color::NONE,
        panel_background: Color::NONE,
        title: look(32.0, TextLayout::justify(Justify::Center)),
        hint: look(18.0, TextLayout::justify(Justify::Center)),
        hint_under_title: true,
        list: Node {
            row_gap: px(8),
            column_gap: px(12),
            ..default()
        },
        row: Node {
            min_width,
            justify_content: JustifyContent::Center,
            padding: UiRect::axes(px(24), px(9)),
            border: UiRect::all(px(1)),
            ..default()
        },
        row_border: Color::srgb(0.63, 0.65, 0.58),
        row_background: Color::srgb(0.18, 0.21, 0.19),
        lit_background: LIT_BACKGROUND,
        row_text: look(20.0, TextLayout::default()),
        name: None,
        // No question of its own and no delete button: the rest is unused.
        ..default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::states::{AppState, toggle_pause};
    use crate::ui::pointer_test;
    use bevy::picking::pointer::PointerButton;
    use bevy::state::app::StatesPlugin;
    use gt_settings::DialogRowNode;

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
        crate::ui::add_dialogs(&mut app);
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

    /// The node of `item`'s row in the page that is up.
    fn item_node(app: &mut App, item: PauseItem) -> Entity {
        let page = page(app);
        let row = items(page)
            .iter()
            .position(|&other| other == item)
            .expect("the page shows it");
        let w = app.world_mut();
        let dialog = w
            .query_filtered::<Entity, With<PauseDialog>>()
            .single(w)
            .expect("one pause dialog");
        w.query::<(Entity, &DialogRowNode)>()
            .iter(w)
            .find(|(_, node)| node.dialog == dialog && node.row == row)
            .expect("the row is drawn")
            .0
    }

    /// A click of `button` on the item's node, not yet run.
    fn press_item(app: &mut App, item: PauseItem, button: PointerButton) {
        let entity = item_node(app, item);
        pointer_test::click(app.world_mut(), entity, button);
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

    /// The row lit in the pause dialog that is up.
    fn lit(app: &mut App) -> usize {
        let w = app.world_mut();
        w.query_filtered::<&DialogCursor, With<PauseDialog>>()
            .single(w)
            .expect("one pause dialog")
            .lit()
    }

    #[test]
    fn the_list_wraps_and_enter_resumes() {
        let mut app = paused();
        assert_eq!(phase(&app), InGamePhase::Paused);
        assert_eq!(lit(&mut app), 0);
        key(&mut app, KeyCode::ArrowUp);
        assert_eq!(lit(&mut app), 4);
        key(&mut app, KeyCode::ArrowDown);
        assert_eq!(lit(&mut app), 0);
        key(&mut app, KeyCode::Enter);
        assert_eq!(phase(&app), InGamePhase::Running);
    }

    #[test]
    fn quit_asks_first_and_starts_on_cancel() {
        let mut app = paused();
        key(&mut app, KeyCode::ArrowUp);
        key(&mut app, KeyCode::Enter);
        assert_eq!(page(&app), PausePage::ConfirmQuit);
        assert_eq!(lit(&mut app), 0);
        key(&mut app, KeyCode::Enter);
        assert_eq!(page(&app), PausePage::Menu);
        assert_eq!(lit(&mut app), 4, "Quit is lit again");
        key(&mut app, KeyCode::Enter);
        for (code, at) in [
            (KeyCode::ArrowRight, 1),
            (KeyCode::ArrowLeft, 0),
            (KeyCode::ArrowDown, 1),
        ] {
            key(&mut app, code);
            assert_eq!(lit(&mut app), at, "{code:?}");
        }
        assert!(app.should_exit().is_none());
        key(&mut app, KeyCode::Enter);
        assert_eq!(app.should_exit(), Some(AppExit::Success));
    }

    #[test]
    fn a_new_pause_starts_on_resume() {
        let mut app = paused();
        // Quit picked, so the list remembers row 4 ...
        key(&mut app, KeyCode::ArrowUp);
        key(&mut app, KeyCode::Enter);
        assert_eq!(page(&app), PausePage::ConfirmQuit);
        key(&mut app, KeyCode::Escape);
        assert_eq!(page(&app), PausePage::Menu);
        assert_eq!(lit(&mut app), 4, "Quit is lit again");
        // ... and only leaving the pause forgets it.
        key(&mut app, KeyCode::Escape);
        assert_eq!(phase(&app), InGamePhase::Running);
        key(&mut app, KeyCode::Escape);
        assert_eq!(phase(&app), InGamePhase::Paused);
        assert_eq!(lit(&mut app), 0);
    }

    /// What F5 in the pause and a save made from its list both do.
    fn pause_again(app: &mut App) {
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Paused);
        app.update();
    }

    #[test]
    fn pausing_again_while_paused_lights_resume() {
        let mut app = paused();
        // Settings lit (Up, Up wraps to the fourth row), then F5's re-entry ...
        key(&mut app, KeyCode::ArrowUp);
        key(&mut app, KeyCode::ArrowUp);
        assert_eq!(lit(&mut app), 3);
        pause_again(&mut app);
        assert_eq!(page(&app), PausePage::Menu);
        assert_eq!(lit(&mut app), 0, "F5 lights Resume again");
        // ... and the save's, which sets the phase it came from once more.
        key(&mut app, KeyCode::ArrowUp);
        assert_eq!(lit(&mut app), 4);
        pause_again(&mut app);
        assert_eq!(lit(&mut app), 0, "a save lights Resume again");
    }

    #[test]
    fn pausing_again_leaves_the_quit_question_alone() {
        let mut app = paused();
        key(&mut app, KeyCode::ArrowUp);
        key(&mut app, KeyCode::Enter);
        key(&mut app, KeyCode::ArrowRight);
        assert_eq!(lit(&mut app), 1);
        pause_again(&mut app);
        assert_eq!(page(&app), PausePage::ConfirmQuit);
        assert_eq!(lit(&mut app), 1);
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
    fn the_save_list_lies_over_the_pause_list() {
        // The highest dialog has the keys and the pointer.
        assert!(super::super::saves::list_style().z > pause_style(Val::Auto).z);
    }

    #[test]
    fn the_pause_list_holds_still_under_a_dialog_over_it() {
        let mut app = paused();
        let over = (
            Dialog {
                title: "over".to_owned(),
                hint: String::new(),
                rows: vec![DialogRow::new("a"), DialogRow::new("b")],
                direction: DialogDirection::Column,
                delete_button: None,
            },
            super::super::saves::list_style(),
        );
        app.world_mut().spawn(over);
        app.update();
        let settings = item_node(&mut app, PauseItem::Settings);
        pointer_test::hover(app.world_mut(), settings);
        app.update();
        press_item(&mut app, PauseItem::Quit, PointerButton::Primary);
        app.update();
        app.update();
        assert_eq!(lit(&mut app), 0, "no hover or click moved the cursor");
        assert_eq!(page(&app), PausePage::Menu);
    }

    #[test]
    fn the_pause_list_wears_roadsides_look() {
        let layout = |layout: &TextLayout| format!("{layout:?}");
        for min_width in [Val::VMin(24.0), Val::Auto] {
            let style = pause_style(min_width);
            assert_eq!(style.z, 16);
            assert_eq!(style.backdrop, Color::srgba(0.01, 0.02, 0.025, 0.82));
            assert_eq!(
                style.panel,
                Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Center,
                    row_gap: px(12),
                    ..default()
                }
            );
            assert_eq!(style.panel_border, Color::NONE);
            assert_eq!(style.panel_background, Color::NONE);
            assert!(style.font.is_none());
            for (look, size, centred) in [
                (&style.title, 32.0, true),
                (&style.hint, 18.0, true),
                (&style.row_text, 20.0, false),
            ] {
                assert_eq!(look.size, FontSize::Px(size));
                assert_eq!(look.color, Color::WHITE);
                let wanted = if centred {
                    TextLayout::justify(Justify::Center)
                } else {
                    TextLayout::default()
                };
                assert_eq!(layout(&look.layout), layout(&wanted));
            }
            assert!(style.hint_under_title);
            assert_eq!(
                style.list,
                Node {
                    row_gap: px(8),
                    column_gap: px(12),
                    ..default()
                }
            );
            assert_eq!(
                style.row,
                Node {
                    min_width,
                    justify_content: JustifyContent::Center,
                    padding: UiRect::axes(px(24), px(9)),
                    border: UiRect::all(px(1)),
                    ..default()
                }
            );
            assert_eq!(style.row_border, Color::srgb(0.63, 0.65, 0.58));
            assert_eq!(style.row_background, Color::srgb(0.18, 0.21, 0.19));
            assert_eq!(style.lit_background, LIT_BACKGROUND);
            assert!(style.name.is_none());
        }
    }
}
