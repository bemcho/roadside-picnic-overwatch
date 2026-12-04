//! Native local collision bridge and selectively articulated playable avatar.
mod clearance;
pub(crate) mod collision;
mod impact;
pub(in crate::player) mod placement;
mod recovery;
pub(in crate::player) mod rig;

pub(crate) use placement::safe_save_point;
pub(crate) use recovery::{
    Knockdown, RecoveryPhase, bind_playable_rig, physical_recovery_clearance,
    playable_recovery_ready,
};

pub(crate) struct RagdollCollisionPlugin;

impl bevy::prelude::Plugin for RagdollCollisionPlugin {
    fn build(&self, app: &mut bevy::prelude::App) {
        collision::install(app);
    }
}

/// Pose ownership requires the stock player's animation and lifecycle systems.
pub(crate) struct RagdollRecoveryPlugin;

impl bevy::prelude::Plugin for RagdollRecoveryPlugin {
    fn build(&self, app: &mut bevy::prelude::App) {
        recovery::install(app);
        impact::install(app);
    }
}
