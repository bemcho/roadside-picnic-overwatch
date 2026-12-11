//! Weathered paint: the procedural detail's look for the models that ship as one atlas and a plain
//! `StandardMaterial`: the cordon's concrete, the site buildings, the abandoned vehicles' hulls
//! and the wrecks' scorch and jelly, on the same seam.
//!
//! A model's own colour stays the base. A baked set, projected on the world, only lightens and
//! darkens it; the live layers (panels that differ, stains, grime, the weather by the way a face
//! looks) are laid on by `shaders/weathering/`, whose `common.wesl` the families share. Nothing is
//! swapped in classic, which draws today's pixels and loads none of the sets (`shared`). To add a
//! family: an extension of `StandardMaterial` implementing `Weathering`, a shader importing
//! `common`, a `Weatherable` tag on the meshes it draws, and its `MaterialPlugin`, `add_family`
//! and weather sync registered below.
//!
//! The families so far: the cordon's concrete box (`cordon`), the site buildings' and
//! checkpoints' scans in plaster, concrete and bitumen (`masonry`), and the vehicles' paint and
//! rust (`hull`). A wreck's look belongs to one instance, so `wreck` draws it through the hull's
//! material with a lane of its own, outside the shared swap.

mod cordon;
mod hull;
mod masonry;
mod shared;
mod wreck;

use bevy::pbr::MaterialPlugin;
use bevy::prelude::*;

use crate::states::AppState;

use super::surface_sync::sync_weathering_weather;

pub(super) use cordon::{CordonConcrete, CordonMaterial};
pub(super) use hull::{HullMaterial, HullMetal, tag_hull_meshes};
pub(super) use masonry::{Masonry, MasonryMaterial, MasonryScan, SiteLook, Walls};
#[cfg(test)]
pub(super) use shared::PlainPaint;
pub(super) use shared::{Weatherable, Weathered, Weathering, add_family, weatherable};
pub(crate) use wreck::{WreckLook, WreckLookKind, wreck_lane};

/// Registers the weathered families' materials, swaps and weather.
pub(super) struct WeatheringPlugin;

impl Plugin for WeatheringPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            MaterialPlugin::<CordonMaterial>::default(),
            MaterialPlugin::<MasonryMaterial>::default(),
            MaterialPlugin::<HullMaterial>::default(),
        ));
        wreck::add_wreck_paint(app);
        add_family::<CordonConcrete>(app);
        add_family::<Masonry>(app);
        add_family::<HullMetal>(app);
        // A building's scan is drawn the frame its scene is ready, so never plain first.
        app.add_observer(masonry::weather_scan);
        // Paused too: a load while paused changes the clock.
        app.add_systems(
            Update,
            (
                sync_weathering_weather::<CordonConcrete>,
                sync_weathering_weather::<Masonry>,
                sync_weathering_weather::<HullMetal>,
            )
                .run_if(in_state(AppState::InGame)),
        );
    }
}

#[cfg(test)]
mod tests {
    use bevy::asset::AssetPlugin;
    use gt_atmos::{Atmos, Sky};

    use super::*;
    use crate::render::SurfaceDetail;
    use crate::world::{Weather, WorldClock};

    /// An app with the cordon family's swap systems and the stores they use, at `detail`.
    fn app(detail: SurfaceDetail) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<CordonMaterial>()
            .insert_resource(detail)
            .init_resource::<Atmos>();
        add_family::<CordonConcrete>(&mut app);
        app
    }

    fn plain_paint(app: &mut App) -> Handle<StandardMaterial> {
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default())
    }

    /// A mesh of `family` wearing `paint`, as a chunk of wall spawns.
    fn spawn_mesh(app: &mut App, family: Weatherable, paint: &Handle<StandardMaterial>) -> Entity {
        app.world_mut()
            .spawn((MeshMaterial3d(paint.clone()), weatherable(family, paint)))
            .id()
    }

    /// Frames enough for the commands, the asset events and the handle drops to arrive.
    fn settle(app: &mut App) {
        for _ in 0..3 {
            app.update();
        }
    }

    fn drawn_by(app: &App, mesh: Entity) -> Option<Handle<CordonMaterial>> {
        app.world()
            .get::<MeshMaterial3d<CordonMaterial>>(mesh)
            .map(|paint| paint.0.clone())
    }

    fn plain_of(app: &App, mesh: Entity) -> Option<Handle<StandardMaterial>> {
        app.world()
            .get::<MeshMaterial3d<StandardMaterial>>(mesh)
            .map(|paint| paint.0.clone())
    }

    fn made(app: &App) -> usize {
        app.world().resource::<Assets<CordonMaterial>>().len()
    }

    #[test]
    fn a_procedural_detail_swaps_a_tagged_mesh_and_classic_restores_its_paint() {
        let mut app = app(SurfaceDetail::Procedural);
        let paint = plain_paint(&mut app);
        let mesh = spawn_mesh(&mut app, Weatherable::Cordon, &paint);
        settle(&mut app);
        // Drawn by the extended material the frame it appeared, its plain paint kept.
        let extended = drawn_by(&app, mesh).expect("a procedural detail draws the family's paint");
        assert_eq!(plain_of(&app, mesh), None);
        assert_eq!(
            app.world()
                .get::<PlainPaint>(mesh)
                .map(|plain| plain.0.id()),
            Some(paint.id())
        );
        let drawn = app.world().resource::<Assets<CordonMaterial>>();
        let material = drawn.get(&extended).expect("the material is alive");
        assert_eq!(material.extension.detail(), SurfaceDetail::Procedural);

        // The detail turns classic: the original handle is back and nothing is drawn extended.
        app.insert_resource(SurfaceDetail::Classic);
        settle(&mut app);
        assert_eq!(drawn_by(&app, mesh), None);
        assert_eq!(
            plain_of(&app, mesh).map(|plain| plain.id()),
            Some(paint.id())
        );

        // And procedural again draws it extended once more.
        app.insert_resource(SurfaceDetail::Procedural);
        settle(&mut app);
        assert!(drawn_by(&app, mesh).is_some());
        assert_eq!(plain_of(&app, mesh), None);
    }

    #[test]
    fn classic_swaps_nothing() {
        let mut app = app(SurfaceDetail::Classic);
        let paint = plain_paint(&mut app);
        let mesh = spawn_mesh(&mut app, Weatherable::Cordon, &paint);
        settle(&mut app);
        assert_eq!(drawn_by(&app, mesh), None);
        assert_eq!(
            plain_of(&app, mesh).map(|plain| plain.id()),
            Some(paint.id())
        );
        assert_eq!(made(&app), 0, "classic makes no extended material");
    }

    #[test]
    fn instances_of_one_paint_share_one_material() {
        let mut app = app(SurfaceDetail::Procedural);
        let paint = plain_paint(&mut app);
        let first = spawn_mesh(&mut app, Weatherable::Cordon, &paint);
        let second = spawn_mesh(&mut app, Weatherable::Cordon, &paint);
        settle(&mut app);
        let shared = drawn_by(&app, first).expect("the first is drawn");
        assert_eq!(
            drawn_by(&app, second).map(|paint| paint.id()),
            Some(shared.id())
        );
        assert_eq!(made(&app), 1);

        // Another paint gets a material of its own.
        let other = plain_paint(&mut app);
        let third = spawn_mesh(&mut app, Weatherable::Cordon, &other);
        settle(&mut app);
        assert_ne!(
            drawn_by(&app, third).map(|paint| paint.id()),
            Some(shared.id())
        );
        assert_eq!(made(&app), 2);

        // A round trip through classic: no mesh wears the extended material in classic, so it
        // stays alive only because `shared` holds it (a re-streamed scan finds one a mesh still
        // holds the same way); the swap back finds it and makes none. Held by nothing, it is
        // freed (`a_material_nothing_draws_is_not_kept`).
        app.insert_resource(SurfaceDetail::Classic);
        settle(&mut app);
        assert_eq!(drawn_by(&app, first), None);
        app.insert_resource(SurfaceDetail::Procedural);
        settle(&mut app);
        assert_eq!(
            drawn_by(&app, first).map(|paint| paint.id()),
            Some(shared.id())
        );
        assert_eq!(
            drawn_by(&app, second).map(|paint| paint.id()),
            Some(shared.id())
        );
    }

    #[test]
    fn a_material_nothing_draws_is_not_kept() {
        let mut app = app(SurfaceDetail::Procedural);
        let paint = plain_paint(&mut app);
        let mesh = spawn_mesh(&mut app, Weatherable::Cordon, &paint);
        settle(&mut app);
        assert_eq!(made(&app), 1);
        // The scan streams out: its materials, and the textures they hold, go with it.
        app.world_mut().despawn(mesh);
        settle(&mut app);
        assert_eq!(made(&app), 0);
    }

    #[test]
    fn an_untagged_mesh_is_never_swapped() {
        let mut app = app(SurfaceDetail::Procedural);
        let paint = plain_paint(&mut app);
        let mesh = app.world_mut().spawn(MeshMaterial3d(paint.clone())).id();
        settle(&mut app);
        assert_eq!(drawn_by(&app, mesh), None);
        assert_eq!(
            plain_of(&app, mesh).map(|plain| plain.id()),
            Some(paint.id())
        );
        assert_eq!(made(&app), 0);
    }

    #[test]
    fn a_mesh_of_another_family_is_left_to_it() {
        let mut app = app(SurfaceDetail::Procedural);
        let paint = plain_paint(&mut app);
        let mesh = spawn_mesh(&mut app, Weatherable::Hull, &paint);
        settle(&mut app);
        assert_eq!(drawn_by(&app, mesh), None, "no cordon concrete on a hull");
        assert_eq!(
            plain_of(&app, mesh).map(|plain| plain.id()),
            Some(paint.id())
        );
    }

    #[test]
    fn a_change_between_the_procedural_details_reaches_the_material() {
        let mut app = app(SurfaceDetail::Procedural);
        let paint = plain_paint(&mut app);
        let mesh = spawn_mesh(&mut app, Weatherable::Cordon, &paint);
        settle(&mut app);
        let extended = drawn_by(&app, mesh).expect("drawn");
        app.insert_resource(SurfaceDetail::Unfiltered);
        settle(&mut app);
        let drawn = app.world().resource::<Assets<CordonMaterial>>();
        let detail = drawn
            .get(&extended)
            .map(|material| material.extension.detail());
        assert_eq!(detail, Some(SurfaceDetail::Unfiltered));
        assert_eq!(made(&app), 1, "the same material, re-specialized");
    }

    #[test]
    fn the_weathers_water_reaches_the_weathered_paint() {
        let mut app = app(SurfaceDetail::Procedural);
        app.insert_resource(WorldClock::at(24.0 * 5.0 + 12.0))
            .insert_resource(Weather {
                sky: Sky::Rain,
                ..default()
            })
            .add_systems(Update, sync_weathering_weather::<CordonConcrete>);
        let paint = plain_paint(&mut app);
        let mesh = spawn_mesh(&mut app, Weatherable::Cordon, &paint);
        settle(&mut app);
        let extended = drawn_by(&app, mesh).expect("drawn");
        let water = |app: &App| {
            app.world()
                .resource::<Assets<CordonMaterial>>()
                .get(&extended)
                .map(|material| material.extension.water())
        };
        assert_eq!(water(&app), Some(Vec4::new(1.0, 1.0, 1.0, 0.0)));

        // Dry again the day after.
        app.insert_resource(WorldClock::at(24.0 * 6.0 + 12.0))
            .insert_resource(Weather {
                sky: Sky::Clear,
                ..default()
            });
        settle(&mut app);
        assert_eq!(water(&app), Some(Vec4::ZERO));
    }
}
