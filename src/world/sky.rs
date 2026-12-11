//! The sky's numbers, its spawn and the time-lapse key. `gt_atmos` owns the
//! clock, the sun and moon, the climate, the wind, the water on the ground and
//! the sky's light, and runs them; this file spells out the numbers this game
//! gives it, spawns the sun, the moon and the atmosphere under the world's
//! root, and holds T to run the clock faster.

use std::f32::consts::PI;

use bevy::camera::visibility::RenderLayers;
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::light_consts::lux;
use bevy::prelude::*;
use gt_atmos::{Atmos, Climate, ClockRate, FogLaw, Ramp, Sky, SkyLight, SunPath, WorldClock};
use gt_settings::Actions;

use crate::player::controls::GameAction;

use super::{SPHERE_SHADOW_LAYER, WorldRoot};

/// Holding T runs the clock this many times faster.
const FAST_FORWARD: f32 = 40.0;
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
        fog: FOG,
    }
}

/// The ground fog's law: when it gathers and lifts, how the sky lights it, how it drifts. The
/// numbers are spelled out here, where the game owns them; they equal the crate's default
/// (`roadsides_day_is_the_crates_default`).
pub(crate) const FOG: FogLaw = FogLaw {
    // The tendency every night brings, whatever the day's weather; the hours over which it
    // gathers in the evening and lifts after dawn.
    night: 0.7,
    gathers: (19.0, 21.0),
    lifts: (7.5, 9.5),
    // Camera heights above the ground over which the fog thins out, so the zoomed-out map is
    // not a white blanket.
    overview: (140.0, 520.0),
    // Cloud cover aloft from a clear day (a few fair-weather puffs) to a rainy one.
    cover: (0.3, 0.6),
    // Diffuse skylight on a clear day, in lux, and the tints of the night's and the day's sky.
    sky_lux: 18_000.0,
    sky_night: [0.50, 0.60, 1.0],
    sky_day: [0.80, 0.87, 1.0],
    moon_share: 0.3,
    cloud_dim: 0.35,
    // The rate of the fog's slow internal churn, and how much gusts add.
    churn: 0.05,
    gust_churn: 2.0,
    // Dense vapor's top above the ground (m) and its visibility (m): thicker than the thickest
    // bank, and taller than the layer's top.
    source_top: 7.0,
    source_visibility: 3.0,
};

/// Spawns the atmosphere, the sun and the moon at the hour a run starts.
pub(super) fn spawn_sky(
    mut commands: Commands,
    mut mediums: ResMut<Assets<ScatteringMedium>>,
    atmos: Res<Atmos>,
) {
    // Earth-like sky, thickened so the Zone sits in a dusty haze.
    let sky = gt_atmos::sky_atmosphere(&atmos, &mut mediums);
    let hour = WorldClock::at(atmos.start_hour).hour();

    commands
        .spawn((WorldRoot, Transform::IDENTITY, Visibility::default()))
        .with_children(|world| {
            world.spawn(sky);
            // Raw (unscattered) sunlight is the input the atmosphere expects;
            // it reddens and fades both lights near the horizon.
            world.spawn((
                gt_atmos::sun_light(&atmos, hour),
                // The Golden Sphere's shadow caster's layer too.
                RenderLayers::from_layers(&[0, SPHERE_SHADOW_LAYER]),
            ));
            world.spawn(gt_atmos::moon_light(&atmos, hour));
        });
}

/// Holding T runs the clock `FAST_FORWARD` times faster.
pub(super) fn set_clock_rate(actions: Res<Actions<GameAction>>, mut rate: ResMut<ClockRate>) {
    rate.set_if_neq(ClockRate(if actions.pressed(GameAction::TimeLapse) {
        FAST_FORWARD
    } else {
        1.0
    }));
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

    #[derive(Resource, Default)]
    struct Changes(usize);

    fn note_change(mut changes: ResMut<Changes>) {
        changes.0 += 1;
    }

    #[test]
    fn the_t_key_runs_the_clock_forty_times_faster() {
        let mut app = App::new();
        app.add_plugins(crate::player::controls::test_actions())
            .init_resource::<ClockRate>()
            .init_resource::<Changes>()
            .add_systems(
                Update,
                (
                    set_clock_rate,
                    note_change.run_if(resource_changed::<ClockRate>),
                )
                    .chain(),
            );
        let rate = |app: &App| *app.world().resource::<ClockRate>();
        let changes = |app: &App| app.world().resource::<Changes>().0;
        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .press(KeyCode::KeyT);
        app.update();
        assert_eq!(rate(&app), ClockRate(40.0));

        app.world_mut()
            .resource_mut::<ButtonInput<KeyCode>>()
            .release(KeyCode::KeyT);
        app.update();
        assert_eq!(rate(&app), ClockRate(1.0));

        // An idle frame marks nothing changed.
        let before = changes(&app);
        app.update();
        assert_eq!(rate(&app), ClockRate(1.0));
        assert_eq!(changes(&app), before);
    }

    #[test]
    fn the_sun_carries_the_spheres_shadow_layer() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<ScatteringMedium>()
            .insert_resource(atmos())
            .add_systems(Update, spawn_sky);
        app.update();
        let mut suns = app
            .world_mut()
            .query_filtered::<&RenderLayers, With<crate::world::Sun>>();
        let layers = suns.single(app.world()).expect("one sun");
        assert_eq!(
            *layers,
            RenderLayers::from_layers(&[0, SPHERE_SHADOW_LAYER])
        );
    }
}
