//! Synthesized Zone ambience — no audio files, everything is generated.
//!
//! Three looping stems (`stems.rs` sets their gains):
//! - the base: a low, uneasy drone, two detuned sines beating against each
//!   other, and something unknown far away, occasional deep moans and faint
//!   metallic pings, smeared by echo so they sound distant (the wind is no
//!   longer here: `wind.rs` blows it with each gust)
//! - the birds: sparse distant chirps, alone
//! - the insects: a soft summer buzz in the grass, well under the drone,
//!   heard only inside the Zone (`stems.rs` silences them on the safe side)
//!
//! Deterministic: the same seed produces the same ambience every run.

use std::f32::consts::TAU;
use std::sync::Arc;

use super::{SAMPLE_RATE, encode_wav};

/// Loop length in seconds.
const DURATION_SECS: u32 = 150;

/// The gain the base and the birds play at: the one that brought their mix
/// to RMS 0.19 while the rushing water (`add_rushing_water`) was in it,
/// measured once (mix RMS 0.025438851), so the drone, moans, pings and
/// birds stay exactly as loud as they were without it.
const MIX_GAIN: f32 = 7.468_890_7;

/// Deterministic PRNG so the ambience is reproducible.
pub(super) struct XorShift64(u64);

impl XorShift64 {
    pub(super) fn new(seed: u64) -> Self {
        Self(seed.max(1))
    }

    /// Uniform in `[0, 1)`.
    pub(super) fn next_f32(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }

    pub(super) fn range(&mut self, lo: f32, hi: f32) -> f32 {
        lo + (hi - lo) * self.next_f32()
    }
}

/// The insects' loop in seconds: every buzz in it repeats a whole number of
/// times, so it loops seamlessly.
const INSECT_LOOP: f32 = 12.0;
/// The insects are a soft bed under the drone: the loop is normalised to
/// this RMS, about a sixth of the base's.
const INSECT_RMS: f32 = 0.02;

/// The insects: (pulses a second, whole swells in the loop, swell phase, tone).
const INSECT_VOICES: [(f32, f32, f32, f32); 4] = [
    (45.0, 1.0, 0.0, 4400.0),
    (52.0, 2.0, 1.9, 5150.0),
    (38.0, 3.0, 4.2, 3850.0),
    (61.0, 1.0, 3.1, 6050.0),
];

/// The ambience's stems as WAV byte buffers, in `Stem` order: base, birds
/// and insects.
pub fn synth_ambience_stems() -> [Arc<[u8]>; 3] {
    let n = (SAMPLE_RATE * DURATION_SECS) as usize;
    let mut base = vec![0.0f32; n];
    let mut birds = vec![0.0f32; n];
    // One generator in the old order, so every layer is as it always was.
    let mut rng = XorShift64::new(0x5EED_20E0);

    // The rushing water drew one number a sample here; skip them, so the
    // birds, moans and pings keep their places.
    for _ in 0..n {
        rng.next_f32();
    }
    add_drone(&mut base);
    add_birds(&mut birds, &mut rng);
    add_moans(&mut base, &mut rng);
    add_pings(&mut base, &mut rng);

    // Fade the loop edges so the restart is seamless.
    let fade = (SAMPLE_RATE / 2) as usize;
    for stem in [&mut base, &mut birds] {
        for i in 0..fade {
            let g = i as f32 / fade as f32;
            stem[i] *= g;
            stem[n - 1 - i] *= g;
        }
    }

    // Bring both up by their old gain, soft clip, and encode to 16-bit PCM.
    let encode =
        |stem: Vec<f32>| encode_wav(n, stem.into_iter().map(|s| (s * MIX_GAIN).tanh() * 0.95));
    [encode(base), encode(birds), synth_insects()]
}

/// Insects in summer grass: a few bright, rasping buzzes, each pulsing at
/// its own wing rate and swelling and fading at its own slow pace.
fn synth_insects() -> Arc<[u8]> {
    let count = (INSECT_LOOP * SAMPLE_RATE as f32) as usize;
    let mut rng = XorShift64::new(0x01A5_EC75);
    let white: Vec<f32> = (0..count).map(|_| rng.next_f32() * 2.0 - 1.0).collect();
    // Run the filters over the loop once first, so they start where they end.
    let (mut low, mut bright) = (0.0, 0.0);
    for &noise in &white {
        low += (noise - low) * 0.3;
        bright += ((noise - low) - bright) * 0.7;
    }
    let mut mix: Vec<f32> = white
        .iter()
        .enumerate()
        .map(|(i, &noise)| {
            let t = i as f32 / SAMPLE_RATE as f32;
            low += (noise - low) * 0.3;
            bright += ((noise - low) - bright) * 0.7;
            INSECT_VOICES
                .iter()
                .map(|&(rate, swells, phase, tone)| {
                    let pulse = (0.5 + 0.5 * (TAU * rate * t).sin()).powi(4);
                    let swell = 0.5 + 0.5 * (TAU * swells * t / INSECT_LOOP + phase).sin();
                    let rasp = bright * 0.8 + (TAU * tone * t).sin() * 0.35;
                    rasp * pulse * swell * swell
                })
                .sum::<f32>()
        })
        .collect();
    let rms = (mix.iter().map(|s| s * s).sum::<f32>() / count as f32).sqrt();
    let gain = if rms > 0.0 { INSECT_RMS / rms } else { 1.0 };
    for sample in &mut mix {
        *sample *= gain;
    }
    encode_wav(count, mix)
}

/// Rushing water, a waterfall or a fast river: white noise through a
/// one-pole low-pass (~350 Hz) with a brown rumble and a hiss over it,
/// swelling with slow incommensurate LFOs. It was the ambience's wind until
/// players heard falling water in it, masking what happens around them.
/// The Harmont map has no river or waterfall yet (`world/hydrology.rs`), so
/// it plays nowhere; kept for the first one.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "no waterfall or fast river on the map yet")
)]
fn add_rushing_water(mix: &mut [f32], rng: &mut XorShift64) {
    let lp_alpha = 0.095; // ~350 Hz cutoff at 22050 Hz
    let mut lp = 0.0f32;
    let mut brown = 0.0f32;
    let mut air = 0.0f32;

    for (i, sample) in mix.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;

        let gust = 0.55
            + 0.35 * (TAU * 0.030 * t + 1.7).sin()
            + 0.25 * (TAU * 0.011 * t + 4.1).sin()
            + 0.15 * (TAU * 0.007 * t + 2.3).sin();
        let gust = gust.clamp(0.0, 1.5);

        let white = rng.next_f32() * 2.0 - 1.0;
        lp += lp_alpha * (white - lp);
        air += 0.38 * (white - air);
        brown = 0.992 * brown + 0.008 * white * 3.0;

        // The roar, its deep body and the spray's hiss.
        *sample += (lp * 0.50 + brown * 0.2 + (air - lp) * 0.30) * gust * 0.23;
    }
}

/// The drone: two detuned low sines beating slowly, with tremolo.
fn add_drone(mix: &mut [f32]) {
    for (i, sample) in mix.iter_mut().enumerate() {
        let t = i as f32 / SAMPLE_RATE as f32;
        let body = 0.5 * (TAU * 41.0 * t).sin() + 0.5 * (TAU * 44.7 * t + 0.5).sin();
        let harmonics = 0.42 * (TAU * 123.0 * t).sin() + 0.2 * (TAU * 178.8 * t).sin();
        let tremolo = 0.75 + 0.25 * (TAU * 0.07 * t).sin();
        *sample += (body * 0.45 + harmonics) * tremolo * 0.055;
    }
}

/// A single bird chirp: a quick descending frequency sweep with a sharp
/// attack and exponential decay.
fn render_chirp(mix: &mut [f32], start_secs: f32, f_start: f32, f_end: f32, amp: f32) {
    let dur = 0.16;
    let start = (start_secs * SAMPLE_RATE as f32) as usize;
    let len = (dur * SAMPLE_RATE as f32) as usize;
    let n = mix.len();

    for s in 0..len {
        let i = start + s;
        if i >= n {
            break;
        }
        let t = s as f32 / SAMPLE_RATE as f32;
        let phase = TAU * (f_start * t + 0.5 * (f_end - f_start) / dur * t * t);
        let env = (-t * 18.0).exp() * (1.0 - (-t * 400.0).exp());
        let harmonic = 0.4 * (phase * 2.0).sin();
        mix[i] += (phase.sin() + harmonic) * env * amp;
    }
}

/// Sparse distant birds: a handful of chirp bursts, some doubled like a
/// call-and-response.
fn add_birds(mix: &mut [f32], rng: &mut XorShift64) {
    let mut t = rng.range(6.0, 15.0);
    while t < (DURATION_SECS - 4) as f32 {
        let amp = rng.range(0.030, 0.055);
        let f = rng.range(2400.0, 3800.0);
        render_chirp(mix, t, f, f * 0.6, amp);
        if rng.next_f32() < 0.5 {
            render_chirp(mix, t + rng.range(0.3, 0.5), f * 1.15, f * 0.7, amp * 0.7);
        }
        t += rng.range(7.0, 18.0);
    }
}

/// Something unknown, far away: a deep moan — a slow descending sweep with
/// vibrato, echoed twice so it sounds like it comes from beyond the hills.
fn render_moan(mix: &mut [f32], start_secs: f32, f_start: f32, f_end: f32, dur: f32, amp: f32) {
    let start = (start_secs * SAMPLE_RATE as f32) as usize;
    let len = (dur * SAMPLE_RATE as f32) as usize;
    let n = mix.len();

    let mut sweep = |i: usize, gain: f32| {
        if i >= n {
            return;
        }
        let t = (i - start) as f32 / SAMPLE_RATE as f32;
        let f = f_start + (f_end - f_start) * (t / dur);
        let vibrato = 1.0 + 0.06 * (TAU * 4.7 * t).sin();
        let phase = TAU * f * vibrato * t;
        let env = (t / dur).powf(1.5) * (1.0 - (t / dur).powi(4));
        mix[i] += (phase.sin() + 0.35 * (phase * 0.5).sin()) * env * amp * gain;
    };

    for s in 0..len {
        let i = start + s;
        // Direct sound + two echo taps (0.45s and 0.9s delay).
        sweep(i, 1.0);
        let echo1 = i + (0.45 * SAMPLE_RATE as f32) as usize;
        let echo2 = i + (0.9 * SAMPLE_RATE as f32) as usize;
        if (s as f32 / SAMPLE_RATE as f32) < dur {
            sweep(echo1, 0.45);
            sweep(echo2, 0.2);
        }
    }
}

fn add_moans(mix: &mut [f32], rng: &mut XorShift64) {
    let mut t = rng.range(12.0, 25.0);
    while t < (DURATION_SECS - 10) as f32 {
        let dur = rng.range(3.5, 6.0);
        let f = rng.range(110.0, 150.0);
        render_moan(mix, t, f, f * 0.45, dur, rng.range(0.07, 0.10));
        t += rng.range(22.0, 40.0);
    }
}

/// A single metallic ping: high, pure, decaying fast, with one echo.
fn render_ping(mix: &mut [f32], start_secs: f32, f: f32, amp: f32) {
    let start = (start_secs * SAMPLE_RATE as f32) as usize;
    let len = (2.5 * SAMPLE_RATE as f32) as usize;
    let n = mix.len();

    for s in 0..len {
        let i = start + s;
        if i >= n {
            break;
        }
        let t = s as f32 / SAMPLE_RATE as f32;
        let env = (-t * 3.2).exp();
        mix[i] += (TAU * f * t).sin() * env * amp;

        let echo = i + (0.35 * SAMPLE_RATE as f32) as usize;
        if echo < n {
            mix[echo] += (TAU * f * (t - 0.35)).sin() * env * amp * 0.35;
        }
    }
}

fn add_pings(mix: &mut [f32], rng: &mut XorShift64) {
    let mut t = rng.range(20.0, 45.0);
    while t < (DURATION_SECS - 5) as f32 {
        render_ping(mix, t, rng.range(1050.0, 1450.0), rng.range(0.020, 0.035));
        t += rng.range(25.0, 55.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wav_header_is_well_formed() {
        let wav = encode_wav(1000, [0.0; 1000]);
        assert_eq!(&wav[0..4], b"RIFF");
        assert_eq!(&wav[8..12], b"WAVE");
        assert_eq!(&wav[12..16], b"fmt ");
        assert_eq!(&wav[36..40], b"data");
        // Data chunk size must match the declared length.
        let declared = u32::from_le_bytes(wav[40..44].try_into().expect("4 bytes"));
        assert_eq!(declared, 2000);
    }

    fn samples(wav: &[u8]) -> Vec<f32> {
        wav[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&c| i16::from_le_bytes(c) as f32 / i16::MAX as f32)
            .collect()
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    #[test]
    fn wav_decodes_to_expected_size() {
        let [base, birds, insects] = synth_ambience_stems();
        // 44-byte header + 2 bytes per sample.
        for wav in [&base, &birds] {
            assert_eq!(wav.len(), 44 + (SAMPLE_RATE * DURATION_SECS * 2) as usize);
        }
        assert_eq!(
            insects.len(),
            44 + 2 * (INSECT_LOOP * SAMPLE_RATE as f32) as usize
        );
        // The declared data size matches the buffer.
        for wav in [base, birds, insects] {
            let declared = u32::from_le_bytes(wav[40..44].try_into().expect("4 bytes"));
            assert_eq!(declared as usize, wav.len() - 44);
        }
    }

    #[test]
    // The base and the birds together play at RMS 0.13: the drone, moans,
    // pings and birds as loud as they were, without the rushing water that
    // brought the old loop to 0.19. The birds alone are sparse chirps, the
    // insects (RMS 0.02) a soft bed well under the base.
    fn ambience_is_loud_enough_to_hear() {
        let [base, birds, insects] = synth_ambience_stems();
        let (base, birds) = (samples(&base), samples(&birds));
        let mix: Vec<f32> = base.iter().zip(&birds).map(|(a, b)| a + b).collect();
        let rms_mix = rms(&mix);
        assert!((0.12..0.15).contains(&rms_mix), "ambience RMS {rms_mix}");
        assert!(rms(&birds) < 0.2 * rms(&base), "birds {}", rms(&birds));
        assert!(birds.iter().filter(|s| s.abs() > 1e-3).count() < birds.len() / 4);
        let insects = rms(&samples(&insects));
        assert!((0.015..0.03).contains(&insects), "insects RMS {insects}");
        // The insects stay a soft bed: under a fifth of the base's level.
        assert!(insects < 0.2 * rms(&base), "insects {insects} vs base");
    }

    /// Sample-to-sample roughness, RMS(diff) / RMS: near 0.8 for a noise
    /// bed, a few hundredths for low tones.
    fn roughness(samples: &[f32]) -> f32 {
        let steps: Vec<f32> = samples.windows(2).map(|w| w[1] - w[0]).collect();
        rms(&steps) / rms(samples)
    }

    #[test]
    // The base is tones (the drone, the moans, the pings) with no noise bed
    // under them: the rushing water that masked the Zone has left it.
    fn the_base_has_no_noise_bed() {
        let [base, ..] = synth_ambience_stems();
        let roughness = roughness(&samples(&base));
        assert!(roughness < 0.15, "base roughness {roughness}");
    }

    #[test]
    // Rushing water: a noise bed swelling and ebbing slowly, about half its
    // power in the low roar. Nothing plays it yet.
    fn rushing_water_is_a_swelling_low_roar() {
        let seconds = 30;
        let mut water = vec![0.0f32; (SAMPLE_RATE * seconds) as usize];
        add_rushing_water(&mut water, &mut XorShift64::new(0x5EED_20E0));
        let whole = rms(&water);
        assert!(roughness(&water) > 0.5, "roughness {}", roughness(&water));
        let seconds: Vec<f32> = water.chunks(SAMPLE_RATE as usize).map(rms).collect();
        let (quietest, loudest) = seconds
            .iter()
            .fold((f32::MAX, 0.0f32), |(lo, hi), &s| (lo.min(s), hi.max(s)));
        assert!(loudest > 2.0 * quietest, "{quietest} {loudest}");
        assert!(loudest > whole, "{loudest} {whole}");
        // A one-pole low-pass at about 1 kHz keeps most of its power.
        let mut low = 0.0;
        let roar: Vec<f32> = water
            .iter()
            .map(|&s| {
                low += (s - low) * 0.25;
                low
            })
            .collect();
        let share = (rms(&roar) / whole).powi(2);
        assert!(share > 0.45, "low share {share}");
    }

    #[test]
    // Every buzz repeats a whole number of times, so the loop has no seam.
    fn the_insects_loop_without_a_seam() {
        for (rate, swells, _, tone) in INSECT_VOICES {
            for cycles in [rate * INSECT_LOOP, swells, tone * INSECT_LOOP] {
                assert_eq!(cycles.fract(), 0.0, "{cycles}");
            }
        }
    }
}
