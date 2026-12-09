//! The sky's systems: the clock, the wind and the light. The clock, the weather,
//! the wind and the numbers behind them are `gt_atmos`'s (`sky::atmos` has this
//! game's); the systems stay here until the crate's own run them.

use bevy::camera::Exposure;
use bevy::pbr::DistanceFog;
use bevy::prelude::*;
use gt_atmos::{Atmos, Weather, Wind, WorldClock, gust, wind_velocity};

use super::ground_fog::OutdoorCamera;
use super::{Moon, Sun};

/// Holding T runs the clock this many times faster.
const FAST_FORWARD: f32 = 40.0;

pub(super) fn start_clock(mut commands: Commands, atmos: Res<Atmos>) {
    let clock = WorldClock::at(atmos.start_hour);
    commands.insert_resource(clock);
    commands.insert_resource(atmos.weather(&clock));
    commands.insert_resource(Wind::default());
}

/// Gusts the day's breeze up, veering it a little while they blow.
pub(super) fn blow_wind(
    time: Res<Time>,
    weather: Res<Weather>,
    atmos: Res<Atmos>,
    mut wind: ResMut<Wind>,
) {
    wind.seconds += time.delta_secs();
    wind.gust = gust(wind.seconds, atmos.climate.seed);
    wind.velocity = Vec2::from_array(wind_velocity(
        weather.wind.to_array(),
        wind.gust,
        wind.seconds,
    ));
}

pub(super) fn advance_clock(
    time: Res<Time>,
    keys: Res<ButtonInput<KeyCode>>,
    atmos: Res<Atmos>,
    mut clock: ResMut<WorldClock>,
    mut weather: ResMut<Weather>,
) {
    let rate = if keys.pressed(KeyCode::KeyT) {
        FAST_FORWARD
    } else {
        1.0
    };
    clock.advance(time.delta_secs() * rate / atmos.seconds_per_hour);
    *weather = atmos.weather(&clock);
}

/// A sky light (`Of`), kept apart from the other one (`Not`).
type SkyLight<'w, 's, Of, Not> = Query<
    'w,
    's,
    (&'static mut Transform, &'static mut DirectionalLight),
    (With<Of>, Without<Not>),
>;

/// Places the sun and moon, hands shadows to whichever is up, and adapts the
/// camera's exposure and haze to the light.
pub(super) fn light_the_sky(
    clock: Res<WorldClock>,
    weather: Res<Weather>,
    atmos: Res<Atmos>,
    mut suns: SkyLight<Sun, Moon>,
    mut moons: SkyLight<Moon, Sun>,
    mut cameras: Query<(&mut Exposure, &mut DistanceFog), OutdoorCamera>,
) {
    let hour = clock.hour();
    let (sun, moon) = (atmos.sun.sun(hour), atmos.sun.moon(hour));
    let look = atmos.light.look(sun, moon, weather.cloud);
    for (mut transform, mut light) in &mut suns {
        *transform =
            Transform::from_translation(Vec3::from_array(sun)).looking_at(Vec3::ZERO, Vec3::Y);
        light.illuminance = look.sun_lux;
        light.shadow_maps_enabled = look.sun_shadows;
    }
    for (mut transform, mut light) in &mut moons {
        *transform =
            Transform::from_translation(Vec3::from_array(moon)).looking_at(Vec3::ZERO, Vec3::Y);
        light.illuminance = look.moon_lux;
        light.shadow_maps_enabled = look.moon_shadows;
    }
    let [r, g, b] = look.fog;
    let glow = look.glow;
    for (mut exposure, mut fog) in &mut cameras {
        exposure.ev100 = look.ev100;
        fog.color = Color::linear_rgb(r, g, b);
        fog.directional_light_color = Color::linear_rgba(glow[0], glow[1], glow[2], glow[3]);
    }
}
