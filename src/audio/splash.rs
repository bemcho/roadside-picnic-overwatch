//! The Zone heard from the hangar while the splash is up: a bald's 64 Hz hum
//! far off, and now and then a bird's or a mutant's call across the dark. Quiet,
//! flat (no position) and gone the moment the game starts; the hangar's own
//! hum (`effects::hangar`) lies under it.

use bevy::audio::{AudioSource, PlaybackSettings, Volume};
use bevy::prelude::*;

use crate::states::AppState;
use crate::world::CreatureKind as Kind;

use super::ambience::XorShift64;
use super::creatures::CreatureSounds;
use super::{AudioMode, effects};

/// How loud the far bald hums, linear: about -15 dB under its old 0.16, so it
/// is just audible under the hangar's own hum.
const HUM_VOLUME: f32 = 0.03;
/// The calls the night carries, one picked each time: birds and mutants.
const CALLERS: [Kind; 9] = [
    Kind::Owl,
    Kind::Raven,
    Kind::Hawk,
    Kind::Heron,
    Kind::Sparrow,
    Kind::Chimera,
    Kind::Fleshdeer,
    Kind::Bovine,
    Kind::Mutt,
];
/// Seconds between calls, and how loud (linear) and how pitched one is.
const GAP: (f32, f32) = (6.0, 16.0);
const VOLUME: (f32, f32) = (0.07, 0.16);
const SPEED: (f32, f32) = (0.85, 1.05);

/// The far bald, looping while the splash lasts.
pub(super) fn start_far_bald(
    mut commands: Commands,
    mut bank: ResMut<Assets<AudioSource>>,
    mode: Res<AudioMode>,
) {
    commands.spawn((
        AudioPlayer(bank.add(AudioSource {
            bytes: effects::far_bald(),
        })),
        mode.settings(PlaybackSettings::LOOP.with_volume(Volume::Linear(HUM_VOLUME))),
        DespawnOnExit(AppState::Loading),
    ));
}

/// When the next call comes, and the dice for choosing it.
#[derive(Resource)]
pub(super) struct SplashCalls {
    next: f32,
    dice: XorShift64,
}

impl Default for SplashCalls {
    fn default() -> Self {
        let mut dice = XorShift64::new(0x5A1A_5C11);
        Self {
            next: dice.range(GAP.0, GAP.1) * 0.5,
            dice,
        }
    }
}

/// Plays an animal's call every few seconds on the splash.
pub(super) fn play_splash_calls(
    mut commands: Commands,
    time: Res<Time>,
    mut calls: ResMut<SplashCalls>,
    sounds: Res<CreatureSounds>,
    mode: Res<AudioMode>,
) {
    calls.next -= time.delta_secs();
    if calls.next > 0.0 {
        return;
    }
    calls.next = calls.dice.range(GAP.0, GAP.1);
    let pick = (calls.dice.next_f32() * CALLERS.len() as f32) as usize;
    let Some(&kind) = CALLERS.get(pick.min(CALLERS.len() - 1)) else {
        return;
    };
    let volume = calls.dice.range(VOLUME.0, VOLUME.1);
    let speed = calls.dice.range(SPEED.0, SPEED.1);
    commands.spawn((
        AudioPlayer(sounds.call(kind).clone()),
        mode.settings(
            PlaybackSettings::DESPAWN
                .with_volume(Volume::Linear(volume))
                .with_speed(speed),
        ),
        DespawnOnExit(AppState::Loading),
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_splash_calls_come_seldom_and_softly() {
        assert!(
            GAP.0 >= 5.0 && GAP.1 > GAP.0,
            "a call every few seconds, not a chorus"
        );
        assert!(VOLUME.1 < 0.2, "far off, not at the ear");
        let mut calls = SplashCalls::default();
        let first = calls.next;
        assert!(
            (GAP.0 * 0.5..=GAP.1 * 0.5).contains(&first),
            "the first comes early"
        );
        for _ in 0..200 {
            let gap = calls.dice.range(GAP.0, GAP.1);
            assert!((GAP.0..=GAP.1).contains(&gap));
        }
    }
}
