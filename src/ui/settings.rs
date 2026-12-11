//! The settings screen: `gt_settings`' own screen in Roadside's colours, on the
//! `effects` volume channel, the game's graphics presets and its core
//! controls (`player::controls`). The pause list and
//! the start screen open it (`gt_settings::OpenSettings`); it covers the window
//! and takes the input focus, which is how `gt_hud::keys_on_world()` keeps the
//! keys that moved through it away from the game: the Esc that closes it never
//! also resumes.

use bevy::prelude::*;

use super::saves::{CHOSEN_COLOR, DIM_COLOR, ROW_COLOR};
use super::text;
use crate::audio::EFFECTS;
use crate::player::controls::{GameAction, declare};
use crate::save::slots::GAME_ID;

/// The settings screen and the file behind it, `--settings FILE` read from
/// `args`.
pub(crate) fn settings_plugin(
    args: impl IntoIterator<Item = String>,
) -> gt_settings::SettingsPlugin<GameAction> {
    declare(gt_settings::SettingsPlugin::from_args(args, GAME_ID))
        .volume_channel(EFFECTS, text::VOLUME_EFFECTS)
        .graphics_presets(&text::GRAPHICS_PRESETS)
        .screen(style())
}

/// The save list's panel and text colours on the crate's screen; the rest is
/// the crate's own layout and words.
fn style() -> gt_settings::ScreenStyle {
    gt_settings::ScreenStyle {
        panel: Color::srgb(0.035, 0.04, 0.047),
        text: ROW_COLOR,
        selected: CHOSEN_COLOR,
        dim: DIM_COLOR,
        ..default()
    }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use bevy::input::ButtonState;
    use bevy::input::InputPlugin;
    use bevy::input::keyboard::{Key, KeyboardInput};
    use bevy::input_focus::{InputDispatchPlugin, InputFocusPlugin};
    use bevy::state::app::StatesPlugin;
    use bevy::window::PrimaryWindow;

    use super::*;
    use crate::launch::LaunchOptions;
    use crate::save::{LoadSave, SaveTo, no_saves};
    use crate::states::{AppState, InGamePhase, SaveMenu, SplashPhase, toggle_pause};
    use crate::ui::pause::PausePlugin;
    use crate::ui::saves::SavesPlugin;
    use crate::world::Terrain;

    /// A folder of the test's own, removed when it goes.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(test: &str) -> Self {
            let name = format!("roadside-settings-{}-{test}", std::process::id());
            let folder = std::env::temp_dir().join(name);
            let _ = std::fs::remove_dir_all(&folder);
            std::fs::create_dir_all(&folder).expect("a scratch folder");
            Self(folder)
        }

        fn file(&self) -> PathBuf {
            self.0.join("settings.txt")
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// `--settings` on `file`, as the walker passes it.
    fn args(file: &Path) -> [String; 2] {
        ["--settings".to_owned(), file.to_string_lossy().into_owned()]
    }

    fn key(app: &mut App, code: KeyCode, state: ButtonState) {
        app.world_mut().write_message(KeyboardInput {
            key_code: code,
            logical_key: Key::Dead(None),
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
    }

    /// Presses `code` for one frame and lets it go in the next, as the keyboard
    /// would; each press is its own frame, so no two count as one.
    fn tap(app: &mut App, code: KeyCode) {
        key(app, code, ButtonState::Pressed);
        app.update();
        key(app, code, ButtonState::Released);
        app.update();
    }

    /// The paused game with the settings screen behind it: the keys through
    /// Bevy's own input, the focus and dispatch that decide who has them, and
    /// the HUD's condition over its focus.
    fn paused_game(file: &Path) -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            StatesPlugin,
            InputPlugin,
            InputFocusPlugin,
            InputDispatchPlugin,
            gt_hud::HudPlugin,
        ))
        .insert_state(AppState::InGame)
        .add_sub_state::<InGamePhase>()
        .init_state::<SaveMenu>()
        .add_plugins((PausePlugin, settings_plugin(args(file))))
        .add_systems(
            Update,
            toggle_pause
                .run_if(in_state(AppState::InGame))
                .run_if(gt_hud::keys_on_world()),
        );
        crate::ui::add_dialogs(&mut app);
        // The focus nobody took: the window, as `DefaultPlugins` starts it.
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.update();
        app
    }

    fn phase(app: &App) -> InGamePhase {
        app.world().resource::<State<InGamePhase>>().get().clone()
    }

    fn page(app: &App) -> crate::states::PausePage {
        *app.world()
            .resource::<State<crate::states::PausePage>>()
            .get()
    }

    /// The pause list's panel, which holds its heading, hint and buttons: one
    /// visibility for all of them.
    fn pause_contents(app: &mut App) -> Vec<Visibility> {
        let world = app.world_mut();
        let mut query =
            world.query_filtered::<(&Visibility, &ChildOf), With<gt_settings::DialogPanel>>();
        let panels: Vec<(Visibility, Entity)> = query
            .iter(world)
            .map(|(visibility, parent)| (*visibility, parent.parent()))
            .collect();
        panels
            .into_iter()
            .filter(|(_, root)| world.get::<crate::ui::PauseMenuRoot>(*root).is_some())
            .map(|(visibility, _)| visibility)
            .collect()
    }

    /// The row the pause list's cursor is on.
    fn pause_lit(app: &mut App) -> usize {
        let world = app.world_mut();
        let mut query =
            world.query_filtered::<&gt_settings::DialogCursor, With<crate::ui::PauseMenuRoot>>();
        query.single(world).expect("one pause list").lit()
    }

    /// The start screen's list, if it is up.
    fn list_visibility(app: &mut App) -> Option<Visibility> {
        let world = app.world_mut();
        let mut query =
            world.query_filtered::<(&Visibility, &ChildOf), With<gt_settings::DialogPanel>>();
        let panels: Vec<(Visibility, Entity)> = query
            .iter(world)
            .map(|(visibility, parent)| (*visibility, parent.parent()))
            .collect();
        panels
            .into_iter()
            .find(|(_, root)| world.get::<crate::ui::saves::MenuRoot>(*root).is_some())
            .map(|(visibility, _)| visibility)
    }

    #[test]
    fn the_pause_list_hides_under_the_settings_and_comes_back_lit() {
        let scratch = Scratch::new("pause_list_hidden");
        let mut app = paused_game(&scratch.file());
        tap(&mut app, KeyCode::Escape);
        assert_eq!(phase(&app), InGamePhase::Paused, "Esc pauses");
        assert_eq!(
            pause_contents(&mut app),
            [Visibility::Inherited],
            "the heading, the hint and the list are drawn"
        );

        // Resume, Save, Load, Settings: three rows down is Settings.
        for _ in 0..3 {
            tap(&mut app, KeyCode::ArrowDown);
        }
        tap(&mut app, KeyCode::Enter);
        assert!(
            app.world().contains_resource::<gt_settings::SettingsOpen>(),
            "the screen is up"
        );
        assert_eq!(
            pause_contents(&mut app),
            [Visibility::Hidden],
            "the pause list's words and buttons are hidden under the screen"
        );

        tap(&mut app, KeyCode::Escape);
        assert!(!app.world().contains_resource::<gt_settings::SettingsOpen>());
        assert_eq!(
            pause_contents(&mut app),
            [Visibility::Inherited],
            "and they come back"
        );
        assert_eq!(pause_lit(&mut app), 3, "still on Settings, the fourth row");
        assert_eq!(phase(&app), InGamePhase::Paused, "and still paused");
    }

    #[test]
    fn the_start_screen_list_hides_under_the_settings_too() {
        let scratch = Scratch::new("splash_list_hidden");
        let mut app = start_screen(Some(&scratch.file()));
        assert_eq!(
            list_visibility(&mut app),
            Some(Visibility::Inherited),
            "the load list is up on the ready splash"
        );

        // Up from New game wraps to Quit, Up again lands on Settings; Enter
        // opens the real screen, through `gt_settings`' own plugin as the
        // player's would, and not a resource planted here: a planted one sits
        // in the world a frame before its screen could.
        tap(&mut app, KeyCode::ArrowUp);
        tap(&mut app, KeyCode::ArrowUp);
        tap(&mut app, KeyCode::Enter);
        assert!(
            app.world().contains_resource::<gt_settings::SettingsOpen>(),
            "Enter on Settings opened the screen"
        );
        assert_eq!(
            list_visibility(&mut app),
            Some(Visibility::Hidden),
            "the list goes under the screen on the frame its panel is drawn"
        );

        tap(&mut app, KeyCode::Escape);
        assert!(
            !app.world().contains_resource::<gt_settings::SettingsOpen>(),
            "Esc closed the screen"
        );
        assert_eq!(
            list_visibility(&mut app),
            Some(Visibility::Inherited),
            "and the list comes back the frame it goes"
        );
        assert!(
            !scratch.file().exists(),
            "closing without Apply writes no file"
        );
    }

    #[test]
    fn esc_that_closes_the_settings_does_not_resume() {
        let scratch = Scratch::new("esc_does_not_resume");
        let mut app = paused_game(&scratch.file());

        tap(&mut app, KeyCode::Escape);
        assert_eq!(phase(&app), InGamePhase::Paused, "Esc pauses");

        // Resume, Save, Load, Settings: three rows down is Settings, and Enter
        // opens the screen.
        for _ in 0..3 {
            tap(&mut app, KeyCode::ArrowDown);
        }
        tap(&mut app, KeyCode::Enter);
        assert!(
            app.world().contains_resource::<gt_settings::SettingsOpen>(),
            "Enter on Settings opened the screen"
        );
        // The Enter that opened it did not also act inside: nothing is waiting
        // for Keep, and nothing was written.
        assert!(
            !app.world()
                .contains_resource::<gt_settings::PendingDisplay>(),
            "the opening Enter did not apply a display change"
        );
        assert!(
            !scratch.file().exists(),
            "a screen closed without Apply writes no file"
        );

        tap(&mut app, KeyCode::Escape);
        assert!(
            !app.world().contains_resource::<gt_settings::SettingsOpen>(),
            "Esc closed the screen"
        );
        assert_eq!(phase(&app), InGamePhase::Paused, "and did not resume");
        assert_eq!(page(&app), crate::states::PausePage::Menu);

        tap(&mut app, KeyCode::Escape);
        assert_eq!(phase(&app), InGamePhase::Running, "a second Esc resumes");
        assert!(!scratch.file().exists());
    }

    #[derive(Resource, Default)]
    struct Opens(usize);

    fn count_opens(mut opens: MessageReader<gt_settings::OpenSettings>, mut count: ResMut<Opens>) {
        count.0 += opens.read().count();
    }

    /// The start screen, as the splash offers it: the load list on the ready
    /// splash, with `New game`, `Settings` and `Quit`. With a `file`, the real
    /// settings screen sits over it too, `gt_settings`' plugin and its keys, and
    /// the focus that decides who has them.
    fn start_screen(file: Option<&Path>) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin, InputPlugin, SavesPlugin));
        if let Some(file) = file {
            app.add_plugins((
                InputFocusPlugin,
                InputDispatchPlugin,
                gt_hud::HudPlugin,
                settings_plugin(args(file)),
            ));
        }
        crate::ui::add_dialogs(&mut app);
        app.insert_resource(no_saves())
            .init_state::<AppState>()
            .init_state::<SaveMenu>()
            .add_sub_state::<SplashPhase>()
            .add_message::<LoadSave>()
            .add_message::<SaveTo>()
            .init_resource::<gt_hud::WorldInput>()
            .insert_resource(Terrain::new())
            .insert_resource(LaunchOptions::default())
            .init_resource::<Opens>()
            .add_systems(Update, count_opens);
        app.update();
        app.world_mut()
            .resource_mut::<NextState<SplashPhase>>()
            .set(SplashPhase::Ready);
        app.update();
        app.update();
        app
    }

    #[test]
    fn the_start_screen_list_keeps_no_keys_under_the_settings() {
        // `rows` puts Settings just before Quit on the start screen; the save
        // menu's own tests pin that order (`the_splash_list_ends_with_settings_
        // quit_and_no_other_list_does`). Up from New game wraps to Quit, and Up
        // again lands on Settings.
        let mut app = start_screen(None);
        tap(&mut app, KeyCode::ArrowUp);
        tap(&mut app, KeyCode::ArrowUp);
        tap(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<Opens>().0,
            1,
            "Enter on Settings opens the screen"
        );
        assert!(app.should_exit().is_none(), "not Quit");

        // The screen covers the window: its layer holds the keys, so the list
        // under it hears nothing while it is up. Written here as the condition
        // the list reads (`gt_hud::WorldInput`), which is what this test is
        // about; that the real focus sets it is `gt_hud`'s own test and the
        // paused list's test above, and this app keeps the screen's plugin out
        // because it counts the `OpenSettings` requests the real screen would
        // answer.
        app.world_mut().resource_mut::<gt_hud::WorldInput>().keys = false;
        tap(&mut app, KeyCode::ArrowDown);
        // Once the screen closes and gives the keys back, the list is still on
        // Settings: had the Down landed, Enter would have quit from Quit.
        app.world_mut().resource_mut::<gt_hud::WorldInput>().keys = true;
        tap(&mut app, KeyCode::Enter);
        assert_eq!(
            app.world().resource::<Opens>().0,
            2,
            "Enter picks Settings again"
        );
        assert!(app.should_exit().is_none(), "Down did not reach Quit");
    }

    #[test]
    fn with_no_file_the_game_starts_as_today() {
        let scratch = Scratch::new("no_file");
        let missing = scratch.file();
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, InputPlugin))
            .add_plugins(settings_plugin(args(&missing)));
        app.update();

        let settings = app.world().resource::<gt_settings::Settings>();
        let display = settings.display();
        assert_eq!(display.mode, gt_settings::DisplayMode::Windowed);
        assert_eq!(
            display.size,
            gt_settings::PixelSize {
                width: 1280,
                height: 720
            }
        );
        assert!(display.vsync, "vsync on, as Bevy's default window has it");
        assert_eq!(settings.volume("master"), Some(1.0));
        assert_eq!(settings.volume(EFFECTS), Some(1.0));
        assert_eq!(settings.preset(), 0, "Auto");
        let labels: Vec<&str> = settings
            .preset_labels()
            .iter()
            .map(String::as_str)
            .collect();
        assert_eq!(labels, ["Auto", "Low", "Medium", "High"]);
        assert!(!missing.exists(), "reading a file writes none");
    }

    #[test]
    fn the_screen_uses_the_save_lists_colours() {
        let style = style();
        assert_eq!(style.panel, Color::srgb(0.035, 0.04, 0.047));
        assert_eq!(style.text, ROW_COLOR);
        assert_eq!(style.selected, CHOSEN_COLOR);
        assert_eq!(style.dim, DIM_COLOR);
    }
}
