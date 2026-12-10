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
    use gt_settings::{MenuMove, MenuMoved, VolumeChannel};

    /// A settings file with the given lines, in a folder of the test's own.
    fn settings_file(tag: &str, lines: &str) -> std::path::PathBuf {
        let folder =
            std::env::temp_dir().join(format!("roadside-menu-sounds-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).expect("a scratch folder");
        let file = folder.join("settings.txt");
        std::fs::write(&file, lines).expect("written");
        file
    }

    /// The game's own wiring (`add_menu_sounds`) on an app built like the game's
    /// settings: the effects channel, no screen, the clips loaded, one frame run
    /// (the crate drops what is said in its first).
    fn menu_app(file: &std::path::Path, mode: AudioMode) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, bevy::input::InputPlugin))
            .add_plugins(bevy::asset::AssetPlugin::default())
            .init_asset::<AudioSource>()
            .add_plugins(
                gt_settings::SettingsPlugin::<()>::new("roadside-picnic-test")
                    .file(file)
                    .volume_channel(EFFECTS, "Effects")
                    .no_screen(),
            )
            .insert_resource(mode);
        add_menu_sounds(&mut app);
        app.add_systems(Startup, load_menu_sounds);
        app.update();
        app
    }

    /// Says one step and runs a frame; the cues that now play, with their channel.
    fn step_cues(app: &mut App) -> Vec<VolumeChannel> {
        app.world_mut().write_message(MenuMoved {
            kind: MenuMove::Step,
        });
        app.update();
        let world = app.world_mut();
        let mut cues = world.query::<(&AudioPlayer<AudioSource>, &VolumeChannel)>();
        cues.iter(world)
            .map(|(_, channel)| channel.clone())
            .collect()
    }

    #[test]
    // The real wiring: a move ticks once on the effects channel while the game
    // is audible, nothing while N has muted it, and the tick comes back on un-mute.
    fn the_menu_ticks_on_effects_unless_the_game_is_muted() {
        let file = settings_file("audible", "volume.master = 1\nvolume.effects = 0.5\n");
        let mut app = menu_app(&file, AudioMode::Audible);
        assert_eq!(step_cues(&mut app), [VolumeChannel(EFFECTS.into())]);

        let mut app = menu_app(&file, AudioMode::Muted);
        assert!(step_cues(&mut app).is_empty(), "N-muted: no tick");
        assert!(step_cues(&mut app).is_empty(), "still muted");
        // The set's first run is after the un-mute, so it drops what was said
        // before it; the next move is heard.
        app.insert_resource(AudioMode::Audible);
        app.update();
        assert_eq!(step_cues(&mut app).len(), 1, "un-muted: ticks");
    }

    #[test]
    // The cue follows Effects, not Master alone: effects at 0 is silent.
    fn a_silent_effects_channel_silences_the_menu() {
        let file = settings_file("silent", "volume.master = 1\nvolume.effects = 0\n");
        let mut app = menu_app(&file, AudioMode::Audible);
        assert!(step_cues(&mut app).is_empty());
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
