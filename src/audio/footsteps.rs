//! The stalker's footsteps, one per kind of ground ([`Footing`]) and gait,
//! synthesized once at startup like the rest of the game's sounds.

use std::f32::consts::{PI, TAU};
use std::sync::Arc;

use crate::world::Footing;

use super::{SAMPLE_RATE, ambience::XorShift64, encode_wav};

/// How a gait treads: the clip's length, its loudness and the body's weight
/// in the heel's thud (crawling drags more than it strikes).
#[derive(Clone, Copy)]
pub(super) struct Tread {
    seed: u64,
    duration: f32,
    gain: f32,
    strike: f32,
}

/// Walking, running and crawling, in the order of the step clock's clips.
pub(super) const TREADS: [Tread; 3] = [
    Tread {
        seed: 0xBE07,
        duration: 0.2,
        gain: 0.36,
        strike: 1.0,
    },
    Tread {
        seed: 0xB007,
        duration: 0.24,
        gain: 0.52,
        strike: 1.25,
    },
    Tread {
        seed: 0xC2A1,
        duration: 0.38,
        gain: 0.26,
        strike: 0.35,
    },
];

/// Every step's loudness against the first design: half, -6 dB.
const MILDNESS: f32 = 0.5;
/// The one-pole low-pass over the whole step (0..1, smaller is duller): its
/// cutoff sits near 2.5 kHz, taking the click off the heel.
const SOFTEN: f32 = 0.3;
/// Seconds the step takes to reach full level.
const ATTACK: f32 = 0.012;

/// A two-pole band-pass (a state-variable filter), for resonant textures.
#[derive(Default)]
struct Band {
    low: f32,
    band: f32,
}

impl Band {
    fn pass(&mut self, input: f32, frequency: f32, damping: f32) -> f32 {
        let f = 2.0 * (PI * frequency / SAMPLE_RATE as f32).sin();
        self.low += f * self.band;
        let high = input - self.low - damping * self.band;
        self.band += f * high;
        self.band
    }
}

/// A heel's low thud at `pitch`, gone in `decay` seconds.
fn thud(t: f32, pitch: f32, decay: f32) -> f32 {
    (TAU * pitch * t * (1.0 - t * 1.2).max(0.6)).sin() * (-t / decay).exp()
}

/// Decaying partials `(frequency, seconds to fade, level)`: a ringing body.
fn ring(t: f32, partials: &[(f32, f32, f32)]) -> f32 {
    partials
        .iter()
        .map(|&(frequency, decay, level)| (TAU * frequency * t).sin() * (-t / decay).exp() * level)
        .sum()
}

/// One footstep on `footing` at `tread`'s gait.
pub(super) fn footstep(footing: Footing, tread: Tread) -> Arc<[u8]> {
    let Tread {
        seed,
        duration,
        gain,
        strike,
    } = tread;
    // Metal rings on past the step.
    let duration = if footing == Footing::Metal {
        duration.max(0.5)
    } else {
        duration
    };
    let mut rng = XorShift64::new(seed ^ ((footing as u64 + 1) * 0x9E37));
    let (mut low, mut grain) = (0.0, 0.0);
    let mut band = Band::default();
    let count = (duration * SAMPLE_RATE as f32) as usize;
    let mut soft = 0.0;
    let samples = (0..count).map(|i| {
        let t = i as f32 / SAMPLE_RATE as f32;
        let fade = 1.0 - t / duration;
        let white = rng.next_f32() * 2.0 - 1.0;
        low += (white - low) * 0.18;
        let hiss = white - low;
        // A crawl drags the knees and gear over hard ground.
        let drag = hiss * (1.0 - strike).max(0.0) * 0.3 * fade;
        let sample = match footing {
            // A soft heel in grass, the blades brushing the boot after it.
            Footing::Weeds => {
                let brush = band.pass(hiss, 3400.0, 0.9) * (t / 0.025).min(1.0) * fade.powi(2);
                thud(t, 92.0, 0.028) * 0.38 * strike + brush * 0.9 + low * 0.5 * fade.powi(3)
            }
            // A dull thump and loose soil.
            Footing::Earth => {
                thud(t, 100.0, 0.032) * 0.58 * strike + (white * 0.3 + low * 1.55) * fade.powi(2)
            }
            // A sunk heel and the squelch of the boot pulling free.
            Footing::Mud => {
                let sweep = 260.0 + 900.0 * (t / duration);
                let squelch = band.pass(white, sweep, 0.25) * fade.powf(1.5);
                let suck = (TAU * 190.0 * (t - duration * 0.55)).sin()
                    * (-((t - duration * 0.55) / 0.018).powi(2)).exp();
                thud(t, 70.0, 0.04) * 0.5 * strike + squelch * 0.7 + suck * 0.25
            }
            // Crushed stone: a crunch of little stones grinding together.
            Footing::Gravel => {
                if rng.next_f32() < 0.09 * fade.powf(1.5) {
                    grain = rng.next_f32() * 2.0 - 1.0;
                }
                grain *= 0.82;
                thud(t, 105.0, 0.022) * 0.34 * strike + band.pass(grain, 2600.0, 1.1) * 1.4
            }
            // A sharp heel click and a short scuff on a hard, flat surface.
            Footing::Asphalt => {
                let click = hiss * (-t / 0.004).exp();
                (thud(t, 125.0, 0.018) * 0.55 * strike + click * 0.75 + hiss * 0.08 * fade.powi(3))
                    * 1.6
                    + drag
            }
            // A hard knock with a brief stony ring and grit underfoot.
            Footing::Rock => {
                if rng.next_f32() < 0.02 * fade {
                    grain = rng.next_f32() * 2.0 - 1.0;
                }
                grain *= 0.7;
                let knock = ring(t, &[(1650.0, 0.012, 0.22), (2380.0, 0.008, 0.14)]);
                (thud(t, 118.0, 0.02) * 0.5 * strike
                    + knock
                    + hiss * (-t / 0.006).exp() * 0.4
                    + grain * 0.5)
                    * 1.6
                    + drag
            }
            // A hollow clack as a loose stone rocks, knocking once more.
            Footing::SteppingStones => {
                let clack = |at: f32| {
                    let age = t - at;
                    if age < 0.0 {
                        0.0
                    } else {
                        ring(age, &[(540.0, 0.035, 0.45), (1370.0, 0.018, 0.25)])
                    }
                };
                thud(t, 110.0, 0.02) * 0.32 * strike
                    + clack(0.0)
                    + clack(0.045) * 0.45
                    + low * 0.25 * fade.powi(2)
                    + drag
            }
            // A boot on sheet metal: a clang of inharmonic partials over a dull thud.
            Footing::Metal => {
                let clang = ring(
                    t,
                    &[
                        (318.0, 0.2, 0.3),
                        (747.0, 0.14, 0.22),
                        (1191.0, 0.09, 0.14),
                        (1907.0, 0.05, 0.09),
                    ],
                );
                thud(t, 82.0, 0.03) * 0.5 * strike
                    + clang * strike.min(1.0)
                    + hiss * (-t / 0.005).exp() * 0.3
                    + drag
            }
        };
        soft += (sample - soft) * SOFTEN;
        soft * gain * MILDNESS * (t / ATTACK).min(1.0) * fade
    });
    encode_wav(count, samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn samples(wav: &[u8]) -> Vec<f32> {
        wav[44..]
            .chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]) as f32 / i16::MAX as f32)
            .collect()
    }

    #[test]
    fn steps_are_half_as_loud_and_mild() {
        // The loudest surface at the loudest gait stayed under 0.55 before
        // (peak 0.98 at the limit); halved and softened it stays under 0.4.
        for footing in Footing::ALL {
            for tread in TREADS {
                let clip = samples(&footstep(footing, tread));
                let peak = clip.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
                assert!(peak < 0.4, "{footing:?} peaks at {peak}");
            }
        }
    }

    #[test]
    fn every_ground_and_gait_sounds_its_own_step_without_clipping() {
        let mut heard = Vec::new();
        for footing in Footing::ALL {
            for tread in TREADS {
                let clip = samples(&footstep(footing, tread));
                let peak = clip.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
                assert!((0.025..0.98).contains(&peak), "{footing:?} peaks at {peak}");
                assert!(
                    clip.last().is_some_and(|s| s.abs() < 0.01),
                    "{footing:?} clicks off"
                );
                heard.push(clip);
            }
        }
        for (i, a) in heard.iter().enumerate() {
            assert!(
                heard[..i].iter().all(|b| b != a),
                "clip {i} repeats another"
            );
        }
    }
}
