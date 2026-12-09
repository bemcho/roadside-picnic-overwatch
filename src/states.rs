//! Top-level application states and their sub-states.
//!
//! Systems must run only in the state they belong to. Use `OnEnter`/`OnExit`
//! to spawn and despawn scene objects, and `run_if(in_state(...))` for
//! per-frame logic.

use bevy::prelude::*;

/// Global game states. Never model state with boolean resources.
#[derive(States, Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum AppState {
    /// Hangar splash while assets load and until the player continues.
    #[default]
    Loading,
    /// Inside the Zone. Gameplay sub-states live in [`InGamePhase`].
    InGame,
}

#[derive(SubStates, Debug, Clone, PartialEq, Eq, Hash, Default)]
#[source(AppState = AppState::Loading)]
pub(crate) enum SplashPhase {
    #[default]
    Loading,
    Ready,
    Failed,
}

/// Sub-states of [`AppState::InGame`].
///
/// Pausing is an overlay on top of the Zone: world, player, and HUD stay
/// spawned while paused, so this is a sub-state rather than a top-level one.
#[derive(SubStates, Debug, Clone, PartialEq, Eq, Hash, Default)]
#[source(AppState = AppState::InGame)]
pub enum InGamePhase {
    /// Gameplay active.
    #[default]
    Running,
    /// Pause menu overlay on top of the Zone.
    Paused,
    /// The stalker died: the Zone stands still under the death splash until
    /// they wake at the hangar.
    Dead,
}

#[derive(SubStates, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[source(InGamePhase = InGamePhase::Paused)]
pub(crate) enum PausePage {
    #[default]
    Menu,
    ConfirmQuit,
}

/// Who has the view: the player, or one of the story's cut scenes, which
/// take the camera and the controls while the Zone goes on (`story/cutscene.rs`).
/// A sub-state of [`AppState::InGame`] rather than of `Running`, so pausing
/// does not end a scene.
#[derive(SubStates, Debug, Clone, PartialEq, Eq, Hash, Default)]
#[source(AppState = AppState::InGame)]
pub enum CutScene {
    #[default]
    Off,
    Playing,
}

/// Whether Chapter 4's walk is under way (`story/expedition/`). Other plugins
/// read it instead of the story: a death then loads the newest save, a save
/// puts the stalker back at the Borscht's door, foot orders stop routing
/// round found anomalies, and the vehicles stay parked.
#[derive(SubStates, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[source(AppState = AppState::InGame)]
pub enum Expedition {
    #[default]
    Off,
    UnderWay,
}

/// The list of what the stalker carries (`ui/inventory.rs`), opened with I.
/// It does not pause the Zone, so it is a sub-state of [`AppState::InGame`]
/// beside [`InGamePhase`]; Esc closes it before it would pause.
#[derive(SubStates, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[source(AppState = AppState::InGame)]
pub enum InventoryView {
    #[default]
    Closed,
    Open,
}

/// The save menu (`ui/saves.rs`): the load list on the splash and in the
/// pause menu, and the save list on F5. A top-level state, since it serves
/// both the splash and the Zone.
#[derive(States, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SaveMenu {
    #[default]
    Closed,
    Load,
    Save,
}

/// The systems that take the keyboard from the game before gameplay reads
/// it: a map note's keys (`ui::map_input::capture_note_keys`) and a cut
/// scene's (`story::cutscene::swallow_input`). Anything that reads a raw
/// `KeyboardInput` press must run after this set, so it sees the keys, the
/// phase and the scene as those systems left them.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct InputCapture;

/// Toggles [`InGamePhase`] between `Running` and `Paused` on Escape.
pub fn toggle_pause(
    keys: Res<ButtonInput<KeyCode>>,
    phase: Res<State<InGamePhase>>,
    menu: Res<State<SaveMenu>>,
    inventory: Option<Res<State<InventoryView>>>,
    page: Option<Res<State<PausePage>>>,
    next_page: Option<ResMut<NextState<PausePage>>>,
    mut next_phase: ResMut<NextState<InGamePhase>>,
) {
    // Esc in the save menu closes the menu, back to the pause menu; Esc over
    // the carried list closes the list and pauses nothing.
    let listing = inventory.is_some_and(|view| *view.get() == InventoryView::Open);
    if !keys.just_pressed(KeyCode::Escape) || *menu.get() != SaveMenu::Closed || listing {
        return;
    }
    match phase.get() {
        InGamePhase::Running => next_phase.set(InGamePhase::Paused),
        InGamePhase::Paused if page.is_some_and(|p| *p.get() == PausePage::ConfirmQuit) => {
            if let Some(mut next) = next_page {
                next.set(PausePage::Menu);
            }
        }
        InGamePhase::Paused => next_phase.set(InGamePhase::Running),
        InGamePhase::Dead => {}
    }
}
