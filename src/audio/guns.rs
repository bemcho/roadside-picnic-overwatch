//! Gunfire from the Perimeter guns: a synthesized burst for each gun, played
//! where it fires and carrying far across the Zone.

use bevy::audio::{PlaybackSettings, SpatialListener, Volume};
use bevy::prelude::*;
use gt_synth::Burst;

use crate::states::{AppState, InGamePhase};
use crate::world::{Gun, GunSound};

use super::falloff::{self, Reach};
use super::{AudioMode, EFFECTS, on_channel};

#[derive(Resource)]
pub(super) struct GunSounds {
    gatling: Handle<AudioSource>,
    naval: Handle<AudioSource>,
}

pub(super) fn load_gun_sounds(mut commands: Commands, mut bank: ResMut<Assets<AudioSource>>) {
    let mut clip = |spec| {
        bank.add(AudioSource {
            bytes: gt_synth::burst(spec),
        })
    };
    commands.insert_resource(GunSounds {
        gatling: clip(Burst::LIGHT),
        naval: clip(Burst::HEAVY),
    });
}

fn settings(distance: f32, mode: &AudioMode) -> Option<PlaybackSettings> {
    let loudness = falloff::gain(distance, Reach::Gun);
    if loudness <= 0.0 {
        return None;
    }
    Some(
        mode.settings(
            PlaybackSettings::DESPAWN
                .with_spatial(true)
                .with_spatial_scale(falloff::engine_scale(Reach::Gun))
                .with_volume(Volume::Linear(0.8 * loudness)),
        ),
    )
}

pub(super) fn play_gun_sounds(
    mut commands: Commands,
    (mode, phase): (Res<AudioMode>, Res<State<InGamePhase>>),
    bank: Res<GunSounds>,
    listener: Query<&GlobalTransform, With<SpatialListener>>,
    mut sounds: MessageReader<GunSound>,
) {
    let Ok(listener) = listener.single() else {
        sounds.clear();
        return;
    };
    if *phase.get() != InGamePhase::Running || *mode == AudioMode::Muted {
        sounds.clear();
        return;
    }
    for sound in sounds.read() {
        let Some(playback) = settings(falloff::distance(listener.translation(), sound.at), &mode)
        else {
            continue;
        };
        let clip = match sound.gun {
            Gun::Gatling => &bank.gatling,
            Gun::Naval => &bank.naval,
        };
        commands.spawn((
            AudioPlayer(clip.clone()),
            on_channel(playback, EFFECTS),
            Transform::from_translation(sound.at),
            DespawnOnExit(AppState::InGame),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gunfire_carries_far_and_fades_out() {
        let near = settings(50.0, &AudioMode::Audible).expect("heard near");
        assert!(near.spatial && near.volume.to_linear() > 0.75);
        let far = settings(600.0, &AudioMode::Audible).expect("heard far");
        assert!(far.volume.to_linear() < 0.1);
        assert!(settings(Reach::Gun.metres(), &AudioMode::Audible).is_none());
    }
}
