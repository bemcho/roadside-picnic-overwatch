//! Keeps the surface materials, the terrain's, the hangar shell's and the weathered
//! paints' (`world::weathering`), in step with the game.

use bevy::prelude::*;
use gt_atmos::{Atmos, GroundWater};

use crate::render::SurfaceDetail;

use super::base::CutawayMaterial;
use super::terrain_material::TerrainMaterial;
use super::weathering::{Weathered, Weathering};
use super::{Weather, WorldClock};

/// The water the weather has put on the ground, as the crate's input. A game hour is a minute, so
/// even at the crate's step (`gt_surface::WATER_STEP`) the rise to wet (30 s) writes about 17 times
/// a second, the puddles filling (2 h) about 4 and draining (4 h) about 2, and the time-lapse (T)
/// many times that; a write a frame would be 60.
fn surface_water(water: GroundWater) -> gt_surface::SurfaceWater {
    gt_surface::SurfaceWater {
        wet: water.wet,
        puddles: water.puddles,
        raining: water.raining,
    }
}

/// Draws both materials at the `SurfaceDetail` in force, the shell with the
/// floor maps that detail reads. Run it when that changes; each material takes
/// the detail of the day when it is built. The terrain's ground maps follow it
/// (`GroundLayers::set_detail`: it loads
/// the maps of the new detail and lets the old ones go).
pub(super) fn sync_surface_detail(
    detail: Res<SurfaceDetail>,
    server: Res<AssetServer>,
    mut terrains: ResMut<Assets<TerrainMaterial>>,
    mut shells: ResMut<Assets<CutawayMaterial>>,
) {
    update_where(
        &mut terrains,
        |material| material.extension.detail != *detail,
        |material| material.extension.set_detail(*detail, &server),
    );
    update_where(
        &mut shells,
        |material| material.extension.detail != *detail,
        |material| material.extension.set_detail(&server, *detail),
    );
}

/// Gives the terrain and the hangar shell the water the weather has put on
/// the ground (the shell's floor takes the rain blown in at the door, its
/// apron the rain on the concrete).
/// Classic draws none, so it writes nothing then: the first frame of a
/// procedural detail catches the uniforms up.
pub(super) fn sync_surface_weather(
    detail: Res<SurfaceDetail>,
    clock: Res<WorldClock>,
    weather: Res<Weather>,
    atmos: Res<Atmos>,
    mut terrains: ResMut<Assets<TerrainMaterial>>,
    mut shells: ResMut<Assets<CutawayMaterial>>,
) {
    if *detail == SurfaceDetail::Classic {
        return;
    }
    let water = Vec4::from_array(surface_water(atmos.ground_water(&weather, &clock)).lanes());
    update_where(
        &mut terrains,
        |material| {
            gt_surface::water_stale(
                material.extension.surface_weather.to_array(),
                water.to_array(),
            )
        },
        |material| material.extension.surface_weather = water,
    );
    update_where(
        &mut shells,
        |material| {
            gt_surface::water_stale(
                material.extension.surface_weather.to_array(),
                water.to_array(),
            )
        },
        |material| material.extension.surface_weather = water,
    );
}

/// Gives a weathered family's materials the water the weather has put on the ground (their
/// vertical faces darken, the faces that look up gloss). Like the terrain's and the shell's,
/// classic draws none and writes nothing.
pub(super) fn sync_weathering_weather<E: Weathering>(
    detail: Res<SurfaceDetail>,
    clock: Res<WorldClock>,
    weather: Res<Weather>,
    atmos: Res<Atmos>,
    mut paints: ResMut<Assets<Weathered<E>>>,
) {
    if *detail == SurfaceDetail::Classic {
        return;
    }
    let water = Vec4::from_array(surface_water(atmos.ground_water(&weather, &clock)).lanes());
    update_where(
        &mut paints,
        |paint| gt_surface::water_stale(paint.extension.water().to_array(), water.to_array()),
        |paint| paint.extension.set_water(water),
    );
}

/// Updates the `outdated` assets only: `get_mut` alone would mark each one
/// changed, and it would be prepared and specialized again.
pub(super) fn update_where<A: Asset>(
    assets: &mut Assets<A>,
    outdated: impl Fn(&A) -> bool,
    update: impl Fn(&mut A),
) {
    let stale: Vec<AssetId<A>> = assets
        .iter()
        .filter(|(_, asset)| outdated(asset))
        .map(|(id, _)| id)
        .collect();
    for id in stale {
        if let Some(mut asset) = assets.get_mut(id) {
            update(&mut asset);
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::asset::AssetPlugin;

    use gt_atmos::Sky;

    use super::*;

    /// The sync on a terrain and a shell material, and how often each was
    /// modified.
    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<TerrainMaterial>()
            .init_asset::<CutawayMaterial>()
            .insert_resource(SurfaceDetail::Classic)
            .init_resource::<Modified>()
            .init_resource::<Atmos>()
            .add_systems(
                Update,
                sync_surface_detail.run_if(resource_changed::<SurfaceDetail>),
            )
            .add_systems(Last, count_modified);
        app
    }

    #[derive(Resource, Default)]
    struct Modified(usize);

    fn count_modified(
        mut terrains: MessageReader<AssetEvent<TerrainMaterial>>,
        mut shells: MessageReader<AssetEvent<CutawayMaterial>>,
        mut modified: ResMut<Modified>,
    ) {
        modified.0 += terrains
            .read()
            .filter(|event| matches!(event, AssetEvent::Modified { .. }))
            .count();
        modified.0 += shells
            .read()
            .filter(|event| matches!(event, AssetEvent::Modified { .. }))
            .count();
    }

    /// Frames enough for the asset events to arrive.
    fn settle(app: &mut App) -> usize {
        for _ in 0..3 {
            app.update();
        }
        app.world().resource::<Modified>().0
    }

    #[test]
    fn a_detail_change_reaches_both_materials_once() {
        let mut app = app();
        let terrain = app
            .world_mut()
            .resource_mut::<Assets<TerrainMaterial>>()
            .add(TerrainMaterial::default());
        let shell = app
            .world_mut()
            .resource_mut::<Assets<CutawayMaterial>>()
            .add(CutawayMaterial::default());
        assert_eq!(settle(&mut app), 0, "built at the detail in force");

        app.insert_resource(SurfaceDetail::Procedural);
        assert_eq!(settle(&mut app), 2);
        let world = app.world();
        let terrains = world.resource::<Assets<TerrainMaterial>>();
        let shells = world.resource::<Assets<CutawayMaterial>>();
        let drawn = [
            terrains
                .get(&terrain)
                .map(|material| material.extension.detail),
            shells.get(&shell).map(|material| material.extension.detail),
        ];
        assert_eq!(drawn, [Some(SurfaceDetail::Procedural); 2]);
        // The hall's floor takes the baked plates with the detail, and gives
        // them up with it.
        let floor_albedo = |app: &App| {
            let shells = app.world().resource::<Assets<CutawayMaterial>>();
            let material = shells.get(&shell).expect("the shell material is alive");
            material
                .extension
                .plate_albedo
                .path()
                .map(|path| path.path().to_path_buf())
        };
        let path = |path: &str| Some(std::path::PathBuf::from(path));
        assert_eq!(
            floor_albedo(&app),
            path(crate::assets::SURFACE_STEEL_PLATE_ALBEDO)
        );
        let apron_loaded = |app: &App| {
            app.world()
                .resource::<Assets<CutawayMaterial>>()
                .get(&shell)
                .map(|material| material.extension.concrete_albedo.path().is_some())
        };
        assert_eq!(
            apron_loaded(&app),
            Some(true),
            "the apron's maps come with it"
        );

        // Set again to the same: nothing to prepare.
        app.insert_resource(SurfaceDetail::Procedural);
        assert_eq!(settle(&mut app), 2);

        app.insert_resource(SurfaceDetail::Classic);
        assert_eq!(settle(&mut app), 4);
        assert_eq!(floor_albedo(&app), path(crate::assets::HANGAR_FLOOR_ALBEDO));
        // And the shell lets the apron's maps go.
        assert_eq!(apron_loaded(&app), Some(false));
    }

    /// The weather sync on one material of each kind, in a sky at an hour, at
    /// the procedural detail.
    fn rainy_app() -> (App, Handle<TerrainMaterial>, Handle<CutawayMaterial>) {
        let mut app = app();
        app.insert_resource(SurfaceDetail::Procedural)
            .insert_resource(WorldClock::at(24.0 * 5.0 + 12.0))
            .insert_resource(Weather {
                sky: Sky::Rain,
                ..default()
            })
            .add_systems(Update, sync_surface_weather);
        let mut terrain_material = TerrainMaterial::default();
        terrain_material.extension.detail = SurfaceDetail::Procedural;
        let mut shell_material = CutawayMaterial::default();
        shell_material.extension.detail = SurfaceDetail::Procedural;
        let terrain = app
            .world_mut()
            .resource_mut::<Assets<TerrainMaterial>>()
            .add(terrain_material);
        let shell = app
            .world_mut()
            .resource_mut::<Assets<CutawayMaterial>>()
            .add(shell_material);
        (app, terrain, shell)
    }

    fn drawn_water(
        app: &App,
        terrain: &Handle<TerrainMaterial>,
        shell: &Handle<CutawayMaterial>,
    ) -> [Vec4; 2] {
        let world = app.world();
        let terrains = world.resource::<Assets<TerrainMaterial>>();
        let shells = world.resource::<Assets<CutawayMaterial>>();
        [
            terrains.get(terrain).map(|m| m.extension.surface_weather),
            shells.get(shell).map(|m| m.extension.surface_weather),
        ]
        .map(Option::unwrap_or_default)
    }

    #[test]
    fn the_weathers_water_is_written_once_per_change() {
        let (mut app, terrain, shell) = rainy_app();
        // The first frame writes the terrain and the shell (its floor takes
        // the rain blown in at the door); the frames after it, nothing.
        assert_eq!(settle(&mut app), 2);
        assert_eq!(settle(&mut app), 2, "the same weather writes nothing");
        assert_eq!(
            drawn_water(&app, &terrain, &shell),
            [Vec4::new(1.0, 1.0, 1.0, 0.0); 2]
        );

        // The rain stops at noon of another day: both are dry again.
        app.insert_resource(WorldClock::at(24.0 * 6.0 + 12.0))
            .insert_resource(Weather {
                sky: Sky::Clear,
                ..default()
            });
        assert_eq!(settle(&mut app), 4);
        assert_eq!(drawn_water(&app, &terrain, &shell), [Vec4::ZERO; 2]);
        assert_eq!(settle(&mut app), 4, "and then nothing more");
    }

    #[test]
    fn classic_writes_no_weather() {
        // Built at classic, in the rain.
        let mut app = app();
        app.insert_resource(WorldClock::at(24.0 * 5.0 + 12.0))
            .insert_resource(Weather {
                sky: Sky::Rain,
                ..default()
            })
            .add_systems(Update, sync_surface_weather);
        let terrain = app
            .world_mut()
            .resource_mut::<Assets<TerrainMaterial>>()
            .add(TerrainMaterial::default());
        let shell = app
            .world_mut()
            .resource_mut::<Assets<CutawayMaterial>>()
            .add(CutawayMaterial::default());
        assert_eq!(settle(&mut app), 0, "the rain writes nothing in classic");
        assert_eq!(drawn_water(&app, &terrain, &shell), [Vec4::ZERO; 2]);

        // The first procedural frame catches both uniforms up.
        app.insert_resource(SurfaceDetail::Procedural);
        settle(&mut app);
        assert_eq!(
            drawn_water(&app, &terrain, &shell),
            [Vec4::new(1.0, 1.0, 1.0, 0.0); 2]
        );
    }

    #[test]
    fn a_lane_that_should_be_exactly_dry_or_full_is_snapped() {
        // And in the sync: a material left a hair off dry is made dry.
        let (mut app, terrain, shell) = rainy_app();
        app.insert_resource(Weather {
            sky: Sky::Clear,
            ..default()
        });
        let hair = Vec4::new(0.0, gt_surface::WATER_STEP / 2.0, 0.0, 0.0);
        app.world_mut()
            .resource_mut::<Assets<TerrainMaterial>>()
            .get_mut(&terrain)
            .expect("the terrain material is alive")
            .extension
            .surface_weather = hair;
        app.world_mut()
            .resource_mut::<Assets<CutawayMaterial>>()
            .get_mut(&shell)
            .expect("the shell material is alive")
            .extension
            .surface_weather = hair;
        settle(&mut app);
        assert_eq!(drawn_water(&app, &terrain, &shell), [Vec4::ZERO; 2]);
    }

    /// The hollows drain over four hours from midnight after the rain, and the
    /// ground is dry from 03:00: at 03:00 the uniform must still carry the
    /// puddles, for the shader's early out to let them be drawn.
    #[test]
    fn puddles_are_still_carried_after_the_ground_has_dried() {
        let rain_day = (1..400)
            .find(|&day| {
                let sky_at = |day: i32| {
                    Atmos::default()
                        .weather(&WorldClock::at(day as f32 * 24.0 + 12.0))
                        .sky
                };
                sky_at(day) == Sky::Rain && sky_at(day + 1) != Sky::Rain
            })
            .expect("the rain lets up");
        let clock = WorldClock::at((rain_day + 1) as f32 * 24.0 + 3.0);
        let (mut app, terrain, shell) = rainy_app();
        app.insert_resource(clock)
            .insert_resource(Atmos::default().weather(&clock));
        settle(&mut app);
        let [water, _] = drawn_water(&app, &terrain, &shell);
        assert_eq!(water.x, 0.0, "the ground is dry");
        assert!(water.y > 0.0, "the hollows are not");
        assert_eq!(water.z, 0.0);
    }
}
