//! Fog. A thin, terrain-hugging ground fog, from half the armored car's height
//! to its roof, gathers over the Zone's low ground every night and dawn, and on
//! humid or rainy days, thickest over water and in the woods, with clear
//! patches between its banks. Harmont, the hangar and the Institute get a
//! thinner fog whose top rises and falls between a man's height and a house's
//! ([`render`] raymarches both over the fog [`field`]). The same pass marches
//! three layers of cloud at different
//! heights, whose cover follows the weather, and a tall mist bank along the
//! Zone's edges of the map, where the stalker's way ends. Bevy's distance fog
//! adds a cloud shelf over the far lowlands.

mod field;
mod render;

use std::f32::consts::{PI, TAU};

use bevy::camera::Exposure;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;

use crate::player::PlayerCamera;

use super::cordon::{EDGE, PERIMETER_X};
use super::indoors::Indoors;
use super::terrain::{BASE, Terrain};
use super::terrain_material::{TerrainMaterial, update_terrain_fog_settings};
use super::weather::{self, Weather, Wind, WorldClock};
use super::{LandscapeMaterials, ViewFocus};

pub(super) use field::FogField;
pub(crate) use render::{GroundFog, VAPOR_SOURCES};
pub(super) use render::{GroundFogField, GroundFogRenderPlugin};

pub(crate) const CAMERA_FAR: f32 = 16.0 * 128.0;
const MIN_VISIBILITY: f32 = 10.0 * 128.0;
/// Extra fog-free distance per meter the camera rises above the ground.
const OVERVIEW_CLEARANCE: f32 = 10.0;
/// Camera heights above the ground over which the ground fog thins out, so
/// the zoomed-out map is not a white blanket.
const OVERVIEW_FADE: (f32, f32) = (140.0, 520.0);
/// The far lowlands below this height above the view focus take distance fog.
const CLOUD_SHELF_TOP: f32 = 6.0;
const CLOUD_SHELF_DEPTH: f32 = 10.0;

/// Period of the regional cloud-bank pattern, in meters.
const CLOUD_MAP_WIDTH: f32 = 4_096.0;

/// A ground tile, in meters: the terrain's finest grid cell.
const GROUND_TILE: f32 = 2.0;
/// Visibility inside the ground fog, from its densest to its thinnest banks.
const VISIBILITY_TILES: (f32, f32) = (1.0, 5.0);
/// Height of the fog's top above the ground: half the armored car, up to its roof.
const FOG_TOP: (f32, f32) = (1.25, 2.6);
/// Harmont's fog, from its thinnest to its densest banks: visibility (m, to
/// 2% contrast; a house 50 m away still shows at about a quarter of its
/// contrast) and the height of its top above the ground (m).
const HARMONT_VISIBILITY: (f32, f32) = (150.0, 90.0);
const HARMONT_TOP: (f32, f32) = (1.5, 8.0);
/// The fog tendency every night brings, whatever the day's weather.
const NIGHT_FOG: f32 = 0.7;
/// Hours over which the night's fog gathers in the evening, and over which it
/// lifts after dawn.
const NIGHT_FOG_GATHERS: (f32, f32) = (19.0, 21.0);
const NIGHT_FOG_LIFTS: (f32, f32) = (7.5, 9.5);
/// The fog tendency from which the ground fog covers most of the low ground, and the
/// fog field's affinity at which it settles half (`sample_fog`'s `place`).
const FOG_OUT: f32 = 0.35;
const SETTLES: f32 = 0.35;
/// The hangar hall stays clear of fog.
const HALL_HALF_EXTENTS: Vec2 = Vec2::new(18.5, 20.5);
/// Diffuse skylight on a clear day, in lux.
const SKY_LUX: f32 = 18_000.0;
/// Rate of the fog's slow internal churn.
const CHURN: f32 = 0.05;
/// Visibility inside the Zone mist where it is densest, at the map's edge (m).
const MIST_VISIBILITY: f32 = 40.0;
/// Highest the mist reaches above the ground, its wisps included (the
/// shader's `MIST_TOP` plus their 12.5 m), with a margin.
const MIST_RISE: f32 = 200.0;
/// Camera distances over which the mist fades out with the far world, for a
/// camera on the ground; a higher one sees it farther, `OVERVIEW_CLEARANCE`
/// more per meter, as with the distance fog.
const MIST_SHOWN: (f32, f32) = (1400.0, 2000.0);
/// The radius the mist leaves clear around the view's focus (m).
const MIST_CLEAR_AROUND: f32 = 45.0;
/// The most the mist leaves clear from the camera toward the focus (m), so
/// the overview, far above, still sees the bank.
const MIST_CLEAR_REACH: f32 = 250.0;
/// The mist's band: how far inside the map's edge it starts and how far past
/// the Perimeter its north and south banks reach (the shader's `MIST_BAND`
/// and `MIST_PERIMETER_FADE`, each plus `MIST_RAGGED`). Past the edge it
/// stands on the fog field's ground, sampled out to the field's end.
const MIST_REACH: (f32, f32) = (720.0, 550.0);
/// Cloud cover aloft from a clear day (a few fair-weather puffs) to a rainy one.
const CLOUD_COVER: (f32, f32) = (0.3, 0.6);

/// Where the fog turns to dense vapor, set by the zone's heat patches and
/// burning fluff (`zone/tells/vapor.rs`) and read by `update_ground_fog`.
#[derive(Resource, Default, Debug, PartialEq)]
pub(crate) struct VaporFog {
    /// (x, z, radius, strength) of the nearest patches; strength 0 is none.
    pub sources: [Vec4; VAPOR_SOURCES],
    /// Per source, 1 where it is a heat patch's small cloud and not the
    /// dense vapor of pillars.
    pub clouds: Vec4,
}

/// Dense vapor's top above the ground (m) and its visibility (m): thicker
/// than the thickest bank, and taller than the layer's top.
const VAPOR_TOP: f32 = 7.0;
/// A small cloud's top above the ground (m).
const CLOUD_TOP: f32 = 3.0;
const VAPOR_VISIBILITY: f32 = 3.0;

pub(crate) fn camera_fog() -> GroundFog {
    // Koschmieder: visibility = 3.912 / extinction.
    let extinction = |meters: f32| 3.912 / meters;
    let tiles = |tiles: f32| extinction(tiles * GROUND_TILE);
    GroundFog {
        field: field::origin().extend(1.0 / field::EXTENT).extend(0.0),
        shape: Vec4::new(
            FOG_TOP.0,
            FOG_TOP.1,
            tiles(VISIBILITY_TILES.1),
            tiles(VISIBILITY_TILES.0),
        ),
        harmont: Vec4::new(
            HARMONT_TOP.0,
            HARMONT_TOP.1,
            extinction(HARMONT_VISIBILITY.0),
            extinction(HARMONT_VISIBILITY.1),
        ),
        clear_box: Vec4::new(BASE.0, BASE.1, HALL_HALF_EXTENTS.x, HALL_HALF_EXTENTS.y),
        shroud: super::shroud::mask_bounds(),
        ..default()
    }
}

/// A camera outdoors: the view's focus has no fog, and a camera in an
/// interior set keeps its fog cleared.
type OutdoorView = (Without<ViewFocus>, Without<Indoors>);

/// The player's camera while it is outdoors.
pub(super) type OutdoorCamera = (With<PlayerCamera>, Without<Indoors>);

/// Clears a camera's ground fog and clouds, for an interior set: no extinction
/// in the low layer, Harmont's or the clouds'.
pub(super) fn clear_ground_fog(fog: &mut GroundFog) {
    fog.shape.z = 0.0;
    fog.shape.w = 0.0;
    fog.harmont.z = 0.0;
    fog.harmont.w = 0.0;
    fog.clouds = Vec4::ZERO;
    fog.mist = Vec4::ZERO;
    fog.vapor = [Vec4::ZERO; VAPOR_SOURCES];
    fog.vapor_cloud = Vec4::ZERO;
}

/// The Zone mist's uniform: the height none of it rises above (the highest
/// ground in its band plus `MIST_RISE`), its densest extinction, the map's
/// edge and the Perimeter. The terrain is fixed, so this is measured once.
fn zone_mist(terrain: &Terrain) -> Vec4 {
    let (inside, fade) = MIST_REACH;
    let (lo, hi) = (-field::EXTENT / 2.0, field::EXTENT / 2.0);
    let along =
        |from: f32, to: f32| (0..=((to - from) / 64.0) as i32).map(move |i| from + i as f32 * 64.0);
    let west = along(lo, -EDGE + inside).flat_map(|x| along(lo, hi).map(move |z| Vec2::new(x, z)));
    let ends = along(lo, PERIMETER_X + fade).flat_map(|x| {
        along(EDGE - inside, hi).flat_map(move |z| [Vec2::new(x, z), Vec2::new(x, -z)])
    });
    let highest = west
        .chain(ends)
        .map(|at| terrain.height_at(at.x, at.y))
        .fold(f32::MIN, f32::max);
    Vec4::new(
        highest + MIST_RISE,
        3.912 / MIST_VISIBILITY,
        EDGE,
        PERIMETER_X,
    )
}

pub(crate) fn camera_distance_fog() -> DistanceFog {
    DistanceFog {
        color: Color::linear_rgb(0.72, 0.80, 0.76),
        directional_light_color: Color::linear_rgba(1.0, 0.74, 0.38, 0.18),
        directional_light_exponent: 18.0,
        falloff: FogFalloff::from_visibility_squared(CAMERA_FAR),
    }
}

/// Feeds the weather, the sky light and the wind drift to the fog pass, and
/// thins the fog as the camera climbs to an overview.
pub(super) fn update_ground_fog(
    time: Res<Time>,
    clock: Res<WorldClock>,
    (weather, wind, vapor): (Res<Weather>, Res<Wind>, Res<VaporFog>),
    terrain: Res<Terrain>,
    focus: Query<&Transform, With<ViewFocus>>,
    mut cameras: Query<(&mut GroundFog, &Transform, &Exposure), OutdoorView>,
    mut mist: Local<Option<Vec4>>,
) {
    let mist = *mist.get_or_insert_with(|| zone_mist(&terrain));
    let Ok(focus) = focus.single() else {
        return;
    };
    let ground = terrain.mesh_height_at(focus.translation.xz());
    let day = weather::daylight(clock.hour());
    let sky = Vec3::new(0.50, 0.60, 1.0).lerp(Vec3::new(0.80, 0.87, 1.0), day)
        * (weather::MOON_LUX * 0.3).lerp(SKY_LUX, day)
        * (1.0 - 0.35 * weather.cloud);
    let dt = time.delta_secs();
    // Gusts drift the banks faster and churn them up.
    let drift = wind.velocity * dt;
    let churn = dt * CHURN * (1.0 + 2.0 * wind.gust);
    for (mut fog, camera, exposure) in &mut cameras {
        let height = (camera.translation.y - ground).max(0.0);
        let fade = 1.0 - smoothstep(OVERVIEW_FADE.0, OVERVIEW_FADE.1, height);
        let tendency = fog_tendency(&weather, clock.hour());
        fog.weather = Vec4::new(tendency, fade, 0.0, 0.0);
        fog.clouds = Vec4::new(cloud_cover(weather.cloud), weather.cloud, 0.0, 0.0);
        fog.wind += Vec4::new(drift.x, drift.y, churn, 0.0);
        fog.ambient = (sky * exposure.exposure() / PI).extend(0.0);
        fog.mist = mist;
        fog.vapor = vapor.sources;
        fog.vapor_cloud = vapor.clouds;
        // The march only reaches up for vapor while some patch gives it off:
        // as high as pillars' vapor and as small clouds each need.
        let on = |cloud: bool| {
            let on = |(source, flag): (&Vec4, f32)| source.w > 0.0 && (flag > 0.5) == cloud;
            vapor.sources.iter().zip(vapor.clouds.to_array()).any(on)
        };
        let top = if on(false) { VAPOR_TOP } else { 0.0 };
        let cloud_top = if on(true) { CLOUD_TOP } else { 0.0 };
        fog.vapor_look = Vec4::new(top, 3.912 / VAPOR_VISIBILITY, cloud_top, 0.0);
        let farther = height * OVERVIEW_CLEARANCE;
        fog.mist_shown = Vec4::new(MIST_SHOWN.0 + farther, MIST_SHOWN.1 + farther, 0.0, 0.0);
        let to_focus = camera.translation.distance(focus.translation);
        fog.mist_clear = Vec4::new(
            focus.translation.x,
            focus.translation.z,
            MIST_CLEAR_AROUND,
            to_focus.min(MIST_CLEAR_REACH),
        );
    }
}

pub(super) fn follow_terrain_fog(
    focus: Query<&Transform, With<ViewFocus>>,
    terrain: Res<Terrain>,
    landscape_materials: Res<LandscapeMaterials>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
) {
    let Ok(focus) = focus.single() else {
        return;
    };
    let fog_top = terrain.mesh_height_at(focus.translation.xz()) + CLOUD_SHELF_TOP;
    update_terrain_fog_settings(
        &mut materials,
        &landscape_materials.terrain,
        fog_top,
        CLOUD_SHELF_DEPTH,
    );
}

/// Regional visibility around the view focus, shortened by humid air and
/// stretched by the camera's height so a zoomed-out overview stays clear.
pub(super) fn update_distance_fog(
    focus: Query<&Transform, With<ViewFocus>>,
    terrain: Res<Terrain>,
    weather: Res<Weather>,
    mut cameras: Query<(&mut DistanceFog, &Transform), OutdoorCamera>,
) {
    let Ok(focus) = focus.single() else {
        return;
    };
    let at = focus.translation.xz();
    for (mut fog, camera) in &mut cameras {
        let height = (camera.translation.y - terrain.mesh_height_at(at)).max(0.0);
        let regional = visibility_at(at, &terrain) * (1.0 - 0.4 * weather.fog);
        fog.falloff = FogFalloff::from_visibility_squared(regional + height * OVERVIEW_CLEARANCE);
    }
}

/// The fog tendency of the night at `hour`: it gathers after dusk and lifts
/// a few hours after dawn.
fn night_fog(hour: f32) -> f32 {
    let gathered = smoothstep(NIGHT_FOG_GATHERS.0, NIGHT_FOG_GATHERS.1, hour);
    let lingering = 1.0 - smoothstep(NIGHT_FOG_LIFTS.0, NIGHT_FOG_LIFTS.1, hour);
    NIGHT_FOG * gathered.max(lingering)
}

/// How readily the ground fog gathers now (0-1): the day's weather, or the night's fog.
pub(crate) fn fog_tendency(weather: &Weather, hour: f32) -> f32 {
    weather.fog.max(night_fog(hour))
}

/// Whether a body standing on open land `surface` m high is in the ground fog: the fog
/// is out (the fog pass covers the low ground from a tendency of about `FOG_OUT`) and
/// the ground is low enough for it to settle (the fog field's affinity that the pass
/// fills half, `ground_fog.wesl` `sample_fog`). The pass's drifting banks and clear
/// patches are left out.
pub(crate) fn in_ground_fog(tendency: f32, surface: f32) -> bool {
    tendency >= FOG_OUT && field::lowland(surface) >= SETTLES
}

/// Cover of the cloud layers for the weather's cloudiness (0-1).
fn cloud_cover(cloud: f32) -> f32 {
    CLOUD_COVER.0.lerp(CLOUD_COVER.1, cloud.clamp(0.0, 1.0))
}

fn visibility_at(at: Vec2, terrain: &Terrain) -> f32 {
    let u = at.x / CLOUD_MAP_WIDTH + 0.5;
    let v = at.y / CLOUD_MAP_WIDTH + 0.5;
    let cloud = cloud_noise(u.rem_euclid(1.0), v.rem_euclid(1.0), 0.5);
    let ground = terrain.mesh_height_at(at);
    let lowland = 1.0 - super::terrain::smoothstep(16.0, 95.0, ground);
    let density = (cloud * 0.72 + lowland * 0.18).clamp(0.0, 1.0);
    CAMERA_FAR - (CAMERA_FAR - MIN_VISIBILITY) * density
}

fn cloud_noise(u: f32, v: f32, height: f32) -> f32 {
    let broad = periodic_noise(u, v + height * 0.025, 6.0, 0.7);
    let medium = periodic_noise(u + height * 0.04, v, 15.0, 2.3);
    let fine = periodic_noise(u, v - height * 0.055, 39.0, 4.1);
    let cloud = (broad * 0.57 + medium * 0.31 + fine * 0.12).clamp(0.0, 1.0);
    let billow = smoothstep(0.38, 0.76, cloud);
    let upper_edge = 0.58 + billow * 0.30;
    let vertical = smoothstep(0.0, 0.16, height) * (1.0 - smoothstep(upper_edge, 1.0, height));
    (0.04 + billow * 0.96) * vertical
}

fn periodic_noise(u: f32, v: f32, frequency: f32, phase: f32) -> f32 {
    let x = TAU * u * frequency;
    let z = TAU * v * frequency;
    0.5 + 0.25
        * (f32::sin(x + phase) * f32::cos(z * 0.93 - phase * 0.7)
            + f32::sin((x + z) * 0.73 + phase * 1.9) * f32::cos((z - x) * 0.61 - phase))
}

fn smoothstep(edge0: f32, edge1: f32, value: f32) -> f32 {
    let t = ((value - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fog_covers_bodies_on_low_ground_only_while_it_is_out() {
        let clear_noon = Weather {
            fog: 0.0,
            ..Weather::at(WorldClock::at(12.0))
        };
        let night = fog_tendency(&clear_noon, 23.0);
        assert!(night >= NIGHT_FOG, "night fog {night}");
        assert!(
            in_ground_fog(night, 5.0),
            "the night fog covers the lowlands"
        );
        assert!(!in_ground_fog(night, 60.0), "the hills stay clear");
        let noon = fog_tendency(&clear_noon, 12.0);
        assert!(!in_ground_fog(noon, 5.0), "a clear noon has no fog");
    }

    #[test]
    fn fog_visibility_stays_between_ten_and_sixteen_tiles() {
        let terrain = Terrain::new();
        let visibilities: Vec<_> = (-2..=2)
            .flat_map(|x| (-2..=2).map(move |z| Vec2::new(x as f32 * 384.0, z as f32 * 384.0)))
            .map(|at| visibility_at(at, &terrain))
            .collect();
        assert!(
            visibilities
                .iter()
                .all(|visibility| (MIN_VISIBILITY..=CAMERA_FAR).contains(visibility))
        );
        let minimum = visibilities.iter().fold(f32::INFINITY, |a, &b| a.min(b));
        let maximum = visibilities
            .iter()
            .fold(f32::NEG_INFINITY, |a, &b| a.max(b));
        assert!(maximum - minimum >= 128.0, "fog banks must vary by region");
    }

    #[test]
    fn fog_gathers_every_night_and_lifts_after_dawn() {
        for hour in [22.0, 0.0, 3.0, 5.5, 7.0] {
            assert_eq!(night_fog(hour), NIGHT_FOG, "at {hour}");
        }
        for hour in [10.0, 13.0, 18.5] {
            assert_eq!(night_fog(hour), 0.0, "at {hour}");
        }
        assert!(night_fog(8.5) < night_fog(8.0));
        assert!(night_fog(20.0) > night_fog(19.5));
    }

    #[test]
    fn clear_days_keep_a_few_clouds_and_rain_brings_the_most() {
        assert!(cloud_cover(0.0) > 0.0);
        assert!(cloud_cover(0.0) < cloud_cover(0.65));
        assert!(cloud_cover(0.65) < cloud_cover(0.85));
        assert_eq!(cloud_cover(2.0), CLOUD_COVER.1);
    }

    #[test]
    fn distance_fog_builds_denser_cloud_banks_toward_visibility_limit() {
        assert!(matches!(
            camera_distance_fog().falloff,
            FogFalloff::ExponentialSquared { .. }
        ));
    }
}
