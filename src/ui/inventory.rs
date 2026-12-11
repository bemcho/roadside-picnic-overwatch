//! The carried list: I opens a panel of what the stalker carries (four
//! small slots and one big), I or Esc closes it. It does not pause the Zone,
//! and it redraws when the carried things change (a pickup, a load). Up/Down
//! or Tab/Shift+Tab choose a thing in it and U puts it down where the stalker
//! stands, J throws it toward the pointer; with the list closed they act on
//! the last thing taken (`zone/dropped.rs`, `zone/thrown.rs`). The open list
//! holds the arrows from the camera (`player/camera.rs`), not from the map.

use bevy::prelude::*;
use gt_map::FullMapOpen;
use gt_settings::{Actions, MenuKey, MenuMove, MenuMoved, menu_keys, step};

use super::saves::{CHOSEN_COLOR, DIM_COLOR, ROW_COLOR, label};
use super::{item_title, map_is_open, text};
use crate::player::controls::GameAction;
use crate::states::{AppState, CutScene, InGamePhase, InventoryView};
use crate::zone::collect::Collectible;
use crate::zone::dropped::DropItem;
use crate::zone::inventory::{BIG_SLOTS, Inventory, SMALL_SLOTS, Weight};
use crate::zone::thrown::ThrowItem;

pub(super) struct InventoryPlugin;

impl Plugin for InventoryPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Chosen>()
            .add_message::<DropItem>()
            .add_message::<ThrowItem>()
            .add_message::<MenuMoved>()
            .add_systems(
                OnEnter(InventoryView::Open),
                (reset_choice, draw_list).chain(),
            )
            .add_systems(OnExit(InventoryView::Open), close_list)
            .add_systems(OnExit(InGamePhase::Running), shut_list)
            .add_systems(
                Update,
                (
                    toggle_list,
                    choose_thing.run_if(in_state(InventoryView::Open)),
                    put_down_or_throw_thing,
                    draw_list
                        .run_if(in_state(InventoryView::Open))
                        .run_if(list_changed),
                )
                    .chain()
                    .run_if(in_state(AppState::InGame)),
            );
    }
}

#[derive(Component)]
struct ListRoot;

/// Which listed thing U and J act on, by its place in `listed`.
#[derive(Resource, Default)]
pub(crate) struct Chosen(usize);

/// The carried things or the choice among them changed.
fn list_changed(carried: Res<Inventory>, chosen: Res<Chosen>) -> bool {
    carried.is_changed() || chosen.is_changed()
}

fn reset_choice(mut chosen: ResMut<Chosen>) {
    chosen.0 = 0;
}

/// The carried things in the order the list shows them: small, then big.
fn listed(carried: &Inventory) -> Vec<Collectible> {
    [Weight::Small, Weight::Big]
        .into_iter()
        .flat_map(|weight| {
            carried
                .carried()
                .iter()
                .copied()
                .filter(move |&item| Weight::of(item) == weight)
        })
        .collect()
}

/// Down or Tab moves the choice to the next carried thing, Up or Shift+Tab to
/// the one before, round both ways. Over the open map the arrows are the map's
/// (they slide it), so only Tab chooses. A choice that really moved says so
/// (`MenuMoved`, which ticks); a lone thing, where the step lands on itself, says
/// nothing.
fn choose_thing(
    keys: Res<ButtonInput<KeyCode>>,
    open: Option<Res<FullMapOpen>>,
    carried: Res<Inventory>,
    mut chosen: ResMut<Chosen>,
    mut moved: MessageWriter<MenuMoved>,
) {
    let count = carried.carried().len();
    if count == 0 {
        return;
    }
    let map_open = map_is_open(open);
    for key in menu_keys(&keys) {
        let forward = match key {
            MenuKey::Next => true,
            MenuKey::Previous => false,
            MenuKey::Down if !map_open => true,
            MenuKey::Up if !map_open => false,
            _ => continue,
        };
        // The list shows a choice past the end as the last thing, so that is
        // where the step starts and what a move is measured from.
        let shown = chosen.0.min(count - 1);
        let next = step(shown, count, forward);
        if next != chosen.0 {
            chosen.0 = next;
        }
        if next != shown {
            moved.write(MenuMoved {
                kind: MenuMove::Step,
            });
        }
    }
}

/// The thing U or J acts on: the chosen one while the list is open, else the
/// last one taken; none when the Zone is not running.
fn picked_thing(
    phase: &State<InGamePhase>,
    view: &State<InventoryView>,
    carried: &Inventory,
    chosen: &Chosen,
) -> Option<Collectible> {
    if *phase.get() != InGamePhase::Running {
        return None;
    }
    thing_to_throw(view, carried, chosen)
}

/// The thing J would throw: the chosen one while the list is open, else the last taken.
pub(crate) fn thing_to_throw(
    view: &State<InventoryView>,
    carried: &Inventory,
    chosen: &Chosen,
) -> Option<Collectible> {
    match view.get() {
        InventoryView::Open => {
            let things = listed(carried);
            things
                .get(chosen.0.min(things.len().saturating_sub(1)))
                .copied()
        }
        InventoryView::Closed => carried.carried().last().copied(),
    }
}

/// U puts down, and J throws, the picked thing. The Zone's `drop_carried`
/// and `throw_carried` do it if the stalker is able to.
fn put_down_or_throw_thing(
    actions: Res<Actions<GameAction>>,
    (phase, view): (Res<State<InGamePhase>>, Res<State<InventoryView>>),
    (carried, chosen): (Res<Inventory>, Res<Chosen>),
    (mut drops, mut throws): (MessageWriter<DropItem>, MessageWriter<ThrowItem>),
) {
    let dropping = actions.just_pressed(GameAction::Drop);
    if !dropping && !actions.just_pressed(GameAction::Throw) {
        return;
    }
    let Some(item) = picked_thing(&phase, &view, &carried, &chosen) else {
        return;
    };
    if dropping {
        drops.write(DropItem(item));
    } else {
        throws.write(ThrowItem(item));
    }
}

/// I opens the list while the Zone runs and no scene plays; I or Esc closes
/// it at any time.
fn toggle_list(
    (keys, actions): (Res<ButtonInput<KeyCode>>, Res<Actions<GameAction>>),
    phase: Res<State<InGamePhase>>,
    scene: Res<State<CutScene>>,
    view: Res<State<InventoryView>>,
    mut next: ResMut<NextState<InventoryView>>,
) {
    match view.get() {
        InventoryView::Open
            if actions.just_pressed(GameAction::Inventory)
                || keys.just_pressed(KeyCode::Escape) =>
        {
            next.set(InventoryView::Closed);
        }
        InventoryView::Closed
            if actions.just_pressed(GameAction::Inventory)
                && *phase.get() == InGamePhase::Running
                && *scene.get() == CutScene::Off =>
        {
            next.set(InventoryView::Open);
        }
        _ => {}
    }
}

/// The list does not stay over a pause, a death splash or a load.
fn shut_list(next: Option<ResMut<NextState<InventoryView>>>) {
    if let Some(mut next) = next {
        next.set(InventoryView::Closed);
    }
}

fn close_list(mut commands: Commands, roots: Query<Entity, With<ListRoot>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
}

/// Each slot's name and what lies in it: the small ones first, then the big.
fn slots(carried: &Inventory) -> Vec<(&'static str, Option<&'static str>)> {
    let mut rows = Vec::new();
    for (weight, name, count) in [
        (Weight::Small, text::INVENTORY_SMALL, SMALL_SLOTS),
        (Weight::Big, text::INVENTORY_BIG, BIG_SLOTS),
    ] {
        let mut titles = carried
            .carried()
            .iter()
            .filter(|&&item| Weight::of(item) == weight)
            .map(|&item| item_title(item));
        rows.extend((0..count).map(|_| (name, titles.next().flatten())));
    }
    rows
}

/// Builds the panel afresh.
fn draw_list(
    mut commands: Commands,
    carried: Res<Inventory>,
    chosen: Res<Chosen>,
    roots: Query<Entity, With<ListRoot>>,
) {
    close_list(commands.reborrow(), roots);
    let chosen = chosen.0.min(carried.carried().len().saturating_sub(1));
    let mut filled = 0;
    let panel = commands
        .spawn((
            ListRoot,
            Node {
                position_type: PositionType::Absolute,
                right: Val::VMin(3.0),
                top: Val::Percent(30.0),
                min_width: Val::VMin(48.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::VMin(0.6),
                padding: UiRect::all(Val::VMin(2.4)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(Color::srgb(0.61, 0.48, 0.27)),
            BackgroundColor(Color::srgb(0.035, 0.04, 0.047)),
            GlobalZIndex(15),
        ))
        .id();
    commands.spawn((
        label(text::INVENTORY_TITLE, 3.4, CHOSEN_COLOR),
        ChildOf(panel),
    ));
    for (name, title) in slots(&carried) {
        let row = commands
            .spawn((
                Node {
                    column_gap: Val::VMin(2.0),
                    ..default()
                },
                ChildOf(panel),
            ))
            .id();
        commands.spawn((label(name, 2.6, DIM_COLOR), ChildOf(row)));
        let (words, color) = match title {
            Some(title) => {
                filled += 1;
                (
                    title,
                    if filled - 1 == chosen {
                        CHOSEN_COLOR
                    } else {
                        ROW_COLOR
                    },
                )
            }
            None => (text::INVENTORY_EMPTY_SLOT, DIM_COLOR),
        };
        commands.spawn((label(words, 2.6, color), ChildOf(row)));
    }
    commands.spawn((label(text::INVENTORY_HINT, 2.2, DIM_COLOR), ChildOf(panel)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone::artifacts::{ARTIFACTS, ArtifactKind};
    use crate::zone::collect::{Collectible, Hoard};

    fn row_of(kind: ArtifactKind) -> Collectible {
        let id = ARTIFACTS
            .iter()
            .position(|row| row.kind == kind)
            .expect("the bake lays the kind");
        Collectible {
            hoard: Hoard::Artifact,
            id: u16::try_from(id).expect("under 65 536 rows"),
        }
    }

    #[test]
    // Four small slots then the big one, each named by what lies in it.
    fn the_list_has_every_slot_filled_or_empty() {
        let carried: Inventory = [
            row_of(ArtifactKind::SoSo),
            row_of(ArtifactKind::DeathLamp),
            row_of(ArtifactKind::Bracelet),
        ]
        .into_iter()
        .collect();
        let rows = slots(&carried);
        assert_eq!(rows.len(), SMALL_SLOTS + BIG_SLOTS);
        let title = |kind: ArtifactKind| Some(text::ARTIFACT_COPY[kind.index()].title);
        assert_eq!(rows[0], (text::INVENTORY_SMALL, title(ArtifactKind::SoSo)));
        assert_eq!(
            rows[1],
            (text::INVENTORY_SMALL, title(ArtifactKind::Bracelet))
        );
        assert_eq!(rows[2], (text::INVENTORY_SMALL, None));
        assert_eq!(
            rows[4],
            (text::INVENTORY_BIG, title(ArtifactKind::DeathLamp))
        );
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::state::app::StatesPlugin))
            .init_state::<AppState>()
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .add_sub_state::<InventoryView>()
            .init_resource::<Inventory>()
            .add_message::<DropItem>()
            .add_message::<ThrowItem>()
            .add_plugins(crate::player::controls::test_actions())
            .add_plugins(InventoryPlugin);
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::InGame);
        app.update();
        app
    }

    fn press(app: &mut App, key: KeyCode) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.clear();
        keys.press(key);
        app.update();
        app.update();
    }

    fn open(app: &App) -> bool {
        *app.world().resource::<State<InventoryView>>().get() == InventoryView::Open
    }

    fn panels(app: &mut App) -> usize {
        let world = app.world_mut();
        world.query::<&ListRoot>().iter(world).count()
    }

    #[test]
    // I opens and closes it, Esc closes it, and it never pauses the Zone.
    fn i_and_esc_open_and_close_the_list_without_pausing() {
        let mut app = app();
        assert!(!open(&app));
        press(&mut app, KeyCode::KeyI);
        assert!(open(&app));
        assert_eq!(panels(&mut app), 1);
        assert_eq!(
            *app.world().resource::<State<InGamePhase>>().get(),
            InGamePhase::Running
        );
        press(&mut app, KeyCode::KeyI);
        assert!(!open(&app));
        assert_eq!(panels(&mut app), 0);
        press(&mut app, KeyCode::KeyI);
        press(&mut app, KeyCode::Escape);
        assert!(!open(&app));
        assert_eq!(panels(&mut app), 0);
    }

    #[test]
    // A pickup while it is open shows at once, in the one panel.
    fn the_open_list_redraws_when_the_carried_things_change() {
        let mut app = app();
        press(&mut app, KeyCode::KeyI);
        app.world_mut()
            .resource_mut::<Inventory>()
            .take(row_of(ArtifactKind::SoSo), false)
            .expect("it fits");
        app.update();
        app.update();
        assert_eq!(panels(&mut app), 1);
        let world = app.world_mut();
        let shown: Vec<String> = world
            .query::<&Text>()
            .iter(world)
            .map(|text| text.0.clone())
            .collect();
        assert!(
            shown.contains(
                &text::ARTIFACT_COPY[ArtifactKind::SoSo.index()]
                    .title
                    .to_owned()
            )
        );
    }

    fn asked(app: &mut App) -> Vec<Collectible> {
        app.world_mut()
            .resource_mut::<Messages<DropItem>>()
            .drain()
            .map(|ask| ask.0)
            .collect()
    }

    fn carry(app: &mut App, kinds: &[ArtifactKind]) -> Vec<Collectible> {
        let things: Vec<Collectible> = kinds.iter().map(|&kind| row_of(kind)).collect();
        for &thing in &things {
            app.world_mut()
                .resource_mut::<Inventory>()
                .take(thing, true)
                .expect("it fits");
        }
        things
    }

    /// One key tap, one frame: the key is released first so it counts as
    /// pressed anew.
    fn tap(app: &mut App, key: KeyCode) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
        keys.press(key);
        app.update();
    }

    #[test]
    // U with the list closed puts down the last thing taken; with it open,
    // Tab chooses (small things first, then the big one) and U puts that down.
    fn u_puts_down_the_last_thing_or_the_one_chosen_in_the_list() {
        let mut app = app();
        tap(&mut app, KeyCode::KeyU);
        assert!(asked(&mut app).is_empty(), "nothing carried, nothing asked");
        let things = carry(
            &mut app,
            &[
                ArtifactKind::DeathLamp,
                ArtifactKind::SoSo,
                ArtifactKind::Bracelet,
            ],
        );
        tap(&mut app, KeyCode::KeyU);
        assert_eq!(asked(&mut app), [things[2]], "the last taken");
        app.world_mut()
            .resource_mut::<NextState<InventoryView>>()
            .set(InventoryView::Open);
        app.update();
        asked(&mut app); // the update still sees the last tap
        tap(&mut app, KeyCode::KeyU);
        assert_eq!(asked(&mut app), [things[1]], "the first listed");
        tap(&mut app, KeyCode::Tab);
        tap(&mut app, KeyCode::KeyU);
        assert_eq!(asked(&mut app), [things[2]], "the second listed");
        tap(&mut app, KeyCode::Tab);
        tap(&mut app, KeyCode::KeyU);
        assert_eq!(asked(&mut app), [things[0]], "the big one is listed last");
    }

    fn thrown(app: &mut App) -> Vec<Collectible> {
        app.world_mut()
            .resource_mut::<Messages<ThrowItem>>()
            .drain()
            .map(|ask| ask.0)
            .collect()
    }

    #[test]
    // J with the list closed throws the last thing taken; with it open the
    // one Tab chose; nothing carried, nothing asked; U still asks to drop.
    fn j_throws_the_last_thing_or_the_one_chosen_and_u_still_drops() {
        let mut app = app();
        tap(&mut app, KeyCode::KeyJ);
        assert!(
            thrown(&mut app).is_empty(),
            "nothing carried, nothing asked"
        );
        let things = carry(&mut app, &[ArtifactKind::SoSo, ArtifactKind::Bracelet]);
        tap(&mut app, KeyCode::KeyJ);
        assert_eq!(thrown(&mut app), [things[1]], "the last taken");
        assert!(asked(&mut app).is_empty(), "J does not drop");
        tap(&mut app, KeyCode::KeyU);
        assert_eq!(asked(&mut app), [things[1]]);
        assert!(thrown(&mut app).is_empty(), "U does not throw");
        app.world_mut()
            .resource_mut::<NextState<InventoryView>>()
            .set(InventoryView::Open);
        app.update();
        thrown(&mut app);
        tap(&mut app, KeyCode::KeyJ);
        assert_eq!(thrown(&mut app), [things[0]], "the first listed");
        tap(&mut app, KeyCode::Tab);
        tap(&mut app, KeyCode::KeyJ);
        assert_eq!(thrown(&mut app), [things[1]], "the second listed");
    }

    /// Three things carried and the list open, nothing pressed yet.
    fn open_with_three() -> App {
        let mut app = app();
        carry(
            &mut app,
            &[
                ArtifactKind::DeathLamp,
                ArtifactKind::SoSo,
                ArtifactKind::Bracelet,
            ],
        );
        app.world_mut()
            .resource_mut::<NextState<InventoryView>>()
            .set(InventoryView::Open);
        app.update();
        app
    }

    fn chosen_after(app: &mut App, key: KeyCode) -> usize {
        tap(app, key);
        app.world().resource::<Chosen>().0
    }

    #[test]
    fn up_down_and_shift_tab_choose_both_ways() {
        let mut app = open_with_three();
        assert_eq!(chosen_after(&mut app, KeyCode::ArrowDown), 1);
        assert_eq!(chosen_after(&mut app, KeyCode::ArrowUp), 0);
        assert_eq!(chosen_after(&mut app, KeyCode::ArrowUp), 2);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);
        assert_eq!(chosen_after(&mut app, KeyCode::Tab), 1);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::ShiftLeft);
        assert_eq!(chosen_after(&mut app, KeyCode::Tab), 2);
    }

    #[test]
    fn over_the_open_map_the_arrows_choose_nothing() {
        let mut app = open_with_three();
        app.world_mut().insert_resource(FullMapOpen);
        assert_eq!(chosen_after(&mut app, KeyCode::ArrowDown), 0);
        assert_eq!(chosen_after(&mut app, KeyCode::ArrowUp), 0);
        assert_eq!(chosen_after(&mut app, KeyCode::Tab), 1);
    }

    /// The focus moves said since the last call.
    fn moves(app: &mut App) -> Vec<MenuMove> {
        app.world_mut()
            .resource_mut::<Messages<MenuMoved>>()
            .drain()
            .map(|moved| moved.kind)
            .collect()
    }

    #[test]
    // One `Step` per real move of the choice (the list wraps, so any key moves
    // it among two or more things); opening the list says nothing.
    fn each_real_move_of_the_choice_says_one_step() {
        let mut app = open_with_three();
        assert!(moves(&mut app).is_empty(), "opening the list is no move");
        tap(&mut app, KeyCode::ArrowDown);
        assert_eq!(moves(&mut app), [MenuMove::Step]);
        tap(&mut app, KeyCode::Tab);
        assert_eq!(moves(&mut app), [MenuMove::Step]);
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::ShiftLeft);
        tap(&mut app, KeyCode::Tab);
        assert_eq!(moves(&mut app), [MenuMove::Step], "Shift+Tab goes back");
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::ShiftLeft);
        tap(&mut app, KeyCode::ArrowUp);
        assert_eq!(moves(&mut app), [MenuMove::Step]);
    }

    #[test]
    // Where the choice cannot move nothing is said: over the open map the
    // arrows are the map's, a lone thing is already chosen, and no thing is
    // no choice.
    fn a_step_that_lands_where_it_stood_says_nothing() {
        let mut app = open_with_three();
        app.world_mut().insert_resource(FullMapOpen);
        tap(&mut app, KeyCode::ArrowDown);
        tap(&mut app, KeyCode::ArrowUp);
        assert!(moves(&mut app).is_empty(), "the arrows are the map's");
        tap(&mut app, KeyCode::Tab);
        assert_eq!(moves(&mut app), [MenuMove::Step], "Tab still chooses");

        let mut lone = app_with(&[ArtifactKind::SoSo]);
        tap(&mut lone, KeyCode::Tab);
        tap(&mut lone, KeyCode::ArrowDown);
        assert!(moves(&mut lone).is_empty(), "one thing, nowhere to go");

        let mut empty = app_with(&[]);
        tap(&mut empty, KeyCode::Tab);
        assert!(moves(&mut empty).is_empty(), "nothing carried");
    }

    #[test]
    // A choice left past the end by a put-down is shown as the last thing:
    // a step from there is measured from what the player sees.
    fn a_choice_left_past_the_end_steps_from_the_last_thing_shown() {
        let mut app = app_with(&[ArtifactKind::SoSo, ArtifactKind::Bracelet]);
        app.world_mut().resource_mut::<Chosen>().0 = 5;
        tap(&mut app, KeyCode::ArrowUp);
        assert_eq!(app.world().resource::<Chosen>().0, 0, "from the last, back");
        assert_eq!(moves(&mut app), [MenuMove::Step]);
        let mut lone = app_with(&[ArtifactKind::SoSo]);
        lone.world_mut().resource_mut::<Chosen>().0 = 5;
        tap(&mut lone, KeyCode::ArrowDown);
        assert!(
            moves(&mut lone).is_empty(),
            "the one thing shown stays the one thing shown"
        );
    }

    /// The list open over these carried things, nothing pressed yet.
    fn app_with(kinds: &[ArtifactKind]) -> App {
        let mut app = app();
        carry(&mut app, kinds);
        app.world_mut()
            .resource_mut::<NextState<InventoryView>>()
            .set(InventoryView::Open);
        app.update();
        moves(&mut app);
        app
    }

    #[test]
    // Nothing is thrown while the Zone is paused.
    fn j_does_nothing_while_paused() {
        let mut app = app();
        carry(&mut app, &[ArtifactKind::SoSo]);
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Paused);
        app.update();
        app.update();
        thrown(&mut app);
        tap(&mut app, KeyCode::KeyJ);
        assert!(thrown(&mut app).is_empty());
    }
}
