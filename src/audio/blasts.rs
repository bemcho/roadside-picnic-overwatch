//! A machine blowing up: a synthesized boom with a crackle of burning debris
//! after it, played where it blows and carrying across the Zone like gunfire.

use std::f32::consts::TAU;
use std::sync::Arc;

use bevy::audio::{PlaybackSettings, SpatialListener, Volume};
use bevy::prelude::*;

use crate::states::{AppState, InGamePhase};
use crate::world::Blast;

use super::falloff::{self, Reach};
use super::{AudioMode, EFFECTS, SAMPLE_RATE, ambience::XorShift64, encode_wav, on_channel};

const LENGTH: f32 = 2.6;

#[derive(Resource)]
pub(super) struct BlastSound(Handle<AudioSource>);

pub(super) fn load_blast_sound(mut commands: Commands, mut bank: ResMut<Assets<AudioSource>>) {
    commands.insert_resource(BlastSound(bank.add(AudioSource { bytes: boom() })));
}

/// A deep falling thump under a burst of roar, then a thinning crackle.
fn boom() -> Arc<[u8]> {
    let mut rng = XorShift64::new(0xB00F);
    let (mut low, mut mid) = (0.0, 0.0);
    let count = (LENGTH * SAMPLE_RATE as f32) as usize;
    encode_wav(
        count,
        (0..count).map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let white = rng.next_f32() * 2.0 - 1.0;
            low += (white - low) * 0.03;
            mid += (white - mid) * 0.2;
            let attack = (t / 0.004).min(1.0);
            // The thump falls from 70 Hz to 30 Hz as it dies.
            let thump = (TAU * (70.0 * t - 13.0 * t * t)).sin() * (-t * 4.5).exp();
            let roar = low * 3.2 * (-t * 2.2).exp() + mid * 0.6 * (-t * 7.0).exp();
            let pop = rng.next_f32();
            let crackle =
                if pop > 0.997 { white * 0.5 } else { 0.0 } * (-(t - 0.3).max(0.0) * 1.4).exp();
            ((thump * 0.9 + roar + crackle) * attack * ((LENGTH - t) * 8.0).min(1.0)).tanh()
        }),
    )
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
        let wav = boom();
        assert_eq!(wav.len(), 44 + 2 * (LENGTH * SAMPLE_RATE as f32) as usize);
    }
}
