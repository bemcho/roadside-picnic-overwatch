//! Fog. A thin, terrain-hugging ground fog, from half the armored car's height
//! to its roof, gathers over the Zone's low ground every night and dawn, and on
//! humid or rainy days, thickest over water and in the woods, with clear
//! patches between its banks. Harmont, the hangar and the Institute get a
//! thinner fog whose top rises and falls between a man's height and a house's
//! (`gt_atmos`'s pass raymarches both over the fog [`field`], with this game's
//! fragment, `shaders/ground_fog.wesl`). The same pass marches three layers of
//! cloud at different heights, whose cover follows the weather, and a tall mist bank along the
//! Zone's edges of the map, where the stalker's way ends. Bevy's distance fog
//! adds a cloud shelf over the far lowlands.

mod field;
#[cfg(test)]
mod trace;

use std::f32::consts::TAU;

use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use gt_atmos::{FogLook, ViewGround};

use crate::player::PlayerCamera;

use super::cordon::{EDGE, PERIMETER_X};
use super::indoors::Indoors;
use super::sky::FOG;
use super::terrain::{BASE, Terrain};
use super::terrain_material::{TerrainMaterial, update_terrain_fog_settings};
use super::{LandscapeMaterials, ViewFocus, Weather};

pub(super) use field::FogField;
pub(crate) use gt_atmos::{DenseFog as VaporFog, FOG_SOURCES as VAPOR_SOURCES, GroundFog};

pub(crate) const CAMERA_FAR: f32 = 16.0 * 128.0;
const MIN_VISIBILITY: f32 = 10.0 * 128.0;
/// Extra fog-free distance per meter the camera rises above the ground.
const OVERVIEW_CLEARANCE: f32 = 10.0;
/// The far lowlands below this height above the view focus take distance fog.
const CLOUD_SHELF_TOP: f32 = 6.0;
const CLOUD_SHELF_DEPTH: f32 = 10.0;

/// Period of the regional cloud-bank pattern, in meters.
const CLOUD_MAP_WIDTH: f32 = 4_096.0;

/// The fog tendency from which the ground fog covers most of the low ground, and the
/// fog field's affinity at which it settles half (`sample_fog`'s `place`).
const FOG_OUT: f32 = 0.35;
const SETTLES: f32 = 0.35;
/// The hangar hall stays clear of fog.
const HALL_HALF_EXTENTS: Vec2 = Vec2::new(18.5, 20.5);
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

/// The lanes of the uniform's `extra` array this game fills (`ground_fog.wesl` reads them):
/// the shroud mask's bounds and the Zone mist's three.
const SHROUD_LANE: usize = 0;
const MIST_LANE: usize = 1;
const MIST_SHOWN_LANE: usize = 2;
const MIST_CLEAR_LANE: usize = 3;

/// The look of the layers a camera sees: the crate's numbers, but for the three this map
/// owns, the hall's clear box and the fog field's origin and extent.
pub(crate) fn look() -> FogLook {
    FogLook {
        clear_box: [BASE.0, BASE.1, HALL_HALF_EXTENTS.x, HALL_HALF_EXTENTS.y],
        field_origin: field::origin().to_array(),
        field_extent: field::EXTENT,
        ..FogLook::default()
    }
}

/// A camera's fog as it starts: the crate's from [`look`], and the shroud's bounds in its
/// lane. The mist's are written by [`feed_zone_fog`].
pub(crate) fn camera_fog() -> GroundFog {
    let mut fog = GroundFog::new(&look());
    fog.extra[SHROUD_LANE] = super::shroud::mask_bounds();
    fog
}

/// A camera outdoors: the view's focus has no fog, and a camera in an
/// interior set keeps its fog cleared.
type OutdoorView = (Without<ViewFocus>, Without<Indoors>);

/// The player's camera while it is outdoors.
pub(super) type OutdoorCamera = (With<PlayerCamera>, Without<Indoors>);

/// Clears a camera's ground fog and clouds, for an interior set: the crate's clearing, and
/// the mist.
pub(super) fn clear_ground_fog(fog: &mut GroundFog) {
    gt_atmos::clear_ground_fog(fog);
    fog.extra[MIST_LANE] = Vec4::ZERO;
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

/// Gives the crate's feed the ground under the view, and the mist's lanes their values:
/// the fog pass takes the rest from the weather, the sky and the wind
/// (`gt_atmos::feed_ground_fog`, which runs after this).
pub(super) fn feed_zone_fog(
    terrain: Res<Terrain>,
    focus: Query<&Transform, With<ViewFocus>>,
    mut view: ResMut<ViewGround>,
    mut cameras: Query<(&mut GroundFog, &Transform), OutdoorView>,
    mut mist: Local<Option<Vec4>>,
) {
    let mist = *mist.get_or_insert_with(|| zone_mist(&terrain));
    let Ok(focus) = focus.single() else {
        view.0 = None;
        return;
    };
    let ground = terrain.mesh_height_at(focus.translation.xz());
    view.0 = Some(ground);
    for (mut fog, camera) in &mut cameras {
        let height = (camera.translation.y - ground).max(0.0);
        fog.extra[MIST_LANE] = mist;
        let farther = height * OVERVIEW_CLEARANCE;
        fog.extra[MIST_SHOWN_LANE] =
            Vec4::new(MIST_SHOWN.0 + farther, MIST_SHOWN.1 + farther, 0.0, 0.0);
        let to_focus = camera.translation.distance(focus.translation);
        fog.extra[MIST_CLEAR_LANE] = Vec4::new(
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

/// How readily the ground fog gathers now (0-1): the day's weather, or the night's fog.
pub(crate) fn fog_tendency(weather: &Weather, hour: f32) -> f32 {
    FOG.tendency(weather.fog, hour)
}

/// Whether a body standing on open land `surface` m high is in the ground fog: the fog
/// is out (the fog pass covers the low ground from a tendency of about `FOG_OUT`) and
/// the ground is low enough for it to settle (the fog field's affinity that the pass
/// fills half, `ground_fog.wesl` `sample_fog`). The pass's drifting banks and clear
/// patches are left out.
pub(crate) fn in_ground_fog(tendency: f32, surface: f32) -> bool {
    tendency >= FOG_OUT && field::lowland(surface) >= SETTLES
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
    use gt_atmos::Atmos;

    use super::*;
    use crate::world::WorldClock;

    #[test]
    fn fog_covers_bodies_on_low_ground_only_while_it_is_out() {
        let clear_noon = Weather {
            fog: 0.0,
            ..Atmos::default().weather(&WorldClock::at(12.0))
        };
        let night = fog_tendency(&clear_noon, 23.0);
        assert!(night >= FOG.night, "night fog {night}");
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
    fn distance_fog_builds_denser_cloud_banks_toward_visibility_limit() {
        assert!(matches!(
            camera_distance_fog().falloff,
            FogFalloff::ExponentialSquared { .. }
        ));
    }
}
