//! Keeps the two surface materials, the terrain's and the hangar shell's, in
//! step with the game.

use bevy::prelude::*;

use crate::render::SurfaceDetail;

use super::base::CutawayMaterial;
use super::terrain_material::TerrainMaterial;
use super::weather::{Weather, WorldClock};

/// A change of the weather's water under this shows nowhere, so the materials
/// are not rewritten (and prepared again) for it: the rise to wet takes 30
/// real seconds, which would otherwise be one write a frame.
const WEATHER_EPSILON: f32 = 1.0 / 512.0;

/// Draws both materials at the `SurfaceDetail` in force. Run it when that
/// changes; each material takes the detail of the day when it is built.
pub(super) fn sync_surface_detail(
    detail: Res<SurfaceDetail>,
    mut terrains: ResMut<Assets<TerrainMaterial>>,
    mut shells: ResMut<Assets<CutawayMaterial>>,
) {
    update_where(
        &mut terrains,
        |material| material.extension.detail != *detail,
        |material| material.extension.detail = *detail,
    );
    update_where(
        &mut shells,
        |material| material.extension.detail != *detail,
        |material| material.extension.detail = *detail,
    );
}

/// Gives both materials the water the weather has put on the ground.
pub(super) fn sync_surface_weather(
    clock: Res<WorldClock>,
    weather: Res<Weather>,
    mut terrains: ResMut<Assets<TerrainMaterial>>,
    mut shells: ResMut<Assets<CutawayMaterial>>,
) {
    let water = weather.ground_water(*clock).uniform();
    let stale = |current: Vec4| (current - water).abs().max_element() > WEATHER_EPSILON;
    update_where(
        &mut terrains,
        |material| stale(material.extension.surface_weather),
        |material| material.extension.surface_weather = water,
    );
    update_where(
        &mut shells,
        |material| stale(material.extension.surface_weather),
        |material| material.extension.surface_weather = water,
    );
}

/// Updates the `outdated` assets only: `get_mut` alone would mark each one
/// changed, and it would be prepared and specialized again.
fn update_where<A: Asset>(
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

    use super::super::weather::Sky;
    use super::*;

    /// The sync on a terrain and a shell material, and how often each was
    /// modified.
    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<TerrainMaterial>()
            .init_asset::<CutawayMaterial>()
            .insert_resource(SurfaceDetail::Classic)
            .init_resource::<Modified>()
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

        // Set again to the same: nothing to prepare.
        app.insert_resource(SurfaceDetail::Procedural);
        assert_eq!(settle(&mut app), 2);
    }

    /// The weather sync on one material of each kind, in a sky at an hour.
    fn rainy_app() -> (App, Handle<TerrainMaterial>, Handle<CutawayMaterial>) {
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
        // The first frame writes both materials; the frames after it, nothing.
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
}
