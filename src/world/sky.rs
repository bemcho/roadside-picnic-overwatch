//! The sky's numbers. `gt_atmos` owns the clock, the sun and moon, the climate,
//! the wind, the water on the ground and the sky's light; this file spells out
//! the numbers this game gives it.

use std::f32::consts::PI;

use bevy::light::light_consts::lux;
use gt_atmos::{Atmos, Climate, Ramp, Sky, SkyLight, SunPath};

/// Real seconds per game hour: a whole day lasts 24 minutes.
const SECONDS_PER_HOUR: f32 = 60.0;
/// The run starts shortly after sunrise, while the night's fog still lies low.
const START_HOUR: f32 = 6.25;
/// Of a spell's days, the share that rain.
const RAINY: f32 = 0.45;
/// Atmosphere density relative to Earth; thicker air reads as Zone haze.
const HAZE: f32 = 2.5;
/// Moonlight is far brighter than real, so night stays playable.
const MOON_LUX: f32 = 1_800.0;
const DAY_EV: f32 = 13.0;
const NIGHT_EV: f32 = 9.0;

/// The game's day, in the crate's terms.
pub(crate) fn atmos() -> Atmos {
    Atmos {
        seconds_per_hour: SECONDS_PER_HOUR,
        start_hour: START_HOUR,
        sun: SunPath {
            latitude: 50.0 * PI / 180.0,
            declination: 10.0 * PI / 180.0,
        },
        climate: Climate {
            seed: 0x5EA5_0001,
            rainy: RAINY,
            // The first day is humid, so the opening morning shows the valley fog.
            first_sky: Some(Sky::Humid),
            // How the ground's wetness rises in the rain; it dries by `ground_wetness`.
            wet: Ramp {
                rise_h: 0.5,
                drain_h: 3.0,
            },
            // How its hollows fill with rain and drain once it stops.
            puddles: Ramp {
                rise_h: 2.0,
                drain_h: 4.0,
            },
        },
        light: SkyLight {
            sun_lux: lux::RAW_SUNLIGHT,
            moon_lux: MOON_LUX,
            moon_colour: [0.62, 0.74, 1.0],
            day_ev: DAY_EV,
            night_ev: NIGHT_EV,
            haze_clear: [0.72, 0.80, 0.76],
            haze_overcast: [0.62, 0.66, 0.68],
            dusk: [0.78 * 0.55, 0.52 * 0.55, 0.40 * 0.55],
            night: [0.030, 0.042, 0.065],
            glow: [1.0, 0.74, 0.38, 0.18],
            density: HAZE,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roadsides_day_is_the_crates_default() {
        // The crate's defaults are this game's numbers, so every `default()` in
        // the tests keeps its meaning.
        assert_eq!(atmos(), Atmos::default());
    }
}
