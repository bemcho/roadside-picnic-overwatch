//! A thrown nut coming down: a metallic clink and a little bounce on the
//! ground, a plop in water, and in a mosquito bald a heavy pressure thump that
//! crunches it flat, heard only within the bald's class reach.

use std::f32::consts::TAU;
use std::sync::Arc;

use bevy::audio::{PlaybackSettings, SpatialListener, SpatialScale, Volume};
use bevy::prelude::*;

use crate::states::{AppState, InGamePhase};
use crate::zone::senses::Senses;
use crate::zone::{Landing, NutLanded, PouchAction, PouchChanged};

use super::anomalies::{PAN_REACH, slam_heard};
use super::falloff::{self, Reach};
use super::{AudioMode, EFFECTS, SAMPLE_RATE, ambience::XorShift64, encode_wav, on_channel};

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

/// A landing heard from `distance` meters, by `reach`'s law; `pan` is the
/// spatial scale the engine pans by.
fn settings(
    (distance, reach): (f32, Reach),
    pan: SpatialScale,
    mode: &AudioMode,
) -> Option<PlaybackSettings> {
    let loudness = falloff::gain(distance, reach);
    if loudness <= 0.0 {
        return None;
    }
    Some(
        mode.settings(
            PlaybackSettings::DESPAWN
                .with_spatial(true)
                .with_spatial_scale(pan)
                .with_volume(Volume::Linear(loudness)),
        ),
    )
}

/// How a nut landing at `at` is heard from `ear`, and the scale the engine
/// pans it by: a clink or plop by its distance, a bald's slam by its
/// anomaly's size class, from the bald's edge (`anomalies::slam_heard`).
fn landing_heard(
    senses: &Senses,
    ear: Vec3,
    nut: &NutLanded,
) -> Option<((f32, Reach), SpatialScale)> {
    match nut.on {
        Landing::Bald => {
            let heard = slam_heard(senses, ear, nut.at)?;
            Some((heard, SpatialScale::new(1.0 / PAN_REACH)))
        }
        Landing::Ground | Landing::Water => {
            let heard = (falloff::distance(ear, nut.at), Reach::Clink);
            Some((heard, falloff::engine_scale(Reach::Clink)))
        }
    }
}

pub(super) fn play_nut_sounds(
    mut commands: Commands,
    (mode, phase): (Res<AudioMode>, Res<State<InGamePhase>>),
    sounds: Res<NutSounds>,
    (senses, listener): (Senses, Query<&GlobalTransform, With<SpatialListener>>),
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
        let Some((heard, pan)) = landing_heard(&senses, listener.translation(), nut) else {
            continue;
        };
        let Some(playback) = settings(heard, pan, &mode) else {
            continue;
        };
        let sound = match nut.on {
            Landing::Ground => &sounds.clink,
            Landing::Water => &sounds.plop,
            Landing::Bald => &sounds.slam,
        };
        commands.spawn((
            AudioPlayer(sound.clone()),
            on_channel(playback, EFFECTS),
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
            on_channel(
                mode.settings(
                    PlaybackSettings::DESPAWN
                        .with_spatial(true)
                        .with_volume(Volume::Linear(gain)),
                ),
                EFFECTS,
            ),
            Transform::from_translation(event.at),
            DespawnOnExit(AppState::InGame),
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::zone::footprint::SizeClass;

    #[test]
    fn a_clink_carries_45_m_and_a_slam_only_its_anomalys_reach() {
        let mode = AudioMode::default();
        let pan = falloff::engine_scale(Reach::Clink);
        let clink = |distance| settings((distance, Reach::Clink), pan, &mode);
        assert!(clink(30.0).is_some());
        assert!(clink(46.0).is_none());
        // An xs bald's slam is heard to 3 m past its edge, an xxl one's to 25.
        let slam = |across, class: SizeClass| {
            let reach = Reach::Within(class.sound_reach());
            settings((across, reach), pan, &mode)
        };
        assert!(slam(2.9, SizeClass::Xs).is_some());
        assert!(slam(3.0, SizeClass::Xs).is_none());
        assert!(slam(24.9, SizeClass::Xxl).is_some());
        assert!(slam(25.0, SizeClass::Xxl).is_none());
    }
}
