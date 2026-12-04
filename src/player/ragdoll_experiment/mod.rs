//! Native-only isolated avatar laboratory. Nothing in this module is registered
//! for a normal game, even in a binary compiled with experimental-ragdoll.
mod ground;
mod impact;
use super::ragdoll::rig;
mod scene;
#[cfg(target_os = "linux")]
pub(crate) mod timing;

use avian3d::prelude::*;
use bevy::app::AnimationSystems;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use bevy::window::WindowPlugin;

pub(crate) fn run() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins.set(WindowPlugin {
        close_when_requested: false,
        primary_window: Some(Window {
            title: "Roadside Picnic — experimental ragdoll sandbox (no saves)".into(),
            ..default()
        }),
        ..default()
    }))
    .add_plugins(PhysicsPlugins::new(FixedPostUpdate))
    .insert_resource(Time::<Fixed>::from_hz(120.0))
    .insert_resource(SubstepCount(6))
    .init_resource::<scene::Lab>()
    .add_systems(Startup, scene::setup)
    .add_systems(Last, scene::close_window)
    .add_systems(
        Update,
        (scene::input, scene::control, scene::presentation).chain(),
    )
    .add_systems(FixedUpdate, scene::advance_fixture)
    .add_systems(
        FixedPostUpdate,
        scene::sample_physics.after(PhysicsSystems::Last),
    )
    .add_systems(
        PostUpdate,
        scene::pose
            .after(AnimationSystems)
            .before(TransformSystems::Propagate),
    );
    ground::install(&mut app);
    #[cfg(target_os = "linux")]
    timing::install(&mut app);
    app.run();
}
