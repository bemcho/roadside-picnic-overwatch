//! The native game's local physics collision bridge. A9 will supply the
//! articulated body; ordinary movement still uses the gameplay pillars.
pub(crate) mod collision;

pub(crate) struct RagdollCollisionPlugin;

impl bevy::prelude::Plugin for RagdollCollisionPlugin {
    fn build(&self, app: &mut bevy::prelude::App) {
        collision::install(app);
    }
}
