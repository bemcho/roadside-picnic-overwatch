//! A vehicle's hull in a procedural detail (`shaders/weathering/hull.wesl`): the model's own
//! colour with the `painted_steel` set's sheen and micro-detail, rust that differs from car to
//! car (the `rust` set), bare steel where the paint has chipped, a mud splash and the weather.
//! The model's atlas, normal and ARM maps where it has them, and its vertex colour stay: the
//! shader starts from `pbr_input_from_standard_material`.
//!
//! The extension is made once for each vehicle look's paint (`shared::PaintCache`): a look's
//! rows, and its near and far tiers, share it; each car's own rust and tone come from its
//! position in the shader. The `wreck` lane is 0 for an abandoned vehicle; a wreck's materials
//! (`wreck.rs`) fill it and `wreck.wesl` lays its scorch or jelly on the hull's surface.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use bevy::world_serialization::WorldInstanceReady;

use crate::assets::{self, PreloadedAssets};
use crate::render::{SurfaceDetail, SurfaceKey};

use super::shared::{Weatherable, Weathered, Weathering, weatherable};

pub(in crate::world) type HullMaterial = Weathered<HullMetal>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
#[bind_group_data(SurfaceKey)]
pub(in crate::world) struct HullMetal {
    pub(in crate::world) detail: SurfaceDetail,
    /// The weather's water: wet, puddles, raining (`surface_sync`).
    #[uniform(100)]
    pub(in crate::world) surface_weather: Vec4,
    /// A wreck's state: the look (0 none, 1 scorch, 2 jelly), its amount, a seed from 0 to 1 and
    /// the hull's ground height. All 0 for an abandoned vehicle.
    #[uniform(101)]
    pub(in crate::world) wreck: Vec4,
    /// The baked `painted_steel` set (the hangar's walls): colour, tangent normal, then AO,
    /// roughness, height and the chip field (`tools/encode_surface_maps.py`). Its sampler is
    /// the one both sets are read with.
    #[texture(102)]
    #[sampler(103)]
    paint_albedo: Handle<Image>,
    #[texture(104)]
    paint_normal: Handle<Image>,
    #[texture(105)]
    paint_surface: Handle<Image>,
    /// The baked `rust` set (Roadside's own, `surface::sets`), laid out the same, its last channel
    /// the flake field.
    #[texture(106)]
    rust_albedo: Handle<Image>,
    #[texture(107)]
    rust_normal: Handle<Image>,
    #[texture(108)]
    rust_surface: Handle<Image>,
}

impl From<&HullMetal> for SurfaceKey {
    fn from(hull: &HullMetal) -> Self {
        hull.detail.into()
    }
}

impl MaterialExtension for HullMetal {
    fn fragment_shader() -> ShaderRef {
        assets::HULL_METAL_SHADER.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        assets::HULL_METAL_SHADER.into()
    }

    fn specialize(
        _pipeline: &MaterialExtensionPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _layout: &MeshVertexBufferLayoutRef,
        key: MaterialExtensionKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        key.bind_group_data.define(descriptor);
        Ok(())
    }
}

/// The three maps of each set a hull reads, loaded the way the hangar walls and the apron load
/// theirs: the paint's, then the rust's.
fn hull_maps(server: &AssetServer) -> [Handle<Image>; 6] {
    [
        assets::load_repeating(server, assets::SURFACE_PAINTED_STEEL_ALBEDO, true),
        assets::load_repeating(server, assets::SURFACE_PAINTED_STEEL_NORMAL, false),
        assets::load_repeating(server, assets::SURFACE_PAINTED_STEEL_SURFACE, false),
        assets::load_repeating(server, assets::SURFACE_RUST_ALBEDO, true),
        assets::load_repeating(server, assets::SURFACE_RUST_NORMAL, false),
        assets::load_repeating(server, assets::SURFACE_RUST_SURFACE, false),
    ]
}

impl Weathering for HullMetal {
    const FAMILY: Weatherable = Weatherable::Hull;

    fn drawn_at(server: &AssetServer, detail: SurfaceDetail) -> Self {
        let [
            paint_albedo,
            paint_normal,
            paint_surface,
            rust_albedo,
            rust_normal,
            rust_surface,
        ] = hull_maps(server);
        Self {
            detail,
            paint_albedo,
            paint_normal,
            paint_surface,
            rust_albedo,
            rust_normal,
            rust_surface,
            ..default()
        }
    }

    fn detail(&self) -> SurfaceDetail {
        self.detail
    }

    fn set_detail(&mut self, detail: SurfaceDetail) {
        self.detail = detail;
    }

    fn water(&self) -> Vec4 {
        self.surface_weather
    }

    fn set_water(&mut self, water: Vec4) {
        self.surface_weather = water;
    }
}

/// Holds the paint and rust sets from start-up in a procedural detail, so the splash waits for
/// them and a hull is never kept from drawing by a map still loading. Classic reads neither.
pub(in crate::world) fn preload_hull_maps(
    server: Res<AssetServer>,
    detail: Res<SurfaceDetail>,
    mut preloaded: ResMut<PreloadedAssets>,
) {
    if *detail == SurfaceDetail::Classic {
        return;
    }
    preloaded.0.extend(hull_maps(&server).map(Handle::untyped));
}

/// Tags every mesh of a vehicle's scene as a hull once it has spawned, so the swap draws it
/// through `HullMetal` in a procedural detail. For the yard's vehicles, which spawn as scenes.
pub(in crate::world) fn tag_hull_meshes(
    ready: On<WorldInstanceReady>,
    children: Query<&Children>,
    paints: Query<&MeshMaterial3d<StandardMaterial>>,
    mut commands: Commands,
) {
    for child in children.iter_descendants(ready.entity) {
        if let Ok(paint) = paints.get(child) {
            commands
                .entity(child)
                .insert(weatherable(Weatherable::Hull, &paint.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bevy::asset::AssetPlugin;
    use bevy::world_serialization::WorldInstanceSpawner;

    use super::super::shared::{PlainPaint, add_family};
    use super::*;
    use crate::surface::{sets::RUST, shader_numbers};

    const SHADER: &str = include_str!("../../../assets/shaders/weathering/hull.wesl");

    fn luma([red, green, blue]: [f32; 3]) -> f32 {
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    }

    #[test]
    fn the_shader_normalises_by_the_two_sets_own_numbers() {
        let numbers = |name| shader_numbers(SHADER, name);
        let paint = gt_surface::bake::PAINTED_STEEL;
        assert_eq!(numbers("PAINT_TILE"), [paint.tile_m]);
        let mean = numbers("PAINT_MEAN_LUMA")[0];
        assert!(
            (mean - luma(paint.albedo)).abs() < 5e-4,
            "the shader divides by {mean}, the paint's mean is {}",
            luma(paint.albedo)
        );
        assert_eq!(numbers("RUST_TILE"), [RUST.tile_m]);
        let mean = numbers("RUST_MEAN_LUMA")[0];
        assert!(
            (mean - luma(RUST.albedo)).abs() < 5e-4,
            "the shader divides by {mean}, the rust's mean is {}",
            luma(RUST.albedo)
        );
        assert_eq!(numbers("RUST_COLOR"), RUST.albedo);
    }

    /// The wreck states are `wreck.wesl`'s one `wreck_layers`: the hull imports it and calls it
    /// through `wreck_on_hull` over the sets it binds, and keeps no copy or stub of its own.
    #[test]
    fn the_wreck_states_are_wreck_wesls_one_function_that_the_fragment_calls() {
        assert!(SHADER.contains(
            "import package::shaders::weathering::wreck::{WreckSurface, burn_of_shade, wreck_layers};"
        ));
        assert!(
            !SHADER.contains("fn wreck_layers("),
            "one implementation, in wreck.wesl"
        );
        assert!(SHADER.contains("s = wreck_on_hull(s, burn, world, normal, fp);"));
        assert!(SHADER.contains("paint_surface, rust_surface, set_sampler"));
    }

    #[test]
    fn the_hull_binds_the_painted_steel_and_rust_sets() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let server = app.world().resource::<AssetServer>();
        let hull = HullMetal::drawn_at(server, SurfaceDetail::Procedural);
        assert_eq!(hull.detail(), SurfaceDetail::Procedural);
        assert_eq!(
            hull.wreck,
            Vec4::ZERO,
            "an abandoned vehicle has no wreck state"
        );
        let paths = [
            &hull.paint_albedo,
            &hull.paint_normal,
            &hull.paint_surface,
            &hull.rust_albedo,
            &hull.rust_normal,
            &hull.rust_surface,
        ]
        .map(|map| map.path().map(|path| path.path()));
        let expected = [
            assets::SURFACE_PAINTED_STEEL_ALBEDO,
            assets::SURFACE_PAINTED_STEEL_NORMAL,
            assets::SURFACE_PAINTED_STEEL_SURFACE,
            assets::SURFACE_RUST_ALBEDO,
            assets::SURFACE_RUST_NORMAL,
            assets::SURFACE_RUST_SURFACE,
        ]
        .map(|path| Some(Path::new(path)));
        assert_eq!(paths, expected);
    }

    fn preloaded_by(detail: SurfaceDetail) -> usize {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_resource::<PreloadedAssets>()
            .insert_resource(detail)
            .add_systems(Update, preload_hull_maps);
        app.update();
        app.world().resource::<PreloadedAssets>().0.len()
    }

    #[test]
    fn a_procedural_start_holds_both_sets_and_classic_none() {
        assert_eq!(preloaded_by(SurfaceDetail::Procedural), 6);
        assert_eq!(preloaded_by(SurfaceDetail::Unfiltered), 6);
        assert_eq!(preloaded_by(SurfaceDetail::Classic), 0);
    }

    /// An app with the hull family's swap systems, at `detail`.
    fn app(detail: SurfaceDetail) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<HullMaterial>()
            .insert_resource(detail);
        add_family::<HullMetal>(&mut app);
        app
    }

    fn paint(app: &mut App) -> Handle<StandardMaterial> {
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default())
    }

    fn hull_mesh(app: &mut App, paint: &Handle<StandardMaterial>) -> Entity {
        app.world_mut()
            .spawn((
                MeshMaterial3d(paint.clone()),
                weatherable(Weatherable::Hull, paint),
            ))
            .id()
    }

    fn drawn_by(app: &App, mesh: Entity) -> Option<AssetId<HullMaterial>> {
        app.world()
            .get::<MeshMaterial3d<HullMaterial>>(mesh)
            .map(|paint| paint.0.id())
    }

    fn settle(app: &mut App) {
        for _ in 0..3 {
            app.update();
        }
    }

    #[test]
    fn a_look_has_one_hull_material_for_its_rows_and_tiers() {
        let mut app = app(SurfaceDetail::Procedural);
        let sedan = paint(&mut app);
        let wagon = paint(&mut app);
        // A row's near mesh and its far child, and a second row of the same look.
        let (near, far, second) = (
            hull_mesh(&mut app, &sedan),
            hull_mesh(&mut app, &sedan),
            hull_mesh(&mut app, &sedan),
        );
        let other = hull_mesh(&mut app, &wagon);
        settle(&mut app);
        let shared = drawn_by(&app, near).expect("a procedural detail draws a hull's paint");
        assert_eq!(drawn_by(&app, far), Some(shared));
        assert_eq!(drawn_by(&app, second), Some(shared));
        assert_ne!(drawn_by(&app, other), Some(shared));
        assert_eq!(app.world().resource::<Assets<HullMaterial>>().len(), 2);
        let first = app.world().resource::<Assets<HullMaterial>>().get(shared);
        assert_eq!(
            first.map(|hull| hull.extension.wreck),
            Some(Vec4::ZERO),
            "abandoned vehicles carry no wreck state"
        );
    }

    #[test]
    fn classic_draws_a_vehicle_with_its_plain_paint() {
        let mut app = app(SurfaceDetail::Classic);
        let sedan = paint(&mut app);
        let mesh = hull_mesh(&mut app, &sedan);
        settle(&mut app);
        assert_eq!(drawn_by(&app, mesh), None);
        assert_eq!(
            app.world()
                .get::<MeshMaterial3d<StandardMaterial>>(mesh)
                .map(|paint| paint.0.id()),
            Some(sedan.id())
        );
        assert_eq!(app.world().resource::<Assets<HullMaterial>>().len(), 0);
    }

    #[test]
    fn a_vehicle_scene_has_every_mesh_tagged_and_nothing_else() {
        let mut app = app(SurfaceDetail::Procedural);
        let steel = paint(&mut app);
        let root = app.world_mut().spawn_empty().observe(tag_hull_meshes).id();
        let body = app
            .world_mut()
            .spawn((MeshMaterial3d(steel.clone()), ChildOf(root)))
            .id();
        let nested = app.world_mut().spawn(ChildOf(body)).id();
        let wheel = app
            .world_mut()
            .spawn((MeshMaterial3d(steel.clone()), ChildOf(nested)))
            .id();
        let bare = app.world_mut().spawn(ChildOf(root)).id();
        let instance_id = WorldInstanceSpawner::default().spawn(Handle::default());
        app.world_mut().trigger(WorldInstanceReady {
            entity: root,
            instance_id,
        });
        settle(&mut app);
        for mesh in [body, wheel] {
            assert_eq!(
                app.world().get::<Weatherable>(mesh),
                Some(&Weatherable::Hull)
            );
            assert_eq!(
                app.world()
                    .get::<PlainPaint>(mesh)
                    .map(|plain| plain.0.id()),
                Some(steel.id())
            );
            assert!(drawn_by(&app, mesh).is_some(), "swapped the frame after");
        }
        assert_eq!(drawn_by(&app, body), drawn_by(&app, wheel));
        assert_eq!(app.world().get::<Weatherable>(bare), None);
        assert_eq!(app.world().get::<Weatherable>(root), None);
    }
}
