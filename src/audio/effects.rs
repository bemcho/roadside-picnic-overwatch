//! The creatures' calls and cries, on `gt_synth`'s voice.

use std::f32::consts::TAU;
use std::sync::Arc;

use gt_synth::{Note, XorShift64, primed, render, voice};

use crate::world::CreatureKind as Kind;

pub(super) fn creature_call(kind: Kind) -> Arc<[u8]> {
    let (notes, rough, tremolo): (&[Note], _, _) = match kind {
        Kind::Sparrow => (
            &[
                (0.0, 0.072, 2580.0, 3440.0),
                (0.099, 0.093, 3020.0, 2280.0),
                (0.229, 0.078, 2250.0, 2950.0),
            ],
            0.09,
            32.0,
        ),
        Kind::Raven => (
            &[(0.0, 0.23, 720.0, 385.0), (0.33, 0.27, 646.0, 335.0)],
            0.82,
            29.0,
        ),
        Kind::Owl => (
            &[(0.0, 0.23, 549.0, 412.0), (0.36, 0.43, 456.0, 365.0)],
            0.11,
            6.0,
        ),
        Kind::Hawk => (
            &[(0.0, 0.41, 2340.0, 1170.0), (0.54, 0.25, 1730.0, 1040.0)],
            0.30,
            19.0,
        ),
        Kind::Heron => (
            &[(0.0, 0.20, 1185.0, 584.0), (0.24, 0.19, 942.0, 415.0)],
            0.91,
            28.0,
        ),
        Kind::Skyglider => (
            &[(0.0, 0.33, 740.0, 1720.0), (0.38, 0.23, 1690.0, 990.0)],
            0.30,
            16.0,
        ),
        Kind::Frostwolf => (
            &[(0.0, 0.21, 390.0, 210.0), (0.30, 0.33, 375.0, 154.0)],
            0.68,
            13.0,
        ),
        Kind::Hexadeer => (
            &[(0.0, 0.34, 505.0, 393.0), (0.39, 0.19, 462.0, 340.0)],
            0.29,
            12.0,
        ),
        Kind::Bovine => (&[(0.0, 0.69, 187.0, 108.0)], 0.57, 14.0),
        Kind::Chimera => (&[(0.0, 0.55, 193.0, 78.0)], 0.92, 26.0),
        Kind::Fleshdeer => (&[(0.0, 0.48, 415.0, 216.0)], 0.44, 13.0),
        Kind::Mutt => (
            &[(0.0, 0.17, 398.0, 239.0), (0.24, 0.19, 336.0, 174.0)],
            0.74,
            15.0,
        ),
        Kind::Chameleon => (&[(0.0, 0.25, 1268.0, 730.0)], 0.98, 31.0),
        // The machines: servo whines over a mains buzz.
        Kind::Mechastag => (
            &[(0.0, 0.42, 310.0, 880.0), (0.47, 0.30, 880.0, 520.0)],
            0.38,
            50.0,
        ),
        Kind::Clawdrone => (
            &[(0.0, 0.16, 190.0, 420.0), (0.21, 0.16, 190.0, 420.0)],
            0.55,
            60.0,
        ),
        Kind::Discdrone => (&[(0.0, 0.62, 1480.0, 1120.0)], 0.22, 47.0),
    };
    voice(0x700D + kind as u64, notes, rough, tremolo)
}

pub(super) fn predator_voice(kind: Kind, strike: bool) -> Arc<[u8]> {
    let (growl, bark, flutter) = match kind {
        Kind::Frostwolf => (167.0, 491.0, 22.0),
        Kind::Mutt => (237.0, 570.0, 21.0),
        _ => (115.0, 303.0, 33.0),
    };
    let seed = 0xC0B4 + kind as u64;
    if strike {
        voice(
            seed + 75,
            &[
                (0.0, 0.27, bark, growl),
                (0.19, 0.34, growl * 1.34, growl * 0.73),
            ],
            0.96,
            flutter,
        )
    } else {
        voice(
            seed,
            &[(0.0, 0.66, growl * 0.84, growl * 1.12)],
            0.88,
            flutter,
        )
    }
}

pub(super) fn deer_alarm() -> Arc<[u8]> {
    voice(
        0xA1A4,
        &[(0.0, 0.19, 530.0, 830.0), (0.22, 0.43, 1120.0, 388.0)],
        0.41,
        22.0,
    )
}

pub(super) fn wing_rustle() -> Arc<[u8]> {
    let mut rng = XorShift64::new(0xFA7E);
    let mut low = 0.0;
    primed(&render(0.62, |t| {
        let white = rng.next_f32() * 2.0 - 1.0;
        low += (white - low) * 0.085;
        let flutter = (TAU * 5.1 * t + 0.6).sin().max(0.0).powi(2);
        let envelope = (t * 29.0).min(1.0) * (1.0 - t / 0.62);
        (low * 1.85 + (white - low) * 0.17) * flutter * envelope
    }))
}

/// A Mutt uneasy by an anomaly: a thin nasal whine, rising then sagging.
pub(super) fn mutt_whine() -> Arc<[u8]> {
    voice(
        0x3A11,
        &[(0.0, 0.48, 760.0, 1180.0), (0.55, 0.42, 1090.0, 690.0)],
        0.16,
        7.0,
    )
}

/// A short, rough nasal warning distinct from a Mutt's whine.
pub(super) fn creature_snort() -> Arc<[u8]> {
    voice(0x5E11, &[(0.0, 0.28, 240.0, 105.0)], 0.92, 19.0)
}

/// A Mutt bolting: two sharp, high yelps.
pub(super) fn mutt_yelp() -> Arc<[u8]> {
    voice(
        0x7E1F,
        &[(0.0, 0.10, 1320.0, 1880.0), (0.14, 0.17, 1640.0, 820.0)],
        0.46,
        24.0,
    )
}
