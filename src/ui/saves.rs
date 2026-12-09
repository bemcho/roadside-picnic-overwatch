//! The save menu: the load list on the splash and in the pause menu, and
//! the save list on F5. One list of rows, driven by the `SaveMenu` state.

use bevy::camera::visibility::VisibilitySystems;
use bevy::ecs::system::SystemParam;
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;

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

use super::menu_keys::{LIT_BACKGROUND, MenuKey, menu_keys, quit, step};
use super::{text, tooltip};

pub(super) struct SavesPlugin;

impl Plugin for SavesPlugin {
    fn build(&self, app: &mut App) {
        app.add_message::<MenuInput>()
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
                (
                    // Not while the settings screen over the list has the keys.
                    read_menu_keys.run_if(gt_hud::keys_on_world()),
                    act_on_menu,
                    draw_menu.run_if(resource_exists_and_changed::<Menu>),
                    style_rows,
                )
                    .chain()
                    .run_if(resource_exists::<Menu>),
            )
            .add_systems(
                // `gt_settings` opens and closes its screen with `Commands` in
                // `Update`, so `SettingsOpen` is there for a reader only once
                // `Update` has finished; read before visibility propagates in
                // `PostUpdate`, the list goes under the panel on the frame it
                // is drawn, not a frame later.
                PostUpdate,
                hide_menu_under_settings.before(VisibilitySystems::VisibilityPropagate),
            );
    }
}

/// One line of the menu.
#[derive(Clone, Debug)]
enum Row {
    /// The newest loadable save, and the slot it is in.
    Continue(Progress, Slot),
    /// A slot with a file; its progress is `None` when the game can't read it.
    Saved(SlotInfo),
    /// A finished chapter to replay from its start.
    Chapter(u8),
    NewGame,
    /// An empty player slot in the save list.
    EmptySlot(Slot),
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
            Row::Saved(_) | Row::EmptySlot(_) if mode == SaveMenu::Save => true,
            Row::EmptySlot(_) | Row::Saved(SlotInfo { progress: None, .. }) => false,
            _ => true,
        }
    }
}

/// The chapters a finished one can be replayed from (`chapter_start`).
const REPLAYABLE: [u8; 2] = [1, 4];

/// The rows of the load or save list, given the slots newest first. The load
/// list on the start screen ends with Quit.
fn rows(mode: SaveMenu, slots: &[SlotInfo], on_splash: bool) -> Vec<Row> {
    if mode == SaveMenu::Save {
        return (1..=PLAYER_SLOTS)
            .map(Slot::Player)
            .map(|slot| match slots.iter().find(|info| info.slot == slot) {
                Some(info) => Row::Saved(info.clone()),
                None => Row::EmptySlot(slot),
            })
            .collect();
    }
    let mut rows = Vec::new();
    let newest = slots
        .iter()
        .find_map(|info| info.progress.as_ref().map(|progress| (progress, info.slot)));
    if let Some((progress, slot)) = newest {
        rows.push(Row::Continue(progress.clone(), slot));
    }
    rows.extend(slots.iter().cloned().map(Row::Saved));
    for chapter in REPLAYABLE {
        let finished = slots
            .iter()
            .filter_map(|info| info.progress.as_ref())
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
        Row::Continue(progress, slot) => (
            text::SAVE_CONTINUE.to_owned(),
            format!("{} | {}", slot_name(*slot), detail(progress)),
        ),
        Row::Saved(info) => (
            slot_name(info.slot),
            info.progress
                .as_ref()
                .map_or_else(|| text::SAVE_UNREADABLE.to_owned(), detail),
        ),
        Row::Chapter(number) => (
            text::save_chapter(*number),
            text::SAVE_CHAPTER_DETAIL.to_owned(),
        ),
        Row::NewGame => (text::SAVE_NEW_GAME.to_owned(), String::new()),
        Row::EmptySlot(slot) => (slot_name(*slot), text::SAVE_EMPTY.to_owned()),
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

/// The (year, month, day) of a count of days since 1970-01-01, by Howard
/// Hinnant's civil-from-days algorithm.
fn civil_date(days: u64) -> (i64, u32, u32) {
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = (day_of_year - (153 * shifted + 2) / 5 + 1) as u32;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    } as u32;
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// A step asked of the menu, by key or by pointer.
#[derive(Message, Clone, Copy, Debug)]
enum MenuInput {
    Up,
    Down,
    Left,
    Right,
    /// Enter: picks the row, or gives a waiting question the lit answer.
    Pick,
    /// The Yes button: yes, whichever answer is lit.
    Yes,
    Delete,
    Back,
    Hover(usize),
    /// A row clicked: picks it, or says no to a question waiting.
    Click(usize),
}

/// What an Enter now would confirm.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Confirm {
    Delete(Slot),
    Overwrite(Slot),
    NewGame,
}

/// The open menu: its list, the row under the cursor, a question waiting
/// for an answer.
#[derive(Resource)]
struct Menu {
    mode: SaveMenu,
    rows: Vec<Row>,
    confirm: Option<Confirm>,
    /// The answer to it that is lit: Yes (the left button) until Right.
    yes: bool,
    /// A chapter under way: a save made now restarts it.
    chapter_under_way: bool,
}

impl Menu {
    fn ask(&mut self, question: Confirm) {
        self.confirm = Some(question);
        self.yes = true;
    }
}

/// The row under the cursor, kept apart from [`Menu`] so moving it restyles
/// the rows without rebuilding them.
#[derive(Resource, Default)]
struct Cursor(usize);

#[derive(Component)]
pub(super) struct MenuRoot;

#[derive(Component)]
struct MenuRow(usize);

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
    commands.insert_resource(Menu {
        mode,
        rows: rows(mode, &slots::list(&save_slots), on_splash),
        confirm: None,
        yes: true,
        chapter_under_way: chapter.is_some_and(|chapter| chapter.in_progress()),
    });
    commands.insert_resource(Cursor::default());
}

fn close_menu(mut commands: Commands, roots: Query<Entity, With<MenuRoot>>) {
    commands.remove_resource::<Menu>();
    commands.remove_resource::<Cursor>();
    commands.remove_resource::<SaveListFrom>();
    for root in &roots {
        commands.entity(root).despawn();
    }
}

fn read_menu_keys(keys: Res<ButtonInput<KeyCode>>, mut input: MessageWriter<MenuInput>) {
    for key in menu_keys(&keys) {
        input.write(match key {
            MenuKey::Up => MenuInput::Up,
            MenuKey::Down => MenuInput::Down,
            MenuKey::Left => MenuInput::Left,
            MenuKey::Right => MenuInput::Right,
            MenuKey::Confirm => MenuInput::Pick,
            MenuKey::Back => MenuInput::Back,
            MenuKey::Delete => MenuInput::Delete,
            // One list: no tabs to switch.
            MenuKey::Next | MenuKey::Previous => continue,
        });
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

fn act_on_menu(
    mut input: MessageReader<MenuInput>,
    mut menu: ResMut<Menu>,
    mut cursor: ResMut<Cursor>,
    mut effects: MenuEffects,
) {
    for &asked in input.read() {
        let count = menu.rows.len();
        let last = count.saturating_sub(1);
        match asked {
            // Keep the row and the pending answer until the question closes.
            MenuInput::Up | MenuInput::Down | MenuInput::Delete | MenuInput::Hover(_)
                if menu.confirm.is_some() => {}
            MenuInput::Up => cursor.0 = step(cursor.0, count, false),
            MenuInput::Down => cursor.0 = step(cursor.0, count, true),
            // By side, not a toggle: pressing Right again must not come back
            // round to Yes and delete a save.
            MenuInput::Left | MenuInput::Right => {
                if menu.confirm.is_some() {
                    menu.yes = matches!(asked, MenuInput::Left);
                }
            }
            MenuInput::Hover(row) => {
                if cursor.0 != row && row <= last {
                    cursor.0 = row;
                }
            }
            MenuInput::Click(_) | MenuInput::Back if menu.confirm.is_some() => {
                menu.confirm = None;
            }
            MenuInput::Click(row) => {
                cursor.0 = row.min(last);
                pick(cursor.0, &mut menu, &mut effects);
            }
            MenuInput::Back => effects.back(),
            MenuInput::Delete => {
                if let Some(Row::Saved(info)) = menu.rows.get(cursor.0) {
                    let slot = info.slot;
                    menu.ask(Confirm::Delete(slot));
                }
            }
            MenuInput::Pick => match menu.confirm.take() {
                Some(question) if menu.yes => {
                    answer(question, &mut menu, &mut cursor, &mut effects);
                }
                Some(_) => {}
                None => pick(cursor.0, &mut menu, &mut effects),
            },
            MenuInput::Yes => {
                if let Some(question) = menu.confirm.take() {
                    answer(question, &mut menu, &mut cursor, &mut effects);
                }
            }
        }
    }
}

/// Enter on a row: load or save it, or ask first.
fn pick(row: usize, menu: &mut Menu, effects: &mut MenuEffects) {
    let Some(picked) = menu.rows.get(row).cloned() else {
        return;
    };
    if menu.mode == SaveMenu::Save {
        match picked {
            Row::EmptySlot(slot) => effects.save(slot),
            Row::Saved(info) => menu.ask(Confirm::Overwrite(info.slot)),
            _ => {}
        }
        return;
    }
    match picked {
        Row::Continue(progress, _)
        | Row::Saved(SlotInfo {
            progress: Some(progress),
            ..
        }) => {
            effects.load(Some(progress));
        }
        Row::Chapter(number) => {
            let newest = menu.rows.iter().find_map(|row| match row {
                Row::Continue(progress, _) => Some(progress),
                _ => None,
            });
            if let Some(newest) = newest {
                let start = chapter_start(number, newest, &effects.terrain);
                effects.load(Some(start));
            }
        }
        Row::NewGame if effects.on_splash() => effects.load(None),
        Row::NewGame => menu.ask(Confirm::NewGame),
        Row::Settings => effects.open_settings(),
        Row::Quit => quit("the start screen", &mut effects.exits),
        Row::Saved(_) | Row::EmptySlot(_) => {}
    }
}

/// Yes to a question.
fn answer(confirm: Confirm, menu: &mut Menu, cursor: &mut Cursor, effects: &mut MenuEffects) {
    match confirm {
        Confirm::Overwrite(slot) => effects.save(slot),
        Confirm::NewGame => effects.load(None),
        Confirm::Delete(slot) => {
            if let Err(error) = effects.slots.delete(slot) {
                warn!("Could not delete the save: {error}");
            }
            let saved = slots::list(&effects.slots);
            menu.rows = rows(menu.mode, &saved, effects.on_splash());
            cursor.0 = cursor.0.min(menu.rows.len().saturating_sub(1));
        }
    }
}

pub(super) const ROW_COLOR: Color = Color::srgb(0.85, 0.84, 0.80);
pub(super) const CHOSEN_COLOR: Color = Color::srgb(1.0, 0.89, 0.63);
pub(super) const DIM_COLOR: Color = Color::srgb(0.55, 0.54, 0.50);

/// The menu's title line: the mode, a question waiting, or the chapter note.
fn heading(menu: &Menu) -> (String, &'static str) {
    let name = |slot| slot_name(slot);
    match menu.confirm {
        Some(Confirm::Delete(slot)) => (
            text::save_confirm_delete(&name(slot)),
            text::SAVE_CONFIRM_HINT,
        ),
        Some(Confirm::Overwrite(slot)) => (
            text::save_confirm_overwrite(&name(slot)),
            text::SAVE_CONFIRM_HINT,
        ),
        Some(Confirm::NewGame) => (
            text::SAVE_CONFIRM_NEW_GAME.to_owned(),
            text::SAVE_CONFIRM_HINT,
        ),
        None if menu.mode == SaveMenu::Save => {
            let title = if menu.chapter_under_way {
                format!("{}\n{}", text::SAVE_SAVE_TITLE, text::SAVE_CHAPTER_RESTARTS)
            } else {
                text::SAVE_SAVE_TITLE.to_owned()
            };
            (title, text::SAVE_SAVE_HINT)
        }
        None => (text::SAVE_LOAD_TITLE.to_owned(), text::SAVE_LOAD_HINT),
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

/// Builds the menu afresh whenever its list or question changes.
fn draw_menu(mut commands: Commands, menu: Res<Menu>, roots: Query<Entity, With<MenuRoot>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
    let (title, hint) = heading(&menu);
    let root = commands
        .spawn((
            MenuRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                align_items: AlignItems::Center,
                justify_content: JustifyContent::Center,
                ..default()
            },
            GlobalZIndex(20),
        ))
        .id();
    let panel = commands
        .spawn((
            Node {
                min_width: Val::VMin(96.0),
                max_width: Val::Percent(92.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::VMin(0.6),
                padding: UiRect::all(Val::VMin(2.4)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(Color::srgb(0.61, 0.48, 0.27)),
            BackgroundColor(Color::srgb(0.035, 0.04, 0.047)),
            ChildOf(root),
        ))
        .id();
    commands.spawn((label(title, 3.4, CHOSEN_COLOR), ChildOf(panel)));
    for (index, row) in menu.rows.iter().enumerate() {
        spawn_row(&mut commands, panel, index, row, menu.mode);
    }
    commands.spawn((label(hint, 2.2, DIM_COLOR), ChildOf(panel)));
    let buttons = commands
        .spawn((
            Node {
                justify_content: JustifyContent::Center,
                column_gap: Val::VMin(1.6),
                ..default()
            },
            ChildOf(panel),
        ))
        .id();
    if menu.confirm.is_some() {
        for (word, input, lit) in [
            (text::SAVE_YES, MenuInput::Yes, menu.yes),
            (text::SAVE_NO, MenuInput::Back, !menu.yes),
        ] {
            spawn_button(&mut commands, buttons, word, input, lit);
        }
    } else if menu.rows.iter().any(|row| matches!(row, Row::Saved(_))) {
        let delete = MenuInput::Delete;
        spawn_button(&mut commands, buttons, text::SAVE_DELETE, delete, false);
    }
}

/// A framed word that asks `input` of the menu when clicked, `lit` when Enter
/// would give the same answer.
fn spawn_button(commands: &mut Commands, parent: Entity, word: &str, input: MenuInput, lit: bool) {
    commands
        .spawn((
            Node {
                padding: UiRect::axes(Val::VMin(1.2), Val::VMin(0.3)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(DIM_COLOR),
            BackgroundColor(if lit { LIT_BACKGROUND } else { Color::NONE }),
            ChildOf(parent),
        ))
        .with_child(label(word, 2.2, ROW_COLOR))
        .observe(
            // The primary button's, as in the settings screen.
            move |event: On<PointerClick>, mut menu: MessageWriter<MenuInput>| {
                if event.button == PointerButton::Primary {
                    menu.write(input);
                }
            },
        );
}

fn spawn_row(commands: &mut Commands, panel: Entity, index: usize, row: &Row, mode: SaveMenu) {
    let (name, detail) = columns(row);
    let color = if row.pickable(mode) {
        ROW_COLOR
    } else {
        DIM_COLOR
    };
    commands
        .spawn((
            MenuRow(index),
            Node {
                column_gap: Val::VMin(2.0),
                padding: UiRect::axes(Val::VMin(1.0), Val::VMin(0.4)),
                ..default()
            },
            BackgroundColor(Color::NONE),
            ChildOf(panel),
        ))
        .with_children(|line| {
            line.spawn((
                label(name, 2.8, color),
                Node {
                    width: Val::VMin(22.0),
                    ..default()
                },
            ));
            line.spawn((label(detail, 2.8, color), TextLayout::no_wrap()));
        })
        .observe(
            // On moving, not on entering: a row rebuilt under a resting pointer
            // must not steal the cursor from the keys.
            move |_: On<PointerMove>, mut input: MessageWriter<MenuInput>| {
                input.write(MenuInput::Hover(index));
            },
        )
        .observe(
            move |event: On<PointerClick>, mut input: MessageWriter<MenuInput>| {
                if event.button == PointerButton::Primary {
                    input.write(MenuInput::Click(index));
                }
            },
        );
}

/// Lights the row under the cursor.
fn style_rows(cursor: Res<Cursor>, mut rows: Query<(&MenuRow, &mut BackgroundColor)>) {
    for (row, mut background) in &mut rows {
        let lit = if row.0 == cursor.0 {
            LIT_BACKGROUND
        } else {
            Color::NONE
        };
        background.set_if_neq(BackgroundColor(lit));
    }
}

/// The panel is a covering box, not a backdrop: the settings screen's own
/// panel would leave this one's title, rows and hint showing at the edges.
/// The list goes under the screen and comes back as it was, its row still
/// lit, once the screen closes. Read in `PostUpdate`, before visibility
/// propagates, it also catches a list rebuilt while the screen is up, so such
/// a list never shows for a frame.
fn hide_menu_under_settings(
    settings: Option<Res<gt_settings::SettingsOpen>>,
    mut roots: Query<&mut Visibility, With<MenuRoot>>,
) {
    let wanted = if settings.is_some() {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut visibility in &mut roots {
        visibility.set_if_neq(wanted);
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

    fn damaged(slot: Slot) -> SlotInfo {
        SlotInfo {
            slot,
            progress: None,
        }
    }

    #[test]
    fn the_save_and_load_action_buttons_are_centred() {
        for mode in [SaveMenu::Save, SaveMenu::Load] {
            for confirm in [None, Some(Confirm::Delete(Slot::Player(1)))] {
                let mut app = App::new();
                app.add_plugins(MinimalPlugins)
                    .add_message::<MenuInput>()
                    .insert_resource(Menu {
                        mode,
                        rows: rows(mode, &[damaged(Slot::Player(1))], false),
                        confirm,
                        yes: true,
                        chapter_under_way: false,
                    })
                    .add_systems(Update, draw_menu);
                app.update();
                let world = app.world_mut();
                let root = world
                    .query_filtered::<Entity, With<MenuRoot>>()
                    .single(world)
                    .expect("menu root");
                let panel = world.get::<Children>(root).expect("menu panel")[0];
                let buttons = *world
                    .get::<Children>(panel)
                    .expect("panel children")
                    .last()
                    .expect("button row");
                assert_eq!(
                    world
                        .get::<Node>(buttons)
                        .expect("button layout")
                        .justify_content,
                    JustifyContent::Center
                );
                assert_eq!(
                    world
                        .get::<Children>(buttons)
                        .expect("action buttons")
                        .len(),
                    if confirm.is_some() { 2 } else { 1 }
                );
            }
        }
    }

    #[test]
    fn the_load_list_offers_continue_saves_chapters_and_new_game() {
        let slots = [
            info(Slot::Autosave, 30, &[1]),
            info(Slot::Player(2), 10, &[]),
        ];
        let rows = rows(SaveMenu::Load, &slots, false);
        assert!(matches!(&rows[0], Row::Continue(p, Slot::Autosave) if p.saved_at == 30));
        assert!(matches!(&rows[1], Row::Saved(i) if i.slot == Slot::Autosave));
        assert!(matches!(&rows[2], Row::Saved(i) if i.slot == Slot::Player(2)));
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
        assert!(matches!(&after[0], Row::Continue(p, _) if p.saved_at == 10));
    }

    #[test]
    fn a_damaged_save_is_listed_but_not_loadable() {
        let slots = [damaged(Slot::Player(3))];
        let rows = rows(SaveMenu::Load, &slots, false);
        assert!(matches!(&rows[0], Row::Saved(i) if i.slot == Slot::Player(3)));
        assert!(!rows[0].pickable(SaveMenu::Load));
        assert!(matches!(rows[1], Row::NewGame));
        assert_eq!(
            columns(&rows[0]),
            ("Save 3".into(), text::SAVE_UNREADABLE.into())
        );
        // The save list shows it too, so saving over it asks first.
        let save_rows = super::rows(SaveMenu::Save, &slots, false);
        assert!(matches!(&save_rows[2], Row::Saved(i) if i.progress.is_none()));
    }

    #[test]
    fn the_save_list_shows_six_player_slots_and_no_autosave() {
        let slots = [
            info(Slot::Autosave, 30, &[]),
            info(Slot::Player(4), 10, &[]),
        ];
        let rows = rows(SaveMenu::Save, &slots, false);
        assert_eq!(rows.len(), 6);
        assert!(matches!(rows[0], Row::EmptySlot(Slot::Player(1))));
        assert!(matches!(&rows[3], Row::Saved(i) if i.slot == Slot::Player(4)));
        assert!(matches!(rows[5], Row::EmptySlot(Slot::Player(6))));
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
            columns(&Row::Saved(saved.clone())),
            ("Save 2".into(), detail.clone())
        );
        let newest = saved.progress.clone().expect("a progress");
        assert_eq!(
            columns(&Row::Continue(newest, Slot::Player(2))),
            (text::SAVE_CONTINUE.into(), format!("Save 2 | {detail}"))
        );
        assert_eq!(
            columns(&Row::EmptySlot(Slot::Player(5))),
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

    #[test]
    fn dates_count_days_from_1970() {
        assert_eq!(civil_date(0), (1970, 1, 1));
        assert_eq!(civil_date(1_764_535_860 / 86_400), (2025, 11, 30));
        assert_eq!(civil_date(11_016), (2000, 2, 29));
    }

    #[test]
    fn a_new_game_on_the_command_line_skips_the_menu() {
        use bevy::state::app::StatesPlugin;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, SavesPlugin))
            .insert_resource(crate::save::no_saves())
            .init_state::<AppState>()
            .init_state::<SaveMenu>()
            .add_sub_state::<SplashPhase>()
            .init_resource::<ButtonInput<KeyCode>>()
            // `gt_hud`'s keys condition; the HUD plugin is not in this app.
            .init_resource::<gt_hud::WorldInput>()
            .insert_resource(Terrain::new())
            .insert_resource(LaunchOptions::parse(["--new".to_owned()]));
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
        use bevy::state::app::StatesPlugin;

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, SavesPlugin))
            .insert_resource(crate::save::no_saves())
            .init_state::<AppState>()
            .init_state::<SaveMenu>()
            .add_sub_state::<SplashPhase>()
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<gt_hud::WorldInput>()
            .insert_resource(Terrain::new());
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<SaveMenu>>().get(),
            SaveMenu::Closed
        );
    }

    #[test]
    fn quit_on_the_start_screen_exits() {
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
            .init_resource::<gt_hud::WorldInput>()
            .insert_resource(Terrain::new())
            .insert_resource(LaunchOptions::default());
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

    mod in_game {
        use bevy::state::app::StatesPlugin;

        use super::*;
        use crate::states::{CutScene, toggle_pause};
        use crate::story::Stage;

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
            app.world_mut()
                .resource_mut::<NextState<AppState>>()
                .set(AppState::InGame);
            app.update();
            app
        }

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

        #[test]
        fn f5_opens_the_save_list_paused() {
            let mut app = zone();
            tap(&mut app, KeyCode::F5);
            assert_eq!(menu(&app), SaveMenu::Save);
            assert_eq!(phase(&app), InGamePhase::Paused);
            assert!(app.world().contains_resource::<Menu>());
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
            assert!(!app.world().contains_resource::<Menu>());
        }

        #[test]
        fn saving_over_a_slot_asks_first() {
            let mut app = zone();
            tap(&mut app, KeyCode::F5);
            app.world_mut().resource_mut::<Menu>().rows =
                vec![Row::Saved(info(Slot::Player(1), 30, &[]))];
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .press(KeyCode::Enter);
            app.update();
            let asked = app.world().resource::<Menu>().confirm;
            assert!(matches!(asked, Some(Confirm::Overwrite(Slot::Player(1)))));
            assert_eq!(app.world().resource::<Messages<SaveTo>>().len(), 0);
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::Enter);
            keys.clear();
            keys.press(KeyCode::Enter);
            app.update();
            let saved: Vec<Slot> = app
                .world()
                .resource::<Messages<SaveTo>>()
                .iter_current_update_messages()
                .map(|save| save.0)
                .collect();
            assert_eq!(saved, [Slot::Player(1)]);
        }

        fn saved(app: &App) -> Vec<Slot> {
            app.world()
                .resource::<Messages<SaveTo>>()
                .iter_current_update_messages()
                .map(|save| save.0)
                .collect()
        }

        /// The save list over one used slot, asked whether to overwrite it.
        fn asked_to_overwrite() -> App {
            let mut app = zone();
            tap(&mut app, KeyCode::F5);
            app.world_mut().resource_mut::<Menu>().rows =
                vec![Row::Saved(info(Slot::Player(1), 30, &[]))];
            tap(&mut app, KeyCode::Enter);
            assert!(app.world().resource::<Menu>().confirm.is_some());
            assert!(app.world().resource::<Menu>().yes);
            app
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

        #[test]
        fn up_and_down_wrap_round_the_list() {
            let mut app = zone();
            tap(&mut app, KeyCode::F5);
            tap(&mut app, KeyCode::ArrowUp);
            assert_eq!(app.world().resource::<Cursor>().0, 5);
            tap(&mut app, KeyCode::ArrowDown);
            assert_eq!(app.world().resource::<Cursor>().0, 0);
        }

        #[test]
        fn left_and_right_choose_the_answer() {
            let mut app = asked_to_overwrite();
            // Twice: No stays lit.
            tap(&mut app, KeyCode::ArrowRight);
            tap(&mut app, KeyCode::ArrowRight);
            press(&mut app, KeyCode::Enter);
            assert!(app.world().resource::<Menu>().confirm.is_none());
            assert!(saved(&app).is_empty(), "No writes nothing");
            // Asked again, it starts on Yes again.
            press(&mut app, KeyCode::Enter);
            assert_eq!(
                app.world().resource::<Menu>().confirm,
                Some(Confirm::Overwrite(Slot::Player(1)))
            );
            assert!(app.world().resource::<Menu>().yes);
            tap(&mut app, KeyCode::ArrowRight);
            assert!(!app.world().resource::<Menu>().yes);
            tap(&mut app, KeyCode::ArrowLeft);
            assert!(app.world().resource::<Menu>().yes);
            press(&mut app, KeyCode::Enter);
            assert_eq!(saved(&app), [Slot::Player(1)]);
        }

        #[test]
        fn a_question_holds_its_row_target_and_answer() {
            for (opener, question) in [
                (KeyCode::Enter, Confirm::Overwrite(Slot::Player(2))),
                (KeyCode::Delete, Confirm::Delete(Slot::Player(2))),
            ] {
                let mut app = zone();
                tap(&mut app, KeyCode::F5);
                app.world_mut().resource_mut::<Menu>().rows = (1..=3)
                    .map(|number| Row::Saved(info(Slot::Player(number), 30, &[])))
                    .collect();
                tap(&mut app, KeyCode::ArrowDown);
                tap(&mut app, opener);
                assert_eq!(app.world().resource::<Menu>().confirm, Some(question));
                assert!(app.world().resource::<Menu>().yes);
                tap(&mut app, KeyCode::ArrowRight);

                let assert_unchanged = |app: &App| {
                    let menu = app.world().resource::<Menu>();
                    assert_eq!(app.world().resource::<Cursor>().0, 1);
                    assert_eq!(menu.confirm, Some(question));
                    assert!(!menu.yes);
                };
                for key in [KeyCode::ArrowUp, KeyCode::ArrowDown, KeyCode::Delete] {
                    tap(&mut app, key);
                    assert_unchanged(&app);
                }
                app.world_mut().write_message(MenuInput::Hover(2));
                app.update();
                assert_unchanged(&app);

                tap(&mut app, KeyCode::Escape);
                assert!(app.world().resource::<Menu>().confirm.is_none());
                tap(&mut app, KeyCode::ArrowDown);
                assert_eq!(app.world().resource::<Cursor>().0, 2);
            }
        }

        #[test]
        fn the_yes_button_says_yes_whichever_answer_is_lit() {
            let mut app = asked_to_overwrite();
            tap(&mut app, KeyCode::ArrowRight);
            app.world_mut().write_message(MenuInput::Yes);
            app.update();
            assert_eq!(saved(&app), [Slot::Player(1)]);
        }

        /// Saves into an empty Save 1 from the open save list.
        fn save_into_an_empty_slot(app: &mut App) {
            app.world_mut().resource_mut::<Menu>().rows = vec![Row::EmptySlot(Slot::Player(1))];
            app.world_mut().write_message(MenuInput::Click(0));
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
            let (title, _) = heading(app.world().resource::<Menu>());
            assert!(title.contains(text::SAVE_CHAPTER_RESTARTS), "{title}");
        }

        #[test]
        fn clicking_a_row_while_asked_says_no() {
            let mut app = zone();
            tap(&mut app, KeyCode::F5);
            app.world_mut().resource_mut::<Menu>().rows = vec![
                Row::Saved(info(Slot::Player(1), 30, &[])),
                Row::EmptySlot(Slot::Player(2)),
            ];
            app.world_mut().resource_mut::<Menu>().confirm =
                Some(Confirm::Overwrite(Slot::Player(1)));
            app.world_mut().write_message(MenuInput::Click(1));
            app.update();
            assert!(app.world().resource::<Menu>().confirm.is_none());
            assert_eq!(app.world().resource::<Messages<SaveTo>>().len(), 0);
            // With no question, a click picks the row.
            app.world_mut().write_message(MenuInput::Click(1));
            app.update();
            let saved: Vec<Slot> = app
                .world()
                .resource::<Messages<SaveTo>>()
                .iter_current_update_messages()
                .map(|save| save.0)
                .collect();
            assert_eq!(saved, [Slot::Player(2)]);
        }

        fn row_node(app: &mut App, index: usize) -> Entity {
            let world = app.world_mut();
            world
                .query::<(Entity, &MenuRow)>()
                .iter(world)
                .find(|(_, row)| row.0 == index)
                .expect("the list draws the row")
                .0
        }

        /// The framed button whose word is `word`.
        fn button_node(app: &mut App, word: &str) -> Entity {
            let world = app.world_mut();
            world
                .query::<(&Text, &ChildOf)>()
                .iter(world)
                .find(|(text, _)| text.0 == word)
                .expect("the list draws the button")
                .1
                .parent()
        }

        #[test]
        fn only_the_primary_button_picks_a_row_or_a_button() {
            use crate::ui::pointer_test::click;

            let mut app = zone();
            tap(&mut app, KeyCode::F5);
            app.world_mut().resource_mut::<Menu>().rows = vec![Row::EmptySlot(Slot::Player(1))];
            app.update();
            let row = row_node(&mut app, 0);
            for button in [PointerButton::Secondary, PointerButton::Middle] {
                click(app.world_mut(), row, button);
                app.update();
                assert!(saved(&app).is_empty(), "{button:?} picked a row");
                assert_eq!(menu(&app), SaveMenu::Save);
            }
            // A used slot's Delete button asks only for the primary button.
            app.world_mut().resource_mut::<Menu>().rows =
                vec![Row::Saved(info(Slot::Player(1), 30, &[]))];
            app.update();
            let delete = button_node(&mut app, text::SAVE_DELETE);
            click(app.world_mut(), delete, PointerButton::Secondary);
            app.update();
            assert!(app.world().resource::<Menu>().confirm.is_none());
            click(app.world_mut(), delete, PointerButton::Primary);
            app.update();
            assert!(app.world().resource::<Menu>().confirm.is_some());
            // The primary button saves into the empty slot.
            app.world_mut().resource_mut::<Menu>().confirm = None;
            app.world_mut().resource_mut::<Menu>().rows = vec![Row::EmptySlot(Slot::Player(1))];
            app.update();
            let row = row_node(&mut app, 0);
            click(app.world_mut(), row, PointerButton::Primary);
            app.update();
            assert_eq!(saved(&app), [Slot::Player(1)]);
        }
    }
}
