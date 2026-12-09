//! The save menu: the load list on the splash and in the pause menu, and
//! the save list on F5. One list of rows, driven by the `SaveMenu` state.

use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use gt_save::{SlotRow, civil_date, load_rows, save_rows};
use gt_settings::{
    Asked, Dialog, DialogChoice, DialogChosen, DialogDirection, DialogRow, DialogStyle,
    DialogSystems, Question, TextLook,
};

use crate::launch::LaunchOptions;
use crate::save::{
    LoadSave, PLAYER_SLOTS, Progress, SaveSlots, SaveTo, SavedProgress, Slot, SlotInfo,
    chapter_start, new_game, slots,
};
use crate::states::{AppState, CutScene, InGamePhase, SaveMenu, SplashPhase};
use crate::story::Chapter;
use crate::world::{Terrain, in_zone, place_at};

#[cfg(test)]
use crate::world::BASE;

use super::{text, tooltip};

pub(super) struct SavesPlugin;

impl Plugin for SavesPlugin {
    fn build(&self, app: &mut App) {
        app
            // The settings screen this list opens, and the pause list's too.
            .add_message::<gt_settings::OpenSettings>()
            .add_systems(OnEnter(SplashPhase::Ready), offer_saves)
            .add_systems(OnEnter(SaveMenu::Load), open_menu)
            .add_systems(OnEnter(SaveMenu::Save), open_menu)
            .add_systems(OnEnter(SaveMenu::Closed), close_menu)
            .add_systems(
                Update,
                // The web build keeps no saves: no lists to open.
                (open_save_menu, open_load_menu)
                    .run_if(|| cfg!(not(target_arch = "wasm32")))
                    .run_if(not(in_state(crate::states::PausePage::ConfirmQuit)))
                    .run_if(in_state(SaveMenu::Closed))
                    .run_if(in_state(AppState::InGame))
                    .run_if(in_state(CutScene::Off))
                    .run_if(gt_hud::keys_on_world()),
            )
            .add_systems(
                Update,
                // What the list chose acts in the frame it was chosen, so the
                // rows it changes are drawn and the cursor fitted in that frame.
                // Only while a list is open: an app with no save plumbing (a
                // test's, the HUD's) hosts the plugin without the messages and
                // slots a pick writes. A choice of another dialog is skipped by
                // its entity, so none is left to a list opened later.
                act_on_save_list
                    .after(DialogSystems::Input)
                    .before(DialogSystems::Draw)
                    .run_if(resource_exists::<SaveList>),
            );
    }
}

/// One line of the menu.
// A list holds a handful of rows and the slot rows are most of them: boxing the
// progress would only cost the patterns their shape.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Debug)]
enum Row {
    /// A slot's row (`gt_save`'s): the newest loadable save, a slot with a
    /// file (its progress is `None` when the game can't read it) or an empty
    /// player slot in the save list.
    Slot(SlotRow<Progress>),
    /// A finished chapter to replay from its start.
    Chapter(u8),
    NewGame,
    /// The settings screen, on the start screen only.
    Settings,
    /// The way out of the start screen.
    Quit,
}

impl Row {
    /// Whether Enter does something with it in the `mode` list: any slot
    /// takes a save; only a readable save, a chapter or a new game loads.
    fn pickable(&self, mode: SaveMenu) -> bool {
        match self {
            Row::Slot(_) if mode == SaveMenu::Save => true,
            Row::Slot(row) => row.loads(),
            _ => true,
        }
    }
}

/// The chapters a finished one can be replayed from (`chapter_start`).
const REPLAYABLE: [u8; 2] = [1, 4];

/// The slots with a file, as `gt_save`'s rows take them.
fn listed(slots: &[SlotInfo]) -> Vec<(Slot, Option<Progress>)> {
    slots
        .iter()
        .map(|info| (info.slot, info.progress.clone()))
        .collect()
}

/// The rows of the load or save list, given the slots newest first. The load
/// list on the start screen ends with Quit.
fn rows(mode: SaveMenu, slots: &[SlotInfo], on_splash: bool) -> Vec<Row> {
    let slots = listed(slots);
    if mode == SaveMenu::Save {
        return save_rows(PLAYER_SLOTS, &slots)
            .into_iter()
            .map(Row::Slot)
            .collect();
    }
    let mut rows: Vec<Row> = load_rows(&slots).into_iter().map(Row::Slot).collect();
    for chapter in REPLAYABLE {
        let finished = slots
            .iter()
            .filter_map(|(_, progress)| progress.as_ref())
            .any(|progress| progress.finished.contains(&chapter));
        if finished {
            rows.push(Row::Chapter(chapter));
        }
    }
    rows.push(Row::NewGame);
    if on_splash {
        rows.extend([Row::Settings, Row::Quit]);
    }
    rows
}

fn slot_name(slot: Slot) -> String {
    match slot {
        Slot::Autosave => text::SAVE_AUTOSAVE.to_owned(),
        Slot::Player(number) => text::save_slot(number),
    }
}

/// A row's name and its detail, the menu's two columns.
fn columns(row: &Row) -> (String, String) {
    match row {
        Row::Slot(SlotRow::Continue(progress, slot)) => (
            text::SAVE_CONTINUE.to_owned(),
            format!("{} | {}", slot_name(*slot), detail(progress)),
        ),
        Row::Slot(SlotRow::Saved(slot, progress)) => (
            slot_name(*slot),
            progress
                .as_ref()
                .map_or_else(|| text::SAVE_UNREADABLE.to_owned(), detail),
        ),
        Row::Slot(SlotRow::Empty(slot)) => (slot_name(*slot), text::SAVE_EMPTY.to_owned()),
        Row::Chapter(number) => (
            text::save_chapter(*number),
            text::SAVE_CHAPTER_DETAIL.to_owned(),
        ),
        Row::NewGame => (text::SAVE_NEW_GAME.to_owned(), String::new()),
        Row::Settings => (text::PAUSE_SETTINGS.to_owned(), String::new()),
        Row::Quit => (text::PAUSE_QUIT.to_owned(), String::new()),
    }
}

/// When it was saved (in UTC, and labeled so: the game reads no time zone),
/// the game's clock, and where the stalker stands.
fn detail(progress: &Progress) -> String {
    let minutes = (progress.hours.rem_euclid(24.0) * 60.0).round() as u32 % (24 * 60);
    let clock = format!("{:02}:{:02}", minutes / 60, minutes % 60);
    let at = progress.stalker.xz();
    let place = place_at(at).map(tooltip::title).unwrap_or(if in_zone(at) {
        text::SAVE_PLACE_ZONE
    } else {
        text::SAVE_PLACE_HARMONT
    });
    if progress.saved_at == 0 {
        return format!("{clock} | {place}");
    }
    let (_, month, day) = civil_date(progress.saved_at / 86_400);
    let time = progress.saved_at % 86_400;
    let month = text::MONTHS[(month - 1) as usize];
    format!(
        "{day} {month} {:02}:{:02} {} | {clock} | {place}",
        time / 3600,
        time / 60 % 60,
        text::SAVE_UTC
    )
}

/// The open list: its rows and the mode it opened in. What the player sees of
/// them, the cursor and a question waiting are the dialog's (`gt_settings`).
#[derive(Resource)]
struct SaveList {
    mode: SaveMenu,
    rows: Vec<Row>,
    /// A chapter under way: a save made now restarts it.
    chapter_under_way: bool,
}

/// The save or load list's dialog.
#[derive(Component)]
pub(super) struct MenuRoot;

/// On the splash, once the Zone is ready: the load list, unless the
/// command line chose (`--new`, `--continue`, a collider dump), which enters
/// at once. The web build keeps no saves and enters on any key instead.
fn offer_saves(
    mut commands: Commands,
    launch: Res<LaunchOptions>,
    save_slots: Res<SaveSlots>,
    mut menu: ResMut<NextState<SaveMenu>>,
    mut app: ResMut<NextState<AppState>>,
) {
    if cfg!(target_arch = "wasm32") {
        return;
    }
    if !launch.skips_menu() {
        menu.set(SaveMenu::Load);
        return;
    }
    // With no save yet, `--continue` starts a new game.
    if launch.continue_game
        && launch.keeps_progress()
        && let Some(newest) = slots::newest(&save_slots)
    {
        commands.insert_resource(SavedProgress(newest));
    }
    app.set(AppState::InGame);
}

/// Where the save list goes back to after a save: the game, or the pause
/// menu, whichever F5 was pressed in.
#[derive(Resource)]
struct SaveListFrom(InGamePhase);

/// F5 in the Zone, walking or paused: the save list, over the pause menu.
/// Not while dead, nor in a cut scene, whose moment a save cannot hold.
fn open_save_menu(
    mut commands: Commands,
    keys: Res<ButtonInput<KeyCode>>,
    phase: Res<State<InGamePhase>>,
    mut next_phase: ResMut<NextState<InGamePhase>>,
    mut next_menu: ResMut<NextState<SaveMenu>>,
) {
    if keys.just_pressed(KeyCode::F5) && *phase.get() != InGamePhase::Dead {
        commands.insert_resource(SaveListFrom(phase.get().clone()));
        next_phase.set(InGamePhase::Paused);
        next_menu.set(SaveMenu::Save);
    }
}

/// L in the pause menu: the load list.
fn open_load_menu(
    keys: Res<ButtonInput<KeyCode>>,
    phase: Res<State<InGamePhase>>,
    mut next_menu: ResMut<NextState<SaveMenu>>,
) {
    if keys.just_pressed(KeyCode::KeyL) && *phase.get() == InGamePhase::Paused {
        next_menu.set(SaveMenu::Load);
    }
}

fn open_menu(
    mut commands: Commands,
    mode: Res<State<SaveMenu>>,
    app: Res<State<AppState>>,
    save_slots: Res<SaveSlots>,
    chapter: Option<Res<Chapter>>,
) {
    let mode = *mode.get();
    let on_splash = *app.get() == AppState::Loading;
    let list = SaveList {
        mode,
        rows: rows(mode, &slots::list(&save_slots), on_splash),
        chapter_under_way: chapter.is_some_and(|chapter| chapter.in_progress()),
    };
    commands.spawn((list_dialog(&list, on_splash), list_style(), MenuRoot));
    commands.insert_resource(list);
}

fn close_menu(mut commands: Commands, roots: Query<Entity, With<MenuRoot>>) {
    commands.remove_resource::<SaveList>();
    commands.remove_resource::<SaveListFrom>();
    for root in &roots {
        commands.entity(root).despawn();
    }
}

/// What a pick can change: the game it loads or saves, and the menu's state.
#[derive(SystemParam)]
struct MenuEffects<'w, 's> {
    commands: Commands<'w, 's>,
    terrain: Res<'w, Terrain>,
    app: Res<'w, State<AppState>>,
    next_app: ResMut<'w, NextState<AppState>>,
    next_menu: ResMut<'w, NextState<SaveMenu>>,
    next_phase: Option<ResMut<'w, NextState<InGamePhase>>>,
    save_list_from: Option<Res<'w, SaveListFrom>>,
    loads: MessageWriter<'w, LoadSave>,
    saves: MessageWriter<'w, SaveTo>,
    opens_settings: MessageWriter<'w, gt_settings::OpenSettings>,
    slots: Res<'w, SaveSlots>,
    exits: MessageWriter<'w, AppExit>,
}

impl MenuEffects<'_, '_> {
    fn on_splash(&self) -> bool {
        *self.app.get() == AppState::Loading
    }

    /// Loads `progress` (`None`: a new game, as the defaults have it).
    fn load(&mut self, progress: Option<Progress>) {
        if self.on_splash() {
            if let Some(progress) = progress {
                self.commands.insert_resource(SavedProgress(progress));
            }
            self.next_app.set(AppState::InGame);
        } else {
            let progress = progress.unwrap_or_else(|| new_game(&self.terrain));
            self.loads.write(LoadSave(progress));
        }
        self.next_menu.set(SaveMenu::Closed);
    }

    /// Saves into `slot` and goes back to where F5 was pressed: the game,
    /// or the pause menu.
    fn save(&mut self, slot: Slot) {
        self.saves.write(SaveTo(slot));
        self.next_menu.set(SaveMenu::Closed);
        if let (Some(next_phase), Some(from)) =
            (self.next_phase.as_mut(), self.save_list_from.as_ref())
        {
            next_phase.set(from.0.clone());
        }
    }

    fn back(&mut self) {
        if !self.on_splash() {
            self.next_menu.set(SaveMenu::Closed);
        }
    }

    /// The settings screen over the list; the list stays as it is under it.
    fn open_settings(&mut self) {
        self.opens_settings.write(gt_settings::OpenSettings);
    }
}

/// What the list's dialog chose, acted on: a pick, a question's yes, Esc.
fn act_on_save_list(
    mut chosen: MessageReader<DialogChosen>,
    roots: Query<(), With<MenuRoot>>,
    mut dialogs: Query<&mut Dialog, With<MenuRoot>>,
    mut list: ResMut<SaveList>,
    mut effects: MenuEffects,
) {
    for &DialogChosen { dialog, choice } in chosen.read() {
        if !roots.contains(dialog) {
            continue;
        }
        match choice {
            DialogChoice::Row(row) => pick(row, &list, &mut effects),
            DialogChoice::Answer {
                row,
                asked: Asked::Pick,
                yes: true,
            } => confirmed(row, &list, &mut effects),
            DialogChoice::Answer {
                row,
                asked: Asked::Delete,
                yes: true,
            } => {
                delete_saved(row, &mut list, &mut effects);
                // The crate fits the cursor to the shorter list.
                if let Ok(mut content) = dialogs.get_mut(dialog) {
                    content.rows = dialog_rows(&list, effects.on_splash());
                }
            }
            DialogChoice::Answer { yes: false, .. } => {}
            DialogChoice::Back => effects.back(),
        }
    }
}

/// Enter on a row the dialog did not ask about: load or save it.
fn pick(row: usize, list: &SaveList, effects: &mut MenuEffects) {
    let Some(picked) = list.rows.get(row).cloned() else {
        return;
    };
    if list.mode == SaveMenu::Save {
        // A used slot asks first (`confirmed`); an empty one saves.
        if let Row::Slot(SlotRow::Empty(slot)) = picked {
            effects.save(slot);
        }
        return;
    }
    match picked {
        Row::Slot(SlotRow::Continue(progress, _) | SlotRow::Saved(_, Some(progress))) => {
            effects.load(Some(progress));
        }
        Row::Chapter(number) => {
            let newest = list.rows.iter().find_map(|row| match row {
                Row::Slot(SlotRow::Continue(progress, _)) => Some(progress),
                _ => None,
            });
            if let Some(newest) = newest {
                let start = chapter_start(number, newest, &effects.terrain);
                effects.load(Some(start));
            }
        }
        Row::NewGame => effects.load(None),
        Row::Settings => effects.open_settings(),
        Row::Quit => quit("the start screen", &mut effects.exits),
        Row::Slot(_) => {}
    }
}

/// Yes to the question a row asked before it was picked: overwrite a slot, or
/// start a new game.
fn confirmed(row: usize, list: &SaveList, effects: &mut MenuEffects) {
    match list.rows.get(row) {
        Some(&Row::Slot(SlotRow::Saved(slot, _))) => effects.save(slot),
        Some(Row::NewGame) => effects.load(None),
        _ => {}
    }
}

/// Yes to deleting a save: its file goes and the rows are made again.
fn delete_saved(row: usize, list: &mut SaveList, effects: &mut MenuEffects) {
    let Some(&Row::Slot(SlotRow::Saved(slot, _))) = list.rows.get(row) else {
        return;
    };
    if let Err(error) = effects.slots.delete(slot) {
        warn!("Could not delete the save: {error}");
    }
    let saved = slots::list(&effects.slots);
    list.rows = rows(list.mode, &saved, effects.on_splash());
}

/// The background of the row or button under a menu's cursor.
pub(super) const LIT_BACKGROUND: Color = Color::srgba(0.61, 0.48, 0.27, 0.35);

pub(super) const ROW_COLOR: Color = Color::srgb(0.85, 0.84, 0.80);
pub(super) const CHOSEN_COLOR: Color = Color::srgb(1.0, 0.89, 0.63);
pub(super) const DIM_COLOR: Color = Color::srgb(0.55, 0.54, 0.50);

/// Leaves the game. The log says where from, so a walk can tell a quit by the
/// keys from its own F12.
pub(super) fn quit(from: &str, exits: &mut MessageWriter<AppExit>) {
    info!("Quit: chosen in {from}");
    exits.write(AppExit::Success);
}

/// The list's title and hint: the mode, with the chapter note.
fn heading(list: &SaveList) -> (String, &'static str) {
    if list.mode == SaveMenu::Save {
        let title = if list.chapter_under_way {
            format!("{}\n{}", text::SAVE_SAVE_TITLE, text::SAVE_CHAPTER_RESTARTS)
        } else {
            text::SAVE_SAVE_TITLE.to_owned()
        };
        (title, text::SAVE_SAVE_HINT)
    } else {
        (text::SAVE_LOAD_TITLE.to_owned(), text::SAVE_LOAD_HINT)
    }
}

pub(super) fn label(content: impl Into<String>, size: f32, color: Color) -> impl Bundle {
    (
        Text::new(content),
        TextFont {
            font_size: FontSize::VMin(size),
            ..default()
        },
        TextColor(color),
    )
}

/// The list as a dialog: its title and hint, a row each, a Delete button.
fn list_dialog(list: &SaveList, on_splash: bool) -> Dialog {
    let (title, hint) = heading(list);
    Dialog {
        title,
        hint: hint.to_owned(),
        rows: dialog_rows(list, on_splash),
        direction: DialogDirection::Column,
        delete_button: Some(text::SAVE_DELETE.to_owned()),
    }
}

fn dialog_rows(list: &SaveList, on_splash: bool) -> Vec<DialogRow> {
    list.rows
        .iter()
        .map(|row| row_of(row, list.mode, on_splash))
        .collect()
}

/// A yes/no question in the list's words.
fn question(ask: String) -> Question {
    Question {
        text: ask,
        hint: text::SAVE_CONFIRM_HINT.to_owned(),
        yes: text::SAVE_YES.to_owned(),
        no: text::SAVE_NO.to_owned(),
    }
}

/// A row as the dialog takes it: what it says, whether Enter does anything
/// with it, the question that comes before a pick (a used slot is overwritten,
/// a new game in the Zone throws the game away) and before a delete (any file).
fn row_of(row: &Row, mode: SaveMenu, on_splash: bool) -> DialogRow {
    let (name, detail) = columns(row);
    let confirm = match row {
        Row::Slot(SlotRow::Saved(slot, _)) if mode == SaveMenu::Save => {
            Some(question(text::save_confirm_overwrite(&slot_name(*slot))))
        }
        Row::NewGame if !on_splash => Some(question(text::SAVE_CONFIRM_NEW_GAME.to_owned())),
        _ => None,
    };
    let delete = match row {
        Row::Slot(SlotRow::Saved(slot, _)) => {
            Some(question(text::save_confirm_delete(&slot_name(*slot))))
        }
        _ => None,
    };
    DialogRow {
        name,
        detail,
        enabled: row.pickable(mode),
        confirm,
        delete,
    }
}

/// The list's look: a bordered panel in the middle of the window, over the
/// game as it is.
pub(super) fn list_style() -> DialogStyle {
    let look = |size: f32, color: Color| TextLook {
        size: FontSize::VMin(size),
        color,
        layout: TextLayout::default(),
    };
    DialogStyle {
        z: 20,
        backdrop: Color::NONE,
        panel: Node {
            min_width: Val::VMin(96.0),
            max_width: Val::Percent(92.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::VMin(0.6),
            padding: UiRect::all(Val::VMin(2.4)),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        panel_border: Color::srgb(0.61, 0.48, 0.27),
        panel_background: Color::srgb(0.035, 0.04, 0.047),
        font: None,
        title: look(3.4, CHOSEN_COLOR),
        hint: look(2.2, DIM_COLOR),
        hint_under_title: false,
        list: Node {
            flex_direction: FlexDirection::Column,
            row_gap: Val::VMin(0.6),
            ..default()
        },
        row: Node {
            column_gap: Val::VMin(2.0),
            padding: UiRect::axes(Val::VMin(1.0), Val::VMin(0.4)),
            ..default()
        },
        row_border: Color::NONE,
        row_background: Color::NONE,
        lit_background: LIT_BACKGROUND,
        row_text: look(2.8, ROW_COLOR),
        dim: DIM_COLOR,
        name: Some(Node {
            width: Val::VMin(22.0),
            ..default()
        }),
        buttons: Node {
            justify_content: JustifyContent::Center,
            column_gap: Val::VMin(1.6),
            ..default()
        },
        button: Node {
            padding: UiRect::axes(Val::VMin(1.2), Val::VMin(0.3)),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        },
        button_border: DIM_COLOR,
        button_background: Color::NONE,
        button_text: look(2.2, ROW_COLOR),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::progress_sample;

    fn info(slot: Slot, saved_at: u64, finished: &[u8]) -> SlotInfo {
        SlotInfo {
            slot,
            progress: Some(Progress {
                saved_at,
                finished: finished.iter().copied().collect(),
                chapter_one: false,
                ..progress_sample()
            }),
        }
    }

    /// A listed slot as its row.
    fn saved_row(info: SlotInfo) -> Row {
        Row::Slot(SlotRow::Saved(info.slot, info.progress))
    }

    fn damaged(slot: Slot) -> SlotInfo {
        SlotInfo {
            slot,
            progress: None,
        }
    }

    #[test]
    fn the_load_list_offers_continue_saves_chapters_and_new_game() {
        let slots = [
            info(Slot::Autosave, 30, &[1]),
            info(Slot::Player(2), 10, &[]),
        ];
        let rows = rows(SaveMenu::Load, &slots, false);
        assert!(
            matches!(&rows[0], Row::Slot(SlotRow::Continue(p, Slot::Autosave)) if p.saved_at == 30)
        );
        assert!(matches!(
            &rows[1],
            Row::Slot(SlotRow::Saved(Slot::Autosave, _))
        ));
        assert!(matches!(
            &rows[2],
            Row::Slot(SlotRow::Saved(Slot::Player(2), _))
        ));
        assert!(matches!(rows[3], Row::Chapter(1)));
        assert!(matches!(rows[4], Row::NewGame));
        assert_eq!(rows.len(), 5);
    }

    #[test]
    fn no_saves_leave_only_new_game() {
        let rows = rows(SaveMenu::Load, &[], false);
        assert!(matches!(rows[..], [Row::NewGame]));
    }

    #[test]
    fn deleting_the_newest_moves_continue_to_the_next() {
        let slots = [
            info(Slot::Player(1), 30, &[]),
            info(Slot::Player(2), 10, &[]),
        ];
        let after = rows(SaveMenu::Load, &slots[1..], false);
        assert!(matches!(&after[0], Row::Slot(SlotRow::Continue(p, _)) if p.saved_at == 10));
    }

    #[test]
    fn a_damaged_save_is_listed_but_not_loadable() {
        let slots = [damaged(Slot::Player(3))];
        let rows = rows(SaveMenu::Load, &slots, false);
        assert!(matches!(
            &rows[0],
            Row::Slot(SlotRow::Saved(Slot::Player(3), None))
        ));
        assert!(!rows[0].pickable(SaveMenu::Load));
        assert!(matches!(rows[1], Row::NewGame));
        assert_eq!(
            columns(&rows[0]),
            ("Save 3".into(), text::SAVE_UNREADABLE.into())
        );
        // The save list shows it too, so saving over it asks first.
        let save_list = super::rows(SaveMenu::Save, &slots, false);
        assert!(matches!(&save_list[2], Row::Slot(SlotRow::Saved(_, None))));
    }

    #[test]
    fn the_save_list_shows_six_player_slots_and_no_autosave() {
        let slots = [
            info(Slot::Autosave, 30, &[]),
            info(Slot::Player(4), 10, &[]),
        ];
        let rows = rows(SaveMenu::Save, &slots, false);
        assert_eq!(rows.len(), 6);
        assert!(matches!(
            rows[0],
            Row::Slot(SlotRow::Empty(Slot::Player(1)))
        ));
        assert!(matches!(
            &rows[3],
            Row::Slot(SlotRow::Saved(Slot::Player(4), _))
        ));
        assert!(matches!(
            rows[5],
            Row::Slot(SlotRow::Empty(Slot::Player(6)))
        ));
        // Every slot takes a save, the empty ones first of all.
        assert!(rows.iter().all(|row| row.pickable(SaveMenu::Save)));
        assert!(!rows[0].pickable(SaveMenu::Load));
    }

    #[test]
    fn labels_show_kind_date_clock_and_place() {
        let terrain = Terrain::new();
        let mut saved = info(Slot::Player(2), 1_764_535_860, &[]);
        if let Some(progress) = saved.progress.as_mut() {
            progress.hours = 38.0 + 5.0 / 60.0;
            progress.stalker = Vec3::new(BASE.0, terrain.height_at(BASE.0, BASE.1), BASE.1);
        }
        // 1 764 535 860 s is 30 Nov 2025, 20:51 UTC.
        let detail = format!("30 Nov 20:51 UTC | 14:05 | {}", text::HANGAR.title);
        assert_eq!(
            columns(&saved_row(saved.clone())),
            ("Save 2".into(), detail.clone())
        );
        let newest = saved.progress.clone().expect("a progress");
        assert_eq!(
            columns(&Row::Slot(SlotRow::Continue(newest, Slot::Player(2)))),
            (text::SAVE_CONTINUE.into(), format!("Save 2 | {detail}"))
        );
        assert_eq!(
            columns(&Row::Slot(SlotRow::Empty(Slot::Player(5)))),
            ("Save 5".into(), text::SAVE_EMPTY.into())
        );
    }

    #[test]
    fn the_load_list_offers_chapter_four_once_finished() {
        let slots = [
            info(Slot::Autosave, 30, &[1]),
            info(Slot::Player(2), 10, &[1, 4]),
        ];
        let chapters: Vec<u8> = rows(SaveMenu::Load, &slots, false)
            .iter()
            .filter_map(|row| match row {
                Row::Chapter(number) => Some(*number),
                _ => None,
            })
            .collect();
        assert_eq!(chapters, [1, 4]);
        let only_one = rows(SaveMenu::Load, &slots[..1], false);
        assert!(!only_one.iter().any(|row| matches!(row, Row::Chapter(4))));
    }

    #[test]
    fn the_chapter_entry_needs_a_finished_save() {
        let unfinished = [info(Slot::Autosave, 30, &[])];
        let rows = rows(SaveMenu::Load, &unfinished, false);
        assert!(!rows.iter().any(|row| matches!(row, Row::Chapter(_))));
    }

    #[test]
    fn the_splash_list_ends_with_settings_quit_and_no_other_list_does() {
        assert!(matches!(
            rows(SaveMenu::Load, &[], true)[..],
            [Row::NewGame, Row::Settings, Row::Quit]
        ));
        assert!(matches!(
            rows(SaveMenu::Load, &[], false)[..],
            [Row::NewGame]
        ));
        let save_rows = rows(SaveMenu::Save, &[], true);
        assert!(
            !save_rows
                .iter()
                .any(|row| matches!(row, Row::Settings | Row::Quit))
        );
    }

    /// The list's plugin on the start screen's states, with the dialogs the
    /// game draws it with.
    fn start_screen() -> App {
        use bevy::state::app::StatesPlugin;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, SavesPlugin))
            .insert_resource(crate::save::no_saves())
            .init_state::<AppState>()
            .init_state::<SaveMenu>()
            .add_sub_state::<SplashPhase>()
            .add_message::<LoadSave>()
            .add_message::<SaveTo>()
            .init_resource::<ButtonInput<KeyCode>>()
            // `gt_hud`'s keys condition; the HUD plugin is not in this app.
            .init_resource::<gt_hud::WorldInput>()
            .insert_resource(Terrain::new());
        crate::ui::add_dialogs(&mut app);
        app
    }

    #[test]
    fn a_new_game_on_the_command_line_skips_the_menu() {
        let mut app = start_screen();
        app.insert_resource(LaunchOptions::parse(["--new".to_owned()]));
        app.update();
        app.world_mut()
            .resource_mut::<NextState<SplashPhase>>()
            .set(SplashPhase::Ready);
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<AppState>>().get(),
            AppState::InGame
        );
        assert_eq!(
            *app.world().resource::<State<SaveMenu>>().get(),
            SaveMenu::Closed
        );
        assert!(!app.world().contains_resource::<SavedProgress>());
    }

    #[test]
    fn the_menu_runs_with_no_menu_open() {
        let mut app = start_screen();
        app.insert_resource(LaunchOptions::default());
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<SaveMenu>>().get(),
            SaveMenu::Closed
        );
    }

    #[test]
    fn quit_on_the_start_screen_exits() {
        let mut app = start_screen();
        app.insert_resource(LaunchOptions::default());
        app.update();
        app.world_mut()
            .resource_mut::<NextState<SplashPhase>>()
            .set(SplashPhase::Ready);
        app.update();
        app.update();
        // Up from the first row wraps to the last: Quit.
        for key in [KeyCode::ArrowUp, KeyCode::Enter] {
            assert!(app.should_exit().is_none());
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.clear();
            keys.press(key);
            app.update();
        }
        assert_eq!(app.should_exit(), Some(AppExit::Success));
    }

    #[test]
    fn the_list_wears_roadsides_look() {
        let style = list_style();
        let panel = Node {
            min_width: Val::VMin(96.0),
            max_width: Val::Percent(92.0),
            flex_direction: FlexDirection::Column,
            row_gap: Val::VMin(0.6),
            padding: UiRect::all(Val::VMin(2.4)),
            border: UiRect::all(Val::Px(1.0)),
            ..default()
        };
        assert_eq!(style.z, 20);
        assert_eq!(style.backdrop, Color::NONE);
        assert_eq!(style.panel, panel);
        assert_eq!(style.panel_border, Color::srgb(0.61, 0.48, 0.27));
        assert_eq!(style.panel_background, Color::srgb(0.035, 0.04, 0.047));
        assert!(style.font.is_none());
        for (look, size, color) in [
            (&style.title, 3.4, CHOSEN_COLOR),
            (&style.hint, 2.2, DIM_COLOR),
            (&style.row_text, 2.8, ROW_COLOR),
            (&style.button_text, 2.2, ROW_COLOR),
        ] {
            assert_eq!(look.size, FontSize::VMin(size));
            assert_eq!(look.color, color);
            // `TextLayout` has no `PartialEq`: its `Debug` says all of it.
            assert_eq!(
                format!("{:?}", look.layout),
                format!("{:?}", TextLayout::default())
            );
        }
        assert!(!style.hint_under_title, "the hint is under the list");
        assert_eq!(
            style.list,
            Node {
                flex_direction: FlexDirection::Column,
                row_gap: Val::VMin(0.6),
                ..default()
            }
        );
        assert_eq!(
            style.row,
            Node {
                column_gap: Val::VMin(2.0),
                padding: UiRect::axes(Val::VMin(1.0), Val::VMin(0.4)),
                ..default()
            }
        );
        assert_eq!(style.row_border, Color::NONE);
        assert_eq!(style.row_background, Color::NONE);
        assert_eq!(style.lit_background, LIT_BACKGROUND);
        assert_eq!(style.dim, DIM_COLOR);
        assert_eq!(
            style.name,
            Some(Node {
                width: Val::VMin(22.0),
                ..default()
            })
        );
        assert_eq!(
            style.buttons,
            Node {
                justify_content: JustifyContent::Center,
                column_gap: Val::VMin(1.6),
                ..default()
            }
        );
        assert_eq!(
            style.button,
            Node {
                padding: UiRect::axes(Val::VMin(1.2), Val::VMin(0.3)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            }
        );
        assert_eq!(style.button_border, DIM_COLOR);
        assert_eq!(style.button_background, Color::NONE);
    }

    #[test]
    fn a_used_slot_asks_before_it_is_overwritten_and_any_file_before_it_is_deleted() {
        let used = saved_row(info(Slot::Player(1), 30, &[]));
        let row = row_of(&used, SaveMenu::Save, false);
        assert!(row.enabled);
        let overwrite = row
            .confirm
            .expect("a used slot asks before it is saved over");
        assert_eq!(overwrite.text, text::save_confirm_overwrite("Save 1"));
        assert_eq!(overwrite.hint, text::SAVE_CONFIRM_HINT);
        assert_eq!(
            (overwrite.yes.as_str(), overwrite.no.as_str()),
            ("Yes", "No")
        );
        let delete = row.delete.expect("any file may be deleted");
        assert_eq!(delete.text, text::save_confirm_delete("Save 1"));
        // Loading a readable save asks nothing; a damaged one is dim but may go.
        let row = row_of(&used, SaveMenu::Load, false);
        assert!(row.enabled && row.confirm.is_none() && row.delete.is_some());
        let damaged = saved_row(damaged(Slot::Player(3)));
        let row = row_of(&damaged, SaveMenu::Load, false);
        assert!(!row.enabled && row.confirm.is_none() && row.delete.is_some());
        // An empty slot saves at once and has nothing to delete.
        let empty = Row::Slot(SlotRow::Empty(Slot::Player(2)));
        let row = row_of(&empty, SaveMenu::Save, false);
        assert!(row.enabled && row.confirm.is_none() && row.delete.is_none());
        // A new game asks only where it throws a game away.
        let in_zone = row_of(&Row::NewGame, SaveMenu::Load, false);
        let asked = in_zone.confirm.expect("a new game in the Zone asks first");
        assert_eq!(asked.text, text::SAVE_CONFIRM_NEW_GAME);
        let on_splash = row_of(&Row::NewGame, SaveMenu::Load, true);
        assert!(on_splash.confirm.is_none() && on_splash.delete.is_none());
        let newest = info(Slot::Autosave, 30, &[]).progress.expect("progress");
        let row = row_of(
            &Row::Slot(SlotRow::Continue(newest, Slot::Autosave)),
            SaveMenu::Load,
            false,
        );
        assert!(row.enabled && row.confirm.is_none() && row.delete.is_none());
    }

    mod in_game {
        use bevy::picking::pointer::PointerButton;
        use gt_settings::{Asked, DialogCursor, DialogDelete, DialogRowNode};

        use super::*;
        use crate::states::{CutScene, toggle_pause};
        use crate::story::Stage;
        use crate::ui::pointer_test::click;

        /// The menu's plugin in the Zone, unpaused, with the pause toggle.
        fn zone() -> App {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, StatesPlugin, SavesPlugin))
                .insert_resource(crate::save::no_saves())
                .init_state::<AppState>()
                .init_state::<SaveMenu>()
                .add_sub_state::<SplashPhase>()
                .add_sub_state::<InGamePhase>()
                .add_sub_state::<CutScene>()
                .add_message::<LoadSave>()
                .add_message::<SaveTo>()
                .init_resource::<ButtonInput<KeyCode>>()
                .init_resource::<gt_hud::WorldInput>()
                .insert_resource(Terrain::new())
                .add_systems(Update, toggle_pause.run_if(in_state(AppState::InGame)));
            crate::ui::add_dialogs(&mut app);
            app.world_mut()
                .resource_mut::<NextState<AppState>>()
                .set(AppState::InGame);
            app.update();
            app
        }

        use bevy::state::app::StatesPlugin;

        /// Presses `key` for one frame, then lets the states settle.
        fn tap(app: &mut App, key: KeyCode) {
            press(app, key);
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(key);
            keys.clear();
            app.update();
        }

        fn set_phase(app: &mut App, phase: InGamePhase) {
            app.world_mut()
                .resource_mut::<NextState<InGamePhase>>()
                .set(phase);
            app.update();
        }

        fn menu(app: &App) -> SaveMenu {
            *app.world().resource::<State<SaveMenu>>().get()
        }

        fn phase(app: &App) -> InGamePhase {
            app.world().resource::<State<InGamePhase>>().get().clone()
        }

        /// One frame with `key` newly pressed, so its messages can be read.
        fn press(app: &mut App, key: KeyCode) {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            // No InputPlugin in this app: clear both held keys and last
            // frame's presses before simulating the next independent tap.
            keys.reset_all();
            keys.press(key);
            app.update();
        }

        fn saved(app: &App) -> Vec<Slot> {
            app.world()
                .resource::<Messages<SaveTo>>()
                .iter_current_update_messages()
                .map(|save| save.0)
                .collect()
        }

        /// The open list's cursor and the question it waits on.
        fn cursor(app: &mut App) -> DialogCursor {
            let world = app.world_mut();
            *world
                .query_filtered::<&DialogCursor, With<MenuRoot>>()
                .single(world)
                .expect("the open list")
        }

        /// Puts `rows` in the open list, and draws them.
        fn show(app: &mut App, rows: Vec<Row>) {
            let world = app.world_mut();
            let mut list = world.resource_mut::<SaveList>();
            list.rows = rows;
            let wanted = dialog_rows(&list, false);
            let mut dialogs = world.query_filtered::<&mut Dialog, With<MenuRoot>>();
            dialogs.single_mut(world).expect("the open list").rows = wanted;
            app.update();
        }

        fn row_node(app: &mut App, index: usize) -> Entity {
            let world = app.world_mut();
            world
                .query::<(Entity, &DialogRowNode)>()
                .iter(world)
                .find(|(_, node)| node.row == index)
                .expect("the list draws the row")
                .0
        }

        fn delete_node(app: &mut App) -> Entity {
            let world = app.world_mut();
            world
                .query_filtered::<Entity, With<DialogDelete>>()
                .single(world)
                .expect("the list draws a Delete button")
        }

        #[test]
        fn f5_opens_the_save_list_paused() {
            let mut app = zone();
            tap(&mut app, KeyCode::F5);
            assert_eq!(menu(&app), SaveMenu::Save);
            assert_eq!(phase(&app), InGamePhase::Paused);
            assert!(app.world().contains_resource::<SaveList>());
        }

        #[test]
        fn f5_does_nothing_while_dead_or_in_a_cut_scene() {
            let mut app = zone();
            set_phase(&mut app, InGamePhase::Dead);
            tap(&mut app, KeyCode::F5);
            assert_eq!(menu(&app), SaveMenu::Closed);
            set_phase(&mut app, InGamePhase::Running);
            app.world_mut()
                .resource_mut::<NextState<CutScene>>()
                .set(CutScene::Playing);
            app.update();
            tap(&mut app, KeyCode::F5);
            assert_eq!(menu(&app), SaveMenu::Closed);
            assert_eq!(phase(&app), InGamePhase::Running);
        }

        #[test]
        fn l_opens_the_load_list_only_when_paused() {
            let mut app = zone();
            tap(&mut app, KeyCode::KeyL);
            assert_eq!(menu(&app), SaveMenu::Closed);
            set_phase(&mut app, InGamePhase::Paused);
            tap(&mut app, KeyCode::KeyL);
            assert_eq!(menu(&app), SaveMenu::Load);
        }

        #[test]
        fn esc_in_the_menu_returns_to_the_pause_menu_not_the_game() {
            let mut app = zone();
            tap(&mut app, KeyCode::F5);
            tap(&mut app, KeyCode::Escape);
            assert_eq!(menu(&app), SaveMenu::Closed);
            assert_eq!(phase(&app), InGamePhase::Paused);
            assert!(!app.world().contains_resource::<SaveList>());
        }

        #[test]
        fn saving_over_a_slot_asks_first() {
            let mut app = zone();
            tap(&mut app, KeyCode::F5);
            show(&mut app, vec![saved_row(info(Slot::Player(1), 30, &[]))]);
            press(&mut app, KeyCode::Enter);
            assert_eq!(cursor(&mut app).asking(), Some((0, Asked::Pick)));
            assert!(saved(&app).is_empty());
            press(&mut app, KeyCode::Enter);
            assert_eq!(saved(&app), [Slot::Player(1)]);
        }

        /// Saves into an empty Save 1 from the open save list.
        fn save_into_an_empty_slot(app: &mut App) {
            show(app, vec![Row::Slot(SlotRow::Empty(Slot::Player(1)))]);
            let row = row_node(app, 0);
            click(app.world_mut(), row, PointerButton::Primary);
            app.update();
            app.update();
        }

        #[test]
        fn a_save_goes_back_to_where_f5_was_pressed() {
            // From the pause menu: the pause menu again.
            let mut app = zone();
            set_phase(&mut app, InGamePhase::Paused);
            tap(&mut app, KeyCode::F5);
            save_into_an_empty_slot(&mut app);
            assert_eq!(menu(&app), SaveMenu::Closed);
            assert_eq!(phase(&app), InGamePhase::Paused);
            assert!(!app.world().contains_resource::<SaveListFrom>());
            // From the game: the game.
            set_phase(&mut app, InGamePhase::Running);
            tap(&mut app, KeyCode::F5);
            assert_eq!(phase(&app), InGamePhase::Paused);
            save_into_an_empty_slot(&mut app);
            assert_eq!(menu(&app), SaveMenu::Closed);
            assert_eq!(phase(&app), InGamePhase::Running);
        }

        #[test]
        fn a_chapter_under_way_titles_the_save_list() {
            let mut app = zone();
            let mut chapter = Chapter::starting(0.0);
            chapter.stage = Stage::Markers;
            app.insert_resource(chapter);
            tap(&mut app, KeyCode::F5);
            let (title, _) = heading(app.world().resource::<SaveList>());
            assert!(title.contains(text::SAVE_CHAPTER_RESTARTS), "{title}");
        }

        #[test]
        fn only_the_primary_button_picks_a_row_or_a_button() {
            let mut app = zone();
            tap(&mut app, KeyCode::F5);
            show(&mut app, vec![Row::Slot(SlotRow::Empty(Slot::Player(1)))]);
            let row = row_node(&mut app, 0);
            for button in [PointerButton::Secondary, PointerButton::Middle] {
                click(app.world_mut(), row, button);
                app.update();
                assert!(saved(&app).is_empty(), "{button:?} picked a row");
                assert_eq!(menu(&app), SaveMenu::Save);
            }
            // A used slot's Delete button asks only for the primary button.
            show(&mut app, vec![saved_row(info(Slot::Player(1), 30, &[]))]);
            let delete = delete_node(&mut app);
            click(app.world_mut(), delete, PointerButton::Secondary);
            app.update();
            assert_eq!(cursor(&mut app).asking(), None);
            click(app.world_mut(), delete, PointerButton::Primary);
            app.update();
            assert_eq!(cursor(&mut app).asking(), Some((0, Asked::Delete)));
            // The primary button saves into the empty slot.
            show(&mut app, vec![Row::Slot(SlotRow::Empty(Slot::Player(1)))]);
            let row = row_node(&mut app, 0);
            click(app.world_mut(), row, PointerButton::Primary);
            app.update();
            assert_eq!(saved(&app), [Slot::Player(1)]);
        }
    }
}
