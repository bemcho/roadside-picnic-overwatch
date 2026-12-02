//! An opt-in, windowless GPU capture of the actual hangar poster and exhibits.

use std::path::Path;
use std::time::{Duration, Instant};

use bevy::asset::{AssetPlugin, RenderAssetUsages};
use bevy::audio::AudioPlugin;
use bevy::camera::{Exposure, Hdr, RenderTarget, ShadowLodOrigin};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::ecs::system::RunSystemOnce;
use bevy::gltf::GltfMaterial;
use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy::render::render_resource::{PollType, TextureFormat};
use bevy::render::renderer::RenderDevice;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;

use crate::assets;

fn frame(app: &mut App) {
    app.update();
    app.world()
        .resource::<RenderDevice>()
        .wgpu_device()
        .poll(PollType::Wait {
            submission_index: None,
            timeout: None,
        })
        .expect("render the preview frame");
}

fn capture(app: &mut App, target: Handle<Image>, path: &'static Path) {
    std::fs::create_dir_all(path.parent().unwrap()).expect("capture directory");
    if path.exists() {
        std::fs::remove_file(path).expect("remove the previous capture");
    }
    app.world_mut()
        .spawn(Screenshot::image(target))
        .observe(save_to_disk(path));
    let deadline = Instant::now() + Duration::from_secs(30);
    while !path.exists() {
        frame(app);
        assert!(Instant::now() < deadline, "poster screenshot was not saved");
    }
}

#[test]
#[ignore = "manual GPU capture: writes target/poster-visual/"]
fn capture_hangar_poster_without_a_window() {
    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(AssetPlugin {
                file_path: concat!(env!("CARGO_MANIFEST_DIR"), "/assets").into(),
                ..default()
            })
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .set(RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..default()
            })
            .disable::<WinitPlugin>()
            .disable::<AudioPlugin>(),
    )
    .add_systems(
        Update,
        crate::world::terrain_material::mipmap_filtered_textures,
    );
    app.finish();
    app.cleanup();

    let server = app.world().resource::<AssetServer>().clone();
    let shell: Handle<WorldAsset> =
        server.load(GltfAssetLabel::Scene(0).from_asset(assets::BASE_HANGAR));
    let poster = assets::load_hangar_poster(&server);
    let (_, golden_material) = assets::load_single_primitive(&server, assets::ARTIFACT_PREVIEWS[1]);
    let hall = app
        .world_mut()
        .spawn((Transform::IDENTITY, Visibility::default()))
        .id();
    app.world_mut().spawn((
        WorldAssetRoot(shell.clone()),
        Transform::from_xyz(0.0, -super::FLOOR_DATUM * super::MODEL_SCALE, 0.0)
            .with_scale(Vec3::splat(super::MODEL_SCALE)),
        ChildOf(hall),
    ));
    app.world_mut()
        .run_system_once(
            move |mut commands: Commands,
                  server: Res<AssetServer>,
                  mut meshes: ResMut<Assets<Mesh>>,
                  mut materials: ResMut<Assets<StandardMaterial>>,
                  mut images: ResMut<Assets<Image>>| {
                super::props::spawn_hangar_props(
                    &mut commands,
                    hall,
                    &server,
                    &mut meshes,
                    &mut materials,
                );
                super::spawn_hall_probe(&mut commands, hall, &mut images);
                super::spawn_lamps(&mut commands, hall, &mut meshes, &mut materials);
            },
        )
        .expect("spawn the real hangar props and lights");

    let mut target = Image::new_target_texture(1920, 1080, TextureFormat::Rgba8UnormSrgb, None);
    target.asset_usage = RenderAssetUsages::RENDER_WORLD;
    let target = app.world_mut().resource_mut::<Assets<Image>>().add(target);
    let camera = app
        .world_mut()
        .spawn((
            Camera3d::default(),
            RenderTarget::Image(target.clone().into()),
            Hdr,
            ShadowLodOrigin,
            Exposure { ev100: 13.0 },
            Tonemapping::AcesFitted,
            Transform::from_xyz(-6.0, 3.37, -11.07)
                .looking_at(Vec3::new(-6.0, 1.6, -16.8), Vec3::Y),
        ))
        .id();

    let deadline = Instant::now() + Duration::from_secs(120);
    loop {
        frame(&mut app);
        assert!(
            !server.load_state(poster.id()).is_failed()
                && !server.load_state(shell.id()).is_failed(),
            "poster or hangar asset failed to load"
        );
        if server.is_loaded_with_dependencies(shell.id())
            && server.is_loaded(poster.id())
            && app
                .world()
                .resource::<Assets<GltfMaterial>>()
                .get(&golden_material)
                .is_some()
        {
            break;
        }
        assert!(Instant::now() < deadline, "hangar assets took too long");
        std::thread::sleep(Duration::from_millis(50));
    }

    app.world_mut()
        .run_system_once(
            move |mut commands: Commands,
                  server: Res<AssetServer>,
                  paints: Res<Assets<GltfMaterial>>,
                  mut meshes: ResMut<Assets<Mesh>>,
                  mut materials: ResMut<Assets<StandardMaterial>>| {
                super::artifacts::spawn_artifact_showcase(
                    &mut commands,
                    hall,
                    &server,
                    &paints,
                    &mut meshes,
                    &mut materials,
                );
            },
        )
        .expect("spawn the real exhibit rows");
    let nearest: Handle<WorldAsset> =
        server.load(GltfAssetLabel::Scene(0).from_asset(assets::ARTIFACT_PREVIEWS[0]));
    let deadline = Instant::now() + Duration::from_secs(120);
    while !server.is_loaded_with_dependencies(nearest.id()) {
        frame(&mut app);
        assert!(
            !server.load_state(nearest.id()).is_failed() && Instant::now() < deadline,
            "the nearest exhibit failed to load"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    for _ in 0..10 {
        frame(&mut app);
    }

    capture(
        &mut app,
        target.clone(),
        Path::new("target/poster-visual/hangar-poster.png"),
    );
    *app.world_mut().get_mut::<Transform>(camera).unwrap() =
        Transform::from_xyz(-2.5, 6.5, -4.5).looking_at(Vec3::new(-6.0, 2.0, -16.3), Vec3::Y);
    for _ in 0..5 {
        frame(&mut app);
    }
    capture(
        &mut app,
        target,
        Path::new("target/poster-visual/hangar-context.png"),
    );
}
