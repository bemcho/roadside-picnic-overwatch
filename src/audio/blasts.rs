//! A machine blowing up: a synthesized boom with a crackle of burning debris
//! after it, played where it blows and carrying across the Zone like gunfire.

use bevy::audio::{PlaybackSettings, SpatialListener, Volume};
use bevy::prelude::*;

use crate::states::{AppState, InGamePhase};
use crate::world::Blast;

use super::falloff::{self, Reach};
use super::{AudioMode, EFFECTS, on_channel};

#[derive(Resource)]
pub(super) struct BlastSound(Handle<AudioSource>);

pub(super) fn load_blast_sound(mut commands: Commands, mut bank: ResMut<Assets<AudioSource>>) {
    commands.insert_resource(BlastSound(bank.add(AudioSource {
        bytes: gt_synth::boom(),
    })));
}

fn settings(distance: f32, mode: &AudioMode) -> Option<PlaybackSettings> {
    let loudness = falloff::gain(distance, Reach::Blast);
    if loudness <= 0.0 {
        return None;
    }
    Some(
        mode.settings(
            PlaybackSettings::DESPAWN
                .with_spatial(true)
                .with_spatial_scale(falloff::engine_scale(Reach::Blast))
                .with_volume(Volume::Linear(loudness)),
        ),
    )
}

pub(super) fn play_blast_sounds(
    mut commands: Commands,
    (mode, phase): (Res<AudioMode>, Res<State<InGamePhase>>),
    sound: Res<BlastSound>,
    listener: Query<&GlobalTransform, With<SpatialListener>>,
    mut blasts: MessageReader<Blast>,
) {
    let Ok(listener) = listener.single() else {
        blasts.clear();
        return;
    };
    if *phase.get() != InGamePhase::Running || *mode == AudioMode::Muted {
        blasts.clear();
        return;
    }
    for blast in blasts.read() {
        let Some(playback) = settings(falloff::distance(listener.translation(), blast.at), &mode)
        else {
            continue;
        };
        commands.spawn((
            AudioPlayer(sound.0.clone()),
            on_channel(playback, EFFECTS),
            Transform::from_translation(blast.at),
            DespawnOnExit(AppState::InGame),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blast_carries_farther_than_gunfire_and_fades_out() {
        let near = settings(80.0, &AudioMode::Audible).expect("heard near");
        assert!(near.spatial && near.volume.to_linear() > 0.99);
        assert!(
            settings(800.0, &AudioMode::Audible)
                .expect("far")
                .volume
                .to_linear()
                < 0.1
        );
        assert!(settings(Reach::Blast.metres(), &AudioMode::Audible).is_none());
    }
}
