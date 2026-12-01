//! The Zone: anomalies, artifacts, and per-run state.
//!
//! Anomalies (`anomalies.rs`) lie where the novel's would: mostly unseen, each
//! with its own tell (`tells.rs`), found with thrown nuts (`nuts.rs`). The
//! Institute's marked road (`markers.rs`) leads to the Garage (`garage.rs`),
//! where Chapter 1 goes. The rows past the hand-placed ones are the
//! scatter's, baked offline (`scatter.rs`, `bake.rs`). What the Zone leaves
//! of its victims is kept in the save (`remains.rs`). Artifacts are still
//! placeholder geometry.

mod anomalies;
#[cfg(test)]
mod bake;
pub(crate) mod chapter_four;
pub(crate) mod crater_seal;
#[cfg(test)]
mod dump;
pub(crate) mod field;
pub(crate) mod garage;
mod hulls;
pub(crate) mod markers;
mod nuts;
pub(crate) mod remains;
pub(crate) mod scatter;
pub(crate) mod senses;
mod tells;
mod wreck;
mod wreckage;

pub(crate) use anomalies::barring_bald;
pub use anomalies::{Anomaly, AnomalyDischarged, AnomalyKind, Discoveries};
pub(crate) use anomalies::{Cycle, GRINDER_REST, KeepOut, Spared};
#[cfg(test)]
pub(crate) use anomalies::{RAMP_GRINDER_RADIUS, placements};
#[cfg(test)]
pub(crate) use hulls::shove_velocity;
pub(crate) use hulls::{Condition, Fleet, HullKind};
pub(crate) use nuts::{Landing, NutLanded, ThrowNut};
pub(crate) use remains::RemainsLog;
pub(crate) use tells::{Brushes, Drift};
#[cfg(test)]
pub(crate) use wreckage::sample_wreck;
pub(crate) use wreckage::{WreckLog, WreckRecord, kind_from_word, kind_word};

use bevy::prelude::*;

use crate::states::{AppState, InGamePhase};
use crate::world::{Collider, Pillar, Terrain};

pub struct ZonePlugin;

/// Per-run Zone statistics. Shown in the HUD and used for scoring.
#[derive(Resource, Default)]
pub struct ZoneRun {
    pub artifacts_collected: u32,
    pub anomalies_triggered: u32,
}

/// A valuable artifact — the reason stalkers enter the Zone.
#[derive(Component)]
pub struct Artifact;

/// Solid shape of the placeholder artifact sphere.
const ARTIFACT_SHAPE: &[Pillar] = &[Pillar::centered(0.2, 0.4)];

/// Root marker for everything spawned by this plugin's OnEnter.
#[derive(Component)]
pub(crate) struct ZoneRoot;

impl Plugin for ZonePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ZoneRun>()
            .init_resource::<Discoveries>()
            .init_resource::<RemainsLog>()
            .init_resource::<Fleet>()
            .init_resource::<WreckLog>()
            .init_resource::<wreckage::FreshWrecks>()
            .init_resource::<wreckage::WreckShapes>()
            .add_message::<hulls::HullStruck>()
            .add_message::<ThrowNut>()
            .add_message::<NutLanded>()
            .add_message::<AnomalyDischarged>()
            .add_systems(
                OnEnter(AppState::InGame),
                (
                    spawn_zone_objects,
                    chapter_four::spawn_excavator,
                    anomalies::spawn_anomalies,
                    markers::spawn_markers,
                    nuts::prepare_nuts,
                )
                    .chain(),
            )
            .add_systems(OnExit(AppState::InGame), despawn_zone_objects)
            .add_systems(
                Update,
                (
                    anomalies::restore_discoveries,
                    tells::pull_stakes,
                    tells::dress_anomalies,
                    anomalies::cycle_anomalies,
                    anomalies::send_shimmers,
                    tells::drift_shimmers,
                    anomalies::wake_sleepers,
                    hulls::judge_hulls,
                    anomalies::trigger_anomalies,
                    anomalies::throw_shoved,
                    (
                        hulls::strike_hulls,
                        wreckage::wreck_hulls,
                        hulls::tick_stalls,
                    )
                        .chain(),
                    anomalies::heal_on_respawn,
                    anomalies::stop_hearts,
                    nuts::throw_nut,
                    nuts::throw_asked_nuts,
                    nuts::fly_nuts,
                    nuts::spread_slams,
                    anomalies::record_found,
                    tells::stake_found,
                )
                    .chain()
                    .run_if(in_state(InGamePhase::Running)),
            )
            .add_systems(
                Update,
                (
                    tells::flicker_flames,
                    tells::heave_jelly,
                    tells::drift_fluff,
                    tells::reveal_cobwebs,
                    tells::tear_threads.after(tells::reveal_cobwebs),
                    tells::mend_cobwebs,
                    tells::whirl_dust,
                    tells::turn_shadows,
                    tells::crackle_lightning,
                )
                    .run_if(in_state(InGamePhase::Running)),
            )
            // Wrecks keep in step with the fleet and the log in every phase
            // (a load lands while paused or dead), and crumple but while paused.
            .add_systems(
                Update,
                (
                    wreckage::replace_wrecked_car,
                    wreckage::sync_fleet,
                    wreckage::sync_wrecks,
                    wreckage::build_wrecks,
                    wreckage::crumple_wrecks.run_if(not(in_state(InGamePhase::Paused))),
                )
                    .chain()
                    .after(hulls::tick_stalls)
                    .run_if(in_state(AppState::InGame)),
            )
            .add_message::<senses::WildlifeTaken>()
            .add_systems(
                Update,
                senses::feed_on_wildlife
                    .after(anomalies::trigger_anomalies)
                    .run_if(in_state(InGamePhase::Running)),
            );
    }
}

fn spawn_zone_objects(
    mut commands: Commands,
    terrain: Res<Terrain>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let root = commands
        .spawn((ZoneRoot, Transform::default(), Visibility::default()))
        .id();

    let artifact_material = materials.add(StandardMaterial {
        base_color: Color::srgb(0.2, 1.0, 0.6),
        emissive: LinearRgba::rgb(2.0, 6.0, 2.0),
        ..default()
    });

    // Keep the flats' artifacts on the verge of the junction, not in the driving lane.
    for (x, z) in [
        (4.0, 20.0),
        (-7.0, 5.0),
        (0.0, -15.0),
        (-5.0, -4.0),
        (19.0, -3.0),
        (-75.0, -55.0), // bald hill
        (78.0, 44.0),   // quarry floor
    ] {
        let y = terrain.height_at(x, z) + 0.35;
        commands.entity(root).with_children(|zone| {
            zone.spawn((
                Artifact,
                Name::new("artifact"),
                Collider(ARTIFACT_SHAPE),
                Mesh3d(meshes.add(Sphere::new(0.2))),
                MeshMaterial3d(artifact_material.clone()),
                Transform::from_xyz(x, y, z),
            ));
        });
    }
}

fn despawn_zone_objects(mut commands: Commands, roots: Query<Entity, With<ZoneRoot>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    // Entering the Zone lays every anomaly and the marked road under one
    // root; a second root (the excavator once was one) left both unlaid.
    fn entering_the_zone_lays_every_anomaly_under_one_root() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .init_asset::<bevy::world_serialization::WorldAsset>()
            .insert_resource(Terrain::new())
            .add_systems(
                Update,
                (
                    spawn_zone_objects,
                    chapter_four::spawn_excavator,
                    anomalies::spawn_anomalies,
                    markers::spawn_markers,
                )
                    .chain(),
            );
        app.update();
        let world = app.world_mut();
        let laid = world.query::<&Anomaly>().iter(world).count();
        let roots = world
            .query_filtered::<(), With<ZoneRoot>>()
            .iter(world)
            .count();
        let expected = anomalies::placements(world.resource::<Terrain>()).len();
        assert_eq!(roots, 1, "one root for the Zone's objects");
        assert_eq!(laid, expected, "every placement laid");
    }

    #[test]
    fn zone_run_starts_empty() {
        let run = ZoneRun::default();
        assert_eq!(run.artifacts_collected, 0);
        assert_eq!(run.anomalies_triggered, 0);
    }
}
