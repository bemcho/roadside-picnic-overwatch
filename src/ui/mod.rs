//! UI: HUD and menus.
//!
//! All player-facing text lives in [`text`] as localization-ready constants —
//! never hardcode display strings in systems.

mod curtain;
mod death;
mod inventory;
mod locator;
mod map;
mod map_pins;
mod map_view;
pub(crate) use inventory::{Chosen, thing_to_throw};
pub(crate) use map::map_is_open;
mod saves;
mod splash;
pub mod text;
mod tooltip;

use bevy::diagnostic::{Diagnostic, DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::ui::UiSystems;

use crate::audio::AudioMode;
use crate::player::{
    Locomotion, OrbitCamera, Player,
    vehicle::{Driving, Seat},
};
use crate::save::ProgressSaved;
use crate::states::{AppState, CutScene, InGamePhase};
use crate::world::{ArtifactDisplay, Errand, MapMarks, RescueMenu, Sky, Weather, WorldClock};
use crate::zone::artifacts::ARTIFACTS;
use crate::zone::collect::{Collected, Collectible, Hoard, PickupRefused};
use crate::zone::dropped::Laid;
use crate::zone::locker::{LockerFull, Retrieved, Unloaded};
use crate::zone::stash::STASHES;
use crate::zone::thrown::{ThrowRefused, Thrown};
use crate::zone::{AnomalyKind, NutPouch, PouchAction, PouchChanged, Stranded, ZoneRun};

const ARTIFACT_READ_RANGE: f32 = 3.2;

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
struct HudControls;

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
struct PauseMenuRoot;

/// A UI root's layout mode before the death splash took the screen.
#[derive(Component)]
struct BeforeDeathDisplay(Display);

impl Plugin for UiPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            splash::SplashPlugin,
            saves::SavesPlugin,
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
        // Before the game reads the wheel, clicks and keys the open map takes.
        .add_systems(
            PreUpdate,
            map_pins::map_input
                .after(InputSystems)
                .run_if(in_state(InGamePhase::Running)),
        )
        .add_systems(
            Update,
            (
                map::toggle_map,
                map::update_map,
                map::cover_sites,
                map::pencil_found,
                map::fly_map_birds,
                map_view::apply_view,
                map_pins::draw_pins,
            )
                .chain()
                .run_if(in_state(InGamePhase::Running)),
        )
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
                update_vehicle_prompt,
                update_rescue_panel,
                update_artifact_readout,
                update_free_camera_banner,
                show_saved_notice,
                show_taken_notice,
                show_pouch.run_if(resource_exists::<NutPouch>),
                tooltip::update_tooltip,
                locator::update_locator,
            )
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            PostUpdate,
            hide_other_ui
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
        .add_systems(OnEnter(CutScene::Playing), (hide_hud, map::close_map))
        .add_systems(OnExit(CutScene::Playing), show_hud)
        .add_systems(OnEnter(InGamePhase::Paused), spawn_pause_menu)
        .add_systems(OnExit(InGamePhase::Paused), despawn_pause_menu);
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
            HudControls,
            Text::new(text::HUD_CONTROLS_HINT),
            TextFont {
                font_size: FontSize::Px(16.0),
                ..default()
            },
            TextColor(Color::srgb(0.7, 0.7, 0.65)),
            Node {
                position_type: PositionType::Absolute,
                bottom: Val::Px(12.0),
                left: Val::Px(12.0),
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
            HudSaved::default(),
            Text::new(text::PROGRESS_SAVED),
            Visibility::Hidden,
            TextFont {
                font_size: FontSize::Px(18.0),
                ..default()
            },
            TextColor(Color::srgb(0.85, 0.85, 0.8)),
            TextShadow {
                offset: Vec2::splat(1.0),
                ..default()
            },
            TextLayout::justify(Justify::Center),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                bottom: Val::Px(64.0),
                ..default()
            },
        ));

        hud.spawn((
            HudTaken::default(),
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
            TextLayout::justify(Justify::Center),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                bottom: Val::Px(90.0),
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
            VehiclePrompt,
            Text::default(),
            TextFont {
                font_size: FontSize::Px(22.0),
                ..default()
            },
            TextColor(Color::srgb(0.97, 0.9, 0.66)),
            TextLayout::justify(Justify::Center),
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                bottom: Val::Percent(14.0),
                ..default()
            },
        ));

        hud.spawn((
            RescuePanel,
            Text::default(),
            TextFont {
                font_size: FontSize::Px(20.0),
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
                bottom: Val::Percent(19.0),
                ..default()
            },
        ));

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

fn update_vehicle_prompt(
    phase: Res<State<InGamePhase>>,
    audio: Res<AudioMode>,
    player: Query<(&Transform, &Locomotion, Option<&Driving>), With<Player>>,
    (seats, stranded): (Query<(&Transform, &Seat)>, Query<&Stranded>),
    mut prompts: Query<&mut Text, (With<VehiclePrompt>, Without<HudControls>)>,
    mut controls: Query<&mut Text, With<HudControls>>,
) {
    let (Ok((feet, locomotion, driving)), Ok(mut prompt), Ok(mut controls)) =
        (player.single(), prompts.single_mut(), controls.single_mut())
    else {
        return;
    };
    let warning = driving
        .and_then(|driving| stranded.get(driving.0).ok())
        .map(|stranded| stranded_warning(stranded.0));
    let driving = driving.is_some();
    let hint = if *phase.get() == InGamePhase::Paused {
        ""
    } else if let Some(warning) = warning {
        warning
    } else if driving {
        text::HUD_EXIT_VEHICLE
    } else if seats
        .iter()
        .any(|(at, seat)| seat.can_enter(locomotion, at, feet.translation))
    {
        text::HUD_ENTER_VEHICLE
    } else {
        ""
    };
    let controls_hint = match (driving, *audio == AudioMode::Muted) {
        (false, false) => text::HUD_CONTROLS_HINT,
        (false, true) => text::HUD_CONTROLS_MUTED,
        (true, false) => text::HUD_DRIVER_CONTROLS,
        (true, true) => text::HUD_DRIVER_MUTED,
    };
    if prompt.0 != hint {
        prompt.0 = hint.to_owned();
    }
    if controls.0 != controls_hint {
        controls.0 = controls_hint.to_owned();
    }
}

/// What the HUD shouts at a crew a wreck has stranded aboard.
fn stranded_warning(kind: AnomalyKind) -> &'static str {
    match kind {
        AnomalyKind::HeatPatch => text::HUD_STUCK_ON_HEAT,
        _ => text::HUD_SUNK_IN_JELLY,
    }
}

fn show_saved_notice(
    time: Res<Time>,
    mut saves: MessageReader<ProgressSaved>,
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
    cameras: Query<&OrbitCamera>,
    mut banner: Single<&mut Visibility, With<HudFreeCamera>>,
) {
    let roaming = cameras.single().is_ok_and(OrbitCamera::roaming);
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

fn spawn_pause_menu(mut commands: Commands) {
    let root = commands
        .spawn((
            PauseMenuRoot,
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
        ))
        .id();

    commands.entity(root).with_children(|menu| {
        // Dimmed full-screen backdrop.
        menu.spawn((
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(0.0),
                left: Val::Px(0.0),
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.45)),
        ));

        // Centered "PAUSED" label.
        menu.spawn((
            Text::new(text::PAUSE_TITLE),
            TextLayout::justify(Justify::Center),
            TextFont {
                font_size: FontSize::Px(40.0),
                ..default()
            },
            TextColor(Color::srgb(0.9, 0.9, 0.85)),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(45.0),
                left: Val::Percent(0.0),
                width: Val::Percent(100.0),
                ..default()
            },
        ));

        // Below it: resume hint.
        menu.spawn((
            Text::new(text::PAUSE_HINT),
            TextLayout::justify(Justify::Center),
            TextFont {
                font_size: FontSize::Px(18.0),
                ..default()
            },
            TextColor(Color::srgb(0.7, 0.7, 0.65)),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Percent(52.0),
                left: Val::Percent(0.0),
                width: Val::Percent(100.0),
                ..default()
            },
        ));
    });
}

fn despawn_pause_menu(mut commands: Commands, roots: Query<Entity, With<PauseMenuRoot>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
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
        .init_resource::<ButtonInput<KeyCode>>()
        .init_resource::<ButtonInput<MouseButton>>()
        // The open map takes the wheel, the pointer's motion and typed notes.
        .init_resource::<bevy::input::mouse::AccumulatedMouseScroll>()
        .init_resource::<bevy::input::mouse::AccumulatedMouseMotion>()
        .add_message::<bevy::input::keyboard::KeyboardInput>()
        .add_message::<bevy::input::mouse::MouseButtonInput>()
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
        .add_message::<ProgressSaved>()
        .add_message::<Collected>()
        .add_message::<crate::zone::collect::PickupRefused>()
        .add_message::<Laid>()
        .add_message::<Thrown>()
        .add_message::<ThrowRefused>()
        .add_message::<Unloaded>()
        .add_message::<Retrieved>()
        .add_message::<LockerFull>()
        .configure_sets(
            PostUpdate,
            (UiSystems::Prepare, UiSystems::Layout, UiSystems::PostLayout).chain(),
        )
        .add_systems(
            PostUpdate,
            update_clipping_system.in_set(UiSystems::PostLayout),
        )
        .add_plugins(UiPlugin);

        let player = app
            .world_mut()
            .spawn((Player::default(), Transform::IDENTITY))
            .id();
        app.world_mut()
            .get_mut::<Locomotion>(player)
            .expect("player locomotion")
            .grounded = true;
        app.world_mut().spawn((Seat::CAR, Transform::IDENTITY));
        app.world_mut().spawn((
            PlayerCamera,
            Camera::default(),
            Transform::IDENTITY,
            GlobalTransform::IDENTITY,
        ));
        app.world_mut().spawn((Window::default(), PrimaryWindow));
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
        assert!(hud_line::<HudControls>(&mut app).1);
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
        RunSystemOnce::run_system_once(&mut world, spawn_pause_menu)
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
}
