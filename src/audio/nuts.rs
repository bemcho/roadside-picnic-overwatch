//! A thrown nut coming down: a metallic clink and a little bounce on the
//! ground, a plop in water, and in a mosquito bald a heavy pressure thump that
//! crunches it flat, heard much farther than a clink.

use std::f32::consts::TAU;
use std::sync::Arc;

use bevy::audio::{PlaybackSettings, SpatialListener, SpatialScale, Volume};
use bevy::prelude::*;

use crate::states::{AppState, InGamePhase};
use crate::zone::{Landing, NutLanded, PouchAction, PouchChanged};

use super::{AudioMode, SAMPLE_RATE, ambience::XorShift64, encode_wav};

#[derive(Resource)]
pub(super) struct NutSounds {
    clink: Handle<AudioSource>,
    plop: Handle<AudioSource>,
    /// Also played by `anomalies.rs` when a bald takes anything but a nut.
    pub slam: Handle<AudioSource>,
    dry: Handle<AudioSource>,
}

pub(super) fn load_nut_sounds(mut commands: Commands, mut bank: ResMut<Assets<AudioSource>>) {
    let mut add = |bytes| bank.add(AudioSource { bytes });
    commands.insert_resource(NutSounds {
        clink: add(clink()),
        plop: add(plop()),
        slam: add(slam()),
        dry: add(render(0.055, |t| {
            (TAU * 1150.0 * t).sin() * (-t / 0.008).exp() * (t / 0.001).min(1.0)
        })),
    });
}

fn render(duration: f32, mut sample: impl FnMut(f32) -> f32) -> Arc<[u8]> {
    let count = (duration * SAMPLE_RATE as f32) as usize;
    encode_wav(
        count,
        (0..count).map(|i| sample(i as f32 / SAMPLE_RATE as f32)),
    )
}

/// A struck nut's ring: a few inharmonic partials, the highest dying first.
fn ring(t: f32, pitch: f32) -> f32 {
    const PARTIALS: [(f32, f32, f32); 4] = [
        (1.0, 1.0, 0.075),
        (1.58, 0.7, 0.055),
        (2.18, 0.5, 0.04),
        (2.89, 0.35, 0.025),
    ];
    PARTIALS
        .iter()
        .map(|&(ratio, gain, decay)| (TAU * pitch * ratio * t).sin() * gain * (-t / decay).exp())
        .sum::<f32>()
        * 0.35
}

/// Steel on hard ground, then a smaller bounce.
fn clink() -> Arc<[u8]> {
    let mut rng = XorShift64::new(0xC11C);
    render(0.35, |t| {
        let tick = (rng.next_f32() * 2.0 - 1.0) * (-t / 0.004).exp() * 0.4;
        let bounce = (t - 0.11).max(0.0);
        let second = if t > 0.11 {
            ring(bounce, 2480.0) * 0.4
        } else {
            0.0
        };
        ((ring(t, 2350.0) + tick + second) * (t / 0.0008).min(1.0)).tanh()
    })
}

/// A small stone's plop: a falling chirp over a splash of noise.
fn plop() -> Arc<[u8]> {
    let mut rng = XorShift64::new(0x9109);
    let mut splash = 0.0;
    render(0.3, |t| {
        let white = rng.next_f32() * 2.0 - 1.0;
        splash += (white - splash) * 0.35;
        let chirp = (TAU * (900.0 * t - 1100.0 * t * t)).sin() * (-t / 0.035).exp();
        (chirp * 0.6 + splash * 0.5 * (-t / 0.06).exp()) * (t / 0.002).min(1.0)
    })
}

/// The bald slamming down: a crack, a deep pressure thump falling in pitch,
/// a rush of pressed air and the nut crunching flat.
fn slam() -> Arc<[u8]> {
    const LENGTH: f32 = 1.1;
    let mut rng = XorShift64::new(0x5A1A);
    let (mut low, mut air) = (0.0, 0.0);
    render(LENGTH, |t| {
        let white = rng.next_f32() * 2.0 - 1.0;
        low += (white - low) * 0.02;
        air += (white - air) * 0.12;
        let crack = white * (-t / 0.006).exp();
        let thump = (TAU * (58.0 * t - 14.0 * t * t)).sin() * (-t / 0.22).exp();
        let rush = (low * 3.5 + air * 0.4) * (-t / 0.18).exp();
        let crunch = ring(t, 1300.0) * 0.8 * (1.0 + white * 0.6);
        let tail = ((LENGTH - t) * 10.0).min(1.0);
        ((crack * 0.6 + thump * 1.4 + rush + crunch) * (t / 0.001).min(1.0) * tail).tanh()
    })
}

/// Heard at full strength within `near` meters, fading out by `far`.
fn reach(on: Landing) -> (f32, f32) {
    match on {
        Landing::Ground | Landing::Water => (6.0, 45.0),
        Landing::Bald => (20.0, 160.0),
    }
}

fn settings(distance: f32, on: Landing, mode: &AudioMode) -> Option<PlaybackSettings> {
    let (near, far) = reach(on);
    if distance >= far {
        return None;
    }
    let feather = ((far - distance) / (far - near)).clamp(0.0, 1.0);
    Some(
        mode.settings(
            PlaybackSettings::DESPAWN
                .with_spatial(true)
                .with_spatial_scale(SpatialScale::new(1.0 / near))
                .with_volume(Volume::Linear(feather * feather)),
        ),
    )
}

pub(super) fn play_nut_sounds(
    mut commands: Commands,
    (mode, phase): (Res<AudioMode>, Res<State<InGamePhase>>),
    sounds: Res<NutSounds>,
    listener: Query<&GlobalTransform, With<SpatialListener>>,
    mut landed: MessageReader<NutLanded>,
    mut pouch: MessageReader<PouchChanged>,
) {
    let Ok(listener) = listener.single() else {
        landed.clear();
        pouch.clear();
        return;
    };
    if *phase.get() != InGamePhase::Running || *mode == AudioMode::Muted {
        landed.clear();
        pouch.clear();
        return;
    }
    for nut in landed.read() {
        let distance = listener.translation().distance(nut.at);
        let Some(playback) = settings(distance, nut.on, &mode) else {
            continue;
        };
        let sound = match nut.on {
            Landing::Ground => &sounds.clink,
            Landing::Water => &sounds.plop,
            Landing::Bald => &sounds.slam,
        };
        commands.spawn((
            AudioPlayer(sound.clone()),
            playback,
            Transform::from_translation(nut.at),
            DespawnOnExit(AppState::InGame),
        ));
    }
    for event in pouch.read() {
        let (sound, gain) = match event.action {
            PouchAction::Thrown => continue,
            PouchAction::Received => (&sounds.clink, 0.18),
            PouchAction::Empty => (&sounds.dry, 0.22),
        };
        commands.spawn((
            AudioPlayer(sound.clone()),
            mode.settings(
                PlaybackSettings::DESPAWN
                    .with_spatial(true)
                    .with_volume(Volume::Linear(gain)),
            ),
            Transform::from_translation(event.at),
            DespawnOnExit(AppState::InGame),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bald_slam_carries_farther_than_a_clink() {
        let mode = AudioMode::default();
        assert!(settings(30.0, Landing::Ground, &mode).is_some());
        assert!(settings(60.0, Landing::Ground, &mode).is_none());
        assert!(settings(120.0, Landing::Bald, &mode).is_some());
    }
}
