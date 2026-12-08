//! UI: HUD and menus.
//!
//! All player-facing text lives in [`text`] as localization-ready constants —
//! never hardcode display strings in systems.

mod curtain;
mod death;
mod inventory;
mod locator;
mod map;
mod map_pen;
mod map_pins;
#[cfg(test)]
mod map_trace;
pub(crate) mod map_view;
mod menu_keys;
pub(crate) use inventory::{Chosen, thing_to_throw};
pub(crate) use map::{MapOverlay, map_is_open};
pub(crate) use map_pins::MapDraft;
mod pause;
mod saves;
mod settings;
mod splash;
pub mod text;
mod tooltip;
pub(crate) use curtain::EntryCurtain;
pub(crate) use settings::settings_plugin;

use bevy::camera::visibility::VisibilitySystems;
use bevy::diagnostic::{Diagnostic, DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::ui::UiSystems;
use gt_cutscene::CutsceneSystems;

use crate::audio::AudioMode;
use crate::player::{
    Locomotion, Player, ViewRoam,
    vehicle::{Driving, Seat},
};
use crate::save::Saved;
use crate::states::{AppState, CutScene, InGamePhase, InputCapture};
use crate::world::{
    ArtifactDisplay, Errand, MapMarks, MapStrokes, RescueMenu, Sky, Weather, WorldClock,
};
use crate::zone::artifacts::ARTIFACTS;
use crate::zone::collect::{Collected, Collectible, Hoard, PickupRefused};
use crate::zone::dropped::Laid;
use crate::zone::locker::{self, LockerFull, Retrieved, Unloaded};
use crate::zone::stash::STASHES;
use crate::zone::thrown::{ThrowRefused, Thrown};
use crate::zone::{AnomalyKind, NutPouch, PouchAction, PouchChanged, Stranded, ZoneRun};

const ARTIFACT_READ_RANGE: f32 = 3.2;

/// The keyboard the open map owns: the M toggle, then the arrows' slide, in
/// that order. The camera's roam is ordered after the set
/// (`player::camera::map_closed` gates it as well), so the toggle, the slide
/// and the roam all read the same open state in one frame: the frame the map
/// opens slides, the frame it closes roams, and no frame does both or neither.
/// The set stands down for a whole cut scene (`MapArrows.run_if`,
/// `UiPlugin::build`), the frame one begins and the frame a paused one is
/// resumed included: in both, the scene's `PreUpdate` swallow has not run, so
/// its M and arrows would otherwise reach `Update`.
#[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct MapArrows;

pub struct UiPlugin;

/// Root marker for the in-game HUD.
#[derive(Component)]
struct UiRoot;

/// Marks the HUD text node that shows per-run Zone statistics.
#[derive(Component)]
struct HudStats;

#[derive(Component)]
struct HudFps;

/// The stalker's x, y, z under the frame rate.
#[derive(Component)]
struct HudPosition;

/// Clock, temperature, humidity and sky under the Zone statistics.
#[derive(Component)]
struct HudWeather;

#[derive(Component)]
struct VehiclePrompt;

/// The rescue helicopter's menu, call hint or errand, over the vehicle prompt.
#[derive(Component)]
struct RescuePanel;

#[derive(Component)]
struct HudControls {
    driving: bool,
    muted: bool,
    /// Chapter 4's walk is under way.
    walking: bool,
}

/// Banner shown while the camera roams free of the stalker.
#[derive(Component)]
struct HudFreeCamera;

/// "Progress saved", shown for a moment after each save.
#[derive(Component, Default)]
struct HudSaved {
    seconds_left: f32,
}

const SAVED_NOTICE_SECONDS: f32 = 2.5;

/// "Taken: <artifact>", shown for a moment after a pickup.
#[derive(Component, Default)]
struct HudTaken {
    seconds_left: f32,
}

const TAKEN_NOTICE_SECONDS: f32 = 3.0;

// HUD layout: the bottom controls hint, the bottom-centre prompt stack and the
// notice lines above it.
/// The hint's margin off the screen's bottom and left edges, and its font.
const HINT_BOTTOM: f32 = 12.0;
const HINT_LEFT: f32 = 12.0;
const HINT_FONT: f32 = 16.0;
/// One flex column above the controls hint, in bottom-to-top order.
#[derive(Component)]
struct BottomHud;

/// Its four boxes retain their own text and visibility state.
#[derive(Component)]
struct BottomHudBox;

// Keep the widest line of even the six-line Chapter 4 hint below the column:
// 12 px bottom margin + 6 * 16 * 1.2 px of text + at least 8 px of air.
const BOTTOM_HUD_MIN: f32 = 136.0;
const BOTTOM_HUD_GAP: f32 = 8.0;
const VEHICLE_PROMPT_FONT: f32 = 22.0;
const RESCUE_FONT: f32 = 20.0;
const SAVED_FONT: f32 = 18.0;
const TAKEN_FONT: f32 = 20.0;
const LINE_HEIGHT: f32 = 1.2;

#[derive(Component, Default)]
struct HudPouch {
    seconds_left: f32,
}

#[derive(Component)]
struct ArtifactReadout;

#[derive(Component)]
struct ArtifactReadoutTitle;

#[derive(Component)]
struct ArtifactReadoutDescription;

/// Root marker for the pause menu overlay.
#[derive(Component)]
pub(super) struct PauseMenuRoot;

/// A UI root's layout mode before the death splash took the screen.
#[derive(Component)]
struct BeforeDeathDisplay(Display);

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            splash::SplashPlugin,
            saves::SavesPlugin,
            pause::PausePlugin,
            inventory::InventoryPlugin,
            curtain::CurtainPlugin,
            FrameTimeDiagnosticsPlugin::new(20),
        ))
        .add_systems(
            OnEnter(AppState::InGame),
            (spawn_hud, locator::spawn_locator, map::spawn_map),
        )
        .add_systems(OnExit(AppState::InGame), (despawn_hud, map::despawn_map))
        .init_resource::<map_view::MapView>()
        .init_resource::<map_pins::MapDraft>()
        .init_resource::<MapMarks>()
        .init_resource::<map_pen::MapPen>()
        .init_resource::<MapStrokes>()
        // The pointer and the note's keys, before anything in `Update` reads
        // them; the slide follows the toggle in `Update` (`MapArrows`).
        // Ordered after `UiSystems::Focus` as well as the input: that is where
        // `bevy_ui` writes `RelativeCursorPosition` from this frame's mouse
        // position, and the map reads the pointer through it - an order that
        // let a click land in the frame before the move would judge the
        // pointer where it was last frame (onto a swatch and off a stroke). No
        // cycle: `ui_focus_system` is only `.after(InputSystems)` and reads
        // nothing the map writes.
        .add_systems(
            PreUpdate,
            (
                map_pins::map_input.run_if(in_state(InGamePhase::Running)),
                // Drain physical digit releases even during a pause or load.
                map_pins::capture_note_keys.in_set(InputCapture),
            )
                .chain()
                .after(InputSystems)
                .after(UiSystems::Focus),
        )
        .add_systems(
            Update,
            (
                map::toggle_map.in_set(MapArrows),
                map_view::scroll_map.in_set(MapArrows),
                // Right after the toggle: the frame the map closes commits the
                // stroke it interrupted, and Backspace takes back the last
                // kept one. Both read the open state this frame settled.
                map_pen::end_pen,
                map_pen::undo_stroke,
                map::update_map,
                map::cover_sites,
                map::pencil_found,
                map::fly_map_birds,
                map_view::apply_view,
                map_pen::draw_strokes,
                map_pins::draw_pins,
                map_pen::draw_swatches,
            )
                .chain()
                .run_if(in_state(InGamePhase::Running)),
        )
        .add_systems(
            PostUpdate,
            map_pins::place_notes
                .before(UiSystems::Layout)
                .before(bevy::camera::visibility::VisibilitySystems::VisibilityPropagate),
        )
        // A cut scene has the screen, and two frames leave its own input
        // swallow (`story::cutscene::swallow_input`) behind: the frame one
        // begins (its `PreUpdate` still saw `CutScene::Off`) and the frame a
        // paused one resumes (the swallow does not run while paused). In both,
        // M and a held arrow reach `Update`, after `OnEnter(CutScene::Playing)`
        // has closed the map (`map::close_map`). Gated here, exactly the M
        // toggle and the arrow slide stand down for the whole scene -- the
        // toggle could otherwise reopen the map during it (older than the
        // slide) and the slide would carry a held arrow through it -- and
        // nothing else about the map changes.
        .configure_sets(Update, MapArrows.run_if(in_state(CutScene::Off)))
        .add_systems(
            Update,
            (update_hud_stats, update_hud_weather).run_if(in_state(InGamePhase::Running)),
        )
        .add_systems(
            Update,
            (update_fps, update_hud_position).run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            PostUpdate,
            (
                (
                    update_vehicle_prompt,
                    update_rescue_panel,
                    show_saved_notice,
                    show_taken_notice,
                    layout_bottom_hud,
                )
                    .chain()
                    .before(VisibilitySystems::VisibilityPropagate)
                    .before(UiSystems::Prepare),
                // Before visibility propagates, so the frame the map opens the
                // hint is gone from the screen too, not a frame later.
                hide_hint_under_map.before(VisibilitySystems::VisibilityPropagate),
                update_artifact_readout,
                update_free_camera_banner,
                show_pouch.run_if(resource_exists::<NutPouch>),
                tooltip::update_tooltip
                    .before(VisibilitySystems::VisibilityPropagate)
                    .before(UiSystems::Prepare),
                // Glyph bounds become current in PostLayout's text_system.
                // Correct after shaping but before clipping/render extraction;
                // never rewrite a Node or the picker's desired Visibility.
                tooltip::separate_tooltip_from_hud
                    .after(VisibilitySystems::VisibilityPropagate)
                    .after(UiSystems::Layout)
                    .after(bevy::ui::widget::text_system)
                    .before(bevy::ui::update::update_clipping_system)
                    .in_set(UiSystems::PostLayout),
                locator::update_locator,
            )
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            PostUpdate,
            hide_other_ui
                // A cut scene starting as the stalker dies draws its
                // letterbox here in `PostUpdate`; it is hidden too.
                .after(CutsceneSystems::Control)
                .before(UiSystems::Prepare)
                .run_if(in_state(InGamePhase::Dead)),
        )
        .init_resource::<death::Fallen>()
        .add_systems(Update, death::die.run_if(in_state(InGamePhase::Running)))
        .add_systems(OnEnter(InGamePhase::Dead), death::spawn_death_splash)
        .add_systems(Update, death::mourn.run_if(in_state(InGamePhase::Dead)))
        .add_systems(
            OnExit(InGamePhase::Dead),
            (death::restore_colour, restore_other_ui),
        )
        .add_systems(
            OnEnter(CutScene::Playing),
            (hide_hud, map::close_map, map_pen::end_stroke_any),
        )
        .add_systems(OnExit(CutScene::Playing), show_hud)
        // The pause menu and the death splash take the screen from the map,
        // which may still show underneath: a stroke in flight ends there, with
        // the button still down, never to be resumed by it.
        .add_systems(OnEnter(InGamePhase::Paused), map_pen::end_stroke_any)
        .add_systems(OnEnter(InGamePhase::Dead), map_pen::end_stroke_any);
    }
}

type OtherUiRoots<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static mut Node,
        Option<&'static BeforeDeathDisplay>,
    ),
    (Without<ChildOf>, Without<death::DeathSplash>),
>;

/// Put every other screen aside without overriding its own visibility state.
fn hide_other_ui(mut commands: Commands, mut roots: OtherUiRoots) {
    for (entity, mut node, before) in &mut roots {
        if before.is_none() {
            commands
                .entity(entity)
                .try_insert(BeforeDeathDisplay(node.display));
        }
        if node.display != Display::None {
            node.display = Display::None;
        }
    }
}

fn restore_other_ui(
    mut commands: Commands,
    mut roots: Query<(Entity, &mut Node, &BeforeDeathDisplay)>,
) {
    for (entity, mut node, before) in &mut roots {
        if node.display != before.0 {
            node.display = before.0;
        }
        commands.entity(entity).try_remove::<BeforeDeathDisplay>();
    }
}

/// A cut scene has the screen: the HUD, prompts and tooltips step aside.
fn hide_hud(mut roots: Query<&mut Visibility, With<UiRoot>>) {
    for mut root in &mut roots {
        root.set_if_neq(Visibility::Hidden);
    }
}

fn show_hud(mut roots: Query<&mut Visibility, With<UiRoot>>) {
    for mut root in &mut roots {
        root.set_if_neq(Visibility::Inherited);
    }
}

fn spawn_hud(mut commands: Commands) {
    let root = commands
        .spawn((
            UiRoot,
            Node {
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ))
        .id();

    commands.entity(root).with_children(|hud| {
        // Top-left corner: place title.
        hud.spawn((
            Text::new(text::HUD_TITLE),
            TextFont {
                font_size: FontSize::Px(24.0),
                ..default()
            },
            TextColor(Color::srgb(0.85, 0.85, 0.8)),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(12.0),
                left: Val::Px(12.0),
                ..default()
            },
        ));

        // Below the title: live Zone statistics, refreshed each frame.
        hud.spawn((
            HudStats,
            Text::new(text::hud_zone_stats(0, 0)),
            TextFont {
                font_size: FontSize::Px(18.0),
                ..default()
            },
            TextColor(Color::srgb(0.75, 0.75, 0.7)),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(44.0),
                left: Val::Px(12.0),
                ..default()
            },
        ));

        hud.spawn((
            HudWeather,
            Text::default(),
            TextFont {
                font_size: FontSize::Px(17.0),
                ..default()
            },
            TextColor(Color::srgb(0.78, 0.84, 0.86)),
            TextShadow {
                offset: Vec2::splat(1.0),
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(70.0),
                left: Val::Px(12.0),
                ..default()
            },
        ));

        hud.spawn((
            HudFps,
            Text::new(text::HUD_FPS_PENDING),
            TextFont {
                font_size: FontSize::Px(16.0),
                ..default()
            },
            TextColor(Color::srgb(0.85, 0.85, 0.8)),
            TextShadow {
                offset: Vec2::splat(1.0),
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(12.0),
                right: Val::Px(12.0),
                ..default()
            },
        ));

        hud.spawn((
            HudPosition,
            Text::new(text::HUD_POSITION_PENDING),
            TextFont {
                font_size: FontSize::Px(16.0),
                ..default()
            },
            TextColor(Color::srgb(0.85, 0.85, 0.8)),
            TextShadow {
                offset: Vec2::splat(1.0),
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(34.0),
                right: Val::Px(12.0),
                ..default()
            },
        ));

        // Bottom-left corner: controls hint.
        hud.spawn((
            HudControls {
                driving: false,
                muted: false,
                walking: false,
            },
            Text::new(text::controls_hint(false, false, false)),
            TextFont {
                font_size: FontSize::Px(HINT_FONT),
                ..default()
            },
            TextColor(Color::srgb(0.94, 0.94, 0.88)),
            TextShadow::default(),
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(HINT_BOTTOM),
                left: Val::Px(HINT_LEFT),
                ..default()
            },
        ));

        hud.spawn((
            HudFreeCamera,
            Text::new(text::HUD_FREE_CAMERA),
            Visibility::Hidden,
            TextFont {
                font_size: FontSize::Px(18.0),
                ..default()
            },
            TextColor(Color::srgb(0.97, 0.9, 0.66)),
            TextShadow {
                offset: Vec2::splat(1.0),
                ..default()
            },
            TextLayout::justify(Justify::Center),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                top: Val::Px(14.0),
                ..default()
            },
        ));

        hud.spawn((
            HudPouch::default(),
            Text::default(),
            Visibility::Hidden,
            TextFont {
                font_size: FontSize::Px(20.0),
                ..default()
            },
            TextColor(Color::srgb(0.97, 0.9, 0.66)),
            TextShadow {
                offset: Vec2::splat(1.0),
                ..default()
            },
            Node {
                position_type: PositionType::Absolute,
                right: Val::Px(16.0),
                bottom: Val::Px(86.0),
                ..default()
            },
        ));

        hud.spawn((
            BottomHud,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                bottom: Val::Px(BOTTOM_HUD_MIN),
                flex_direction: FlexDirection::ColumnReverse,
                ..default()
            },
        ))
        .with_children(|column| {
            column.spawn((
                VehiclePrompt,
                BottomHudBox,
                Text::default(),
                Visibility::Hidden,
                TextFont {
                    font_size: FontSize::Px(VEHICLE_PROMPT_FONT),
                    ..default()
                },
                TextColor(Color::srgb(0.97, 0.9, 0.66)),
                TextLayout::justify(Justify::Center),
                Node {
                    display: Display::None,
                    flex_shrink: 0.0,
                    width: Val::Percent(100.0),
                    ..default()
                },
            ));

            column.spawn((
                RescuePanel,
                BottomHudBox,
                Text::default(),
                Visibility::Hidden,
                TextFont {
                    font_size: FontSize::Px(RESCUE_FONT),
                    ..default()
                },
                TextColor(Color::srgb(0.97, 0.9, 0.66)),
                TextShadow {
                    offset: Vec2::splat(1.0),
                    ..default()
                },
                TextLayout::justify(Justify::Center),
                Node {
                    display: Display::None,
                    flex_shrink: 0.0,
                    width: Val::Percent(100.0),
                    ..default()
                },
            ));

            column.spawn((
                HudSaved::default(),
                BottomHudBox,
                Text::new(text::PROGRESS_SAVED),
                Visibility::Hidden,
                TextFont {
                    font_size: FontSize::Px(SAVED_FONT),
                    ..default()
                },
                TextColor(Color::srgb(0.85, 0.85, 0.8)),
                TextShadow {
                    offset: Vec2::splat(1.0),
                    ..default()
                },
                TextLayout::justify(Justify::Center),
                Node {
                    display: Display::None,
                    flex_shrink: 0.0,
                    width: Val::Percent(100.0),
                    ..default()
                },
            ));

            column.spawn((
                HudTaken::default(),
                BottomHudBox,
                Text::default(),
                Visibility::Hidden,
                TextFont {
                    font_size: FontSize::Px(TAKEN_FONT),
                    ..default()
                },
                TextColor(Color::srgb(0.97, 0.9, 0.66)),
                TextShadow {
                    offset: Vec2::splat(1.0),
                    ..default()
                },
                TextLayout::justify(Justify::Center),
                Node {
                    display: Display::None,
                    flex_shrink: 0.0,
                    width: Val::Percent(100.0),
                    ..default()
                },
            ));
        });

        tooltip::spawn_tooltip(hud);

        hud.spawn((
            ArtifactReadout,
            Visibility::Hidden,
            Node {
                position_type: PositionType::Absolute,
                left: Val::Percent(24.0),
                top: Val::Percent(18.0),
                width: Val::Percent(52.0),
                flex_direction: FlexDirection::Column,
                row_gap: Val::Px(6.0),
                align_items: AlignItems::Center,
                padding: UiRect::axes(Val::Px(18.0), Val::Px(14.0)),
                border: UiRect::all(Val::Px(1.0)),
                ..default()
            },
            BorderColor::all(Color::srgb(0.66, 0.52, 0.30)),
            BackgroundColor(Color::srgba(0.025, 0.035, 0.042, 0.94)),
        ))
        .with_children(|readout| {
            readout.spawn((
                Text::new(text::ARTIFACT_READOUT_LABEL),
                TextLayout::justify(Justify::Center),
                TextFont {
                    font_size: FontSize::Px(13.0),
                    ..default()
                },
                TextColor(Color::srgb(0.72, 0.76, 0.78)),
            ));
            readout.spawn((
                ArtifactReadoutTitle,
                Text::default(),
                TextLayout::justify(Justify::Center),
                TextFont {
                    font_size: FontSize::Px(24.0),
                    ..default()
                },
                TextColor(Color::srgb(0.98, 0.80, 0.34)),
            ));
            readout.spawn((
                ArtifactReadoutDescription,
                Text::default(),
                TextLayout::justify(Justify::Center),
                TextFont {
                    font_size: FontSize::Px(17.0),
                    ..default()
                },
                TextColor(Color::srgb(0.90, 0.90, 0.84)),
                Node {
                    width: Val::Percent(100.0),
                    ..default()
                },
            ));
        });
    });
}

fn despawn_hud(mut commands: Commands, roots: Query<Entity, With<UiRoot>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
}

/// Refreshes the HUD statistics line from [`ZoneRun`].
fn update_hud_stats(run: Res<ZoneRun>, mut stats: Query<&mut Text, With<HudStats>>) {
    let Ok(mut text) = stats.single_mut() else {
        return;
    };
    **text = text::hud_zone_stats(run.artifacts_collected, run.anomalies_triggered);
}

fn update_hud_weather(
    clock: Option<Res<WorldClock>>,
    weather: Option<Res<Weather>>,
    mut line: Single<&mut Text, With<HudWeather>>,
) {
    let (Some(clock), Some(weather)) = (clock, weather) else {
        return;
    };
    let sky = match weather.sky {
        Sky::Clear => text::SKY_CLEAR,
        Sky::Humid => text::SKY_HUMID,
        Sky::Overcast => text::SKY_OVERCAST,
        Sky::Rain => text::SKY_RAIN,
    };
    let updated = text::hud_weather(clock.hour(), weather.temperature, weather.humidity, sky);
    if line.0 != updated {
        line.0 = updated;
    }
}

fn update_fps(diagnostics: Res<DiagnosticsStore>, mut fps: Single<&mut Text, With<HudFps>>) {
    let Some(milliseconds) = diagnostics
        .get(&FrameTimeDiagnosticsPlugin::FRAME_TIME)
        .and_then(Diagnostic::smoothed)
        .filter(|&value| value.is_finite() && value > 0.0)
    else {
        return;
    };
    let line = text::hud_fps(1000.0 / milliseconds);
    if fps.0 != line {
        fps.0 = line;
    }
}

/// Shows where the stalker stands (or the car they drive, which carries them).
fn update_hud_position(
    player: Single<&Transform, With<Player>>,
    mut position: Single<&mut Text, With<HudPosition>>,
) {
    let line = text::hud_position(player.translation.to_array());
    if position.0 != line {
        position.0 = line;
    }
}

/// The rescue helicopter's lines: its errand while away, its menu by its pad,
/// else the call hint out in the Zone on Institute business.
fn rescue_lines(menu: &RescueMenu) -> String {
    if let Some(errand) = menu.errand {
        return match errand {
            Errand::FlyingOut => text::RESCUE_FLYING_OUT,
            Errand::Winching => text::RESCUE_WINCHING,
            Errand::FlyingHome => text::RESCUE_FLYING_HOME,
            Errand::SettingDown => text::RESCUE_SETTING_DOWN,
        }
        .to_owned();
    }
    if menu.open {
        let mut lines = vec![text::RESCUE_MENU_TITLE.to_owned()];
        if menu.options.is_empty() {
            lines.push(text::RESCUE_NOTHING.to_owned());
        }
        lines.extend(
            menu.options
                .iter()
                .take(RescueMenu::MAX_OPTIONS)
                .enumerate()
                .map(|(i, &(_, place))| text::rescue_option(i + 1, tooltip::title(place))),
        );
        return lines.join("\n");
    }
    if menu.can_call {
        return text::RESCUE_CALL.to_owned();
    }
    String::new()
}

fn update_rescue_panel(
    phase: Res<State<InGamePhase>>,
    menu: Res<RescueMenu>,
    mut panels: Query<&mut Text, With<RescuePanel>>,
) {
    let Ok(mut panel) = panels.single_mut() else {
        return;
    };
    let lines = if *phase.get() == InGamePhase::Paused {
        String::new()
    } else {
        rescue_lines(&menu)
    };
    if panel.0 != lines {
        panel.0 = lines;
    }
}

#[allow(clippy::type_complexity)]
fn update_vehicle_prompt(
    phase: Res<State<InGamePhase>>,
    audio: Res<AudioMode>,
    player: Query<
        (
            &Transform,
            &Locomotion,
            Option<&Driving>,
            Has<crate::player::ExclusiveAvatarPose>,
            Has<crate::world::Slung>,
        ),
        With<Player>,
    >,
    (seats, stranded, lockers): (
        Query<(&Seat, &Transform), Without<Player>>,
        Query<&Stranded>,
        Query<&GlobalTransform, With<locker::Locker>>,
    ),
    (chapter, expedition, cut_scene, inventory, stored): (
        Option<Res<crate::story::Chapter>>,
        Option<Res<State<crate::states::Expedition>>>,
        Option<Res<State<CutScene>>>,
        Res<crate::zone::inventory::Inventory>,
        Res<locker::Stored>,
    ),
    mut prompts: Query<&mut Text, (With<VehiclePrompt>, Without<HudControls>)>,
    mut controls: Query<(&mut Text, &mut HudControls)>,
) {
    let (
        Ok((feet, locomotion, driving, recovering, slung)),
        Ok(mut prompt),
        Ok((mut controls, mut mode)),
    ) = (player.single(), prompts.single_mut(), controls.single_mut())
    else {
        return;
    };
    let warning = driving
        .and_then(|driving| stranded.get(driving.0).ok())
        .map(|stranded| stranded_warning(stranded.0));
    let driving = driving.is_some();
    let using = locker::Use::now(&inventory, &stored);
    // The tip is the lowest of the prompts, in the prompt line; a table's
    // readout (a panel at the top) and the pointer's tooltip have slots of their
    // own, so they can all show. A cut scene has the screen to itself.
    let on_screen = cut_scene.is_none_or(|state| *state.get() == CutScene::Off);
    let tip = locker::distance_to(feet.translation, &lockers)
        .filter(|_| on_screen)
        .and_then(|distance| locker::tip(distance, locomotion, using));
    let walking = expedition.is_some_and(|s| *s.get() == crate::states::Expedition::UnderWay);
    let hint = if *phase.get() != InGamePhase::Running || slung {
        ""
    } else if let Some(warning) = warning {
        warning
    } else if driving {
        text::HUD_EXIT_VEHICLE
    } else if recovering || walking {
        ""
    } else if chapter.is_some_and(|c| crate::story::can_lift_here(&c, feet.translation)) {
        text::HUD_LIFT
    } else if locker::within_reach(feet.translation, locomotion, &lockers, seats.iter()) {
        using.map_or("", |using| locker_words(using, true))
    } else if seats
        .iter()
        .any(|(seat, at)| seat.can_enter(locomotion, at, feet.translation))
    {
        text::HUD_ENTER_VEHICLE
    } else if let Some(using) = tip {
        locker_words(using, false)
    } else {
        ""
    };
    let muted = *audio == AudioMode::Muted;
    if prompt.0 != hint {
        prompt.0 = hint.to_owned();
    }
    if (mode.driving, mode.muted, mode.walking) != (driving, muted, walking) {
        controls.0 = text::controls_hint(driving, muted, walking);
        *mode = HudControls {
            driving,
            muted,
            walking,
        };
    }
}

/// Whether the bottom-left controls hint shows. The open map covers that corner
/// and keeps a hint line of its own there (`text::MAP_HINT`), so the HUD's
/// stands aside while it is open and returns the frame it closes. Nothing else
/// hides it: the pause menu, a cut scene and the splash keep today's behaviour
/// (a scene takes the whole HUD, and the map closes with it).
pub(super) fn controls_hint_shows(map_open: bool) -> bool {
    !map_open
}

/// Shows the HUD's controls hint, and hides it under the open map.
fn hide_hint_under_map(
    maps: Query<&Visibility, With<MapOverlay>>,
    mut hint: Query<&mut Visibility, (With<HudControls>, Without<MapOverlay>)>,
) {
    let wanted = if controls_hint_shows(map_is_open(maps)) {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    for mut visibility in &mut hint {
        visibility.set_if_neq(wanted);
    }
}

/// What the HUD says of the stash locker: F's prompt within its reach, the tip
/// a few steps off.
fn locker_words(using: locker::Use, in_reach: bool) -> &'static str {
    match (using, in_reach) {
        (locker::Use::Stash, true) => text::HUD_STASH,
        (locker::Use::Retrieve, true) => text::HUD_RETRIEVE,
        (locker::Use::Stash, false) => text::HUD_STASH_TIP,
        (locker::Use::Retrieve, false) => text::HUD_RETRIEVE_TIP,
    }
}

/// What the HUD shouts at a crew a wreck has stranded aboard.
fn stranded_warning(kind: AnomalyKind) -> &'static str {
    match kind {
        AnomalyKind::HeatPatch => text::HUD_STUCK_ON_HEAT,
        _ => text::HUD_SUNK_IN_JELLY,
    }
}

/// Lay out the visible boxes before Bevy measures text and propagates
/// visibility. Margins are relative to the box below, not screen slots:
/// a taller menu or notice pushes everything above it, and Display::None
/// removes both the box and its margin.
#[allow(clippy::type_complexity)]
fn layout_bottom_hud(
    windows: Query<&Window, With<bevy::window::PrimaryWindow>>,
    mut column: Single<&mut Node, (With<BottomHud>, Without<BottomHudBox>)>,
    mut boxes: Query<
        (
            &mut Node,
            &Text,
            &mut Visibility,
            Has<VehiclePrompt>,
            Has<RescuePanel>,
            Has<HudSaved>,
        ),
        (With<BottomHudBox>, Without<BottomHud>),
    >,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let height = window.height();
    let bottom = (height * 0.14).max(BOTTOM_HUD_MIN);
    // Positions equal the old fixed offsets only with all four boxes visible
    // in the one-entry composition (except hint clearance at 720p).
    // Alone, a box sits at the column bottom; hiding a box moves those above
    // it down. Real text heights, not these reference heights, drive the
    // flex layout; extra lines never consume another box's clearance.
    let vehicle_gap =
        (height * 0.19 - bottom - VEHICLE_PROMPT_FONT * LINE_HEIGHT).max(BOTTOM_HUD_GAP);
    let rescue_gap = (height * 0.34
        - bottom
        - VEHICLE_PROMPT_FONT * LINE_HEIGHT
        - vehicle_gap
        - 2.0 * RESCUE_FONT * LINE_HEIGHT)
        .max(BOTTOM_HUD_GAP);
    let saved_gap = (height * 0.05 - SAVED_FONT * LINE_HEIGHT).max(BOTTOM_HUD_GAP);
    if column.bottom != Val::Px(bottom) {
        column.bottom = Val::Px(bottom);
    }
    for (mut node, text, mut visibility, vehicle, rescue, saved) in &mut boxes {
        if vehicle || rescue {
            visibility.set_if_neq(if text.0.is_empty() {
                Visibility::Hidden
            } else {
                Visibility::Inherited
            });
        }
        let display = if *visibility == Visibility::Hidden {
            Display::None
        } else {
            Display::Flex
        };
        let gap = if vehicle {
            vehicle_gap
        } else if rescue {
            rescue_gap
        } else if saved {
            saved_gap
        } else {
            0.0
        };
        if node.display != display {
            node.display = display;
        }
        if node.margin.top != Val::Px(gap) {
            node.margin.top = Val::Px(gap);
        }
    }
}

fn show_saved_notice(
    time: Res<Time>,
    mut saves: MessageReader<Saved>,
    notice: Single<(&mut HudSaved, &mut Visibility)>,
) {
    let (mut notice, mut visibility) = notice.into_inner();
    if saves.read().count() > 0 {
        notice.seconds_left = SAVED_NOTICE_SECONDS;
    }
    notice.seconds_left = (notice.seconds_left - time.delta_secs()).max(0.0);
    visibility.set_if_neq(if notice.seconds_left > 0.0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
}

/// What a collectible is called: an artifact's title, a stash's loot, or a
/// carried prop's.
fn item_title(item: Collectible) -> Option<&'static str> {
    match item.hoard {
        Hoard::Artifact => ARTIFACTS
            .get(usize::from(item.id))
            .map(|row| text::ARTIFACT_COPY[row.kind.index()].title),
        Hoard::Stash => STASHES.get(usize::from(item.id)).map(|_| text::STASH_LOOT),
        Hoard::Prop => crate::world::carryable(item.id).map(|(prop, _)| text::prop_title(prop)),
    }
}

/// Names what the stalker just took, or could not take, for a moment.
fn show_taken_notice(
    time: Res<Time>,
    mut taken: MessageReader<Collected>,
    mut refused: MessageReader<PickupRefused>,
    (mut laid, mut thrown, mut too_heavy): (
        MessageReader<Laid>,
        MessageReader<Thrown>,
        MessageReader<ThrowRefused>,
    ),
    (mut unloaded, mut retrieved, mut full): (
        MessageReader<Unloaded>,
        MessageReader<Retrieved>,
        MessageReader<LockerFull>,
    ),
    notice: Single<(&mut HudTaken, &mut Text, &mut Visibility)>,
) {
    let (mut notice, mut line, mut visibility) = notice.into_inner();
    let taken = taken.read().map(|collected| {
        let item = Collectible {
            hoard: collected.hoard,
            id: collected.id,
        };
        item_title(item).map(text::artifact_taken)
    });
    let turned_away = refused.read().map(|refused| {
        item_title(refused.item).map(|title| text::pickup_refused(refused.reason, title))
    });
    let put_down = laid
        .read()
        .map(|laid| item_title(laid.0).map(text::thing_laid));
    let flung = thrown
        .read()
        .map(|thrown| item_title(thrown.0).map(text::thing_thrown));
    let heavy = too_heavy
        .read()
        .map(|refused| item_title(refused.0).map(text::thing_too_heavy));
    // The cap's line joins the "Stashed" line of the same frame, not replaces it.
    let locker_full = full.read().count() > 0;
    let stashed: Vec<_> = unloaded
        .read()
        .map(|unloaded| {
            let titles: Vec<&str> = unloaded
                .0
                .iter()
                .filter_map(|&item| item_title(item))
                .collect();
            Some(text::things_stashed(&titles, locker_full))
        })
        .collect();
    let fetched = retrieved
        .read()
        .map(|retrieved| item_title(retrieved.0).map(text::thing_taken_from_stash));
    let stash_full =
        (locker_full && stashed.is_empty()).then(|| Some(text::STASH_FULL.to_string()));
    for words in taken
        .chain(turned_away)
        .chain(put_down)
        .chain(flung)
        .chain(heavy)
        .chain(stashed)
        .chain(fetched)
        .chain(stash_full)
        .flatten()
    {
        line.0 = words;
        notice.seconds_left = TAKEN_NOTICE_SECONDS;
    }
    notice.seconds_left = (notice.seconds_left - time.delta_secs()).max(0.0);
    visibility.set_if_neq(if notice.seconds_left > 0.0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
}

fn update_free_camera_banner(
    roams: Query<&ViewRoam>,
    mut banner: Single<&mut Visibility, With<HudFreeCamera>>,
) {
    let roaming = roams.single().is_ok_and(ViewRoam::roaming);
    banner.set_if_neq(if roaming {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
}

fn show_pouch(
    time: Res<Time>,
    phase: Res<State<InGamePhase>>,
    pouch: Res<NutPouch>,
    mut changed: MessageReader<PouchChanged>,
    notice: Single<(&mut HudPouch, &mut Text, &mut Visibility)>,
) {
    let (mut notice, mut line, mut visibility) = notice.into_inner();
    let changed = changed
        .read()
        .filter(|event| event.action != PouchAction::Empty)
        .count()
        > 0;
    if *phase.get() != InGamePhase::Running {
        notice.seconds_left = 0.0;
    } else if changed {
        notice.seconds_left = 2.0;
        line.0 = text::nuts_left(pouch.remaining());
    } else {
        notice.seconds_left = (notice.seconds_left - time.delta_secs()).max(0.0);
    }
    visibility.set_if_neq(if notice.seconds_left > 0.0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    });
}

fn update_artifact_readout(
    phase: Res<State<InGamePhase>>,
    player: Query<&Transform, With<Player>>,
    exhibits: Query<(&ArtifactDisplay, &GlobalTransform)>,
    mut visibility: Single<&mut Visibility, With<ArtifactReadout>>,
    mut title: Single<
        &mut Text,
        (
            With<ArtifactReadoutTitle>,
            Without<ArtifactReadoutDescription>,
        ),
    >,
    mut description: Single<
        &mut Text,
        (
            With<ArtifactReadoutDescription>,
            Without<ArtifactReadoutTitle>,
        ),
    >,
) {
    let selected = if *phase.get() == InGamePhase::Running {
        player
            .single()
            .ok()
            .and_then(|at| nearest_artifact(at.translation.xz(), exhibits.iter()))
    } else {
        None
    };

    if let Some(copy) = selected.and_then(|index| text::ARTIFACT_COPY.get(index)) {
        if title.0 != copy.title {
            title.0 = copy.title.to_owned();
        }
        if description.0 != copy.description {
            description.0 = copy.description.to_owned();
        }
        visibility.set_if_neq(Visibility::Inherited);
    } else {
        visibility.set_if_neq(Visibility::Hidden);
    }
}

fn nearest_artifact<'a>(
    at: Vec2,
    exhibits: impl IntoIterator<Item = (&'a ArtifactDisplay, &'a GlobalTransform)>,
) -> Option<usize> {
    exhibits
        .into_iter()
        .filter_map(|(display, pose)| {
            let distance = at.distance(pose.translation().xz());
            (distance <= ARTIFACT_READ_RANGE).then_some((distance, display.index))
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, index)| index)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::time::Duration;

    use bevy::asset::AssetPlugin;
    use bevy::camera::visibility::VisibilityPlugin;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
    use bevy::state::app::StatesPlugin;
    use bevy::time::TimeUpdateStrategy;
    use bevy::ui::{CalculatedClip, UiSystems, update::update_clipping_system};
    use bevy::window::PrimaryWindow;

    use super::*;
    use crate::assets::gpu_scans::GpuScans;
    use crate::player::{Cause, Died, PlayerCamera, Respawn, Who};
    use crate::save::LoadSave;
    use crate::states::{Expedition, InventoryView, SaveMenu, SplashPhase};
    use crate::world::{PlantsGrowing, Terrain};

    pub(crate) fn hud_app() -> App {
        hud_app_with_layout(None)
    }

    fn hud_app_with_layout(size: Option<UVec2>) -> App {
        hud_app_with_scaled_layout(size, 1.0)
    }

    fn hud_app_with_scaled_layout(size: Option<UVec2>, scale_factor: f32) -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            StatesPlugin,
            VisibilityPlugin,
        ))
        .init_asset::<Image>()
        .init_asset::<Mesh>()
        .init_asset::<StandardMaterial>()
        .init_asset::<SkinnedMeshInverseBindposes>()
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            250,
        )))
        .insert_state(AppState::InGame)
        .init_state::<SaveMenu>()
        .add_sub_state::<SplashPhase>()
        .add_sub_state::<InGamePhase>()
        .add_sub_state::<CutScene>()
        .add_sub_state::<Expedition>()
        .add_sub_state::<InventoryView>()
        .init_resource::<crate::zone::inventory::Inventory>()
        .init_resource::<crate::zone::locker::Stored>()
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        // The keys condition of the pause list and the save menu; the HUD
        // plugin that keeps it current is not part of these apps.
        .init_resource::<gt_hud::WorldInput>()
        // The open map takes the wheel, the pointer's motion and typed notes.
        .init_resource::<bevy::input::mouse::AccumulatedMouseScroll>()
        .init_resource::<bevy::input::mouse::AccumulatedMouseMotion>()
        .add_message::<bevy::input::keyboard::KeyboardInput>()
        .add_message::<bevy::input::mouse::MouseButtonInput>()
        // The window's own messages the map's input reads: it ends a stroke or
        // a pin drag when the window loses focus or the cursor leaves it, since
        // no mouse release is synthesized then (`bevy_window`).
        .add_message::<bevy::window::WindowFocused>()
        .add_message::<bevy::window::CursorLeft>()
        .init_resource::<AudioMode>()
        .init_resource::<ZoneRun>()
        .init_resource::<Terrain>()
        .init_resource::<GpuScans>()
        .init_resource::<PlantsGrowing>()
        .insert_resource(RescueMenu {
            can_call: true,
            ..default()
        })
        .add_message::<Died>()
        .add_message::<Respawn>()
        .add_message::<LoadSave>()
        .add_message::<Saved>()
        .add_message::<Collected>()
        .add_message::<crate::zone::collect::PickupRefused>()
        .add_message::<Laid>()
        .add_message::<Thrown>()
        .add_message::<ThrowRefused>()
        .add_message::<Unloaded>()
        .add_message::<Retrieved>()
        .add_message::<LockerFull>()
        .add_plugins(UiPlugin);

        if size.is_some() {
            // Actual Bevy UI/text layout, without a renderer or OS window.
            app.init_asset::<bevy::image::TextureAtlasLayout>()
                .init_resource::<bevy::input::touch::Touches>()
                .init_resource::<bevy::picking::hover::HoverMap>()
                .init_resource::<bevy::picking::events::PointerState>()
                .add_message::<bevy::picking::pointer::PointerInput>()
                .add_message::<bevy::picking::backend::PointerHits>()
                .add_plugins((bevy::text::TextPlugin, bevy::ui::UiPlugin));
        } else {
            app.configure_sets(
                PostUpdate,
                (UiSystems::Prepare, UiSystems::Layout, UiSystems::PostLayout).chain(),
            )
            .add_systems(
                PostUpdate,
                update_clipping_system.in_set(UiSystems::PostLayout),
            );
        }

        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::IDENTITY))
            .id();
        app.world_mut()
            .get_mut::<Locomotion>(player)
            .expect("player locomotion")
            .grounded = true;
        app.world_mut().spawn((Seat::CAR, Transform::IDENTITY));
        let mut camera = Camera::default();
        let mut window = Window::default();
        if let Some(size) = size {
            camera.computed.target_info = Some(bevy::camera::RenderTargetInfo {
                physical_size: size,
                scale_factor,
            });
            window.resolution = bevy::window::WindowResolution::new(size.x, size.y)
                .with_scale_factor_override(scale_factor);
        }
        app.world_mut().spawn((
            PlayerCamera,
            camera,
            Transform::IDENTITY,
            GlobalTransform::IDENTITY,
        ));
        app.world_mut().spawn((window, PrimaryWindow));
        for _ in 0..4 {
            app.update();
        }
        app
    }

    pub(crate) fn displayed(world: &World, entity: Entity) -> bool {
        world
            .get::<InheritedVisibility>(entity)
            .expect("UI visibility")
            .get()
            && !world
                .get::<CalculatedClip>(entity)
                .is_some_and(CalculatedClip::is_fully_clipped)
    }

    fn hud_line<T: Component>(app: &mut App) -> (String, bool) {
        let world = app.world_mut();
        let (entity, line) = world
            .query_filtered::<(Entity, &Text), With<T>>()
            .single(world)
            .expect("one HUD line");
        (line.0.clone(), displayed(world, entity))
    }

    fn shown<T: Component>(app: &mut App) -> bool {
        let world = app.world_mut();
        let entity = world
            .query_filtered::<Entity, With<T>>()
            .single(world)
            .expect("one UI root");
        displayed(world, entity)
    }

    /// Whether every pin's note -- the map's own writing -- is in the visible
    /// tree. (A note lives inside the map's clipping frame, and this app runs
    /// no layout, so the clip is not what this asks about.)
    fn pin_notes_shown(app: &mut App) -> bool {
        let world = app.world_mut();
        let notes: Vec<Entity> = world
            .query_filtered::<Entity, (With<Text>, With<map_pins::PinStroke>)>()
            .iter(world)
            .collect();
        !notes.is_empty()
            && notes.iter().all(|&note| {
                world
                    .get::<InheritedVisibility>(note)
                    .is_some_and(|visible| visible.get())
            })
    }

    fn hud_rect<T: Component>(app: &mut App) -> Rect {
        let world = app.world_mut();
        let (node, transform) = world
            .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<T>>()
            .single(world)
            .expect("one laid-out HUD node");
        Rect::from_center_size(transform.translation, node.size())
    }

    fn bottom_hud_app(size: UVec2, entries: usize, notice: &str) -> App {
        let mut app = hud_app_with_layout(Some(size));
        let world = app.world_mut();
        *world.resource_mut::<RescueMenu>() = RescueMenu {
            open: true,
            options: vec![(Entity::PLACEHOLDER, crate::world::Place::Vehicle); entries],
            ..default()
        };
        // Stress the layout against the tallest hint even though the vehicle
        // prompt and Chapter 4's walk do not normally show together.
        world
            .query_filtered::<&mut Text, With<HudControls>>()
            .single_mut(world)
            .expect("controls hint")
            .0 = text::controls_hint(false, false, true);
        world
            .query_filtered::<&mut Text, With<HudTaken>>()
            .single_mut(world)
            .expect("taken notice")
            .0 = notice.to_owned();
        world
            .query::<&mut HudTaken>()
            .single_mut(world)
            .expect("taken timer")
            .seconds_left = TAKEN_NOTICE_SECONDS;
        world.write_message(Saved(crate::save::Slot::Autosave));
        app.update();
        app.update();
        app
    }

    fn bottom_hud_rects(app: &mut App) -> [Rect; 5] {
        [
            hud_rect::<HudControls>(app),
            hud_rect::<VehiclePrompt>(app),
            hud_rect::<RescuePanel>(app),
            hud_rect::<HudSaved>(app),
            hud_rect::<HudTaken>(app),
        ]
    }

    fn bottom_hud_without_prompts(size: UVec2) -> App {
        bottom_hud_without_prompts_scaled(size, 1.0)
    }

    fn bottom_hud_without_prompts_scaled(size: UVec2, scale: f32) -> App {
        let mut app = hud_app_with_scaled_layout(Some(size), scale);
        let world = app.world_mut();
        let seat = world
            .query_filtered::<Entity, With<Seat>>()
            .single(world)
            .expect("one seat");
        world.despawn(seat);
        *world.resource_mut::<RescueMenu>() = RescueMenu::default();
        app.update();
        app
    }

    /// Count the lines Bevy actually shaped, not the newlines in the string.
    fn hud_text_lines<T: Component>(app: &mut App) -> usize {
        let world = app.world_mut();
        let layout = world
            .query_filtered::<&bevy::text::TextLayoutInfo, With<T>>()
            .single(world)
            .expect("laid-out text");
        layout
            .glyphs
            .iter()
            .map(|glyph| glyph.line_index as usize + 1)
            .max()
            .unwrap_or(0)
    }

    fn assert_lone_bottom_box<T: Component>(app: &mut App, size: UVec2, bottom: f32) {
        assert!(hud_line::<T>(app).1);
        let rect = hud_rect::<T>(app);
        let column = hud_rect::<BottomHud>(app);
        let hint = hud_rect::<HudControls>(app);
        assert!(rect.width() > 0.0 && rect.height() > 0.0);
        assert!((size.y as f32 - rect.max.y - bottom).abs() <= 2.0);
        assert!((rect.max.y - column.max.y).abs() <= 1.0);
        assert!(
            hint.min.y - rect.max.y >= 6.0,
            "{rect:?} lacks clearance from {hint:?} at {size:?}"
        );
        assert!(rect.min.cmpge(Vec2::ZERO).all() && rect.max.cmple(size.as_vec2()).all());
        let world = app.world_mut();
        let layout = world
            .query_filtered::<&bevy::text::TextLayoutInfo, With<T>>()
            .single(world)
            .expect("laid-out text");
        assert!(!layout.glyphs.is_empty());
        assert!(layout.size.cmple(rect.size() + Vec2::ONE).all());
    }

    fn stage_helicopter_tooltip(app: &mut App, cursor: Vec2) {
        // Freeze the picker's refresh clock: the headless camera has no
        // world projection. Stage the copy and desired visibility only once,
        // leaving subsequent frames' visibility retry to the real correction.
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO));
        app.add_systems(
            PostUpdate,
            (|mut panel: Single<&mut Visibility, With<tooltip::Tooltip>>,
              mut lines: Query<(&mut Text, &tooltip::TooltipLine)>| {
                panel.set_if_neq(Visibility::Inherited);
                for (mut line, kind) in &mut lines {
                    let copy = match kind {
                        tooltip::TooltipLine::Kind => text::KIND_AIRCRAFT.to_uppercase(),
                        tooltip::TooltipLine::Title => text::RESCUE_HELICOPTER.title.to_owned(),
                        tooltip::TooltipLine::Body => {
                            text::RESCUE_HELICOPTER.description.to_owned()
                        }
                    };
                    if line.0 != copy {
                        line.0 = copy;
                    }
                }
            })
            .run_if(run_once)
            .after(tooltip::update_tooltip)
            .before(VisibilitySystems::VisibilityPropagate)
            .before(UiSystems::Prepare),
        );
        {
            let world = app.world_mut();
            *world.resource_mut::<RescueMenu>() = RescueMenu {
                open: true,
                options: vec![(Entity::PLACEHOLDER, crate::world::Place::Vehicle)],
                ..default()
            };
            world
                .query_filtered::<&mut Window, With<PrimaryWindow>>()
                .single_mut(world)
                .expect("window")
                .set_cursor_position(Some(cursor));
        }
    }

    #[test]
    fn a_new_notice_moves_the_helicopter_tooltip_in_the_same_update() {
        let mut app = bottom_hud_without_prompts(UVec2::new(1280, 720));
        stage_helicopter_tooltip(&mut app, Vec2::new(640.0, 360.0));
        app.update();
        let original = hud_rect::<tooltip::Tooltip>(&mut app);
        assert!(shown::<tooltip::Tooltip>(&mut app));
        assert!(!original.is_empty());
        assert_eq!(hud_text_lines::<RescuePanel>(&mut app), 2);
        // The full-width flex column includes the rescue menu's empty top
        // margin. Only rendered text (menu and hint) obstructs the tooltip.
        let before = visible_hud_text_rects(&mut app);
        assert_eq!(before.len(), 2);
        for rect in before {
            assert!(
                original.intersect(rect).is_empty(),
                "menu-only panel {original:?} covers text {rect:?}"
            );
        }
        app.world_mut().write_message(Collected {
            hoard: Hoard::Prop,
            id: 7,
            at: Vec3::ZERO,
        });
        app.update();
        assert_eq!(
            hud_line::<HudTaken>(&mut app),
            (text::artifact_taken("Boot"), true)
        );
        let taken = visible_text_rects::<With<HudTaken>>(&mut app);
        assert_eq!(taken.len(), 1, "the new notice has shaped glyphs");
        assert!(
            !original.intersect(taken[0]).is_empty(),
            "the preceding frame's panel {original:?} would cover the new notice {taken:?}"
        );
        let placed = hud_rect::<tooltip::Tooltip>(&mut app);
        assert!(shown::<tooltip::Tooltip>(&mut app));
        assert_ne!(placed, original);
        let after = visible_hud_text_rects(&mut app);
        assert_eq!(after.len(), 3);
        for rect in after {
            assert!(
                placed.intersect(rect).is_empty(),
                "{placed:?} covers {rect:?}"
            );
        }
        assert!(placed.min.cmpge(Vec2::ZERO).all());
        assert!(placed.max.cmple(Vec2::new(1280.0, 720.0)).all());
        // All three lines must move with the panel, not be left behind.
        let world = app.world_mut();
        for (node, transform) in world
            .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<tooltip::TooltipLine>>()
            .iter(world)
        {
            let line = Rect::from_center_size(transform.translation, node.size());
            assert!(line.min.cmpge(placed.min).all() && line.max.cmple(placed.max).all());
        }
        app.update();
        assert_eq!(hud_rect::<tooltip::Tooltip>(&mut app), placed, "no drift");
    }

    fn visible_hud_text_rects(app: &mut App) -> Vec<Rect> {
        visible_text_rects::<Or<(With<BottomHudBox>, With<HudControls>)>>(app)
    }

    fn visible_text_rects<F: bevy::ecs::query::QueryFilter>(app: &mut App) -> Vec<Rect> {
        let world = app.world_mut();
        world
            .query_filtered::<(
                &ComputedNode,
                &UiGlobalTransform,
                &bevy::text::TextLayoutInfo,
                &InheritedVisibility,
                Option<&TextShadow>,
            ), F>()
            .iter(world)
            .filter_map(|(node, at, layout, visible, shadow)| {
                if visible.get() {
                    tooltip::occupied_text_rect(node, at, layout, shadow)
                } else {
                    None
                }
            })
            .collect()
    }

    #[test]
    fn scaled_helicopter_tooltip_hides_when_it_cannot_clear_visible_hud_text() {
        let mut app = bottom_hud_without_prompts_scaled(UVec2::new(1280, 720), 2.0);
        stage_helicopter_tooltip(&mut app, Vec2::new(320.0, 180.0));
        app.world_mut()
            .write_message(Saved(crate::save::Slot::Autosave));
        app.world_mut().write_message(Collected {
            hoard: Hoard::Prop,
            id: 7,
            at: Vec3::ZERO,
        });
        app.update();
        assert_eq!(hud_text_lines::<RescuePanel>(&mut app), 2);
        assert!(hud_line::<RescuePanel>(&mut app).1);
        assert_eq!(
            hud_line::<HudSaved>(&mut app),
            (text::PROGRESS_SAVED.to_owned(), true)
        );
        assert_eq!(
            hud_line::<HudTaken>(&mut app),
            (text::artifact_taken("Boot"), true)
        );
        assert!(shown::<HudControls>(&mut app));
        // These four texts are obstacles for the tooltip, not a guarantee
        // of mutual clearance: the wrapped hint can overlap the menu here.
        assert_eq!(visible_hud_text_rects(&mut app).len(), 4);
        assert!(hud_rect::<tooltip::Tooltip>(&mut app).height() > 280.0);
        for _ in 0..2 {
            assert!(!shown::<tooltip::Tooltip>(&mut app));
            let world = app.world_mut();
            let mut lines =
                world.query_filtered::<&InheritedVisibility, With<tooltip::TooltipLine>>();
            assert_eq!(lines.iter(world).count(), 3);
            assert!(lines.iter(world).all(|visible| !visible.get()));
            app.update();
        }
        // Remove the menu and expire the notices while the pointer rests.
        {
            let world = app.world_mut();
            *world.resource_mut::<RescueMenu>() = RescueMenu::default();
            world
                .query::<&mut HudSaved>()
                .single_mut(world)
                .expect("saved timer")
                .seconds_left = 0.0;
            world
                .query::<&mut HudTaken>()
                .single_mut(world)
                .expect("taken timer")
                .seconds_left = 0.0;
        }
        app.update();
        assert!(shown::<tooltip::Tooltip>(&mut app));
        let world = app.world_mut();
        assert!(
            world
                .query_filtered::<&InheritedVisibility, With<tooltip::TooltipLine>>()
                .iter(world)
                .all(|visible| visible.get())
        );
        let placed = hud_rect::<tooltip::Tooltip>(&mut app);
        for rect in visible_hud_text_rects(&mut app) {
            assert!(placed.intersect(rect).is_empty());
        }
        app.update();
        assert_eq!(hud_rect::<tooltip::Tooltip>(&mut app), placed);
    }

    #[test]
    fn rescue_menu_alone_sits_at_column_bottom() {
        for (size, bottom) in [
            (UVec2::new(1280, 720), 136.0),
            (UVec2::new(1920, 1080), 151.2),
        ] {
            let mut app = bottom_hud_without_prompts(size);
            *app.world_mut().resource_mut::<RescueMenu>() = RescueMenu {
                open: true,
                options: vec![(Entity::PLACEHOLDER, crate::world::Place::Vehicle)],
                ..default()
            };
            app.update();
            assert_eq!(hud_text_lines::<RescuePanel>(&mut app), 2);
            assert_eq!(hud_rect::<VehiclePrompt>(&mut app).size(), Vec2::ZERO);
            assert_eq!(hud_rect::<HudSaved>(&mut app).size(), Vec2::ZERO);
            assert_eq!(hud_rect::<HudTaken>(&mut app).size(), Vec2::ZERO);
            assert_lone_bottom_box::<RescuePanel>(&mut app, size, bottom);
        }
    }

    #[test]
    fn saved_notice_alone_sits_at_column_bottom() {
        for (size, bottom) in [
            (UVec2::new(1280, 720), 136.0),
            (UVec2::new(1920, 1080), 151.2),
        ] {
            let mut app = bottom_hud_without_prompts(size);
            app.world_mut()
                .write_message(Saved(crate::save::Slot::Autosave));
            app.update();
            assert_eq!(hud_line::<HudSaved>(&mut app).0, text::PROGRESS_SAVED);
            assert_eq!(hud_text_lines::<HudSaved>(&mut app), 1);
            assert_eq!(hud_rect::<VehiclePrompt>(&mut app).size(), Vec2::ZERO);
            assert_eq!(hud_rect::<RescuePanel>(&mut app).size(), Vec2::ZERO);
            assert_eq!(hud_rect::<HudTaken>(&mut app).size(), Vec2::ZERO);
            assert_lone_bottom_box::<HudSaved>(&mut app, size, bottom);
        }
    }

    #[test]
    fn width_wrapped_notices_grow_by_lines_and_push_higher_boxes_up() {
        let size = UVec2::new(1280, 720);
        let notice = "Taken: a boot, a gas mask, a handful of nuts and a strange artifact";
        let mut app = bottom_hud_app(size, 1, notice);
        // Taken is the topmost box. Give the lower Saved slot the same
        // test-only text so wrapping there must also move a visible sibling.
        let world = app.world_mut();
        world
            .query_filtered::<&mut Text, With<HudSaved>>()
            .single_mut(world)
            .expect("saved notice")
            .0 = notice.to_owned();
        app.update();
        assert_eq!(hud_text_lines::<HudSaved>(&mut app), 1);
        assert_eq!(hud_text_lines::<HudTaken>(&mut app), 1);
        let before = bottom_hud_rects(&mut app);

        let world = app.world_mut();
        // Constrain only these boxes, keeping the window and hint unchanged.
        world
            .query_filtered::<&mut Node, With<HudSaved>>()
            .single_mut(world)
            .expect("saved node")
            .width = Val::Px(260.0);
        world
            .query_filtered::<&mut Node, With<HudTaken>>()
            .single_mut(world)
            .expect("taken node")
            .width = Val::Px(260.0);
        app.update();
        let after = bottom_hud_rects(&mut app);
        let saved_lines = hud_text_lines::<HudSaved>(&mut app);
        let taken_lines = hud_text_lines::<HudTaken>(&mut app);
        assert!(saved_lines > 1 && taken_lines > 1);
        assert!(hud_line::<HudSaved>(&mut app).1 && hud_line::<HudTaken>(&mut app).1);
        let saved_growth = after[3].height() - before[3].height();
        let taken_growth = after[4].height() - before[4].height();
        // An extra line at 18/20 px font size uses 21.6/24 px, allowing
        // for the rounding of both the original and the wrapped rectangle.
        assert!((saved_growth - (saved_lines - 1) as f32 * 21.6).abs() <= 2.0);
        assert!((taken_growth - (taken_lines - 1) as f32 * 24.0).abs() <= 2.0);
        for (old, new) in before[..3].iter().zip(&after[..3]) {
            assert!((old.min - new.min).abs().cmple(Vec2::ONE).all());
            assert!((old.max - new.max).abs().cmple(Vec2::ONE).all());
        }
        assert!((after[3].max.y - before[3].max.y).abs() <= 1.0);
        assert!((before[4].max.y - after[4].max.y - saved_growth).abs() <= 1.0);
        assert!((before[4].min.y - after[4].min.y - saved_growth - taken_growth).abs() <= 1.0);
        for rect in after {
            assert!(rect.min.cmpge(Vec2::ZERO).all() && rect.max.cmple(size.as_vec2()).all());
        }
        for pair in after.windows(2) {
            assert!(pair[0].min.y - pair[1].max.y >= 6.0, "{pair:?}");
        }
    }

    #[test]
    fn full_bottom_hud_fits_without_overlaps() {
        assert_eq!(
            rescue_lines(&RescueMenu {
                open: true,
                ..default()
            })
            .lines()
            .count(),
            2
        );
        for size in [UVec2::new(1280, 720), UVec2::new(1920, 1080)] {
            let mut app = bottom_hud_app(
                size,
                RescueMenu::MAX_OPTIONS + 1,
                "Taken: one\nTaken: two\nTaken: three\nTaken: four",
            );
            assert_eq!(hud_line::<RescuePanel>(&mut app).0.lines().count(), 10);
            assert_eq!(hud_line::<HudControls>(&mut app).0.lines().count(), 6);
            assert!(hud_line::<HudTaken>(&mut app).1);
            assert!(hud_line::<HudSaved>(&mut app).1);
            let rects = bottom_hud_rects(&mut app);
            for rect in rects {
                assert!(rect.width() > 0.0 && rect.height() > 0.0, "{rect:?}");
                assert!(
                    rect.min.cmpge(Vec2::ZERO).all() && rect.max.cmple(size.as_vec2()).all(),
                    "{rect:?} outside {size:?}"
                );
            }
            // Bottom-to-top order and vertical separation guarantee clearance
            // even over the widest line of the left-aligned hint.
            for pair in rects.windows(2) {
                assert!(
                    pair[0].min.y - pair[1].max.y >= 6.0,
                    "{pair:?} overlap or lack clearance at {size:?}"
                );
            }
            assert!(rects[2].height() >= 230.0);
            assert!(rects[4].height() >= 90.0);
        }
    }

    #[test]
    fn one_entry_bottom_hud_preserves_positions_except_hint_clearance() {
        for (size, expected_bottoms) in [
            (UVec2::new(1280, 720), [136.0, 170.4, 244.8, 280.8]),
            (UVec2::new(1920, 1080), [151.2, 205.2, 367.2, 421.2]),
        ] {
            let mut app = bottom_hud_app(size, 1, "Taken: boot");
            let rects = bottom_hud_rects(&mut app);
            for (rect, bottom) in rects[1..].iter().zip(expected_bottoms) {
                assert!(
                    (size.y as f32 - rect.max.y - bottom).abs() <= 6.0,
                    "{rect:?} not within 6 px of {bottom} at {size:?}"
                );
                assert!((rect.center().x - size.x as f32 / 2.0).abs() <= 1.0);
            }
        }
    }

    #[test]
    fn expired_notice_and_empty_prompts_do_not_reserve_space() {
        for (size, expected_bottom) in [
            (UVec2::new(1280, 720), 136.0),
            (UVec2::new(1920, 1080), 151.2),
        ] {
            let mut app = bottom_hud_app(size, 1, "Taken: boot");
            let before = hud_rect::<HudTaken>(&mut app);
            let world = app.world_mut();
            world
                .query::<&mut HudSaved>()
                .single_mut(world)
                .expect("saved timer")
                .seconds_left = 0.0;
            app.update();
            let hidden = hud_rect::<HudSaved>(&mut app);
            assert_eq!(hidden.size(), Vec2::ZERO);
            assert!(!hud_line::<HudSaved>(&mut app).1);
            assert!(hud_rect::<HudTaken>(&mut app).max.y > before.max.y + 20.0);

            let world = app.world_mut();
            let seat = world
                .query_filtered::<Entity, With<Seat>>()
                .single(world)
                .expect("one seat");
            world.despawn(seat);
            *world.resource_mut::<RescueMenu>() = RescueMenu::default();
            app.update();
            assert_eq!(hud_rect::<VehiclePrompt>(&mut app).size(), Vec2::ZERO);
            assert_eq!(hud_rect::<RescuePanel>(&mut app).size(), Vec2::ZERO);
            let taken = hud_rect::<HudTaken>(&mut app);
            assert!((size.y as f32 - taken.max.y - expected_bottom).abs() <= 2.0);
        }
    }

    #[test]
    fn death_hides_gameplay_hud_and_restores_it_after_respawn() {
        let mut app = hud_app();
        let grid = app
            .world_mut()
            .spawn(Node {
                display: Display::Grid,
                ..default()
            })
            .id();
        let hidden = app
            .world_mut()
            .spawn(Node {
                display: Display::None,
                ..default()
            })
            .id();
        app.update();
        assert!(displayed(app.world(), grid));
        assert!(!displayed(app.world(), hidden));
        assert_eq!(
            hud_line::<RescuePanel>(&mut app),
            (text::RESCUE_CALL.to_owned(), true)
        );
        assert_eq!(
            hud_line::<VehiclePrompt>(&mut app),
            (text::HUD_ENTER_VEHICLE.to_owned(), true)
        );
        assert!(hud_line::<HudControls>(&mut app).1);

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyM);
        app.update();
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .reset(KeyCode::KeyM);
        assert!(shown::<map::MapOverlay>(&mut app), "map opened");

        app.world_mut().write_message(Died {
            who: Who::Stalker,
            cause: Cause::Other,
            at: Vec3::ZERO,
        });
        app.update();
        app.update();
        assert_eq!(
            *app.world().resource::<State<InGamePhase>>().get(),
            InGamePhase::Dead
        );
        assert!(!hud_line::<RescuePanel>(&mut app).1, "no rescue prompt");
        assert!(!hud_line::<VehiclePrompt>(&mut app).1, "no vehicle prompt");
        assert!(!hud_line::<HudControls>(&mut app).1, "no controls prompt");
        assert!(!shown::<map::MapOverlay>(&mut app), "map steps aside");
        assert!(!displayed(app.world(), grid), "other UI steps aside");
        assert!(
            shown::<death::DeathSplash>(&mut app),
            "death splash remains"
        );

        for _ in 0..40 {
            app.update();
            if *app.world().resource::<State<InGamePhase>>().get() == InGamePhase::Running {
                break;
            }
        }
        assert_eq!(
            *app.world().resource::<State<InGamePhase>>().get(),
            InGamePhase::Running
        );
        assert_eq!(
            hud_line::<RescuePanel>(&mut app),
            (text::RESCUE_CALL.to_owned(), true)
        );
        assert_eq!(
            hud_line::<VehiclePrompt>(&mut app),
            (text::HUD_ENTER_VEHICLE.to_owned(), true)
        );
        // The respawn leaves the map as it was, open: the map is what keeps the
        // hint hidden now, not the death.
        assert!(
            !hud_line::<HudControls>(&mut app).1,
            "the hint stays under the map the respawn reopened"
        );
        assert!(shown::<map::MapOverlay>(&mut app), "map can be used again");
        assert!(displayed(app.world(), grid));
        assert_eq!(
            app.world().get::<Node>(grid).expect("grid").display,
            Display::Grid
        );
        assert!(!displayed(app.world(), hidden));
    }

    #[test]
    fn death_hides_hud_until_both_death_and_cutscene_are_over() {
        let mut app = hud_app();
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Playing);
        app.update();
        assert!(!hud_line::<RescuePanel>(&mut app).1);

        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Dead);
        app.update();
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Off);
        app.update();
        assert!(!hud_line::<RescuePanel>(&mut app).1, "still dead");

        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Running);
        app.update();
        assert!(hud_line::<RescuePanel>(&mut app).1, "both overlays ended");

        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Playing);
        app.update();
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Dead);
        app.update();
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Running);
        app.update();
        assert!(!hud_line::<RescuePanel>(&mut app).1, "scene still playing");
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Off);
        app.update();
        assert!(hud_line::<RescuePanel>(&mut app).1, "scene ended");
    }

    /// Whether the Harmont map shows, read straight from its own visibility.
    fn map_open(app: &mut App) -> bool {
        let world = app.world_mut();
        let mut maps = world.query_filtered::<&Visibility, With<map::MapOverlay>>();
        maps.single(world)
            .is_ok_and(|shown| *shown != Visibility::Hidden)
    }

    /// Where the map's view looks: a share of the whole sheet.
    fn map_view_state(app: &App) -> map_view::MapView {
        *app.world().resource::<map_view::MapView>()
    }

    /// A fresh press of `key` as the frame's only new one: nothing here clears
    /// `ButtonInput` between frames as `keyboard_input_system` does.
    fn press_key(app: &mut App, key: KeyCode) {
        let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keys.release(key);
        keys.clear();
        keys.press(key);
    }

    #[test]
    fn the_open_map_is_what_takes_the_controls_hint() {
        assert!(
            controls_hint_shows(false),
            "the hint shows with the map closed"
        );
        assert!(
            !controls_hint_shows(true),
            "the map's own hint line owns the corner while it is open"
        );
    }

    #[test]
    fn the_map_hides_the_controls_hint_and_gives_it_back() {
        let mut app = hud_app();
        assert!(hud_line::<HudControls>(&mut app).1, "the hint shows");
        // Paused with the map closed: the hint keeps today's place.
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Paused);
        app.update();
        assert!(
            hud_line::<HudControls>(&mut app).1,
            "the pause menu leaves the hint alone"
        );
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Running);
        app.update();
        // A pin and its note, so the map's own writing is there to keep.
        let mut marks = crate::world::MapMarks::default();
        marks.place(Vec2::ZERO, "camp");
        app.insert_resource(marks);
        press_key(&mut app, KeyCode::KeyM);
        app.update();
        assert!(map_open(&mut app), "M opened the map");
        assert!(!hud_line::<HudControls>(&mut app).1, "the map hid the hint");
        assert!(
            shown::<map::MapHint>(&mut app),
            "the map's own hint line stays"
        );
        assert!(pin_notes_shown(&mut app), "a pin's own note stays");
        // Closing it gives the hint back in the same frame.
        press_key(&mut app, KeyCode::KeyM);
        app.update();
        assert!(!map_open(&mut app), "M closed the map");
        assert!(hud_line::<HudControls>(&mut app).1, "the hint came back");
        // A cut scene closes the map and takes the HUD whole; the hint comes
        // back with the HUD, and for the HUD's reason, not the map's.
        press_key(&mut app, KeyCode::KeyM);
        app.update();
        assert!(map_open(&mut app), "M opened the map again");
        // The game clears `just_pressed` every frame (`PreUpdate`); this app has no
        // input plugin, so left latched it would toggle the map again once the
        // scene's frames let `toggle_map` run.
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .clear();
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Playing);
        app.update();
        assert!(!map_open(&mut app), "the scene closed the map");
        assert!(
            !hud_line::<HudControls>(&mut app).1,
            "the HUD is the scene's"
        );
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Off);
        app.update();
        assert!(hud_line::<HudControls>(&mut app).1, "the hint returns");
        assert!(!map_open(&mut app), "and the map stays closed");
    }

    #[test]
    fn a_cut_scene_takes_the_map_arrows_and_the_m_press_that_begins_it() {
        // The frame a scene begins is the frame its own `PreUpdate` swallow
        // (`story::cutscene::swallow_input`) misses: it still sees
        // `CutScene::Off`. `StateTransition` then runs
        // `OnEnter(CutScene::Playing)` -> `map::close_map`, and `Update`'s
        // toggle must not put the map back nor let a held arrow slide it.
        // This app has the real `UiPlugin` and no `swallow_input` at all,
        // which is that frame at its worst.
        let mut app = hud_app();
        app.insert_resource(map_view::MapView {
            zoom: 2.0,
            center: Vec2::splat(0.5),
        });
        let start = map_view_state(&app);
        press_key(&mut app, KeyCode::ArrowRight);
        press_key(&mut app, KeyCode::KeyM);
        app.update();
        assert!(map_open(&mut app), "M opened the map");
        let rested = map_view_state(&app);
        assert_ne!(
            rested, start,
            "the opening frame slides the held arrow's view"
        );

        // The scene begins while M is pressed and the arrow is held.
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Playing);
        press_key(&mut app, KeyCode::KeyM);
        app.update();
        assert!(
            !map_open(&mut app),
            "the scene closed the map, and its first frame's M did not reopen it"
        );
        assert_eq!(
            map_view_state(&app),
            rested,
            "nor did the held arrow slide it while the scene opened"
        );

        // Frames on inside the scene: M stays down, the arrow slides nothing.
        for frame in 0..3 {
            press_key(&mut app, KeyCode::KeyM);
            app.update();
            assert!(
                !map_open(&mut app),
                "M stays down during the scene, frame {frame}"
            );
            assert_eq!(
                map_view_state(&app),
                rested,
                "and nothing slides, frame {frame}"
            );
        }

        // Pausing inside the scene and resuming it is the frame the shipped
        // game really leaves open: the scene's own `PreUpdate` swallow does not
        // run while paused, and on the frame the phase returns to `Running` it
        // has still not run, so an M pressed then reaches `Update`.
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Paused);
        app.update();
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Running);
        press_key(&mut app, KeyCode::KeyM);
        app.update();
        assert!(
            !map_open(&mut app),
            "the resume frame's M does not reopen the map either"
        );
        assert_eq!(map_view_state(&app), rested, "and the arrow slides nothing");

        // The scene ends: the map is the player's again, arrow and all.
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Off);
        press_key(&mut app, KeyCode::KeyM);
        app.update();
        assert!(
            map_open(&mut app),
            "the map opens again once the scene ends"
        );
        assert!(
            map_view_state(&app).center.x > rested.center.x,
            "and the held arrow slides it again, from {rested:?} to {:?}",
            map_view_state(&app)
        );
    }

    #[test]
    // Taking an artifact names it on the HUD for a moment.
    fn a_taken_artifact_is_named_for_a_moment() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Collected>()
            .add_message::<PickupRefused>()
            .add_message::<Laid>()
            .add_message::<Thrown>()
            .add_message::<ThrowRefused>()
            .add_message::<Unloaded>()
            .add_message::<Retrieved>()
            .add_message::<LockerFull>()
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                250,
            )))
            .add_systems(Startup, spawn_hud)
            .add_systems(Update, show_taken_notice);
        app.update();
        let row = &crate::zone::artifacts::ARTIFACTS[0];
        app.world_mut().write_message(Collected {
            hoard: Hoard::Artifact,
            id: 0,
            at: Vec3::ZERO,
        });
        app.update();
        let world = app.world_mut();
        let (line, visibility) = world
            .query_filtered::<(&Text, &Visibility), With<HudTaken>>()
            .single(world)
            .expect("one taken line in the HUD");
        let title = text::ARTIFACT_COPY[row.kind.index()].title;
        assert_eq!(line.0, text::artifact_taken(title));
        assert_eq!(*visibility, Visibility::Inherited);
        // Virtual time steps at most 0.25 s a frame: 16 frames are 4 s.
        for _ in 0..16 {
            app.update();
        }
        let world = app.world_mut();
        let visibility = world
            .query_filtered::<&Visibility, With<HudTaken>>()
            .single(world)
            .expect("one taken line in the HUD");
        assert_eq!(*visibility, Visibility::Hidden, "gone after a few seconds");
    }

    /// The HUD's taken line after `write` sends its messages, one frame.
    fn taken_line(write: impl FnOnce(&mut World)) -> String {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_message::<Collected>()
            .add_message::<PickupRefused>()
            .add_message::<Laid>()
            .add_message::<Thrown>()
            .add_message::<ThrowRefused>()
            .add_message::<Unloaded>()
            .add_message::<Retrieved>()
            .add_message::<LockerFull>()
            .add_systems(Startup, spawn_hud)
            .add_systems(Update, show_taken_notice);
        app.update();
        write(app.world_mut());
        app.update();
        let world = app.world_mut();
        world
            .query_filtered::<&Text, With<HudTaken>>()
            .single(world)
            .expect("one taken line in the HUD")
            .0
            .clone()
    }

    #[test]
    // An unload that stops at the cap says what went in and that the stash is
    // full, in the one line; a full locker alone says only the latter.
    fn a_full_stash_line_keeps_the_stashed_line() {
        let item = Collectible {
            hoard: Hoard::Artifact,
            id: 0,
        };
        let title = item_title(item).expect("a title");
        let both = taken_line(|world| {
            world.write_message(Unloaded(vec![item]));
            world.write_message(LockerFull);
        });
        assert_eq!(both, text::things_stashed(&[title], true));
        assert!(both.starts_with("Stashed: ") && both.contains(text::STASH_FULL));
        let alone = taken_line(|world| {
            world.write_message(LockerFull);
        });
        assert_eq!(alone, text::STASH_FULL);
        let unloaded = taken_line(|world| {
            world.write_message(Unloaded(vec![item]));
        });
        assert_eq!(unloaded, text::things_stashed(&[title], false));
    }

    #[test]
    fn the_pause_menu_is_laid_out_as_ui() {
        let mut world = World::new();
        RunSystemOnce::run_system_once(&mut world, pause::spawn_pause_menu)
            .expect("the pause menu spawns");
        let mut roots = world.query_filtered::<Has<Node>, With<PauseMenuRoot>>();
        let rooted = roots.iter(&world).collect::<Vec<_>>();
        // A UI node under a non-UI parent is never laid out: no PAUSED, no hints.
        assert_eq!(rooted, [true]);
    }

    #[test]
    fn hud_displays_frames_per_second_from_real_frame_time() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, FrameTimeDiagnosticsPlugin::new(20)))
            .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(
                40,
            )))
            .add_systems(Startup, spawn_hud)
            .add_systems(Update, update_fps);
        for _ in 0..4 {
            app.update();
        }
        let world = app.world_mut();
        let line = world
            .query_filtered::<&Text, With<HudFps>>()
            .single(world)
            .expect("one FPS counter in the HUD");
        assert_eq!(line.0, "FPS: 25");
    }

    #[test]
    fn hud_shows_the_stalkers_position_under_the_frame_rate() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_systems(Startup, spawn_hud)
            .add_systems(Update, update_hud_position);
        app.world_mut()
            .spawn((Player::default(), Transform::from_xyz(703.24, 12.06, -45.0)));
        app.update();
        let world = app.world_mut();
        let line = world
            .query_filtered::<&Text, With<HudPosition>>()
            .single(world)
            .expect("one position line in the HUD");
        assert_eq!(line.0, "X: 703.2 Y: 12.1 Z: -45.0");
    }

    #[test]
    fn nearest_artifact_only_selects_the_closest_exhibit_in_range() {
        let mut world = World::new();
        for (index, at) in [
            (3, Vec2::new(1.0, 0.0)),
            (7, Vec2::new(2.5, 0.0)),
            (9, Vec2::new(8.0, 0.0)),
        ] {
            world.spawn((
                ArtifactDisplay { index },
                GlobalTransform::from_xyz(at.x, 0.0, at.y),
            ));
        }
        let mut query = world.query::<(&ArtifactDisplay, &GlobalTransform)>();
        assert_eq!(
            nearest_artifact(Vec2::new(2.1, 0.0), query.iter(&world)),
            Some(7)
        );
        assert_eq!(
            nearest_artifact(Vec2::new(20.0, 0.0), query.iter(&world)),
            None
        );
    }

    #[test]
    fn artifact_readout_tracks_proximity_and_hides_while_paused() {
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .init_state::<AppState>()
            .add_sub_state::<InGamePhase>()
            .add_systems(Update, update_artifact_readout);
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::InGame);
        app.update();
        app.update();

        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::from_xyz(0.0, 0.0, 0.0)))
            .id();
        app.world_mut().spawn((
            ArtifactDisplay { index: 1 },
            GlobalTransform::from_xyz(2.0, 0.0, 0.0),
        ));
        let readout = app
            .world_mut()
            .spawn((ArtifactReadout, Visibility::Hidden))
            .id();
        let title = app
            .world_mut()
            .spawn((ArtifactReadoutTitle, Text::default()))
            .id();
        let description = app
            .world_mut()
            .spawn((ArtifactReadoutDescription, Text::default()))
            .id();
        app.update();

        assert_eq!(
            app.world().get::<Visibility>(readout),
            Some(&Visibility::Inherited)
        );
        assert_eq!(
            app.world().get::<Text>(title).expect("title").0,
            text::ARTIFACT_COPY[1].title
        );
        assert_eq!(
            app.world().get::<Text>(description).expect("description").0,
            text::ARTIFACT_COPY[1].description
        );

        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = Vec3::X * 20.0;
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(readout),
            Some(&Visibility::Hidden)
        );

        app.world_mut()
            .get_mut::<Transform>(player)
            .expect("player")
            .translation = Vec3::ZERO;
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(readout),
            Some(&Visibility::Inherited)
        );
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Paused);
        app.update();
        app.update();
        assert_eq!(
            app.world().get::<Visibility>(readout),
            Some(&Visibility::Hidden)
        );
    }

    /// A walking stalker at the origin, grounded, with the prompt line and the
    /// controls hint the system writes; no car, no chapter, hands empty.
    fn prompt_app() -> App {
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .init_state::<AppState>()
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .init_resource::<AudioMode>()
            .init_resource::<crate::zone::inventory::Inventory>()
            .init_resource::<locker::Stored>()
            .add_systems(Update, update_vehicle_prompt);
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::InGame);
        app.update();
        app.update();
        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::IDENTITY))
            .id();
        app.world_mut()
            .get_mut::<Locomotion>(player)
            .expect("player locomotion")
            .grounded = true;
        app.world_mut().spawn((VehiclePrompt, Text::default()));
        app.world_mut().spawn((
            HudControls {
                driving: false,
                muted: false,
                walking: false,
            },
            Text::default(),
        ));
        app
    }

    /// The prompt line after one frame with the stalker `distance` m from a
    /// locker at (10, 0, 0).
    fn prompt_at(app: &mut App, distance: f32) -> String {
        let mut stalker = app
            .world_mut()
            .query_filtered::<&mut Transform, With<Player>>();
        stalker
            .single_mut(app.world_mut())
            .expect("one stalker")
            .translation = Vec3::X * (10.0 - distance);
        app.update();
        let world = app.world_mut();
        world
            .query_filtered::<&Text, With<VehiclePrompt>>()
            .single(world)
            .expect("one prompt line")
            .0
            .clone()
    }

    fn carried_thing() -> Collectible {
        Collectible {
            hoard: Hoard::Artifact,
            id: 0,
        }
    }

    #[test]
    // A few steps from the locker the prompt line tells what F will do there,
    // by what is true now; in reach it is F's own prompt; farther, and with
    // nothing to do either way, it is blank.
    fn the_locker_tip_tells_what_f_will_do_a_few_steps_off() {
        let mut app = prompt_app();
        app.world_mut()
            .spawn((locker::Locker, GlobalTransform::from_xyz(10.0, 0.0, 0.0)));
        assert_eq!(prompt_at(&mut app, 3.0), "", "nothing carried or stored");

        let thing = carried_thing();
        app.world_mut()
            .resource_mut::<crate::zone::inventory::Inventory>()
            .take(thing, true)
            .expect("room to carry");
        assert_eq!(prompt_at(&mut app, 3.0), text::HUD_STASH_TIP);
        assert_eq!(prompt_at(&mut app, locker::TIP_RANGE), text::HUD_STASH_TIP);
        assert_eq!(prompt_at(&mut app, locker::TIP_RANGE + 0.5), "");
        assert_eq!(prompt_at(&mut app, 1.5), text::HUD_STASH, "in reach");

        app.world_mut()
            .resource_mut::<crate::zone::inventory::Inventory>()
            .put_down(thing);
        *app.world_mut().resource_mut::<locker::Stored>() = [thing].into_iter().collect();
        assert_eq!(prompt_at(&mut app, 3.0), text::HUD_RETRIEVE_TIP);
        assert_eq!(prompt_at(&mut app, 1.5), text::HUD_RETRIEVE, "in reach");
    }

    #[test]
    // The tip is for a stalker walking about: not while a cut scene has the
    // screen, the game is paused, or in the air; a table's readout (its own
    // panel at the top of the screen) does not hide it.
    fn the_locker_tip_yields_to_cut_scenes_pauses_and_jumps_not_to_readouts() {
        let mut app = prompt_app();
        app.world_mut()
            .spawn((locker::Locker, GlobalTransform::from_xyz(10.0, 0.0, 0.0)));
        app.world_mut()
            .resource_mut::<crate::zone::inventory::Inventory>()
            .take(carried_thing(), true)
            .expect("room to carry");
        assert_eq!(prompt_at(&mut app, 3.0), text::HUD_STASH_TIP);

        // A table 2 m from the stalker, inside the readout's range: both show.
        let table = app
            .world_mut()
            .spawn((
                ArtifactDisplay { index: 0 },
                GlobalTransform::from_xyz(9.0, 0.0, 0.0),
            ))
            .id();
        assert_eq!(prompt_at(&mut app, 3.0), text::HUD_STASH_TIP);
        app.world_mut().despawn(table);

        let mut motion = app
            .world_mut()
            .query_filtered::<&mut Locomotion, With<Player>>();
        motion
            .single_mut(app.world_mut())
            .expect("one stalker")
            .grounded = false;
        assert_eq!(prompt_at(&mut app, 3.0), "", "in the air");
        motion
            .single_mut(app.world_mut())
            .expect("one stalker")
            .grounded = true;

        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Playing);
        app.update();
        assert_eq!(prompt_at(&mut app, 3.0), "", "a cut scene");
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Off);
        app.update();
        assert_eq!(prompt_at(&mut app, 3.0), text::HUD_STASH_TIP);

        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Paused);
        app.update();
        assert_eq!(prompt_at(&mut app, 3.0), "", "paused");
    }
}
