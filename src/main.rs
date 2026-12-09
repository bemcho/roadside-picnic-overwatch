//! Roadside-Picnic — a sci-fi game set in the Zone.
//!
//! See `CLAUDE.md` for architecture conventions.

mod assets;
mod audio;
#[cfg(not(target_arch = "wasm32"))]
mod collider_dump;
#[cfg(test)]
mod dump;
#[cfg(not(target_arch = "wasm32"))]
mod frame_trace;
mod launch;
mod player;
#[cfg(not(target_arch = "wasm32"))]
mod playtest_aid;
mod render;
mod save;
mod states;
mod story;
mod surface;
mod ui;
mod world;
mod zone;

use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::settings::{MemoryHints, WgpuFeatures, WgpuSettings};
use bevy::window::WindowPlugin;
#[cfg(not(target_arch = "wasm32"))]
use gt_playtest::AgentPlaytestPlugin;

use assets::gpu_scans::GpuScansPlugin;
#[cfg(not(target_arch = "wasm32"))]
use assets::ram_source::{RamSourcePlugin, register_ram_source};
use assets::{PreloadedAssets, preload_game_assets};
use launch::LaunchOptions;
use player::PlayerPlugin;
use save::SavePlugin;
use states::{
    AppState, CutScene, Expedition, InGamePhase, InventoryView, SaveMenu, SplashPhase, toggle_pause,
};
use story::StoryPlugin;
use ui::UiPlugin;
use world::WorldPlugin;
use zone::ZonePlugin;

fn main() -> AppExit {
    // A separate launch path; never install stock gameplay or saves in the
    // sandbox. Reject an unsupported explicit flag rather than starting a save.
    if std::env::args()
        .skip(1)
        .any(|arg| arg == "--experimental-ragdoll")
    {
        #[cfg(all(feature = "experimental-ragdoll", not(target_arch = "wasm32")))]
        {
            player::ragdoll_experiment::run();
            return AppExit::Success;
        }
        #[cfg(not(all(feature = "experimental-ragdoll", not(target_arch = "wasm32"))))]
        {
            eprintln!("--experimental-ragdoll requires native --features experimental-ragdoll");
            std::process::exit(2);
        }
    }
    let mut app = App::new();
    // Asset sources are built with `AssetPlugin`, so the RAM source comes first.
    #[cfg(not(target_arch = "wasm32"))]
    register_ram_source(&mut app, "assets");
    // wgpu's default 256 MiB memory blocks left ~1.2 GB of a 6 GB card
    // reserved but unused, and a dropped scan freed nothing while its block
    // held anything else. Its smallest (`MemoryUsage`: 8-64 MiB, host 4-32)
    // made 5 of 8 runs crawl at ~620 ms a frame with the GPU idle: the paced
    // 8-12 MB uploads kept allocating and freeing host staging blocks. 32-128
    // MiB (host 16-64) ran 5 of 5 at speed, ~0.1 GB above `MemoryUsage`
    // (measured on the RTX 2060, 2026-12-01).
    let render = RenderPlugin {
        render_creation: WgpuSettings {
            memory_hints: MemoryHints::Manual {
                suballocated_device_memory_block_size: (32 << 20)..(128 << 20),
            },
            // The GPU governor reads only the passes' timestamps; without this
            // `RenderDiagnosticsPlugin` would also count every pass's shader
            // invocations, each frame, for nobody.
            disabled_features: Some(WgpuFeatures::PIPELINE_STATISTICS_QUERY),
            ..default()
        }
        .into(),
        ..default()
    };
    // The window the player kept (`settings.txt`, `--settings FILE`): today's
    // 1280x720 windowed, vsync on, when nothing is stored.
    let window = WindowPlugin {
        primary_window: Some(gt_settings::startup_window(
            save::slots::GAME_ID,
            Window::default(),
        )),
        ..default()
    };
    app.add_plugins(DefaultPlugins.set(render).set(window))
        // The settings file, the window, the volumes and the screen, and
        // whether a UI layer holds the keys (its Esc must not resume).
        .add_plugins((ui::settings_plugin(std::env::args()), gt_hud::HudPlugin))
        // Parsed once the log is up, so a bad `--vram` value is reported.
        .insert_resource(LaunchOptions::from_env())
        // After the options: its fallback budget follows `--vram`.
        .add_plugins(GpuScansPlugin)
        // After `DefaultPlugins`: its `finish` edits what `PbrPlugin`'s inserted.
        .add_plugins(render::RenderTuningPlugin)
        .init_state::<AppState>()
        .init_state::<SaveMenu>()
        .add_sub_state::<SplashPhase>()
        .add_sub_state::<InGamePhase>()
        .add_sub_state::<CutScene>()
        .add_sub_state::<Expedition>()
        .add_sub_state::<InventoryView>()
        .init_resource::<PreloadedAssets>()
        .add_systems(
            PreStartup,
            // After the surface detail, which picks the maps it loads.
            preload_game_assets
                .after(assets::configure_gltf_sampler)
                .after(render::choose_surfaces),
        )
        .add_plugins((
            audio::GameAudioPlugin,
            WorldPlugin,
            PlayerPlugin,
            ZonePlugin,
            StoryPlugin,
            UiPlugin,
            SavePlugin,
        ))
        .add_systems(
            Update,
            // The keys are the game's only while no UI layer covers the window:
            // the Esc that closes the settings screen must not also resume.
            toggle_pause
                .run_if(in_state(AppState::InGame))
                .run_if(gt_hud::keys_on_world()),
        );
    #[cfg(not(target_arch = "wasm32"))]
    app.add_plugins((
        RamSourcePlugin,
        player::ragdoll::RagdollCollisionPlugin,
        player::ragdoll::RagdollRecoveryPlugin,
        frame_trace::FrameColumnsPlugin,
        collider_dump::ColliderDumpPlugin,
        playtest_aid::PlaytestAidPlugin,
        // `--agent-playtest`: F12 quits. No ready line: walks wait for the
        // game's own "Entered the Zone".
        AgentPlaytestPlugin {
            ready_line: None,
            ..AgentPlaytestPlugin::from_args(std::env::args(), AppState::InGame)
        },
    ));
    // The cfg of the direct `wgpu` dependency in Cargo.toml (macOS has none).
    #[cfg(any(
        windows,
        target_os = "linux",
        target_os = "android",
        target_os = "freebsd"
    ))]
    app.add_plugins(render::gpu_check());
    #[cfg(all(feature = "experimental-ragdoll", target_os = "linux"))]
    player::ragdoll_experiment::timing::install(&mut app);
    // The app's exit code is the process's: the GPU check's bail-out is an error.
    app.run()
}
