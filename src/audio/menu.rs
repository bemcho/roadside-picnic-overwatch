//! The menu's cues: a tick when the focus moves in any list or tab, a ping when
//! a choice is taken. `gt_settings` writes `MenuMoved` from its dialogs and its
//! settings screen, the game's own lists write it too (`ui/inventory.rs`, the
//! map's swatches in `ui/map_input.rs`), and `MenuSoundPlugin` plays the clip.
//! The clips are `gt_synth`'s; this module only hands them over and gates the
//! plugin behind the game's N mute.

use bevy::audio::AudioSource;
use bevy::prelude::*;
use gt_settings::{MenuSoundPlugin, MenuSoundSystems, MenuSounds, Settings};

use super::{AudioMode, EFFECTS};

/// Registers the two clips as `MenuSounds`, one Startup load like the other
/// loaders (`clip_trace` runs this one too).
pub(super) fn load_menu_sounds(mut commands: Commands, mut bank: ResMut<Assets<AudioSource>>) {
    let mut clip = |bytes| bank.add(AudioSource { bytes });
    commands.insert_resource(MenuSounds {
        tick: clip(gt_synth::menu_tick()),
        confirm: Some(clip(gt_synth::menu_confirm())),
    });
}

/// The crate's cue system on the effects channel (so Master and Effects follow
/// the settings), silent while N has muted the game. It also waits for the
/// settings, which give the cue its volume (a test app without the settings
/// plugin plays none, as `Volumes` does for the other sounds).
pub(super) fn add_menu_sounds(app: &mut App) {
    app.add_plugins(MenuSoundPlugin::on_channel(EFFECTS))
        .configure_sets(
            Update,
            MenuSoundSystems
                .run_if(menu_is_audible)
                .run_if(resource_exists::<Settings>),
        );
}

/// The game is not muted by N.
fn menu_is_audible(mode: Res<AudioMode>) -> bool {
    *mode == AudioMode::Audible
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Resource, Default)]
    struct Ran(u32);

    /// The sound set's gate over a game that is `mode`, with a probe in the set.
    fn gated_app(mode: AudioMode) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .insert_resource(mode)
            .init_resource::<Ran>()
            .configure_sets(Update, MenuSoundSystems.run_if(menu_is_audible))
            .add_systems(
                Update,
                (|mut ran: ResMut<Ran>| ran.0 += 1).in_set(MenuSoundSystems),
            );
        app
    }

    fn ran(app: &App) -> u32 {
        app.world().resource::<Ran>().0
    }

    #[test]
    // N-muted, the cue system does not run at all, so a muted game ticks
    // nothing; pressing N again lets it run.
    fn the_cue_system_is_held_while_the_game_is_muted() {
        let mut app = gated_app(AudioMode::Muted);
        app.update();
        app.update();
        assert_eq!(ran(&app), 0, "N-muted: held");
        app.insert_resource(AudioMode::Audible);
        app.update();
        assert_eq!(ran(&app), 1, "unmuted: runs");
        app.insert_resource(AudioMode::Muted);
        app.update();
        assert_eq!(ran(&app), 1, "muted again: held");
    }

    #[test]
    fn the_loader_hands_over_a_tick_and_a_confirm_that_differ() {
        let mut app = App::new();
        app.init_resource::<Assets<AudioSource>>()
            .add_systems(Startup, load_menu_sounds);
        app.update();
        let sounds = app.world().resource::<MenuSounds>().clone();
        let bank = app.world().resource::<Assets<AudioSource>>();
        let tick = &bank.get(&sounds.tick).expect("tick registered").bytes;
        let confirm = sounds.confirm.as_ref().expect("a confirm clip");
        let confirm = &bank.get(confirm).expect("confirm registered").bytes;
        assert_ne!(tick, confirm);
    }
}
