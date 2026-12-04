//! Native local collision bridge and selectively articulated playable avatar.
pub(crate) mod collision;
pub(in crate::player) mod placement;
mod recovery;
pub(in crate::player) mod rig;

pub(crate) use recovery::{
    Knockdown, RecoveryPhase, bind_playable_rig, physical_recovery_clearance,
    playable_recovery_ready,
};

pub(crate) struct RagdollCollisionPlugin;

impl bevy::prelude::Plugin for RagdollCollisionPlugin {
    fn build(&self, app: &mut bevy::prelude::App) {
        collision::install(app);
        recovery::install(app);
    }
}
