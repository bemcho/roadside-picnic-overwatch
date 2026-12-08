//! The wind as it is heard. It is rare: the wind blows in spells of 30–60 s
//! a few minutes apart (`spell`), and only a gust of `world::Wind` (its
//! `gust`, 0 to 1, swelling and fading over 4–10 s) that falls in a spell is
//! heard. The plants bend and the coat swings in every gust. A heard gust
//! brings, as one-shots and never as a steady bed of noise (that sounded like
//! water):
//! - air bursts (`PUFFS`): puffs of 0.25–0.7 s, quick to rise, of different
//!   sizes and colours, more of them and stronger as the gust rises;
//! - cloth slapping (`FLAPS`): the stalker's coat in the open, clusters of
//!   3–8 cracks of 10–25 ms fluttering at 7–12 Hz near the gust's peak, from
//!   a heavy hem to a light collar;
//! - whistles (`WHISTLES`): wind across holes and gaps, a narrow resonance
//!   excited by noise (the smaller the gap, the higher), of every kind:
//!   700 Hz–5 kHz, 0.3–2.8 s, steady, rising, falling, warbling, pulsing,
//!   overblown or a beating pair, faint to clear, common to rare, some only
//!   in the strongest gusts;
//! - rustles (`RUSTLES`): weeds, grass, leaves and bushes moving, grains of
//!   clicks gathered in bursts, never a smooth hiss;
//! - creaks (`CREAKS`): trees and branches moving, a wooden resonance
//!   plucked by stick-slip pulses, from the gust's middle on.
//!
//! Every variant is synthesized once at startup (`WindSounds`).
//! `GustScheduler` picks the events from a generator seeded per gust, never
//! the same variant of a family twice in a row. The gust clock freezes when
//! paused, but existing one-shots play out. Indoors and death clear the wind.

use std::f32::consts::{FRAC_1_SQRT_2, PI, TAU};

use bevy::audio::{AudioSink, AudioSinkPlayback, PlaybackSettings, Volume};
use bevy::prelude::*;

use crate::player::{Driving, Galosh, Player, PlayerCamera};
use crate::states::{AppState, InGamePhase};
use crate::world::{Indoors, Wind, lattice_hash};

use super::{AMBIENCE, AudioMode, SAMPLE_RATE, Volumes, ambience::XorShift64, encode_wav, manual};

/// The generator's seed for the first gust; every gust takes its own.
const GUST_SEED: u64 = 0x6057_3D00;
/// Seconds in a slot of the wind's spells: each holds one, or none.
const SPELL_SLOT: f32 = 90.0;
/// The share of slots that hold a spell: about 30% of the time is windy to
/// the ear, and a spell holds a gust or two, so a heard gust comes about
/// every two minutes.
const SPELL_CHANCE: f32 = 0.6;
/// A spell lasts this long, in seconds, at the least and at the most.
const SPELL_LENGTH: [f32; 2] = [30.0, 60.0];
/// Seconds a spell takes to rise to full and to fade.
const SPELL_EDGE: f32 = 4.0;
const SPELL_SEED: u32 = 0x57E1_1000;

/// How far the wind is heard at `seconds` of wind: 0 in the calm between
/// spells, 1 inside one, easing over `SPELL_EDGE` at each end. A spell lies
/// in its slot, wherever in it, from the hash of the slot.
pub(super) fn spell(seconds: f32) -> f32 {
    let slot = (seconds / SPELL_SLOT).floor();
    let roll = |n| lattice_hash(slot as i32, n, SPELL_SEED);
    if roll(0) > SPELL_CHANCE {
        return 0.0;
    }
    let [short, long] = SPELL_LENGTH;
    let length = short + (long - short) * roll(1);
    let start = roll(2) * (SPELL_SLOT - length);
    let into = seconds - slot * SPELL_SLOT - start;
    let ease = |x: f32| {
        let t = (x / SPELL_EDGE).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    ease(into) * ease(length - into)
}

/// The gust the ear hears: the wind's own, in a spell.
pub(super) fn heard(wind: &Wind) -> f32 {
    wind.gust * spell(wind.seconds)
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
    Rustle,
    Creak,
}

impl Family {
    pub(super) const ALL: [Self; 5] = [
        Self::Puff,
        Self::Flap,
        Self::Whistle,
        Self::Rustle,
        Self::Creak,
    ];

    /// Events a second at `gust`: none up to the family's onset, rising to
    /// its full cadence at a full gust. Puffs and rustles come with any
    /// gust, the whistles, the creaks and the coat from about half way.
    pub(super) fn rate(self, gust: f32) -> f32 {
        let (onset, full) = match self {
            Self::Puff => (0.15, 2.2),
            Self::Flap => (0.5, 1.3),
            Self::Whistle => (0.4, 1.0),
            Self::Rustle => (0.1, 2.4),
            Self::Creak => (0.45, 0.35),
        };
        ((gust - onset) / (1.0 - onset)).clamp(0.0, 1.0) * full
    }

    /// A variant's volume at `gust`, from its peak at a full gust: the
    /// puffs, whistles, rustles and creaks follow the gust, the coat's slaps
    /// its square.
    fn volume(self, gain: f32, gust: f32) -> f32 {
        match self {
            Self::Flap => gain * gust * gust,
            Self::Puff | Self::Whistle | Self::Rustle | Self::Creak => gain * gust,
        }
    }

    /// The variants in its bank.
    fn variants(self) -> usize {
        match self {
            Self::Puff => PUFFS.len(),
            Self::Flap => FLAPS.len(),
            Self::Whistle => WHISTLES.len(),
            Self::Rustle => RUSTLES.len(),
            Self::Creak => CREAKS.len(),
        }
    }

    /// A variant's peak at a full gust, and its odds.
    fn traits(self, variant: usize) -> Option<(f32, Odds)> {
        match self {
            Self::Puff => PUFFS.get(variant).map(|p| (p.gain, p.odds)),
            Self::Flap => FLAPS.get(variant).map(|f| (f.gain, f.odds)),
            Self::Whistle => WHISTLES.get(variant).map(|w| (w.gain, w.odds)),
            Self::Rustle => RUSTLES.get(variant).map(|r| (r.gain, r.odds)),
            Self::Creak => CREAKS.get(variant).map(|c| (c.gain, c.odds)),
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

/// Weeds, grass, leaves or a bush moving: how long, how many grains a
/// second at the thickest, their band (Hz), how often they bunch (Hz), its
/// peak at a full gust, and its odds.
pub(super) struct Rustle {
    seconds: f32,
    grains: f32,
    low: f32,
    high: f32,
    bunch: f32,
    gain: f32,
    odds: Odds,
}

/// The rustles, from a few dry ticks of seed heads to a long sweep through a
/// field. Peaks 0.06–0.13 at a full gust.
#[rustfmt::skip]
pub(super) const RUSTLES: [Rustle; 8] = [
    // Dry weeds: sparse, bright crackle.
    Rustle { seconds: 0.9, grains: 450.0, low: 2500.0, high: 8000.0, bunch: 6.0, gain: 0.10, odds: Odds::ANY },
    // Tall grass, a fuller hush in bursts.
    Rustle { seconds: 1.4, grains: 900.0, low: 1200.0, high: 6000.0, bunch: 3.5, gain: 0.10, odds: Odds::ANY },
    // Leaves in a crown: dense and bright.
    Rustle { seconds: 1.8, grains: 1500.0, low: 3000.0, high: 8000.0, bunch: 4.5, gain: 0.08, odds: Odds::ANY },
    // A bush shaken: fewer, lower grains in quick bursts.
    Rustle { seconds: 0.7, grains: 350.0, low: 900.0, high: 5000.0, bunch: 9.0, gain: 0.12, odds: Odds::ANY },
    // Seed heads ticking: very few, high.
    Rustle { seconds: 0.5, grains: 120.0, low: 3500.0, high: 8000.0, bunch: 8.0, gain: 0.06, odds: Odds::ANY },
    // Litter skittering over the ground.
    Rustle { seconds: 0.6, grains: 200.0, low: 600.0, high: 3500.0, bunch: 12.0, gain: 0.10, odds: Odds::ANY },
    // A long sweep through a field, in strong gusts.
    Rustle { seconds: 2.6, grains: 1200.0, low: 1000.0, high: 7000.0, bunch: 2.2, gain: 0.09, odds: Odds::new(0.5, 0.8) },
    // Stiff reeds knocking together.
    Rustle { seconds: 1.2, grains: 700.0, low: 1800.0, high: 6500.0, bunch: 5.0, gain: 0.10, odds: Odds::ANY },
];

/// A tree or branch moving: how long, the wood's pitch (Hz), the pitch's end
/// as a share of its start, the stick-slip pulses a second, its peak at a
/// full gust, and its odds.
pub(super) struct Creak {
    seconds: f32,
    pitch: f32,
    glide: f32,
    slips: f32,
    gain: f32,
    odds: Odds,
}

/// The creaks, from a dark trunk's groan to a rubbing of boughs. Peaks
/// 0.09–0.16 at a full gust.
#[rustfmt::skip]
pub(super) const CREAKS: [Creak; 5] = [
    Creak { seconds: 1.4, pitch: 160.0, glide: 0.8, slips: 14.0, gain: 0.14, odds: Odds::ANY },
    Creak { seconds: 0.9, pitch: 320.0, glide: 1.25, slips: 22.0, gain: 0.11, odds: Odds::ANY },
    Creak { seconds: 0.7, pitch: 520.0, glide: 0.7, slips: 35.0, gain: 0.09, odds: Odds::ANY },
    Creak { seconds: 1.6, pitch: 250.0, glide: 1.0, slips: 55.0, gain: 0.10, odds: Odds::ANY },
    // A long dark sway, in strong gusts only.
    Creak { seconds: 2.2, pitch: 120.0, glide: 1.3, slips: 9.0, gain: 0.16, odds: Odds::new(0.7, 0.6) },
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
    due: [f32; 5],
    /// Each family's last variant.
    last: [Option<usize>; 5],
}

impl GustScheduler {
    /// The events of the `dt` seconds just blown at `gust`; the coat slaps
    /// only when `exposed` to the wind.
    pub(super) fn advance(&mut self, gust: f32, dt: f32, exposed: bool) -> Vec<Gusted> {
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
            if family == Family::Flap && !exposed {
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
    puffs: Vec<Handle<AudioSource>>,
    flaps: Vec<Handle<AudioSource>>,
    whistles: Vec<Handle<AudioSource>>,
    rustles: Vec<Handle<AudioSource>>,
    creaks: Vec<Handle<AudioSource>>,
}

impl WindSounds {
    fn clip(&self, gusted: Gusted) -> Option<&Handle<AudioSource>> {
        match gusted.family {
            Family::Puff => self.puffs.get(gusted.variant),
            Family::Flap => self.flaps.get(gusted.variant),
            Family::Whistle => self.whistles.get(gusted.variant),
            Family::Rustle => self.rustles.get(gusted.variant),
            Family::Creak => self.creaks.get(gusted.variant),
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
        puffs: PUFFS.iter().map(|p| clip(puff(p))).collect(),
        flaps: FLAPS.iter().map(|f| clip(flap(f))).collect(),
        whistles: WHISTLES.iter().map(|w| clip(whistle(w))).collect(),
        rustles: RUSTLES.iter().map(|r| clip(rustle(r))).collect(),
        creaks: CREAKS.iter().map(|c| clip(creak(c))).collect(),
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

/// A rustle: grains of weed, leaf or seed head, each a tiny click through the
/// band, bunched at the rustle's rhythm and swelling and fading over the
/// clip. Sparse enough to stay crackle, never a smooth hiss.
fn rustle(spec: &Rustle) -> Vec<f32> {
    let count = samples(spec.seconds);
    let mut rng = XorShift64::new(seed(spec.grains, spec.seconds));
    let phase = rng.range(0.0, TAU);
    let mut band = Band::new(spec.low, spec.high);
    let sound = (0..count)
        .map(|i| {
            let t = i as f32 / SAMPLE_RATE as f32;
            let swell = (PI * i as f32 / count as f32).sin().powi(2);
            let bunch = (0.5 + 0.5 * (TAU * spec.bunch * t + phase).sin()).powi(2);
            let odds = spec.grains / SAMPLE_RATE as f32 * swell * bunch;
            let grain = if rng.next_f32() < odds {
                rng.range(-1.0, 1.0) * swell.sqrt()
            } else {
                0.0
            };
            band.run(grain)
        })
        .collect();
    to_peak(sound)
}

/// A creak: a wooden resonance plucked by stick-slip pulses, each a little
/// off the beat, its pitch gliding, swelling and fading.
fn creak(spec: &Creak) -> Vec<f32> {
    let count = samples(spec.seconds);
    let mut rng = XorShift64::new(seed(spec.pitch, spec.seconds));
    let mut wood = Biquad::default();
    let (mut phase, mut pace) = (0.0f32, 1.0f32);
    let sound = (0..count)
        .map(|i| {
            let k = i as f32 / count as f32;
            if i % 32 == 0 {
                let pitch = spec.pitch * (1.0 + (spec.glide - 1.0) * k);
                wood.tune(Pass::Band, pitch, 14.0);
            }
            phase += spec.slips / SAMPLE_RATE as f32 * pace;
            let slip = if phase >= 1.0 {
                phase -= 1.0;
                pace = rng.range(0.6, 1.4);
                rng.range(0.5, 1.0)
            } else {
                0.0
            };
            let swell = (PI * k).sin().powi(2);
            wood.run(slip + 0.02 * white(&mut rng)) * swell
        })
        .collect();
    to_peak(sound)
}

/// One of the wind's one-shots, with its requested peak before mix limiting.
#[derive(Component)]
pub(super) struct WindCue(f32);

type Interior<'w, 's> = Query<'w, 's, (), (With<PlayerCamera>, With<Indoors>)>;

/// Wind tails play through a pause, but not a death or a cut to the indoors.
pub(super) fn clear_outdoor_wind(
    mut commands: Commands,
    phase: Res<State<InGamePhase>>,
    interior: Interior,
    cues: Query<Entity, With<WindCue>>,
) {
    if *phase.get() == InGamePhase::Dead || !interior.is_empty() {
        for cue in &cues {
            commands.entity(cue).despawn();
        }
    }
}

/// Plays the heard gust's one-shots and the coat's slaps out in the open.
pub(super) fn play_wind_gusts(
    mut commands: Commands,
    (sounds, mode, time, volumes): (Res<WindSounds>, Res<AudioMode>, Res<Time>, Volumes),
    wind: Option<Res<Wind>>,
    interior: Interior,
    stalker: Query<Option<&Driving>, With<Player>>,
    galoshes: Query<(), With<Galosh>>,
    mut scheduler: Local<GustScheduler>,
) {
    let Some(wind) = wind.filter(|_| interior.is_empty()) else {
        return;
    };
    let exposed = stalker
        .single()
        .is_ok_and(|driving| driving.is_none_or(|seat| galoshes.contains(seat.0)));
    for gusted in scheduler.advance(heard(&wind), time.delta_secs(), exposed) {
        let Some(clip) = sounds.clip(gusted) else {
            continue;
        };
        let peak = gusted.volume * 1.3;
        commands.spawn((
            WindCue(peak),
            AudioPlayer(clip.clone()),
            manual(
                mode.settings(PlaybackSettings::DESPAWN.with_volume(Volume::Linear(peak))),
                AMBIENCE,
                &volumes,
            ),
            DespawnOnExit(AppState::InGame),
        ));
    }
}

/// Quiet gusts get a boost; overlapping voices share a conservative peak
/// budget because any of their normalized WAVs can peak at the same time.
pub(super) fn mix_wind_cues(
    mut cues: Query<(&WindCue, &mut PlaybackSettings, Option<&mut AudioSink>)>,
    volumes: Volumes,
) {
    let peak: f32 = cues.iter().map(|(cue, ..)| cue.0).sum();
    let scale = if peak > 0.30 { 0.30 / peak } else { 1.0 };
    let master = volumes.gain(AMBIENCE);
    for (cue, mut settings, sink) in &mut cues {
        let volume = Volume::Linear(cue.0 * scale * master);
        if settings.volume != volume {
            settings.volume = volume;
            if let Some(mut sink) = sink {
                sink.set_volume(volume);
            }
        }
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

    /// The least and the most of `values`.
    fn span(values: Vec<f32>) -> (f32, f32) {
        values
            .iter()
            .fold((f32::MAX, 0.0f32), |(lo, hi), &v| (lo.min(v), hi.max(v)))
    }

    /// A moment of wind inside a spell, at full, and one in the calm.
    fn in_a_spell() -> f32 {
        (0..10_000)
            .map(|s| s as f32)
            .find(|&s| spell(s) == 1.0)
            .expect("a spell")
    }

    fn in_a_calm() -> f32 {
        (0..10_000)
            .map(|s| s as f32)
            .find(|&s| spell(s) == 0.0)
            .expect("a calm")
    }

    #[test]
    // A calm is silent: no one-shot.
    fn a_calm_is_silent() {
        let mut scheduler = GustScheduler::default();
        assert!(blow(&mut scheduler, 0.0, 120.0, true).is_empty());
    }

    #[test]
    // The wind is rare: spells of 30-60 s that take up about a third of the
    // time, with calms of several minutes between them.
    fn the_wind_blows_in_rare_spells() {
        let day: Vec<f32> = (0..86_400).map(|s| spell(s as f32)).collect();
        let windy = day.iter().filter(|&&s| s > 0.0).count() as f32 / day.len() as f32;
        assert!((0.2..0.4).contains(&windy), "windy {windy}");
        // Each stretch of wind, and each stretch of calm, in seconds.
        let (mut spells, mut calms) = (Vec::new(), Vec::new());
        let mut run = 1;
        for pair in day.windows(2) {
            if (pair[0] > 0.0) == (pair[1] > 0.0) {
                run += 1;
            } else {
                if pair[0] > 0.0 {
                    &mut spells
                } else {
                    &mut calms
                }
                .push(run as f32);
                run = 1;
            }
        }
        // The first and the last stretch are cut short; leave them out.
        let (shortest, longest) = span(spells[1..].to_vec());
        assert!(shortest >= 29.0 && longest <= 61.0, "{shortest} {longest}");
        let (_, longest_calm) = span(calms[1..].to_vec());
        assert!(longest_calm >= 200.0, "longest calm {longest_calm}");
        let mean_calm = calms.iter().sum::<f32>() / calms.len() as f32;
        assert!(mean_calm >= 90.0, "mean calm {mean_calm}");
    }

    #[test]
    // A spell rises and fades over seconds, never in a step, and holds a
    // gust unchanged inside it.
    fn a_spell_has_soft_edges() {
        let steepest = (0..864_000)
            .map(|s| s as f32 * 0.1)
            .map(|t| (spell(t + 0.1) - spell(t)).abs())
            .fold(0.0, f32::max);
        assert!(steepest < 0.05, "steepest step in 0.1 s: {steepest}");
        let wind = Wind {
            gust: 0.8,
            seconds: in_a_spell(),
            ..default()
        };
        assert_eq!(heard(&wind), 0.8);
        let calm = Wind {
            seconds: in_a_calm(),
            ..wind
        };
        assert_eq!(heard(&calm), 0.0);
    }

    #[test]
    // A light gust brings only puffs and rustles; a stronger one more of
    // them, and the rest from about half way; a full gust the most of all.
    fn the_events_come_faster_as_the_gust_rises() {
        let counts = |gust| {
            let events = blow(&mut GustScheduler::default(), gust, 300.0, true);
            Family::ALL.map(|family| count(&events, family))
        };
        let [light, middle, full] = [0.3, 0.7, 1.0].map(counts);
        let [puffs, flaps, whistles, rustles, creaks] = [0, 1, 2, 3, 4];
        assert!(light[puffs] > 0 && light[rustles] > 0);
        assert!(light[flaps] == 0 && light[whistles] == 0 && light[creaks] == 0);
        for family in [puffs, flaps, whistles, rustles, creaks] {
            assert!(full[family] > middle[family], "{middle:?} {full:?}");
            assert!(middle[family] > light[family], "{light:?} {middle:?}");
        }
        // Puffs a second or two at the peak, a slap cluster about every
        // second, a whistle about every second, a rustle every half second
        // and a creak every few seconds.
        let per_second = full.map(|n| n as f32 / 300.0);
        assert!((1.6..2.8).contains(&per_second[puffs]), "{per_second:?}");
        assert!((0.9..1.8).contains(&per_second[flaps]), "{per_second:?}");
        assert!((0.6..1.4).contains(&per_second[whistles]), "{per_second:?}");
        assert!((1.8..3.0).contains(&per_second[rustles]), "{per_second:?}");
        assert!((0.2..0.5).contains(&per_second[creaks]), "{per_second:?}");
        for family in Family::ALL {
            assert_eq!(family.rate(0.0), 0.0);
        }
    }

    #[test]
    // The coat slaps only on foot; the rest blow either way.
    fn the_coat_slaps_only_on_foot() {
        let seated = blow(&mut GustScheduler::default(), 1.0, 120.0, false);
        assert_eq!(count(&seated, Family::Flap), 0);
        for family in [Family::Puff, Family::Whistle, Family::Rustle, Family::Creak] {
            assert!(count(&seated, family) > 0, "{family:?}");
        }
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
    // The weeds and the trees vary too: rustles short and long, sparse and
    // thick, dark and bright; creaks low and high, rising and falling.
    fn the_rustles_and_creaks_are_all_kinds() {
        let (short, long) = span(RUSTLES.iter().map(|r| r.seconds).collect());
        assert!(short <= 0.6 && long >= 2.4, "{short} {long}");
        let (sparse, thick) = span(RUSTLES.iter().map(|r| r.grains).collect());
        assert!(thick >= 8.0 * sparse, "{sparse} {thick}");
        let (dark, bright) = span(RUSTLES.iter().map(|r| r.low).collect());
        assert!(bright >= 4.0 * dark, "{dark} {bright}");
        assert!(RUSTLES.iter().any(|r| r.odds.gust >= 0.5));
        let (low, high) = span(CREAKS.iter().map(|c| c.pitch).collect());
        assert!(high >= 4.0 * low, "{low} {high}");
        assert!(CREAKS.iter().any(|c| c.glide < 0.9));
        assert!(CREAKS.iter().any(|c| c.glide > 1.1));
        assert!(CREAKS.iter().any(|c| c.odds.gust >= 0.7));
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
    // its volume); a puff rises within a quarter of its length.
    fn the_one_shots_are_whole() {
        let clips = PUFFS
            .iter()
            .map(puff)
            .chain(FLAPS.iter().map(flap))
            .chain(WHISTLES.iter().map(whistle))
            .chain(RUSTLES.iter().map(rustle))
            .chain(CREAKS.iter().map(creak));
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

    /// How spiky `sound` is: its peak over its RMS. Smooth noise (a hiss,
    /// the water that was taken out) has about 4; grains and clicks far more.
    fn crest(sound: &[f32]) -> f32 {
        peak(sound) / rms(sound)
    }

    #[test]
    // A rustle is grains, not a hiss: spiky, with silence between its
    // bursts. A creak is pulses: its loudness rises and falls with each slip.
    fn rustles_are_grainy_and_creaks_are_pulsed() {
        for spec in &RUSTLES {
            let sound = rustle(spec);
            assert!(
                crest(&sound) > 6.0,
                "{} grains: {}",
                spec.grains,
                crest(&sound)
            );
        }
        for spec in &CREAKS {
            let sound = creak(spec);
            let middle = &sound[sound.len() / 4..sound.len() * 3 / 4];
            // Loudness over 4 ms windows: it must dip well below its peaks.
            let window = SAMPLE_RATE as usize / 250;
            let loud: Vec<f32> = middle.chunks(window).map(rms).collect();
            let (quiet, top) = span(loud);
            assert!(quiet < 0.3 * top, "{} Hz: {quiet} {top}", spec.pitch);
        }
    }

    /// The wind of one strong gust (a swell and fade of 9 s peaking at
    /// `top`), mixed as the game sums its sinks: each one-shot at its volume.
    fn render_gust(scheduler: &mut GustScheduler, top: f32) -> Vec<f32> {
        let clips = [
            PUFFS.iter().map(puff).collect::<Vec<_>>(),
            FLAPS.iter().map(flap).collect(),
            WHISTLES.iter().map(whistle).collect(),
            RUSTLES.iter().map(rustle).collect(),
            CREAKS.iter().map(creak).collect(),
        ];
        let rate = SAMPLE_RATE as usize;
        let mut out = vec![0.0f32; 12 * rate];
        let frame = rate / 60;
        for (f, start) in (0..out.len()).step_by(frame).enumerate() {
            let t = f as f32 / 60.0;
            let gust = if t < 9.0 {
                (PI * t / 9.0).sin().powi(2) * top
            } else {
                0.0
            };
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
    // Headroom: the ambience plus a full gust every 24 s over its whole
    // loop, wherever the gusts fall, peaks no higher than the old ambience
    // (base and birds, 0.80) did alone; a gust's wind alone peaks under 0.35.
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
        let mut scheduler = GustScheduler::default();
        let gusts: Vec<Vec<f32>> = (0..7).map(|_| render_gust(&mut scheduler, 1.0)).collect();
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

    /// The wind's systems on a running game, with the clips built, at
    /// `seconds` of wind.
    fn wind_app(mode: AudioMode, gust: f32, seconds: f32) -> App {
        let mut app = App::new();
        app.init_resource::<Assets<AudioSource>>()
            .insert_resource(mode)
            .insert_resource(State::new(InGamePhase::Running))
            .insert_resource(Time::<()>::default())
            .insert_resource(Wind {
                gust,
                seconds,
                ..default()
            })
            .add_systems(Startup, load_wind_sounds)
            .add_systems(
                Update,
                (
                    clear_outdoor_wind,
                    play_wind_gusts.run_if(in_state(InGamePhase::Running)),
                    mix_wind_cues,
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

    fn cue_settings(app: &mut App) -> Vec<PlaybackSettings> {
        let world = app.world_mut();
        world
            .query_filtered::<&PlaybackSettings, With<WindCue>>()
            .iter(world)
            .copied()
            .collect()
    }

    #[test]
    // In a calm nothing sounds, and a gust outside a spell is not heard; in
    // a spell a gust plays one-shots, all leaving with the Zone.
    fn a_gust_is_heard_only_in_a_spell() {
        let mut calm = wind_app(AudioMode::Audible, 0.0, in_a_spell());
        step(&mut calm, 3.0);
        assert!(cue_settings(&mut calm).is_empty());

        let mut between = wind_app(AudioMode::Audible, 1.0, in_a_calm());
        step(&mut between, 20.0);
        assert!(cue_settings(&mut between).is_empty());

        let mut gusty = wind_app(AudioMode::Audible, 1.0, in_a_spell());
        step(&mut gusty, 3.0);
        assert!(!cue_settings(&mut gusty).is_empty());
        let world = gusty.world_mut();
        let leaving = world
            .query_filtered::<&DespawnOnExit<AppState>, With<WindCue>>()
            .iter(world)
            .map(|leaves| leaves.0.clone())
            .collect::<Vec<_>>();
        assert!(leaving.len() > 1 && leaving.iter().all(|s| *s == AppState::InGame));
        super::super::assert_volumed(gusty.world_mut());
    }

    #[test]
    fn paused_wind_keeps_its_tails_but_death_clears_them() {
        let mut app = wind_app(AudioMode::Muted, 1.0, in_a_spell());
        step(&mut app, 2.0);
        let cues = cue_settings(&mut app);
        assert!(!cues.is_empty() && cues.iter().all(|s| s.muted));

        app.insert_resource(State::new(InGamePhase::Paused));
        step(&mut app, 0.5);
        assert_eq!(cue_settings(&mut app).len(), cues.len());

        app.insert_resource(State::new(InGamePhase::Dead));
        step(&mut app, 0.5);
        assert!(cue_settings(&mut app).is_empty());

        app.insert_resource(State::new(InGamePhase::Running));
        app.insert_resource(AudioMode::Audible);
        step(&mut app, 2.0);
        assert!(cue_settings(&mut app).iter().any(|s| !s.muted));
        super::super::assert_volumed(app.world_mut());
    }

    #[test]
    fn the_wind_does_not_blow_in_an_indoor_cut_scene() {
        let mut app = wind_app(AudioMode::Audible, 1.0, in_a_spell());
        step(&mut app, 2.0);
        assert!(!cue_settings(&mut app).is_empty());
        app.world_mut().spawn((
            crate::player::PlayerCamera,
            crate::world::Indoors {
                layer: 3,
                ev100: 9.0,
            },
        ));
        step(&mut app, 2.0);
        assert!(cue_settings(&mut app).is_empty());
    }

    #[test]
    fn overlapping_gust_sounds_leave_room_for_the_ambience() {
        let mut app = wind_app(AudioMode::Audible, 1.0, in_a_spell());
        step(&mut app, 0.4);
        let solo = cue_settings(&mut app);
        assert!(!solo.is_empty());
        step(&mut app, 5.0);
        let louder = cue_settings(&mut app);
        assert!(louder.len() > solo.len());
        let peak_bound: f32 = louder
            .iter()
            .map(|settings| settings.volume.to_linear())
            .sum();
        assert!(peak_bound <= 0.301, "wind peaks can add to {peak_bound}");
        super::super::assert_volumed(app.world_mut());
    }

    #[test]
    fn the_coat_slaps_in_exposed_spaces_but_not_in_a_cab() {
        let flaps = |vehicle: Option<bool>| {
            let mut app = wind_app(AudioMode::Audible, 1.0, in_a_spell());
            let stalker = app.world_mut().spawn(Player::default()).id();
            if let Some(deck) = vehicle {
                let seat = if deck {
                    app.world_mut().spawn(crate::player::Galosh::default()).id()
                } else {
                    Entity::PLACEHOLDER
                };
                app.world_mut().entity_mut(stalker).insert(Driving(seat));
            }
            step(&mut app, 20.0);
            super::super::assert_volumed(app.world_mut());
            let flap_clips = app.world().resource::<WindSounds>().flaps.clone();
            // Without an audio device no one-shot ends, so all are still here.
            let world = app.world_mut();
            world
                .query_filtered::<&AudioPlayer, With<WindCue>>()
                .iter(world)
                .filter(|player| flap_clips.contains(&player.0))
                .count()
        };
        assert!(flaps(None) > 0);
        assert_eq!(flaps(Some(false)), 0);
        assert!(flaps(Some(true)) > 0);
    }
}
