//! A golden trace of the start screen's, save, load and pause lists, recorded
//! on the code as it stands before the lists move onto `gt_settings`' dialog
//! and compared frame by frame after it.
//!
//! [`recording`] drives the game's real lists (`SavesPlugin`, `PausePlugin`,
//! the settings screen and `toggle_pause`, on Bevy's input and focus) through
//! a scripted session and records one [`Row`] per `app.update()`: the states,
//! whether the settings screen is up and whether the keys are the world's, then
//! what each list draws (its title and hint, every row's words and colours,
//! the lit row, a question and the answer lit, the buttons, and its look: the
//! panel, the texts, the rows and the buttons as `Node`s and colours), then
//! what the lists did (the slots saved to, the progress loaded, the entry into
//! the Zone, the settings requests, an exit, the files left in the scratch
//! folder). The script walks the start screen's list (keys, hover, the delete
//! question by key and by pointer, the settings screen), enters a new game,
//! saves from F5 (an empty slot, an overwrite), pauses (the settings screen
//! over the pause list, the save and load lists over it with the pointer on
//! the pause list held, the quit question by key and by pointer, a cut scene)
//! and ends on a new game from the load list and on Quit.
//!
//! The controller records the fixture on the commit that holds this file and
//! none of the swap's:
//!
//! ```text
//! pwq test --single "golden baseline before the menu swap" --nocapture --ignored record_menu_trace
//! grep -h '^TRACE menu ' <job log> | cut -d' ' -f3- > tests/fixtures/menu_trace.csv
//! ```
//!
//! (a header line and the rows of `TRACE menu-frames`, of 33 columns), and
//! compares it with `pwq test menu_trace_matches_the_fixture`. The script,
//! [`Row`], the CSV form and the comparison stay put through the swap: only the
//! functions in `mod adapter` are ported.
//!
//! A hover on a row that does not exist (`Target::Row(20)`) triggers nothing:
//! no pointer reaches a node that is not there.

use std::iter;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::picking::pointer::PointerButton;
use bevy::prelude::*;
use gt_playtest::golden::{assert_rows_match, parse_rows, print_recording, read_fixture};

use self::adapter::{answer_entity, delete_entity, list_cells, menu_app, pause_cells, row_entity};
use super::pointer_test;
use crate::save::{LoadSave, SaveTo, SavedProgress};
use crate::states::{AppState, CutScene, InGamePhase, PausePage, SaveMenu, SplashPhase};

/// The frame the script runs at, the game's 1/60 s.
const FRAME: Duration = Duration::from_nanos(16_666_667);

/// What one list draws, as the adapters read it off the world.
struct Cells {
    /// Whether it shows (the settings screen hides what is under it).
    shown: bool,
    title: String,
    hint: String,
    /// Each row: its name, its detail (`""` for none), the name's text colour
    /// and the row's background, as sRGBA.
    rows: Vec<RowCell>,
    /// The row that is lit.
    lit: Option<usize>,
    /// A question waiting: `pick` or `delete`, and the row it is about.
    asking: Option<(&'static str, usize)>,
    /// The answer lit is Yes.
    yes: bool,
    /// The buttons under the rows: their words and backgrounds.
    buttons: Vec<(String, [f32; 4])>,
    /// The panel, texts, rows and buttons as `Node`s and colours, as text.
    look: String,
}

type RowCell = (String, String, [f32; 4], [f32; 4]);

// --- adapters: everything the lists' swap rewrites ---

mod adapter {
    use std::collections::BTreeSet;
    use std::path::Path;

    use bevy::input::InputPlugin;
    use bevy::input_focus::{InputDispatchPlugin, InputFocusPlugin};
    use bevy::prelude::*;
    use bevy::state::app::StatesPlugin;
    use bevy::time::TimeUpdateStrategy;
    use bevy::window::PrimaryWindow;
    use gt_save::SaveStore;

    use super::{Cells, FRAME, RowCell, watch};
    use crate::launch::LaunchOptions;
    use crate::save::{LoadSave, PLAYER_SLOTS, Progress, SaveSlots, SaveTo, Slot, progress_sample};
    use crate::states::toggle_pause;
    use crate::states::{AppState, CutScene, InGamePhase, PausePage, SaveMenu, SplashPhase};
    use crate::ui::menu_keys::LIT_BACKGROUND;
    use crate::ui::pause::{PauseItem, PausePlugin, items};
    use crate::ui::saves::{MenuRoot, SavesPlugin};
    use crate::ui::{PauseMenuRoot, settings_plugin, text};
    use crate::world::{BASE, Terrain};

    /// The game's lists on Bevy's input and focus, with the settings screen
    /// over them and the effects collected (`watch`). The scratch folder holds
    /// the saves and the settings file.
    pub(super) fn menu_app(scratch: &Path) -> App {
        let terrain = Terrain::new();
        let slots = fill_slots(scratch, &terrain);
        let settings = scratch.join("settings.txt").to_string_lossy().into_owned();
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            InputPlugin,
            InputFocusPlugin,
            InputDispatchPlugin,
            gt_hud::HudPlugin,
        ))
        .insert_resource(TimeUpdateStrategy::ManualDuration(FRAME))
        .init_state::<AppState>()
        .init_state::<SaveMenu>()
        .add_sub_state::<SplashPhase>()
        .add_sub_state::<InGamePhase>()
        .add_sub_state::<CutScene>()
        .add_message::<LoadSave>()
        .add_message::<SaveTo>()
        .insert_resource(terrain)
        .insert_resource(slots)
        .insert_resource(LaunchOptions::default())
        .add_plugins((
            SavesPlugin,
            PausePlugin,
            settings_plugin(["--settings".to_owned(), settings]),
        ))
        .add_systems(
            Update,
            // As `main.rs` has it: the keys are the game's only while no UI
            // layer covers the window.
            toggle_pause
                .run_if(in_state(AppState::InGame))
                .run_if(gt_hud::keys_on_world()),
        );
        watch(&mut app);
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.update();
        app
    }

    /// Three saves in the scratch folder: the autosave (Chapter 1 finished,
    /// at the hangar, 14:05 game time, 30 Nov 2025 20:51 UTC), Save 2
    /// (unfinished, older) and a damaged Save 3.
    fn fill_slots(scratch: &Path, terrain: &Terrain) -> SaveSlots {
        let store = SaveStore::new(scratch.join("saves"), PLAYER_SLOTS);
        let autosave = Progress {
            saved_at: 1_764_535_860,
            finished: BTreeSet::from([1]),
            chapter_one: false,
            hours: 38.0 + 5.0 / 60.0,
            stalker: Vec3::new(BASE.0, terrain.height_at(BASE.0, BASE.1), BASE.1),
            ..progress_sample()
        };
        let second = Progress {
            saved_at: 1_764_000_000,
            finished: BTreeSet::new(),
            chapter_one: false,
            ..progress_sample()
        };
        for (slot, text) in [
            (Slot::Autosave, autosave.to_text()),
            (Slot::Player(2), second.to_text()),
            (Slot::Player(3), "damaged".to_owned()),
        ] {
            store.write(slot, &text).expect("a scratch save");
        }
        SaveSlots::new(store)
    }

    fn kids(world: &World, entity: Entity) -> Vec<Entity> {
        world
            .get::<Children>(entity)
            .map_or_else(Vec::new, |children| children.to_vec())
    }

    fn words(world: &World, entity: Entity) -> String {
        world
            .get::<Text>(entity)
            .map_or_else(String::new, |text| text.0.clone())
    }

    fn is_text(world: &World, entity: Entity) -> bool {
        world.get::<Text>(entity).is_some()
    }

    fn rgba(color: Color) -> [f32; 4] {
        let color = color.to_srgba();
        [color.red, color.green, color.blue, color.alpha]
    }

    fn show(color: [f32; 4]) -> String {
        format!(
            "{:.4} {:.4} {:.4} {:.4}",
            color[0], color[1], color[2], color[3]
        )
    }

    fn background(world: &World, entity: Entity) -> [f32; 4] {
        world
            .get::<BackgroundColor>(entity)
            .map_or([0.0; 4], |background| rgba(background.0))
    }

    fn border(world: &World, entity: Entity) -> [f32; 4] {
        world
            .get::<BorderColor>(entity)
            .map_or([0.0; 4], |border| rgba(border.top))
    }

    fn ink(world: &World, entity: Entity) -> [f32; 4] {
        world
            .get::<TextColor>(entity)
            .map_or_else(|| rgba(Color::WHITE), |ink| rgba(ink.0))
    }

    fn visible(world: &World, entity: Entity) -> bool {
        world
            .get::<Visibility>(entity)
            .is_none_or(|visibility| *visibility != Visibility::Hidden)
    }

    fn rect(rect: UiRect) -> String {
        format!(
            "{:?} {:?} {:?} {:?}",
            rect.left, rect.right, rect.top, rect.bottom
        )
    }

    /// The root's layer and its background (`-` when it has none).
    fn root_look(world: &World, root: Entity) -> String {
        let layer = world.get::<GlobalZIndex>(root).map_or(0, |layer| layer.0);
        let fill = background(world, root);
        let fill = if fill[3] > 0.0 {
            show(fill)
        } else {
            "-".to_owned()
        };
        format!("z {layer} root {fill}")
    }

    /// The node that holds the title: its layout, border and background.
    fn holder_look(world: &World, holder: Entity, colours: bool) -> String {
        let node = world.get::<Node>(holder).cloned().unwrap_or_default();
        let paint = if colours {
            let fill = background(world, holder);
            let fill = if fill[3] > 0.0 {
                show(fill)
            } else {
                "-".to_owned()
            };
            format!("border {} fill {fill}", show(border(world, holder)))
        } else {
            "border - fill -".to_owned()
        };
        format!(
            "holder {:?} {:?} rgap {:?} cgap {:?} pad {} edge {} min {:?} max {:?} {paint}",
            node.flex_direction,
            node.align_items,
            node.row_gap,
            node.column_gap,
            rect(node.padding),
            rect(node.border),
            node.min_width,
            node.max_width,
        )
    }

    /// A text's size, colour and justification.
    fn text_look(world: &World, entity: Entity) -> String {
        let size = world
            .get::<TextFont>(entity)
            .map_or_else(|| "-".to_owned(), |font| format!("{:?}", font.font_size));
        let justify = world
            .get::<TextLayout>(entity)
            .map_or_else(|| "-".to_owned(), |layout| format!("{:?}", layout.justify));
        format!("{size} {} {justify}", show(ink(world, entity)))
    }

    /// A row's layout and border colour.
    fn row_look(world: &World, row: Entity) -> String {
        let node = world.get::<Node>(row).cloned().unwrap_or_default();
        format!(
            "row pad {} edge {} min {:?} justify {:?} cgap {:?} border {}",
            rect(node.padding),
            rect(node.border),
            node.min_width,
            node.justify_content,
            node.column_gap,
            show(border(world, row)),
        )
    }

    // --- the save and load list ---

    /// A row of the list: a child of the panel with its name and its detail.
    fn is_list_row(world: &World, entity: Entity) -> bool {
        let kids = kids(world, entity);
        kids.len() == 2 && kids.iter().all(|&kid| is_text(world, kid))
    }

    fn list_root(world: &mut World) -> Option<Entity> {
        world
            .query_filtered::<Entity, With<MenuRoot>>()
            .iter(world)
            .next()
    }

    /// The panel's children: the title, the rows, the hint, the buttons.
    fn list_panel(world: &World, root: Entity) -> Option<(Entity, Vec<Entity>)> {
        let panel = *kids(world, root).first()?;
        Some((panel, kids(world, panel)))
    }

    /// The node that holds the buttons, when there is one.
    fn button_holder(world: &World, panel_kids: &[Entity]) -> Option<Entity> {
        let last = *panel_kids.last()?;
        (!is_text(world, last) && !is_list_row(world, last)).then_some(last)
    }

    pub(super) fn list_cells(world: &mut World) -> Option<Cells> {
        let root = list_root(world)?;
        let (panel, panel_kids) = list_panel(world, root)?;
        let texts: Vec<Entity> = panel_kids
            .iter()
            .copied()
            .filter(|&kid| is_text(world, kid))
            .collect();
        let (title, hint) = (*texts.first()?, *texts.last()?);
        let row_nodes: Vec<Entity> = panel_kids
            .iter()
            .copied()
            .filter(|&kid| is_list_row(world, kid))
            .collect();
        let rows: Vec<RowCell> = row_nodes
            .iter()
            .map(|&row| {
                let parts = kids(world, row);
                (
                    words(world, parts[0]),
                    words(world, parts[1]),
                    ink(world, parts[0]),
                    background(world, row),
                )
            })
            .collect();
        let lit_background = rgba(LIT_BACKGROUND);
        let lit = rows.iter().position(|row| row.3 == lit_background);
        let holder = button_holder(world, &panel_kids);
        let button_nodes = holder.map(|holder| kids(world, holder)).unwrap_or_default();
        let buttons: Vec<(String, [f32; 4])> = button_nodes
            .iter()
            .map(|&button| {
                let word = kids(world, button)
                    .first()
                    .map_or_else(String::new, |&label| words(world, label));
                (word, background(world, button))
            })
            .collect();
        let title_text = words(world, title);
        let asking = (buttons.len() == 2)
            .then(|| question_of(&title_text, &rows))
            .flatten();
        let yes = asking.is_some() && buttons.first().is_some_and(|b| b.1 == lit_background);
        let look = {
            let w = &*world;
            let row_look = row_nodes
                .first()
                .map_or_else(|| "row -".to_owned(), |&row| row_look(w, row));
            let name_width = row_nodes
                .first()
                .and_then(|&row| kids(w, row).first().copied())
                .and_then(|name| w.get::<Node>(name))
                .map_or_else(|| "-".to_owned(), |node| format!("{:?}", node.width));
            let button_look = match (holder, button_nodes.first()) {
                (Some(holder), Some(&button)) => {
                    let holder_node = w.get::<Node>(holder).cloned().unwrap_or_default();
                    let button_node = w.get::<Node>(button).cloned().unwrap_or_default();
                    let word = kids(w, button).first().copied();
                    format!(
                        "buttons {:?} cgap {:?} button pad {} edge {} border {} text {}",
                        holder_node.justify_content,
                        holder_node.column_gap,
                        rect(button_node.padding),
                        rect(button_node.border),
                        show(border(w, button)),
                        word.map_or_else(|| "-".to_owned(), |word| text_look(w, word)),
                    )
                }
                _ => "buttons -".to_owned(),
            };
            format!(
                "{} | flow Column | {} | title {} | hint {} | {row_look} | name {name_width} | {button_look}",
                root_look(w, root),
                holder_look(w, panel, true),
                text_look(w, title),
                text_look(w, hint),
            )
        };
        Some(Cells {
            shown: visible(world, root),
            title: title_text,
            hint: words(world, hint),
            rows,
            lit,
            asking,
            yes,
            buttons,
            look,
        })
    }

    /// The question a title asks and the row it is about: `delete` and `pick`
    /// (an overwrite or a new game).
    fn question_of(title: &str, rows: &[RowCell]) -> Option<(&'static str, usize)> {
        let about = |ask: &dyn Fn(&str) -> String| rows.iter().position(|row| title == ask(&row.0));
        if let Some(row) = about(&text::save_confirm_delete) {
            return Some(("delete", row));
        }
        if let Some(row) = about(&text::save_confirm_overwrite) {
            return Some(("pick", row));
        }
        let new_game = rows.iter().position(|row| row.0 == text::SAVE_NEW_GAME);
        new_game
            .filter(|_| title == text::SAVE_CONFIRM_NEW_GAME)
            .map(|row| ("pick", row))
    }

    // --- the pause list and its question ---

    fn pause_root(world: &mut World) -> Option<Entity> {
        world
            .query_filtered::<Entity, With<PauseMenuRoot>>()
            .iter(world)
            .next()
    }

    pub(super) fn pause_cells(world: &mut World) -> Option<Cells> {
        let root = pause_root(world)?;
        let root_kids = kids(world, root);
        let title = *root_kids.first()?;
        let hint = root_kids
            .iter()
            .copied()
            .filter(|&kid| kid != title)
            .find(|&kid| is_text(world, kid));
        let list = root_kids
            .iter()
            .copied()
            .find(|&kid| !is_text(world, kid))?;
        let item_nodes = kids(world, list);
        let rows: Vec<RowCell> = item_nodes
            .iter()
            .map(|&item| {
                let label = kids(world, item).first().copied();
                (
                    label.map_or_else(String::new, |label| words(world, label)),
                    String::new(),
                    label.map_or_else(|| rgba(Color::WHITE), |label| ink(world, label)),
                    background(world, item),
                )
            })
            .collect();
        let lit_background = rgba(LIT_BACKGROUND);
        let lit = rows.iter().position(|row| row.3 == lit_background);
        let w = &*world;
        let list_node = w.get::<Node>(list).cloned().unwrap_or_default();
        let row_look = item_nodes
            .first()
            .map_or_else(|| "row -".to_owned(), |&item| row_look(w, item));
        let look = format!(
            "{} | flow {:?} lgap {:?} {:?} | {} | title {} | hint {} | {row_look} | name - | buttons -",
            root_look(w, root),
            list_node.flex_direction,
            list_node.row_gap,
            list_node.column_gap,
            holder_look(w, root, false),
            text_look(w, title),
            hint.map_or_else(|| "-".to_owned(), |hint| text_look(w, hint)),
        );
        Some(Cells {
            shown: visible(w, title),
            title: words(w, title),
            hint: hint.map_or_else(String::new, |hint| words(w, hint)),
            rows,
            lit,
            asking: None,
            yes: false,
            buttons: Vec::new(),
            look,
        })
    }

    // --- where a pointer event is triggered ---

    /// The node of row `row` of the save list (`list`) or of the pause page.
    pub(super) fn row_entity(world: &mut World, list: bool, row: usize) -> Option<Entity> {
        if list {
            let root = list_root(world)?;
            let (_, panel_kids) = list_panel(world, root)?;
            return panel_kids
                .into_iter()
                .filter(|&kid| is_list_row(world, kid))
                .nth(row);
        }
        let page = world
            .get_resource::<State<PausePage>>()
            .map(|page| *page.get())?;
        let item = items(page).get(row).copied()?;
        world
            .query::<(Entity, &PauseItem)>()
            .iter(world)
            .find(|(_, other)| **other == item)
            .map(|(entity, _)| entity)
    }

    /// The button of the save list that says `word`.
    fn button_entity(world: &mut World, word: &str) -> Option<Entity> {
        let root = list_root(world)?;
        let (_, panel_kids) = list_panel(world, root)?;
        let holder = button_holder(world, &panel_kids)?;
        kids(world, holder).into_iter().find(|&button| {
            kids(world, button)
                .first()
                .is_some_and(|&label| words(world, label) == word)
        })
    }

    /// The Yes or No button of a question.
    pub(super) fn answer_entity(world: &mut World, yes: bool) -> Option<Entity> {
        button_entity(world, if yes { text::SAVE_YES } else { text::SAVE_NO })
    }

    /// The Delete button under the list.
    pub(super) fn delete_entity(world: &mut World) -> Option<Entity> {
        button_entity(world, text::SAVE_DELETE)
    }
}

// --- what the lists did ---

/// What the lists did in the frame, collected in `Last` and taken by `row`.
#[derive(Resource, Default)]
struct Seen {
    saved: Vec<String>,
    loaded: Vec<String>,
    entered: Option<String>,
    opens: usize,
    exit: bool,
}

/// The collectors: the effects nobody here consumes are read once, in `Last`.
fn watch(app: &mut App) {
    app.init_resource::<Seen>()
        .add_systems(Last, collect_seen)
        .add_systems(OnEnter(AppState::InGame), note_entry);
}

fn collect_seen(
    mut saves: MessageReader<SaveTo>,
    mut loads: MessageReader<LoadSave>,
    mut opens: MessageReader<gt_settings::OpenSettings>,
    mut exits: MessageReader<AppExit>,
    mut seen: ResMut<Seen>,
) {
    seen.saved
        .extend(saves.read().map(|save| slot_name(save.0)));
    seen.loaded
        .extend(loads.read().map(|load| saved_at(load.0.saved_at)));
    seen.opens += opens.read().count();
    seen.exit |= exits.read().count() > 0;
}

/// A new game enters with no `SavedProgress`; a loaded one with it.
fn note_entry(saved: Option<Res<SavedProgress>>, mut seen: ResMut<Seen>) {
    seen.entered = Some(saved.map_or_else(|| "new".to_owned(), |saved| saved_at(saved.0.saved_at)));
}

fn saved_at(seconds: u64) -> String {
    if seconds == 0 {
        "new".to_owned()
    } else {
        seconds.to_string()
    }
}

fn slot_name(slot: crate::save::Slot) -> String {
    match slot {
        crate::save::Slot::Autosave => "autosave".to_owned(),
        crate::save::Slot::Player(number) => number.to_string(),
    }
}

// --- the script ---

/// Where a pointer event goes.
#[derive(Clone, Copy, Debug)]
enum Target {
    /// Row `n` of the save or load list.
    Row(usize),
    /// Button `n` of the pause page.
    PauseItem(usize),
    Yes,
    No,
    Delete,
}

#[derive(Clone, Debug)]
enum Step {
    /// The splash turns ready, as the loading finishes.
    Ready,
    /// A frame with nothing new.
    Idle,
    /// A key pressed in one frame and let go in the next.
    Key(KeyCode),
    /// A key pressed and held: the script ends on it.
    Press(KeyCode),
    /// The primary button on a node.
    Click(Target),
    Hover(Target),
    Scene(CutScene),
}

impl Step {
    fn frames(&self) -> usize {
        match self {
            Step::Key(_) => 2,
            _ => 1,
        }
    }
}

#[derive(Default)]
struct Script {
    phase: &'static str,
    steps: Vec<(&'static str, Step)>,
}

impl Script {
    fn phase(&mut self, name: &'static str) {
        self.phase = name;
    }

    fn step(&mut self, step: Step) {
        self.steps.push((self.phase, step));
    }

    fn keys(&mut self, keys: &[KeyCode]) {
        for &key in keys {
            self.step(Step::Key(key));
        }
    }

    fn times(&mut self, key: KeyCode, count: usize) {
        for _ in 0..count {
            self.step(Step::Key(key));
        }
    }

    fn idle(&mut self, count: usize) {
        for _ in 0..count {
            self.step(Step::Idle);
        }
    }

    fn frames(&self) -> usize {
        self.steps.iter().map(|(_, step)| step.frames()).sum()
    }
}

fn script() -> Script {
    let mut s = Script::default();
    splash(&mut s);
    delete_question(&mut s);
    settings_screen(&mut s);
    new_game(&mut s);
    f5(&mut s);
    pause(&mut s);
    over_pause(&mut s);
    quit(&mut s);
    cut_scene(&mut s);
    new_in_zone(&mut s);
    exit(&mut s);
    s
}

use KeyCode::{
    ArrowDown as Down, ArrowLeft as Left, ArrowRight as Right, ArrowUp as Up, Delete as Del, Enter,
    Escape as Esc,
};

/// The start screen's list: Continue, Autosave, Save 2, Save 3, Chapter 1,
/// New game, Settings, Quit.
fn splash(s: &mut Script) {
    s.phase("splash");
    s.step(Step::Ready);
    s.idle(3);
    s.times(Down, 3);
    s.times(Up, 4); // wraps to Quit
    s.keys(&[Down]); // Continue
    s.step(Step::Hover(Target::Row(2)));
    s.step(Step::Hover(Target::Row(20))); // no such row: Save 2 stays lit
    s.times(Up, 2); // Continue
    s.keys(&[Del]); // Continue has no file to delete
    s.times(Down, 3); // Save 3, damaged
    s.keys(&[Enter]); // disabled: nothing
}

/// Save 3 asked about, by key and by pointer, then deleted.
fn delete_question(s: &mut Script) {
    s.phase("delete-question");
    s.keys(&[Del]);
    // Held while it waits: Up, Down, Delete and a hover.
    s.keys(&[Right, Right, Up, Down, Del]);
    s.step(Step::Hover(Target::Row(1)));
    s.keys(&[Left, Esc]); // no
    s.keys(&[Del, Right, Enter]); // no
    s.step(Step::Click(Target::Delete)); // the button asks too
    s.step(Step::Click(Target::Row(0))); // no
    s.keys(&[Del]);
    s.step(Step::Click(Target::No));
    s.keys(&[Del, Right]);
    s.step(Step::Click(Target::Yes)); // yes, whichever answer is lit
    s.idle(2);
}

/// The settings screen over the list, and back.
fn settings_screen(s: &mut Script) {
    s.phase("settings");
    s.times(Down, 2); // Settings
    s.keys(&[Enter]);
    s.idle(2);
    s.keys(&[Down]); // the screen's
    s.keys(&[Esc]); // back to the list, Settings lit
    s.idle(2);
    s.keys(&[Esc]); // on the start screen: nothing
}

fn new_game(s: &mut Script) {
    s.phase("new-game");
    s.keys(&[Up, Enter]); // New game
    s.idle(4);
}

/// The save list over the game, F5.
fn f5(s: &mut Script) {
    s.phase("f5");
    s.keys(&[KeyCode::F5]);
    s.idle(2);
    s.keys(&[Up, Down, Enter]); // the empty Save 1
    s.idle(3);
    s.keys(&[KeyCode::F5]);
    s.idle(2);
    s.keys(&[Down, Enter]); // Save 2: the overwrite question
    s.keys(&[Right, Enter]); // no
    s.keys(&[Enter, Enter]); // asked again, Yes lit
    s.idle(3);
}

/// The pause list and the settings screen over it.
fn pause(s: &mut Script) {
    s.phase("pause");
    s.keys(&[Esc]);
    s.idle(2);
    s.keys(&[Up, Down]);
    s.step(Step::Hover(Target::PauseItem(3))); // Settings
    s.keys(&[Enter]);
    s.idle(2);
    s.keys(&[Esc]); // back, Settings lit, still paused
    s.idle(2);
}

/// The save and load lists over the pause list, which holds still.
fn over_pause(s: &mut Script) {
    s.phase("over-pause");
    s.times(Up, 2); // Save
    s.keys(&[Enter]);
    s.idle(2);
    s.keys(&[Down]);
    s.step(Step::Hover(Target::PauseItem(4)));
    s.step(Step::Click(Target::PauseItem(4))); // held
    s.keys(&[Esc]);
    s.idle(2);
    s.keys(&[KeyCode::KeyL]);
    s.idle(2);
    s.keys(&[Down, Esc]);
    s.idle(2);
}

/// The quit question, by key and by pointer.
fn quit(s: &mut Script) {
    s.phase("quit");
    s.times(Down, 3); // Quit
    s.keys(&[Enter]);
    s.idle(2);
    s.keys(&[Right, Left, Down, Up]);
    s.step(Step::Hover(Target::PauseItem(1))); // Exit
    s.step(Step::Click(Target::PauseItem(0))); // Cancel
    s.idle(2);
    s.keys(&[Enter]); // the question again
    s.idle(2);
    s.keys(&[Esc]); // `toggle_pause`: the list
    s.idle(2);
    s.keys(&[Enter]);
    s.idle(2);
}

/// A cut scene shuts the save and load rows.
fn cut_scene(s: &mut Script) {
    s.phase("cut-scene");
    s.keys(&[Esc]);
    s.idle(2);
    s.step(Step::Scene(CutScene::Playing));
    s.idle(1);
    s.times(Up, 3); // Save
    s.keys(&[Enter, Down, Enter]);
    s.step(Step::Scene(CutScene::Off));
    s.idle(1);
}

/// A new game from the load list over the pause.
fn new_in_zone(s: &mut Script) {
    s.phase("new-in-zone");
    s.keys(&[KeyCode::KeyL]);
    s.idle(2);
    s.keys(&[Up, Enter]); // New game: the question
    s.idle(2);
    s.keys(&[Enter]); // yes
    s.idle(3);
    s.keys(&[Esc]); // resume
    s.idle(3);
}

/// Quit from the pause list: the last row.
fn exit(s: &mut Script) {
    s.phase("exit");
    s.keys(&[Esc]);
    s.idle(2);
    s.keys(&[Up, Enter]);
    s.idle(2);
    s.keys(&[Right]);
    s.step(Step::Press(Enter)); // AppExit
}

// --- playing it ---

fn send(app: &mut App, code: KeyCode, state: ButtonState) {
    app.world_mut().write_message(KeyboardInput {
        key_code: code,
        logical_key: Key::Dead(None),
        state,
        text: None,
        repeat: false,
        window: Entity::PLACEHOLDER,
    });
}

fn entity_of(world: &mut World, target: Target) -> Option<Entity> {
    match target {
        Target::Row(row) => row_entity(world, true, row),
        Target::PauseItem(row) => row_entity(world, false, row),
        Target::Yes => answer_entity(world, true),
        Target::No => answer_entity(world, false),
        Target::Delete => delete_entity(world),
    }
}

/// One `app.update()` and the row it leaves.
fn frame(app: &mut App, phase: &'static str, rows: &mut Vec<Row>) {
    app.update();
    let number = rows.len();
    rows.push(row(app.world_mut(), number, phase));
}

fn play(app: &mut App, step: Step, phase: &'static str, rows: &mut Vec<Row>) {
    match step {
        Step::Ready => {
            app.world_mut()
                .resource_mut::<NextState<SplashPhase>>()
                .set(SplashPhase::Ready);
            frame(app, phase, rows);
        }
        Step::Idle => frame(app, phase, rows),
        Step::Key(code) => {
            send(app, code, ButtonState::Pressed);
            frame(app, phase, rows);
            send(app, code, ButtonState::Released);
            frame(app, phase, rows);
        }
        Step::Press(code) => {
            send(app, code, ButtonState::Pressed);
            frame(app, phase, rows);
        }
        Step::Click(target) => {
            if let Some(node) = entity_of(app.world_mut(), target) {
                pointer_test::click(app.world_mut(), node, PointerButton::Primary);
            }
            frame(app, phase, rows);
        }
        Step::Hover(target) => {
            if let Some(node) = entity_of(app.world_mut(), target) {
                pointer_test::hover(app.world_mut(), node);
            }
            frame(app, phase, rows);
        }
        Step::Scene(scene) => {
            app.world_mut()
                .resource_mut::<NextState<CutScene>>()
                .set(scene);
            frame(app, phase, rows);
        }
    }
}

/// A scratch folder of the run's own, removed when it goes.
struct Scratch(std::path::PathBuf);

impl Scratch {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let name = format!(
            "roadside-menu-trace-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        );
        let folder = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a scratch folder");
        Self(folder)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs the script and returns its rows and the phases' first frames.
fn recording() -> (Vec<Row>, Vec<(&'static str, usize)>) {
    let scratch = Scratch::new();
    let mut app = menu_app(&scratch.0);
    let script = script();
    let mut rows = Vec::with_capacity(script.frames());
    let mut phases: Vec<(&'static str, usize)> = Vec::new();
    for (phase, step) in script.steps {
        if phases.last().is_none_or(|last| last.0 != phase) {
            phases.push((phase, rows.len()));
        }
        play(&mut app, step, phase, &mut rows);
    }
    (rows, phases)
}

// --- the rows ---

const HEADER: &str = "frame,phase,app,splash,ingame,page,save_menu,settings,world_keys,\
list_shown,list_title,list_hint,list_rows,list_lit,list_asking,list_yes,list_buttons,list_look,\
pause_shown,pause_title,pause_hint,pause_rows,pause_lit,pause_asking,pause_yes,pause_buttons,pause_look,\
saved,loaded,entered,opens,exit,files";

/// One frame: a cell for each column of [`HEADER`].
#[derive(Clone, Debug, PartialEq)]
struct Row(Vec<String>);

impl Row {
    fn cell(&self, column: &str) -> &str {
        let at = HEADER
            .split(',')
            .position(|name| name == column)
            .expect("a column of the trace");
        &self.0[at]
    }

    fn csv(&self) -> String {
        self.0
            .iter()
            .map(|cell| escape(cell))
            .collect::<Vec<_>>()
            .join(",")
    }

    fn from_csv(line: &str) -> Option<Row> {
        let cells = unescape_split(line);
        (cells.len() == HEADER.split(',').count()).then_some(Row(cells))
    }
}

/// A cell on one line: a backslash, a comma and a newline are escaped.
fn escape(cell: &str) -> String {
    cell.replace('\\', "\\\\")
        .replace(',', "\\,")
        .replace('\n', "\\n")
}

/// The cells of a line, split at the commas that are not escaped.
fn unescape_split(line: &str) -> Vec<String> {
    let mut cells = Vec::new();
    let mut cell = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('n') => cell.push('\n'),
                Some(other) => cell.push(other),
                None => {}
            },
            ',' => cells.push(std::mem::take(&mut cell)),
            c => cell.push(c),
        }
    }
    cells.push(cell);
    cells
}

fn state_of<S: States>(world: &World) -> String {
    world
        .get_resource::<State<S>>()
        .map_or_else(|| "-".to_owned(), |state| format!("{:?}", state.get()))
}

fn flag(on: bool) -> String {
    u8::from(on).to_string()
}

fn colour(color: [f32; 4]) -> String {
    format!(
        "{:.4} {:.4} {:.4} {:.4}",
        color[0], color[1], color[2], color[3]
    )
}

/// The nine columns of a list; `-` all through when it is not up.
fn list_columns(cells: Option<Cells>) -> Vec<String> {
    let Some(cells) = cells else {
        return vec!["-".to_owned(); 9];
    };
    let rows: Vec<String> = cells
        .rows
        .iter()
        .map(|(name, detail, text, back)| {
            format!("{name}|{detail}|{}|{}", colour(*text), colour(*back))
        })
        .collect();
    let buttons: Vec<String> = cells
        .buttons
        .iter()
        .map(|(word, back)| format!("{word}|{}", colour(*back)))
        .collect();
    vec![
        flag(cells.shown),
        cells.title,
        cells.hint,
        rows.join(";"),
        cells
            .lit
            .map_or_else(|| "-".to_owned(), |lit| lit.to_string()),
        cells
            .asking
            .map_or_else(|| "-".to_owned(), |(kind, row)| format!("{kind} {row}")),
        flag(cells.yes),
        buttons.join(";"),
        cells.look,
    ]
}

fn listed(items: &[String]) -> String {
    if items.is_empty() {
        "-".to_owned()
    } else {
        items.join(" ")
    }
}

/// The files in the scratch folder, by slot.
fn files_of(world: &World) -> Vec<String> {
    world
        .resource::<crate::save::SaveSlots>()
        .list()
        .iter()
        .map(|entry| slot_name(entry.slot))
        .collect()
}

/// The row of the frame just run, taking what the lists did in it.
fn row(world: &mut World, frame: usize, phase: &str) -> Row {
    let seen = std::mem::take(&mut *world.resource_mut::<Seen>());
    let mut cells = vec![
        frame.to_string(),
        phase.to_owned(),
        state_of::<AppState>(world),
        state_of::<SplashPhase>(world),
        state_of::<InGamePhase>(world),
        state_of::<PausePage>(world),
        state_of::<SaveMenu>(world),
        flag(world.contains_resource::<gt_settings::SettingsOpen>()),
        flag(world.resource::<gt_hud::WorldInput>().keys),
    ];
    cells.extend(list_columns(list_cells(world)));
    cells.extend(list_columns(pause_cells(world)));
    let mut files = files_of(world);
    files.sort();
    cells.extend([
        listed(&seen.saved),
        listed(&seen.loaded),
        seen.entered.unwrap_or_else(|| "-".to_owned()),
        seen.opens.to_string(),
        flag(seen.exit),
        listed(&files),
    ]);
    Row(cells)
}

/// Every cell exactly, naming the frame, the phase and the column.
fn compare(golden: &Row, replayed: &Row) -> Result<(), String> {
    for (name, (old, new)) in HEADER.split(',').zip(golden.0.iter().zip(&replayed.0)) {
        if old != new {
            return Err(format!(
                "frame {} ({}), column {name}: recorded {old:?}, replayed {new:?}",
                replayed.cell("frame"),
                replayed.cell("phase"),
            ));
        }
    }
    Ok(())
}

// --- the tests ---

/// Prints the fixture: the header and every row, each on a `TRACE menu` line
/// for the controller's `grep` and `cut`, then the phase boundaries.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_menu_trace() {
    let (rows, phases) = recording();
    print_recording(
        "menu",
        iter::once(HEADER.to_string()).chain(rows.iter().map(Row::csv)),
    );
    println!("TRACE menu-frames {}", rows.len());
    for (name, first) in phases {
        println!("TRACE menu-steps {name} {first}");
    }
}

/// The replayed script against the recorded fixture, every cell.
#[test]
fn menu_trace_matches_the_fixture() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/menu_trace.csv");
    let recorded = read_fixture(
        &path,
        "pwq test --single \"golden baseline\" --nocapture --ignored record_menu_trace",
    );
    let golden = parse_rows("menu_trace.csv", &recorded, HEADER, Row::from_csv);
    assert_rows_match("menu_trace.csv", &golden, &recording().0, compare);
}

/// The script does what it says: a trace in which a click missed would compare
/// equal and prove nothing.
#[test]
fn the_menu_script_reaches_what_it_scripts() {
    let (rows, phases) = recording();
    assert_eq!(rows.len(), script().frames());
    let first = |name: &str| {
        phases
            .iter()
            .find(|phase| phase.0 == name)
            .expect("a phase of the script")
            .1
    };
    let last_of = |next: &str| &rows[first(next) - 1];
    let during = |name: &str, next: Option<&str>| {
        &rows[first(name)..next.map_or(rows.len(), |next| first(next))]
    };
    let count = |row: &Row, column: &str| row.cell(column).split(';').count();

    // The start screen's list: eight rows, ending on Save 3 (damaged, lit,
    // and not entered).
    let splash = last_of("delete-question");
    assert_eq!(splash.cell("splash"), "Ready");
    assert_eq!(splash.cell("list_title"), super::text::SAVE_LOAD_TITLE);
    assert_eq!(count(splash, "list_rows"), 8);
    assert!(splash.cell("list_rows").starts_with("Continue|"));
    assert_eq!(splash.cell("list_lit"), "3");
    assert_eq!(splash.cell("app"), "Loading");
    assert_eq!(splash.cell("entered"), "-");

    // The delete question is asked, held, answered no four ways and yes by
    // the Yes button: Save 3's file is gone and the list has seven rows.
    let questions = during("delete-question", Some("settings"));
    assert!(
        questions
            .iter()
            .any(|row| row.cell("list_asking") == "delete 3")
    );
    assert!(
        questions
            .iter()
            .any(|row| row.cell("list_asking") != "-" && row.cell("list_yes") == "0"),
        "Right lights No"
    );
    assert!(
        questions
            .iter()
            .any(|row| row.cell("files") == "2 3 autosave")
    );
    let deleted = last_of("settings");
    assert_eq!(deleted.cell("files"), "2 autosave");
    assert_eq!(count(deleted, "list_rows"), 7);
    assert_eq!(deleted.cell("list_asking"), "-");

    // The settings screen hides the list and takes the keys; Esc brings the
    // list back with Settings lit.
    let screens = during("settings", Some("new-game"));
    assert!(screens.iter().any(|row| row.cell("settings") == "1"
        && row.cell("list_shown") == "0"
        && row.cell("world_keys") == "0"));
    assert_eq!(
        screens
            .iter()
            .filter(|row| row.cell("opens") == "1")
            .count(),
        1
    );
    let back = last_of("new-game");
    assert_eq!(back.cell("settings"), "0");
    assert_eq!(back.cell("list_shown"), "1");
    assert_eq!(back.cell("list_lit"), "5");
    assert_eq!(
        back.cell("app"),
        "Loading",
        "Esc on the start screen does nothing"
    );

    // A new game enters the Zone with no saved progress.
    let entry = during("new-game", Some("f5"));
    assert!(entry.iter().any(|row| row.cell("entered") == "new"));
    let zone = last_of("f5");
    assert_eq!(zone.cell("app"), "InGame");
    assert_eq!(zone.cell("ingame"), "Running");

    // F5: six slots, Save 2 used; the empty Save 1 saves, the overwrite asks
    // and says no once before it saves.
    let saving = during("f5", Some("pause"));
    let listing = saving
        .iter()
        .find(|row| row.cell("save_menu") == "Save")
        .expect("the save list opens");
    assert_eq!(count(listing, "list_rows"), 6);
    assert_eq!(listing.cell("ingame"), "Paused");
    let saves: Vec<&str> = saving
        .iter()
        .map(|row| row.cell("saved"))
        .filter(|saved| *saved != "-")
        .collect();
    assert_eq!(saves, ["1", "2"]);
    assert_eq!(
        saving
            .iter()
            .filter(|row| row.cell("list_asking") == "pick 1")
            .map(|row| row.cell("list_yes"))
            .collect::<Vec<_>>()
            .first(),
        Some(&"1"),
        "a question starts on Yes"
    );
    assert!(
        saving
            .iter()
            .any(|row| row.cell("list_yes") == "0" && row.cell("list_asking") == "pick 1")
    );
    let resumed = last_of("pause");
    assert_eq!(resumed.cell("ingame"), "Running");
    assert_eq!(resumed.cell("save_menu"), "Closed");

    // The pause list: the settings screen hides it, and it comes back lit on
    // Settings, still paused.
    let pausing = during("pause", Some("over-pause"));
    assert!(
        pausing
            .iter()
            .any(|row| row.cell("pause_title") == super::text::PAUSE_TITLE
                && row.cell("pause_lit") == "0")
    );
    assert!(
        pausing
            .iter()
            .any(|row| row.cell("settings") == "1" && row.cell("pause_shown") == "0")
    );
    let after_screen = last_of("over-pause");
    assert_eq!(after_screen.cell("pause_lit"), "3");
    assert_eq!(after_screen.cell("pause_shown"), "1");
    assert_eq!(after_screen.cell("ingame"), "Paused");

    // The save list over the pause: the list moves, the pause holds on Save,
    // and a pointer on the pause's Quit changes nothing; then the load list.
    let over = during("over-pause", Some("quit"));
    assert!(over.iter().any(|row| row.cell("save_menu") == "Save"));
    assert!(over.iter().any(|row| row.cell("save_menu") == "Load"));
    assert!(
        over.iter()
            .filter(|row| row.cell("save_menu") != "Closed")
            .all(|row| row.cell("pause_lit") == "1"),
        "the pause list holds still under a list"
    );
    assert!(over.iter().all(|row| row.cell("page") == "Menu"));
    let closed = last_of("quit");
    assert_eq!(closed.cell("save_menu"), "Closed");
    assert_eq!(closed.cell("ingame"), "Paused");

    // The quit question: Cancel lit first, Exit by key and by hover, Cancel
    // by click back to the list with Quit lit.
    let asking = during("quit", Some("cut-scene"));
    let question = asking
        .iter()
        .find(|row| row.cell("page") == "ConfirmQuit")
        .expect("Quit asks first");
    assert_eq!(question.cell("pause_lit"), "0");
    assert!(
        asking
            .iter()
            .any(|row| row.cell("page") == "ConfirmQuit" && row.cell("pause_lit") == "1")
    );
    assert!(
        asking
            .iter()
            .any(|row| row.cell("page") == "Menu" && row.cell("pause_lit") == "4")
    );
    assert_eq!(last_of("cut-scene").cell("page"), "ConfirmQuit");

    // A cut scene shuts Save and Load.
    let scene = during("cut-scene", Some("new-in-zone"));
    assert!(scene.iter().all(|row| row.cell("save_menu") == "Closed"));
    assert!(scene.iter().all(|row| row.cell("saved") == "-"));
    assert_eq!(last_of("new-in-zone").cell("page"), "Menu");

    // New game from the load list in the Zone: the question, then a load of
    // a new game, and Esc resumes.
    let fresh = during("new-in-zone", Some("exit"));
    assert!(fresh.iter().any(|row| row.cell("list_asking") == "pick 4"));
    assert!(fresh.iter().any(|row| row.cell("loaded") == "new"));
    assert_eq!(last_of("exit").cell("ingame"), "Running");

    // Quit is the last row and the only exit.
    let (last, earlier) = rows.split_last().expect("rows");
    assert_eq!(last.cell("exit"), "1");
    assert!(earlier.iter().all(|row| row.cell("exit") == "0"));

    for row in &rows {
        assert_eq!(Row::from_csv(&row.csv()).as_ref(), Some(row));
    }
}
