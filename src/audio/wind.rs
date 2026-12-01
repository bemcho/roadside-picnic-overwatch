//! The wind as it is heard. In a calm it is silent; each gust of
//! `world::Wind` (its `gust`, 0 to 1, swelling and fading over 4–10 s)
//! brings, while the plants bend and the coat swings:
//! - the air passing: a thin band of noise (700–3500 Hz, with a fainter
//!   2.5–6 kHz layer) wobbling slowly, a seamless loop whose gain follows
//!   `gust^1.3` (`air_gain`); no low rumble;
//! - air bursts (`PUFFS`): puffs of 0.25–0.7 s, quick to rise, of different
//!   sizes and colours, more of them and stronger as the gust rises;
//! - cloth slapping (`FLAPS`): the stalker's coat, on foot only, clusters of
//!   3–8 cracks of 10–25 ms fluttering at 7–12 Hz near the gust's peak, from
//!   a heavy hem to a light collar;
//! - whistles (`WHISTLES`): wind across holes, a narrow resonance excited by
//!   noise (the smaller the hole, the higher), of every kind: 700 Hz–5 kHz,
//!   0.3–2.8 s, steady, rising, falling, warbling, pulsing, overblown or a
//!   beating pair, faint to clear, common to rare, some only in the
//!   strongest gusts.
//!
//! Every loop and variant is synthesized once at startup (`WindSounds`).
//! `GustScheduler` picks the events from a generator seeded per gust, never
//! the same variant of a family twice in a row. Pausing drops the wind (the
//! `Wind` waits with the game), N mutes it, and it leaves with the Zone.

use std::f32::consts::{FRAC_1_SQRT_2, PI, TAU};

use bevy::audio::{AudioSink, AudioSinkPlayback, PlaybackSettings, Volume};
use bevy::prelude::*;

use crate::player::{Driving, Player};
use crate::states::{AppState, InGamePhase};
use crate::world::Wind;

use super::{AudioMode, SAMPLE_RATE, ambience::XorShift64, encode_wav};

/// Seconds in the air's loop: whole cycles of its wobble.
const AIR_LOOP: f32 = 10.0;
/// The air's wobble and the slower sway of its phase, in Hz: 9 and 4
/// cycles a loop.
const AIR_WOBBLE: [f32; 2] = [0.9, 0.4];
/// The air's level at a full gust: two thirds of the approved prototype's
/// 0.45, so a full gust over the ambience's loudest moan peaks no higher
/// than the old ambience did (`the_loudest_gust_leaves_the_mix_its_headroom`).
const AIR_LEVEL: f32 = 0.3;
/// Seconds the air's gain takes to ease about two thirds of the way to the
/// gust's: smooth enough not to click, quick enough to follow a swell.
const AIR_SMOOTHING: f32 = 0.15;
/// The generator's seed for the first gust; every gust takes its own.
const GUST_SEED: u64 = 0x6057_3D00;

/// The air's gain at `gust`: nothing in a calm, 1 at a full gust.
pub(super) fn air_gain(gust: f32) -> f32 {
    gust.clamp(0.0, 1.0).powf(1.3)
}

/// When a variant may play: from which gust on, and how often next to the
/// others (`weight`).
#[derive(Clone, Copy, Debug)]
pub(super) struct Odds {
    pub gust: f32,
    pub weight: f32,
}

impl Odds {
    /// In any gust its family sounds in, as often as most.
    const ANY: Self = Self::new(0.0, 1.0);

    const fn new(gust: f32, weight: f32) -> Self {
        Self { gust, weight }
    }
}

/// The wind's one-shots, by kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    Puff,
    Flap,
    Whistle,
}

impl Family {
    pub(super) const ALL: [Self; 3] = [Self::Puff, Self::Flap, Self::Whistle];

    /// Events a second at `gust`: none up to the family's onset, rising to
    /// its full cadence at a full gust. Puffs come with any gust, the coat
    /// and the whistles from about half way.
    pub(super) fn rate(self, gust: f32) -> f32 {
        let (onset, full) = match self {
            Self::Puff => (0.15, 2.2),
            Self::Flap => (0.5, 1.3),
            Self::Whistle => (0.4, 1.0),
        };
        ((gust - onset) / (1.0 - onset)).clamp(0.0, 1.0) * full
    }

    /// A variant's volume at `gust`, from its peak at a full gust: the
    /// puffs and whistles follow the gust, the coat's slaps its square.
    fn volume(self, gain: f32, gust: f32) -> f32 {
        match self {
            Self::Flap => gain * gust * gust,
            Self::Puff | Self::Whistle => gain * gust,
        }
    }

    /// The variants in its bank.
    fn variants(self) -> usize {
        match self {
            Self::Puff => PUFFS.len(),
            Self::Flap => FLAPS.len(),
            Self::Whistle => WHISTLES.len(),
        }
    }

    /// A variant's peak at a full gust, and its odds.
    fn traits(self, variant: usize) -> Option<(f32, Odds)> {
        match self {
            Self::Puff => PUFFS.get(variant).map(|p| (p.gain, p.odds)),
            Self::Flap => FLAPS.get(variant).map(|f| (f.gain, f.odds)),
            Self::Whistle => WHISTLES.get(variant).map(|w| (w.gain, w.odds)),
        }
    }
}

/// An air burst: its length, its band (`low` to `low * width` Hz), how
/// fast it rises, its peak at a full gust, and its odds.
pub(super) struct Puff {
    seconds: f32,
    low: f32,
    width: f32,
    rise: f32,
    gain: f32,
    odds: Odds,
}

/// The air bursts, from small bright flicks to big dark shoves (in strong
/// gusts only). Peaks 0.11–0.22 at a full gust, 0.6 of the prototype's
/// for headroom.
#[rustfmt::skip]
pub(super) const PUFFS: [Puff; 8] = [
    Puff { seconds: 0.25, low: 1100.0, width: 3.5, rise: 45.0, gain: 0.11, odds: Odds::ANY },
    Puff { seconds: 0.30, low: 850.0, width: 4.0, rise: 35.0, gain: 0.13, odds: Odds::ANY },
    Puff { seconds: 0.40, low: 650.0, width: 4.0, rise: 25.0, gain: 0.17, odds: Odds::ANY },
    Puff { seconds: 0.45, low: 520.0, width: 4.0, rise: 25.0, gain: 0.17, odds: Odds::ANY },
    // Narrow and hissy, a rasp of air through grass.
    Puff { seconds: 0.50, low: 1400.0, width: 2.5, rise: 20.0, gain: 0.12, odds: Odds::ANY },
    Puff { seconds: 0.55, low: 900.0, width: 3.0, rise: 30.0, gain: 0.14, odds: Odds::ANY },
    Puff { seconds: 0.60, low: 450.0, width: 4.5, rise: 18.0, gain: 0.19, odds: Odds::new(0.55, 0.8) },
    Puff { seconds: 0.70, low: 400.0, width: 3.5, rise: 12.0, gain: 0.22, odds: Odds::new(0.7, 0.6) },
];

/// The coat slapping: how many cracks, how fast they flutter (Hz), each
/// crack's length, its band (Hz), its peak at a full gust, and its odds.
pub(super) struct Flap {
    cracks: usize,
    flutter: f32,
    crack: f32,
    low: f32,
    high: f32,
    gain: f32,
    odds: Odds,
}

/// The coat's slaps, from the heavy hem (slow, long, low cracks) to the
/// light collar and a flag-like flutter. Peaks 0.11–0.2 at a full gust, 0.6
/// of the prototype's for headroom.
#[rustfmt::skip]
pub(super) const FLAPS: [Flap; 8] = [
    Flap { cracks: 3, flutter: 7.0, crack: 0.025, low: 150.0, high: 1200.0, gain: 0.19, odds: Odds::ANY },
    Flap { cracks: 5, flutter: 7.5, crack: 0.022, low: 180.0, high: 1400.0, gain: 0.2, odds: Odds::ANY },
    Flap { cracks: 5, flutter: 8.5, crack: 0.020, low: 220.0, high: 1800.0, gain: 0.18, odds: Odds::ANY },
    Flap { cracks: 4, flutter: 9.5, crack: 0.018, low: 250.0, high: 2200.0, gain: 0.18, odds: Odds::ANY },
    Flap { cracks: 6, flutter: 10.0, crack: 0.016, low: 300.0, high: 2500.0, gain: 0.16, odds: Odds::ANY },
    Flap { cracks: 7, flutter: 11.0, crack: 0.012, low: 400.0, high: 3000.0, gain: 0.13, odds: Odds::ANY },
    Flap { cracks: 3, flutter: 11.5, crack: 0.014, low: 350.0, high: 2800.0, gain: 0.11, odds: Odds::ANY },
    Flap { cracks: 8, flutter: 12.0, crack: 0.010, low: 450.0, high: 3200.0, gain: 0.12, odds: Odds::new(0.75, 0.7) },
];

/// How a whistle's pitch and loudness move.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Tone {
    Steady,
    /// Up by a third over its length.
    Rising,
    /// Down by a third over its length.
    Falling,
    /// A fast vibrato, 6.5 Hz.
    Warbling,
    /// Swelling and fading five times a second.
    Pulsing,
    /// Blown so hard it leaps to its octave at the peak.
    Overblown,
    /// Two holes of nearly one size, beating against each other.
    Beating,
}

/// A hole the wind whistles across: its tone, its pitch (Hz; the smaller
/// the hole, the higher), its length, its peak at a full gust, and its odds.
pub(super) struct Whistle {
    tone: Tone,
    pitch: f32,
    seconds: f32,
    gain: f32,
    odds: Odds,
}

/// The whistles: common short chirps from any gust worth whistling in,
/// longer calls from gust 0.5, strong calls from 0.75 and rare long moans
/// only in the strongest gusts. Peaks 0.04 (faint) to 0.18 (clear), 0.75 of
/// the prototype's 0.2 for headroom.
#[rustfmt::skip]
pub(super) const WHISTLES: [Whistle; 21] = [
    // Common chirps.
    Whistle { tone: Tone::Steady, pitch: 2600.0, seconds: 0.35, gain: 0.08, odds: Odds::new(0.4, 3.0) },
    Whistle { tone: Tone::Rising, pitch: 3400.0, seconds: 0.3, gain: 0.06, odds: Odds::new(0.4, 3.0) },
    Whistle { tone: Tone::Falling, pitch: 1800.0, seconds: 0.45, gain: 0.09, odds: Odds::new(0.4, 2.5) },
    Whistle { tone: Tone::Pulsing, pitch: 4200.0, seconds: 0.5, gain: 0.05, odds: Odds::new(0.4, 2.0) },
    Whistle { tone: Tone::Steady, pitch: 5000.0, seconds: 0.3, gain: 0.04, odds: Odds::new(0.4, 2.0) },
    Whistle { tone: Tone::Warbling, pitch: 1400.0, seconds: 0.6, gain: 0.09, odds: Odds::new(0.4, 2.0) },
    // Longer calls.
    Whistle { tone: Tone::Steady, pitch: 1150.0, seconds: 1.0, gain: 0.12, odds: Odds::new(0.5, 1.2) },
    Whistle { tone: Tone::Rising, pitch: 1700.0, seconds: 1.2, gain: 0.11, odds: Odds::new(0.5, 1.2) },
    Whistle { tone: Tone::Falling, pitch: 2900.0, seconds: 0.9, gain: 0.08, odds: Odds::new(0.5, 1.2) },
    Whistle { tone: Tone::Warbling, pitch: 2200.0, seconds: 1.4, gain: 0.11, odds: Odds::new(0.5, 1.2) },
    Whistle { tone: Tone::Overblown, pitch: 900.0, seconds: 1.1, gain: 0.12, odds: Odds::new(0.5, 1.2) },
    Whistle { tone: Tone::Beating, pitch: 1600.0, seconds: 1.3, gain: 0.11, odds: Odds::new(0.5, 1.2) },
    Whistle { tone: Tone::Pulsing, pitch: 1250.0, seconds: 1.0, gain: 0.1, odds: Odds::new(0.5, 1.2) },
    Whistle { tone: Tone::Steady, pitch: 3800.0, seconds: 0.8, gain: 0.06, odds: Odds::new(0.5, 1.2) },
    // Strong gusts only.
    Whistle { tone: Tone::Overblown, pitch: 1300.0, seconds: 1.8, gain: 0.15, odds: Odds::new(0.75, 0.8) },
    Whistle { tone: Tone::Rising, pitch: 2400.0, seconds: 1.6, gain: 0.14, odds: Odds::new(0.75, 0.8) },
    Whistle { tone: Tone::Beating, pitch: 3100.0, seconds: 1.5, gain: 0.09, odds: Odds::new(0.75, 0.8) },
    Whistle { tone: Tone::Warbling, pitch: 700.0, seconds: 2.0, gain: 0.17, odds: Odds::new(0.75, 0.8) },
    // Rare long moans in the strongest gusts.
    Whistle { tone: Tone::Steady, pitch: 760.0, seconds: 2.8, gain: 0.18, odds: Odds::new(0.85, 0.3) },
    Whistle { tone: Tone::Falling, pitch: 1050.0, seconds: 2.5, gain: 0.17, odds: Odds::new(0.85, 0.3) },
    Whistle { tone: Tone::Beating, pitch: 880.0, seconds: 2.6, gain: 0.15, odds: Odds::new(0.85, 0.3) },
];

/// One of the wind's one-shots, to play now at `volume`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Gusted {
    pub family: Family,
    pub variant: usize,
    pub volume: f32,
}

/// Picks the wind's one-shots as a gust blows: each family's events come at
/// its `Family::rate`, each a variant drawn by its `Odds` from a generator
/// seeded for this gust, never the one the family played last.
#[derive(Default)]
pub(super) struct GustScheduler {
    /// Gusts blown so far.
    gusts: u64,
    /// This gust's generator; none in a calm.
    rng: Option<XorShift64>,
    /// Each family's countdown to its next event, in events.
    due: [f32; 3],
    /// Each family's last variant.
    last: [Option<usize>; 3],
}

impl GustScheduler {
    /// The events of the `dt` seconds just blown at `gust`; the coat slaps
    /// only `on_foot`.
    pub(super) fn advance(&mut self, gust: f32, dt: f32, on_foot: bool) -> Vec<Gusted> {
        if gust <= 0.0 {
            self.rng = None;
            return Vec::new();
        }
        if self.rng.is_none() {
            self.gusts += 1;
            let seed = GUST_SEED.wrapping_add(self.gusts.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            let mut rng = XorShift64::new(seed);
            self.due = Family::ALL.map(|_| rng.range(0.2, 1.0));
            self.rng = Some(rng);
        }
        let mut events = Vec::new();
        for family in Family::ALL {
            if family == Family::Flap && !on_foot {
                continue;
            }
            let f = family as usize;
            self.due[f] -= family.rate(gust) * dt;
            while self.due[f] <= 0.0 {
                let Some(rng) = self.rng.as_mut() else {
                    break;
                };
                self.due[f] += rng.range(0.5, 1.5);
                events.extend(self.pick(family, gust));
            }
        }
        events
    }

    /// A variant of `family` open at `gust`, drawn by weight, not the last.
    fn pick(&mut self, family: Family, gust: f32) -> Option<Gusted> {
        let last = self.last[family as usize];
        let open = |variant: &usize| {
            last != Some(*variant) && family.traits(*variant).is_some_and(|(_, o)| o.gust <= gust)
        };
        let weight = |variant: usize| family.traits(variant).map_or(0.0, |(_, o)| o.weight);
        let total: f32 = (0..family.variants()).filter(open).map(weight).sum();
        let mut roll = self.rng.as_mut()?.next_f32() * total;
        let variant = (0..family.variants())
            .filter(open)
            .find(|&variant| {
                roll -= weight(variant);
                roll < 0.0
            })
            // Rounding can leave the roll at the very top.
            .or_else(|| (0..family.variants()).rev().find(open))?;
        self.last[family as usize] = Some(variant);
        let (gain, _) = family.traits(variant)?;
        Some(Gusted {
            family,
            variant,
            volume: family.volume(gain, gust),
        })
    }
}

/// Every wind clip, made once.
#[derive(Resource)]
pub(super) struct WindSounds {
    air: Handle<AudioSource>,
    puffs: Vec<Handle<AudioSource>>,
    flaps: Vec<Handle<AudioSource>>,
    whistles: Vec<Handle<AudioSource>>,
}

impl WindSounds {
    fn clip(&self, gusted: Gusted) -> Option<&Handle<AudioSource>> {
        match gusted.family {
            Family::Puff => self.puffs.get(gusted.variant),
            Family::Flap => self.flaps.get(gusted.variant),
            Family::Whistle => self.whistles.get(gusted.variant),
        }
    }
}

pub(super) fn load_wind_sounds(mut commands: Commands, mut bank: ResMut<Assets<AudioSource>>) {
    let mut clip = |samples: Vec<f32>| {
        bank.add(AudioSource {
            bytes: encode_wav(samples.len(), samples),
        })
    };
    commands.insert_resource(WindSounds {
        air: clip(air_loop()),
        puffs: PUFFS.iter().map(|p| clip(puff(p))).collect(),
        flaps: FLAPS.iter().map(|f| clip(flap(f))).collect(),
        whistles: WHISTLES.iter().map(|w| clip(whistle(w))).collect(),
    });
}

/// A second-order filter from the RBJ cookbook, in transposed direct form
/// II, so it can be retuned between samples.
#[derive(Clone, Copy, Default)]
struct Biquad {
    b: [f32; 3],
    a: [f32; 2],
    z: [f32; 2],
}

#[derive(Clone, Copy)]
enum Pass {
    Low,
    High,
    /// Unit gain at the centre.
    Band,
}

impl Biquad {
    fn new(pass: Pass, frequency: f32, q: f32) -> Self {
        let mut filter = Self::default();
        filter.tune(pass, frequency, q);
        filter
    }

    /// New coefficients; the state stays.
    fn tune(&mut self, pass: Pass, frequency: f32, q: f32) {
        let (sin, cos) = (TAU * frequency / SAMPLE_RATE as f32).sin_cos();
        let alpha = sin / (2.0 * q);
        let a0 = 1.0 + alpha;
        let b = match pass {
            Pass::Low => [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0],
            Pass::High => [(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0],
            Pass::Band => [alpha, 0.0, -alpha],
        };
        self.b = b.map(|v| v / a0);
        self.a = [-2.0 * cos / a0, (1.0 - alpha) / a0];
    }

    fn run(&mut self, x: f32) -> f32 {
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

/// A band from `low` to `high` Hz: Butterworth high- and low-passes in turn.
struct Band([Biquad; 2]);

impl Band {
    fn new(low: f32, high: f32) -> Self {
        Self([
            Biquad::new(Pass::High, low, FRAC_1_SQRT_2),
            Biquad::new(Pass::Low, high, FRAC_1_SQRT_2),
        ])
    }

    fn run(&mut self, x: f32) -> f32 {
        let [high, low] = &mut self.0;
        low.run(high.run(x))
    }
}

/// Samples in `seconds`.
fn samples(seconds: f32) -> usize {
    (seconds * SAMPLE_RATE as f32) as usize
}

/// White noise in `[-1, 1)`.
fn white(rng: &mut XorShift64) -> f32 {
    rng.next_f32() * 2.0 - 1.0
}

/// A variant's own seed, from two of its numbers.
fn seed(a: f32, b: f32) -> u64 {
    (u64::from(a.to_bits()) << 32) ^ u64::from(b.to_bits())
}

/// `sound` scaled to peak at 1, so a variant's volume is its peak.
fn to_peak(mut sound: Vec<f32>) -> Vec<f32> {
    let peak = sound.iter().fold(0.0f32, |m, s| m.max(s.abs()));
    if peak > 0.0 {
        sound.iter_mut().for_each(|s| *s /= peak);
    }
    sound
}

/// The air passing at a full gust: one loop of `AIR_LOOP` seconds.
fn air_loop() -> Vec<f32> {
    let mut rng = XorShift64::new(0xA1_2BA5_5ED0);
    let noise: Vec<[f32; 2]> = (0..samples(AIR_LOOP))
        .map(|_| [white(&mut rng), white(&mut rng)])
        .collect();
    let (mut body, mut hiss) = (Band::new(700.0, 3500.0), Band::new(2500.0, 6000.0));
    // Run the filters over the loop once first, so they start where they end.
    for [a, b] in &noise {
        body.run(*a);
        hiss.run(*b);
    }
    let [wobble, sway] = AIR_WOBBLE;
    noise
        .iter()
        .enumerate()
        .map(|(i, [a, b])| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let wobble = 0.75 + 0.25 * (TAU * wobble * t + 2.0 * (TAU * sway * t).sin()).sin();
            (body.run(*a) * 0.6 + hiss.run(*b) * 0.25) * wobble * AIR_LEVEL
        })
        .collect()
}

/// A puff: band-passed noise rising fast and dying away.
fn puff(spec: &Puff) -> Vec<f32> {
    let count = samples(spec.seconds);
    let mut rng = XorShift64::new(seed(spec.low, spec.seconds));
    let mut band = Band::new(spec.low, spec.low * spec.width);
    let sound = (0..count)
        .map(|i| {
            let k = i as f32 / count as f32;
            // Its last twentieth closes it to rest.
            let close = ((1.0 - k) * 20.0).min(1.0);
            let envelope = (1.0 - (-k * spec.rise).exp()) * (-k * 4.5).exp() * close;
            band.run(white(&mut rng)) * envelope
        })
        .collect();
    to_peak(sound)
}

/// A cluster of the coat's cracks: short band-passed snaps at its flutter,
/// each a little off the beat and of its own strength.
fn flap(spec: &Flap) -> Vec<f32> {
    let gap = 1.0 / spec.flutter;
    let crack = samples(spec.crack);
    let mut sound = vec![0.0; samples((spec.cracks - 1) as f32 * gap + spec.crack + 0.03)];
    let mut rng = XorShift64::new(seed(spec.flutter, spec.crack));
    for c in 0..spec.cracks {
        let start = samples(0.01 + c as f32 * gap + rng.range(-0.01, 0.01));
        let strength = rng.range(0.6, 1.0);
        let mut band = Band::new(spec.low, spec.high);
        for (i, slot) in sound[start..].iter_mut().take(crack).enumerate() {
            let k = i as f32 / crack as f32;
            let envelope = (-k * 9.0).exp() * (1.0 - (-k * 60.0).exp());
            *slot += band.run(white(&mut rng)) * envelope * strength;
        }
    }
    to_peak(sound)
}

/// A whistle: noise through a narrow resonance at the hole's pitch (and, as
/// its tone has it, its octave or its twin), wavering, swelling and fading.
fn whistle(spec: &Whistle) -> Vec<f32> {
    let count = samples(spec.seconds);
    let mut rng = XorShift64::new(seed(spec.pitch, spec.seconds));
    let drift = rng.range(0.0, TAU);
    // A beating pair rings longer, so the two pitches beat audibly.
    let q = if spec.tone == Tone::Beating {
        160.0
    } else {
        60.0
    };
    let mut holes = [Biquad::default(); 2];
    let sound = (0..count)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let k = i as f32 / count as f32;
            // Retuned every 32 samples: often enough for a smooth glide.
            if i % 32 == 0 {
                let pitches = whistle_pitches(spec, k, t, drift);
                for (hole, pitch) in holes.iter_mut().zip(pitches) {
                    hole.tune(Pass::Band, pitch, q);
                }
            }
            let noise = white(&mut rng);
            let [first, second] = holes.each_mut().map(|hole| hole.run(noise));
            let swell = (PI * k).sin().powi(2);
            let voice = match spec.tone {
                Tone::Overblown => first * (1.0 - 0.7 * swell) + second * 0.8 * swell,
                Tone::Beating => (first + second) * 0.5,
                Tone::Pulsing => first * (0.55 + 0.45 * (TAU * 5.0 * t).sin()),
                _ => first,
            };
            voice * swell
        })
        .collect();
    to_peak(sound)
}

/// A whistle's two pitches `k` of the way through it, `t` seconds in: the
/// hole's, wavering, and its octave (overblown) or its twin (beating).
fn whistle_pitches(spec: &Whistle, k: f32, t: f32, drift: f32) -> [f32; 2] {
    let waver = 1.0 + 0.02 * (TAU * 3.1 * t).sin() + 0.012 * (TAU * 0.7 * t + drift).sin();
    let glide = match spec.tone {
        Tone::Rising => 0.85 + 0.3 * k,
        Tone::Falling => 1.15 - 0.3 * k,
        Tone::Warbling => 1.0 + 0.05 * (TAU * 6.5 * t).sin(),
        _ => 1.0,
    };
    let pitch = spec.pitch * waver * glide;
    let second = match spec.tone {
        Tone::Overblown => pitch * 2.0,
        Tone::Beating => pitch + 6.0,
        _ => pitch,
    };
    [pitch, second]
}

/// The air's loop, its gain now.
#[derive(Component, Debug)]
pub(super) struct WindAir {
    pub gain: f32,
}

/// One of the wind's one-shots, playing.
#[derive(Component)]
pub(super) struct WindCue;

/// Keeps the air's loop playing while the game runs, its gain eased to
/// `air_gain` of the gust, so a calm is silent and each gust hears another
/// stretch of the loop; paused, the air and every wind one-shot are
/// dropped, as the `Wind` waits with the game.
pub(super) fn sync_wind_air(
    mut commands: Commands,
    (sounds, mode, phase, time): (
        Res<WindSounds>,
        Res<AudioMode>,
        Res<State<InGamePhase>>,
        Res<Time>,
    ),
    wind: Option<Res<Wind>>,
    mut air: Query<(Entity, &mut WindAir, Option<&mut AudioSink>)>,
    cues: Query<Entity, With<WindCue>>,
) {
    if *phase.get() != InGamePhase::Running {
        for entity in air.iter().map(|(entity, ..)| entity).chain(&cues) {
            commands.entity(entity).despawn();
        }
        return;
    }
    let Ok((_, mut air, sink)) = air.single_mut() else {
        commands.spawn((
            WindAir { gain: 0.0 },
            AudioPlayer(sounds.air.clone()),
            mode.settings(PlaybackSettings::LOOP.with_volume(Volume::Linear(0.0))),
            DespawnOnExit(AppState::InGame),
        ));
        return;
    };
    let target = wind.map_or(0.0, |wind| air_gain(wind.gust));
    air.gain += (target - air.gain) * (1.0 - (-time.delta_secs() / AIR_SMOOTHING).exp());
    if let Some(mut sink) = sink {
        sink.set_volume(Volume::Linear(air.gain));
    }
}

/// Plays the gust's puffs and whistles and, on foot, the coat's slaps.
pub(super) fn play_wind_gusts(
    mut commands: Commands,
    (sounds, mode, time): (Res<WindSounds>, Res<AudioMode>, Res<Time>),
    wind: Option<Res<Wind>>,
    stalker: Query<Has<Driving>, With<Player>>,
    mut scheduler: Local<GustScheduler>,
) {
    let Some(wind) = wind else {
        return;
    };
    let on_foot = stalker.single().is_ok_and(|driving| !driving);
    for gusted in scheduler.advance(wind.gust, time.delta_secs(), on_foot) {
        let Some(clip) = sounds.clip(gusted) else {
            continue;
        };
        commands.spawn((
            WindCue,
            AudioPlayer(clip.clone()),
            mode.settings(PlaybackSettings::DESPAWN.with_volume(Volume::Linear(gusted.volume))),
            DespawnOnExit(AppState::InGame),
        ));
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::audio::ambience::synth_ambience_stems;

    /// The scheduler's events over `seconds` of a steady `gust`, at 60 frames
    /// a second.
    fn blow(scheduler: &mut GustScheduler, gust: f32, seconds: f32, on_foot: bool) -> Vec<Gusted> {
        let frames = (seconds * 60.0) as usize;
        (0..frames)
            .flat_map(|_| scheduler.advance(gust, 1.0 / 60.0, on_foot))
            .collect()
    }

    fn count(events: &[Gusted], family: Family) -> usize {
        events.iter().filter(|e| e.family == family).count()
    }

    fn rms(samples: &[f32]) -> f32 {
        (samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32).sqrt()
    }

    fn peak(samples: &[f32]) -> f32 {
        samples.iter().fold(0.0, |m, s| m.max(s.abs()))
    }

    /// Zero crossings a second: about twice the pitch of a narrow band.
    fn crossings(samples: &[f32]) -> f32 {
        let flips = samples
            .windows(2)
            .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
            .count();
        flips as f32 * SAMPLE_RATE as f32 / samples.len() as f32
    }

    #[test]
    // A calm is silent: no air and no one-shot.
    fn a_calm_is_silent() {
        assert_eq!(air_gain(0.0), 0.0);
        let mut scheduler = GustScheduler::default();
        assert!(blow(&mut scheduler, 0.0, 120.0, true).is_empty());
    }

    #[test]
    // The air follows gust^1.3: nothing in a calm, full at a full gust,
    // rising all the way.
    fn the_air_follows_the_gust() {
        assert_eq!(air_gain(1.0), 1.0);
        assert!((air_gain(0.5) - 0.5f32.powf(1.3)).abs() < 1e-6);
        let gains: Vec<f32> = (0..=20).map(|i| air_gain(i as f32 / 20.0)).collect();
        assert!(gains.windows(2).all(|w| w[1] > w[0]), "{gains:?}");
        assert_eq!(air_gain(-0.1), 0.0);
        assert_eq!(air_gain(1.5), 1.0);
    }

    #[test]
    // A light gust brings only puffs; a stronger one more of them, and
    // whistles and slaps from about half way; a full gust the most of all.
    fn the_events_come_faster_as_the_gust_rises() {
        let counts = |gust| {
            let events = blow(&mut GustScheduler::default(), gust, 300.0, true);
            Family::ALL.map(|family| count(&events, family))
        };
        let [light, middle, full] = [0.3, 0.7, 1.0].map(counts);
        let [puffs, flaps, whistles] = [0, 1, 2];
        assert!(light[puffs] > 0 && light[flaps] == 0 && light[whistles] == 0);
        for family in [puffs, flaps, whistles] {
            assert!(full[family] > middle[family], "{middle:?} {full:?}");
            assert!(middle[family] > light[family], "{light:?} {middle:?}");
        }
        // Puffs a second or two at the peak, a slap cluster about every
        // second, a whistle about every second.
        let per_second = full.map(|n| n as f32 / 300.0);
        assert!((1.6..2.8).contains(&per_second[puffs]), "{per_second:?}");
        assert!((0.9..1.8).contains(&per_second[flaps]), "{per_second:?}");
        assert!((0.6..1.4).contains(&per_second[whistles]), "{per_second:?}");
        for family in Family::ALL {
            assert_eq!(family.rate(0.0), 0.0);
        }
    }

    #[test]
    // The coat slaps only on foot; the puffs and whistles blow either way.
    fn the_coat_slaps_only_on_foot() {
        let seated = blow(&mut GustScheduler::default(), 1.0, 120.0, false);
        assert_eq!(count(&seated, Family::Flap), 0);
        assert!(count(&seated, Family::Puff) > 0 && count(&seated, Family::Whistle) > 0);
        let walking = blow(&mut GustScheduler::default(), 1.0, 120.0, true);
        assert!(count(&walking, Family::Flap) > 0);
    }

    #[test]
    // Every family plays all kinds: never one variant twice in a row, every
    // variant heard over many strong gusts, and the louder one-shots in the
    // louder gusts.
    fn no_variant_plays_twice_in_a_row_and_every_one_is_heard() {
        let mut scheduler = GustScheduler::default();
        let mut events = Vec::new();
        for _ in 0..60 {
            events.extend(blow(&mut scheduler, 1.0, 8.0, true));
            blow(&mut scheduler, 0.0, 1.0, true);
        }
        for family in Family::ALL {
            let played: Vec<usize> = events
                .iter()
                .filter(|e| e.family == family)
                .map(|e| e.variant)
                .collect();
            assert!(played.windows(2).all(|w| w[0] != w[1]), "{family:?}");
            for variant in 0..family.variants() {
                assert!(played.contains(&variant), "{family:?} {variant}");
            }
        }
        let quiet = blow(&mut GustScheduler::default(), 0.75, 60.0, true);
        let loud = blow(&mut GustScheduler::default(), 1.0, 60.0, true);
        let mean =
            |events: &[Gusted]| events.iter().map(|e| e.volume).sum::<f32>() / events.len() as f32;
        assert!(
            mean(&loud) > mean(&quiet),
            "{} {}",
            mean(&quiet),
            mean(&loud)
        );
    }

    #[test]
    // The same gust blows the same way every run; the next gust differently.
    fn each_gust_is_seeded_and_the_next_differs() {
        let gust = |scheduler: &mut GustScheduler| blow(scheduler, 1.0, 8.0, true);
        let (mut a, mut b) = (GustScheduler::default(), GustScheduler::default());
        let first = gust(&mut a);
        assert_eq!(first, gust(&mut b));
        blow(&mut a, 0.0, 1.0, true);
        let second = gust(&mut a);
        assert!(!first.is_empty() && second != first);
    }

    #[test]
    // Whistles of every kind: pitches from 700 Hz to 5 kHz, lengths from a
    // 0.3 s chirp to 2.5 s or longer, every tone, faint to clear, common to
    // rare, some only in the strongest gusts.
    fn the_whistles_are_all_kinds() {
        let span = |values: Vec<f32>| {
            values
                .iter()
                .fold((f32::MAX, 0.0f32), |(lo, hi), &v| (lo.min(v), hi.max(v)))
        };
        let (low, high) = span(WHISTLES.iter().map(|w| w.pitch).collect());
        assert!(low <= 760.0 && high >= 4800.0, "{low} {high}");
        let (short, long) = span(WHISTLES.iter().map(|w| w.seconds).collect());
        assert!(short <= 0.3 && long >= 2.5, "{short} {long}");
        let (faint, clear) = span(WHISTLES.iter().map(|w| w.gain).collect());
        assert!(clear >= 4.0 * faint, "{faint} {clear}");
        let (rare, common) = span(WHISTLES.iter().map(|w| w.odds.weight).collect());
        assert!(common >= 6.0 * rare, "{rare} {common}");
        assert!(WHISTLES.iter().any(|w| w.odds.gust >= 0.85));
        for tone in [
            Tone::Steady,
            Tone::Rising,
            Tone::Falling,
            Tone::Warbling,
            Tone::Pulsing,
            Tone::Overblown,
            Tone::Beating,
        ] {
            assert!(WHISTLES.iter().any(|w| w.tone == tone), "{tone:?}");
        }
        // The puffs and the slaps vary too.
        let (small, big) = span(PUFFS.iter().map(|p| p.seconds).collect());
        assert!(small <= 0.25 && big >= 0.7, "{small} {big}");
        let (dark, bright) = span(PUFFS.iter().map(|p| p.low).collect());
        assert!(bright >= 2.0 * dark, "{dark} {bright}");
        let (slow, fast) = span(FLAPS.iter().map(|f| f.flutter).collect());
        assert!(slow <= 7.0 && fast >= 12.0, "{slow} {fast}");
        let (few, many) = span(FLAPS.iter().map(|f| f.cracks as f32).collect());
        assert!(few <= 3.0 && many >= 8.0, "{few} {many}");
    }

    #[test]
    // A steady whistle sings at its hole's pitch: the smaller, the higher.
    fn a_whistle_sings_at_its_pitch() {
        for spec in WHISTLES.iter().filter(|w| w.tone == Tone::Steady) {
            let sound = whistle(spec);
            assert_eq!(
                sound.len(),
                (spec.seconds * SAMPLE_RATE as f32) as usize,
                "{}",
                spec.pitch
            );
            // The loud middle half, where the envelope holds.
            let middle = &sound[sound.len() / 4..sound.len() * 3 / 4];
            let pitch = crossings(middle) / 2.0;
            assert!(
                (pitch / spec.pitch - 1.0).abs() < 0.1,
                "{} sings at {pitch}",
                spec.pitch
            );
        }
    }

    #[test]
    // Every one-shot starts and ends at rest and peaks at 1 (its gain is
    // its volume); a puff rises within a tenth of its length.
    fn the_one_shots_are_whole() {
        let clips = PUFFS
            .iter()
            .map(puff)
            .chain(FLAPS.iter().map(flap))
            .chain(WHISTLES.iter().map(whistle));
        for clip in clips {
            assert!((peak(&clip) - 1.0).abs() < 1e-4, "{}", peak(&clip));
            assert!(clip[0].abs() < 0.05 && clip[clip.len() - 1].abs() < 0.05);
        }
        for spec in &PUFFS {
            let clip = puff(spec);
            let top = clip
                .iter()
                .position(|s| s.abs() > 0.5)
                .expect("a puff rises");
            assert!(top < clip.len() / 4, "{} {top}", spec.seconds);
        }
    }

    #[test]
    // The air is a thin band with no rumble, and its loop has no seam: the
    // step from its end back to its start is no bigger than its steps.
    fn the_air_loops_without_a_seam_or_a_rumble() {
        let air = air_loop();
        assert_eq!(air.len(), (AIR_LOOP * SAMPLE_RATE as f32) as usize);
        for rate in AIR_WOBBLE {
            assert_eq!((rate * AIR_LOOP).fract(), 0.0, "{rate}");
        }
        let steps: Vec<f32> = air.windows(2).map(|w| w[1] - w[0]).collect();
        let seam = (air[0] - air[air.len() - 1]).abs();
        assert!(
            seam < 3.0 * rms(&steps),
            "seam {seam} steps {}",
            rms(&steps)
        );
        // Two one-pole low-passes at about 200 Hz keep almost nothing of it.
        let (mut low, mut lower) = (0.0, 0.0);
        let rumble: Vec<f32> = air
            .iter()
            .map(|&s| {
                low += (s - low) * 0.055;
                lower += (low - lower) * 0.055;
                lower
            })
            .collect();
        assert!(
            rms(&rumble) < 0.1 * rms(&air),
            "{} {}",
            rms(&rumble),
            rms(&air)
        );
        // The air at a full gust is two thirds as loud as the prototype's
        // (RMS 0.067 here, 0.075 in its render at the gust's peak).
        assert!((0.035..0.06).contains(&rms(&air)), "air RMS {}", rms(&air));
    }

    /// The wind of one strong gust (a swell and fade of 9 s peaking at
    /// `top`), mixed as the game sums its sinks: the air's loop times its
    /// eased gain plus each one-shot at its volume.
    fn render_gust(scheduler: &mut GustScheduler, top: f32, air: &[f32]) -> Vec<f32> {
        let clips = [
            PUFFS.iter().map(puff).collect::<Vec<_>>(),
            FLAPS.iter().map(flap).collect(),
            WHISTLES.iter().map(whistle).collect(),
        ];
        let rate = SAMPLE_RATE as usize;
        let mut out = vec![0.0f32; 12 * rate];
        let frame = rate / 60;
        let mut gain = 0.0;
        for (f, start) in (0..out.len()).step_by(frame).enumerate() {
            let t = f as f32 / 60.0;
            let gust = if t < 9.0 {
                (PI * t / 9.0).sin().powi(2) * top
            } else {
                0.0
            };
            gain += (air_gain(gust) - gain) * (1.0 - (-1.0 / 60.0 / AIR_SMOOTHING).exp());
            for i in start..(start + frame).min(out.len()) {
                out[i] += air[i % air.len()] * gain;
            }
            for event in scheduler.advance(gust, 1.0 / 60.0, true) {
                let clip = &clips[event.family as usize][event.variant];
                for (i, s) in clip.iter().enumerate() {
                    if let Some(slot) = out.get_mut(start + i) {
                        *slot += s * event.volume;
                    }
                }
            }
        }
        out
    }

    #[test]
    // Headroom: with the rushing water gone, the ambience plus a full gust
    // every 24 s over its whole loop, wherever the gusts fall, peaks no
    // higher than the old ambience (base and birds, 0.80) did alone; a
    // gust's wind alone peaks near 0.3 (the prototype's 0.45 did not fit).
    fn the_loudest_gust_leaves_the_mix_its_headroom() {
        let decode = |wav: &[u8]| -> Vec<f32> {
            wav[44..]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&c| i16::from_le_bytes(c) as f32 / i16::MAX as f32)
                .collect()
        };
        let [base, birds, _] = synth_ambience_stems();
        let mix: Vec<f32> = decode(&base)
            .iter()
            .zip(decode(&birds))
            .map(|(a, b)| a + b)
            .collect();
        let calm = peak(&mix);
        let air = air_loop();
        let mut scheduler = GustScheduler::default();
        let gusts: Vec<Vec<f32>> = (0..7)
            .map(|_| render_gust(&mut scheduler, 1.0, &air))
            .collect();
        let loudest = gusts.iter().map(|gust| peak(gust)).fold(0.0, f32::max);
        assert!(loudest < 0.35, "a gust's wind peaks at {loudest}");
        let rate = SAMPLE_RATE as usize;
        for offset in [0, 6, 12, 18] {
            let mut windy = mix.clone();
            let starts = (offset * rate..windy.len()).step_by(24 * rate);
            for (start, gust) in starts.zip(gusts.iter().cycle()) {
                for (slot, s) in windy[start..].iter_mut().zip(gust) {
                    *slot += s;
                }
            }
            let windy = peak(&windy);
            assert!(windy <= 0.80, "offset {offset}: calm {calm} windy {windy}");
        }
    }

    /// The wind's systems on a running game, with the clips built.
    fn wind_app(mode: AudioMode, gust: f32) -> App {
        let mut app = App::new();
        app.init_resource::<Assets<AudioSource>>()
            .insert_resource(mode)
            .insert_resource(State::new(InGamePhase::Running))
            .insert_resource(Time::<()>::default())
            .insert_resource(Wind { gust, ..default() })
            .add_systems(Startup, load_wind_sounds)
            .add_systems(
                Update,
                (
                    sync_wind_air,
                    play_wind_gusts.run_if(in_state(InGamePhase::Running)),
                )
                    .chain(),
            );
        app.update();
        app
    }

    fn step(app: &mut App, seconds: f32) {
        for _ in 0..(seconds * 60.0) as usize {
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(Duration::from_secs_f32(1.0 / 60.0));
            app.update();
        }
    }

    fn air_gains(app: &mut App) -> Vec<f32> {
        let world = app.world_mut();
        world
            .query::<&WindAir>()
            .iter(world)
            .map(|a| a.gain)
            .collect()
    }

    fn cue_settings(app: &mut App) -> Vec<PlaybackSettings> {
        let world = app.world_mut();
        world
            .query_filtered::<&PlaybackSettings, With<WindCue>>()
            .iter(world)
            .copied()
            .collect()
    }

    #[test]
    // In a calm the air plays on silent and nothing else sounds; a gust
    // brings the air up and plays one-shots, all leaving with the Zone.
    fn the_air_rises_with_a_gust_and_a_calm_is_silent() {
        let mut calm = wind_app(AudioMode::Audible, 0.0);
        step(&mut calm, 3.0);
        assert_eq!(air_gains(&mut calm), [0.0]);
        assert!(cue_settings(&mut calm).is_empty());

        let mut gusty = wind_app(AudioMode::Audible, 1.0);
        step(&mut gusty, 3.0);
        let [gain] = air_gains(&mut gusty)[..] else {
            panic!("one air loop");
        };
        assert!(gain > 0.95, "{gain}");
        let world = gusty.world_mut();
        let leaving = world
            .query_filtered::<&DespawnOnExit<AppState>, Or<(With<WindCue>, With<WindAir>)>>()
            .iter(world)
            .map(|leaves| leaves.0.clone())
            .collect::<Vec<_>>();
        assert!(leaving.len() > 1 && leaving.iter().all(|s| *s == AppState::InGame));
        // With nobody to wear the coat, it does not slap.
        assert!(!cue_settings(&mut gusty).is_empty());
    }

    #[test]
    // Muted, the air and the one-shots start muted; paused, the air and
    // every one-shot are dropped, and they come back when the game runs on.
    fn the_wind_mutes_and_falls_silent_when_paused() {
        let mut app = wind_app(AudioMode::Muted, 1.0);
        step(&mut app, 2.0);
        let world = app.world_mut();
        let air_muted = world
            .query_filtered::<&PlaybackSettings, With<WindAir>>()
            .iter(world)
            .all(|s| s.muted);
        assert!(air_muted);
        let cues = cue_settings(&mut app);
        assert!(!cues.is_empty() && cues.iter().all(|s| s.muted));

        app.insert_resource(State::new(InGamePhase::Paused));
        step(&mut app, 0.5);
        assert!(air_gains(&mut app).is_empty());
        assert!(cue_settings(&mut app).is_empty());

        app.insert_resource(State::new(InGamePhase::Running));
        app.insert_resource(AudioMode::Audible);
        step(&mut app, 2.0);
        assert_eq!(air_gains(&mut app).len(), 1);
        assert!(cue_settings(&mut app).iter().any(|s| !s.muted));
    }

    #[test]
    // On foot the coat slaps in a strong gust; at the wheel it does not.
    fn the_coat_slaps_on_foot_in_the_game() {
        let flaps = |seated: bool| {
            let mut app = wind_app(AudioMode::Audible, 1.0);
            let stalker = app.world_mut().spawn(Player::default()).id();
            if seated {
                app.world_mut()
                    .entity_mut(stalker)
                    .insert(Driving(Entity::PLACEHOLDER));
            }
            step(&mut app, 20.0);
            let flap_clips = app.world().resource::<WindSounds>().flaps.clone();
            // Without an audio device no one-shot ends, so all are still here.
            let world = app.world_mut();
            world
                .query_filtered::<&AudioPlayer, With<WindCue>>()
                .iter(world)
                .filter(|player| flap_clips.contains(&player.0))
                .count()
        };
        assert!(flaps(false) > 0);
        assert_eq!(flaps(true), 0);
    }
}
