//! The Zone: anomalies, artifacts, and per-run state.
//!
//! Anomalies (`anomalies.rs`) lie where the novel's would: mostly unseen, each
//! with its own tell (`tells.rs`), found with thrown nuts (`nuts.rs`). The
//! Institute's marked road (`markers.rs`) leads to the Garage (`garage.rs`),
//! where Chapter 1 goes. The rows past the hand-placed ones are the
//! scatter's, baked offline (`scatter.rs`, `bake.rs`). What the Zone leaves
//! of its victims is kept in the save (`remains.rs`). Artifacts lie at the
//! anomalies that bred them (`artifacts.rs`), taken on foot as collectibles
//! (`collect.rs`).

mod anomalies;
#[cfg(test)]
mod artifact_bake;
pub(crate) mod artifacts;
#[cfg(test)]
mod bake;
pub(crate) mod carry;
pub(crate) mod chapter_four;
pub(crate) mod collect;
pub(crate) mod crater_seal;
pub(crate) mod dropped;
#[cfg(test)]
mod dump;
pub(crate) mod field;
pub(crate) mod footprint;
#[cfg(test)]
mod footprint_bake;
pub(crate) mod garage;
mod highlight;
mod hulls;
pub(crate) mod influence;
pub(crate) mod inventory;
pub(crate) mod locker;
pub(crate) mod markers;
#[cfg(test)]
pub(crate) mod maze;
mod nuts;
pub(crate) mod remains;
mod reveal;
#[cfg(test)]
mod saturation;
pub(crate) mod scatter;
pub(crate) mod senses;
pub(crate) mod stash;
mod tells;
pub(crate) mod thrown;
mod wreck;
#[cfg(test)]
mod wreck_trace;
mod wreckage;

pub(crate) use anomalies::barring_bald;
#[cfg(test)]
pub(crate) use anomalies::record_found;
pub use anomalies::{Anomaly, AnomalyDischarged, AnomalyKind, Discoveries};
pub(crate) use anomalies::{Cycle, GRINDER_REST, Spared, drift_pace};
pub(crate) use anomalies::{Found, Link};
#[cfg(test)]
pub(crate) use anomalies::{RAMP_GRINDER_RADIUS, placements};
#[cfg(test)]
pub(crate) use anomalies::{Sleep, Temper};
pub(crate) use highlight::footprint_outline;
pub(crate) use hulls::{Condition, Fleet, HullKind};
pub(crate) use nuts::impact::{BaldImpacts, Impact as BaldImpact};
pub(crate) use nuts::pouch::{NutPouch, PouchAction, PouchChanged};
pub(crate) use nuts::{Landing, NutLanded, ThrowNut};
pub(crate) use remains::RemainsLog;
#[cfg(test)]
pub(crate) use tells::shows_tell;
pub(crate) use tells::{Brushes, Drift};
#[cfg(test)]
pub(crate) use wreckage::sample_wreck;
pub(crate) use wreckage::{Stranded, WreckLog, WreckRecord, Wrecked, kind_from_word, kind_word};

use bevy::prelude::*;

use crate::states::{AppState, CutScene, InGamePhase};

pub struct ZonePlugin;

/// Collection runs after movement and before its visible action pose.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct PickupSystems;

/// Per-run Zone statistics. Shown in the HUD and used for scoring.
#[derive(Resource, Default)]
pub struct ZoneRun {
    pub artifacts_collected: u32,
    pub anomalies_triggered: u32,
}

/// Root marker for everything spawned by this plugin's OnEnter.
#[derive(Component)]
pub(crate) struct ZoneRoot;

impl Plugin for ZonePlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((highlight::HighlightPlugin, nuts::aim::AimPlugin))
            .add_plugins(reveal::RevealPlugin)
            .init_resource::<ZoneRun>()
            .init_resource::<Discoveries>()
            .init_resource::<RemainsLog>()
            .init_resource::<BaldImpacts>()
            .init_resource::<NutPouch>()
            .init_resource::<Fleet>()
            .init_resource::<WreckLog>()
            .init_resource::<wreckage::FreshWrecks>()
            .init_resource::<wreckage::WreckShapes>()
            .add_message::<hulls::HullStruck>()
            .add_message::<ThrowNut>()
            .add_message::<NutLanded>()
            .add_message::<nuts::impact::BaldHit>()
            .add_message::<PouchChanged>()
            .add_message::<AnomalyDischarged>()
            .init_resource::<collect::Claimed>()
            .init_resource::<inventory::Inventory>()
            .init_resource::<carry::PlacedProps>()
            .init_resource::<dropped::Dropped>()
            .init_resource::<dropped::Grace>()
            .init_resource::<locker::Stored>()
            .add_message::<locker::Unloaded>()
            .add_message::<locker::Retrieved>()
            .add_message::<locker::LockerFull>()
            .add_message::<dropped::DropItem>()
            .add_message::<dropped::Laid>()
            .add_message::<thrown::Landed>()
            .add_message::<carry::StoneThrown>()
            .add_message::<thrown::ThrowItem>()
            .add_message::<thrown::ThrowAt>()
            .add_message::<thrown::Thrown>()
            .add_message::<thrown::ThrowRefused>()
            .add_message::<collect::Collected>()
            .add_message::<collect::PickupRefused>()
            .add_systems(
                OnEnter(AppState::InGame),
                (
                    spawn_zone_objects,
                    chapter_four::spawn_excavator,
                    anomalies::spawn_anomalies,
                    artifacts::spawn_artifacts,
                    markers::spawn_markers,
                    nuts::prepare_nuts,
                    stash::spawn_stashes,
                )
                    .chain(),
            )
            .add_systems(OnExit(AppState::InGame), despawn_zone_objects)
            // The key is taken before `interact_vehicle` reads it.
            .add_systems(
                Update,
                locker::use_locker
                    .before(crate::player::interact_vehicle)
                    // The key is gone before `collect_on_foot` reads it as a takeover.
                    .before(PickupSystems)
                    .run_if(in_state(InGamePhase::Running))
                    .run_if(in_state(CutScene::Off)),
            )
            .add_systems(
                Update,
                (
                    anomalies::restore_discoveries,
                    tells::dress_anomalies,
                    tells::vapor::dress_vapor,
                    anomalies::cycle_anomalies,
                    anomalies::send_shimmers,
                    tells::drift_shimmers,
                    anomalies::wake_sleepers,
                    hulls::judge_hulls,
                    anomalies::judge_bodies(),
                    anomalies::throw_shoved.after(crate::player::move_player),
                    (wreckage::wreck_hulls, wreckage::escape_wrecks).chain(),
                    anomalies::heal_on_respawn,
                    anomalies::stop_hearts,
                    (
                        nuts::pouch::clear_probes_on_reset,
                        nuts::throw_nut,
                        nuts::throw_asked_nuts,
                        nuts::trim_nuts,
                        nuts::fly_nuts,
                        nuts::pouch::recover_nuts,
                        nuts::dress_nuts,
                        nuts::impact::show_impacts,
                        nuts::impact::fly_mud,
                    )
                        .chain(),
                    anomalies::record_finds(),
                    dropped::drop_carried,
                    (
                        thrown::aim_throws,
                        thrown::throw_carried,
                        thrown::fly_thrown,
                    )
                        .chain(),
                    collect::collect_on_foot
                        .after(crate::player::move_player)
                        .in_set(PickupSystems),
                    (carry::carry_props, thrown::find_by_landing).chain(),
                    nuts::pouch::refill_from_stashes,
                )
                    .chain()
                    .run_if(in_state(InGamePhase::Running)),
            )
            .add_systems(
                Update,
                (
                    // Also while paused: a save loaded in place sets `Claimed`.
                    (collect::hide_claimed, artifacts::count_artifacts)
                        .after(collect::collect_on_foot)
                        .run_if(in_state(AppState::InGame)),
                    // Whenever the death is read, even a frame after the
                    // phase turned to the death splash.
                    inventory::drop_on_death
                        .before(collect::hide_claimed)
                        .run_if(in_state(AppState::InGame)),
                    // Likewise: the outcome comes at the motion's beat, in
                    // the phase of the splash.
                    remains::record_deaths.run_if(in_state(AppState::InGame)),
                    // Also while paused: a save loaded in place sets `Dropped`.
                    (
                        thrown::clear_flights,
                        dropped::note_homes,
                        dropped::place_dropped,
                    )
                        .chain()
                        .after(inventory::drop_on_death)
                        .after(dropped::drop_carried)
                        .after(thrown::throw_carried)
                        .after(collect::collect_on_foot)
                        .run_if(in_state(AppState::InGame)),
                    artifacts::stream_artifact_scan.run_if(in_state(InGamePhase::Running)),
                ),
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
                    tells::waver_haze,
                    tells::vapor::raise_vapor,
                    tells::vapor::drift_clouds,
                    tells::vapor::feed_vapor_fog,
                    (
                        tells::weathered::dress_weathered,
                        tells::weathered::animate_weathered,
                    )
                        .chain()
                        .after(anomalies::cycle_anomalies),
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
                    .after(wreckage::escape_wrecks)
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

fn spawn_zone_objects(mut commands: Commands) {
    commands.spawn((ZoneRoot, Transform::default(), Visibility::default()));
}

fn despawn_zone_objects(mut commands: Commands, roots: Query<Entity, With<ZoneRoot>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
    commands.insert_resource(BaldImpacts::default());
    commands.insert_resource(NutPouch::default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Terrain;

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
