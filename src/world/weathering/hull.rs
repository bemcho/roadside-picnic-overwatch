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

use crate::assets;
use crate::render::{SurfaceDetail, SurfaceKey};

use super::shared::{PaintShop, Weatherable, Weathered, Weathering, weatherable};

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

/// The three maps of each set a hull reads: the paint's, then the rust's. `preload_game_assets`
/// loads both with the tier's sampler first and holds them for the splash, so these loads find
/// the same handles.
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

/// Tags every mesh of a vehicle's scene as a hull once it has spawned and draws it as the detail
/// says the same frame, so a yard vehicle is never shown plain first in a procedural detail. For
/// the yard's vehicles, which spawn as scenes.
pub(in crate::world) fn tag_hull_meshes(
    ready: On<WorldInstanceReady>,
    children: Query<&Children>,
    paints: Query<&MeshMaterial3d<StandardMaterial>>,
    mut shop: PaintShop<HullMetal>,
    mut commands: Commands,
) {
    for child in children.iter_descendants(ready.entity) {
        if let Ok(paint) = paints.get(child) {
            let (tag, plain) = weatherable(Weatherable::Hull, &paint.0);
            commands.entity(child).insert((tag, plain.clone()));
            shop.settle(&mut commands, child, tag, &plain, false);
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

    /// How much of a lower body the grown patches cover: the fraction of a noise field (about
    /// normal around 0.5 with a spread of 0.196, measured on `fbm` of two octaves) over the
    /// threshold `start - reach * growth`, with the shader's smoothstep edge, for a car of `rusty`.
    fn lower_body_covered(rusty: f32, start: f32, reach: f32) -> f32 {
        let (mean, spread) = (0.5_f32, 0.196_f32);
        let edge = start - reach * rusty;
        let width = shader_numbers(SHADER, "PATCH_EDGE")[0];
        let steps = 4000;
        let (mut covered, mut total) = (0.0, 0.0);
        for i in 0..=steps {
            let x = mean + spread * (-4.0 + 8.0 * i as f32 / steps as f32);
            let weight = (-0.5 * ((x - mean) / spread).powi(2)).exp();
            let t = ((x - edge) / width).clamp(0.0, 1.0);
            covered += weight * t * t * (3.0 - 2.0 * t);
            total += weight;
        }
        covered / total
    }

    /// N1 of the round 1 review: the grown rust covered 68 % of the lower body of an average car and
    /// 96 % of the rustiest (the first threshold, `0.8 - 0.7 * growth`), flat orange blobs. Now about
    /// 43 % and 76 %, the cleanest car 14 %: the range between cars stays. The old numbers are the
    /// first assertion (they describe the old code); the second is what fails without the change.
    #[test]
    fn the_grown_rust_covers_less_of_the_lower_body_and_keeps_the_range_between_cars() {
        let [low, high] = shader_numbers(SHADER, "RUSTY")[..] else {
            panic!("RUSTY is a pair")
        };
        let average = (low + high) / 2.0;
        assert!(
            lower_body_covered(average, 0.8, 0.7) > 0.6,
            "the old amount"
        );
        let start = shader_numbers(SHADER, "BLOOM_START")[0];
        let reach = shader_numbers(SHADER, "BLOOM_REACH")[0];
        let covered = |rusty| lower_body_covered(rusty, start, reach);
        assert!(
            (0.3..0.5).contains(&covered(average)),
            "{}",
            covered(average)
        );
        assert!((0.65..0.85).contains(&covered(high)), "{}", covered(high));
        assert!(covered(low) < 0.2, "{}", covered(low));
        assert!(
            covered(high) > 3.0 * covered(low),
            "the rustiest still reads rusty"
        );
        assert!(SHADER.contains("let edge = BLOOM_START - BLOOM_REACH * growth;"));
    }

    /// N4: the rust set's texel lightens the grown rust by at most `RUST_RATIO_MAX` (2, the library's
    /// range allows 4), through its luminance only; the other sets keep the library's range.
    #[test]
    fn the_grown_rust_is_lightened_by_at_most_twice_the_sets_mean() {
        assert_eq!(shader_numbers(SHADER, "RUST_RATIO_MAX"), [2.0]);
        let rust = SHADER
            .split_once("fn rust_layer(")
            .and_then(|(_, rest)| rest.split_once("\n}\n"))
            .expect("hull.wesl keeps rust_layer")
            .0;
        assert!(rust.contains(
            "min(1.0, RUST_RATIO_MAX * RUST_MEAN_LUMA / max(dot(set_color, LUMA), 1.0e-4))"
        ));
        assert!(rust.contains("modulate(r.color, capped, RUST_MEAN_LUMA, RUST_TONE, fade)"));
        assert!(
            SHADER.contains("0.3 to all of what its colour and its lower body allow"),
            "N2's comment"
        );
    }

    /// The wreck states are `wreck.wesl`'s one `wreck_layers`: the hull imports it and calls it
    /// through `wreck_on_hull` over the sets it binds, and keeps no copy or stub of its own.
    #[test]
    fn the_wreck_states_are_wreck_wesls_one_function_that_the_fragment_calls() {
        assert!(SHADER.contains(
            "import package::shaders::weathering::wreck::{\n    WreckSurface, burn_of_shade, burn_slope_of_shade_edge, wreck_layers,\n};"
        ));
        assert!(
            !SHADER.contains("fn wreck_layers("),
            "one implementation, in wreck.wesl"
        );
        assert!(SHADER.contains("s = wreck_on_hull(s, metal, burn, world, normal, fp);"));
        assert!(SHADER.contains("paint_surface, rust_surface, set_sampler"));
    }

    /// A wreck keeps its paint except where it is burnt or etched (spec decision 5): the fragment
    /// hands the rust cover and the bare-steel chips the wreck lane, so a wreck takes its model's
    /// own rust and no grown patch or chip. Without the gate (the first version of the shader ran
    /// both on every fragment) none of these lines exists and the test fails.
    #[test]
    fn a_wreck_takes_no_grown_rust_and_no_bare_steel_chips() {
        assert!(SHADER.contains("fn is_wreck() -> bool {\n    return wreck_state.x > 0.5;"));
        assert!(SHADER.contains(
            "let cover = rust_cover(base, metal, rusty, height, at, normal, fp.width, is_wreck());"
        ));
        let (_, cover) = SHADER
            .split_once("fn rust_cover(")
            .expect("the shader keeps its rust cover");
        let (cover, _) = cover.split_once("\n}\n").expect("the function ends");
        let early = cover.find("if wreck {\n        return vec2<f32>(own, 0.0);");
        let grown = cover.find("let blotch = biplanar_fbm(");
        assert!(
            early.is_some() && early < grown,
            "a wreck returns its own rust before any patch is grown"
        );
        assert!(SHADER.contains("if !is_wreck() {\n        s = bare_metal(s, fp.width);\n    }"));
        assert!(
            SHADER.contains("select(origin, wreck_state.w, is_wreck())"),
            "the lane's ground height is chosen by the look, not by w being non-zero"
        );
    }

    /// The first version laid its noise on "across the face and up it", the across being the
    /// position projected on the horizontal perpendicular of the pixel's normal. That moves with the
    /// normal's azimuth times the position's size: at the Zone's distances (the convoy at x -657, the
    /// yard at 862) a turn of 0.002 rad, which one facet of a low-poly car or a few pixels of a tyre
    /// has, moves it by about a patch's period, so each facet drew its own patches (straight-edged
    /// chevrons) and a curved face scattered them (a stipple). The walk of 2026-12-10 switched
    /// each layer off in turn (`reports/weathering-fix-3.md`): only the patches' coordinates did it.
    #[test]
    fn a_coordinate_built_from_the_normal_jumps_by_more_than_a_patch_at_the_zones_distances() {
        let across = |at: Vec2, azimuth: f32| {
            let normal = Vec2::from_angle(azimuth);
            let side = Vec2::new(-normal.y, normal.x);
            at.dot(side) / side.length().max(1.0e-3)
        };
        let period = shader_numbers(SHADER, "PATCH_PERIOD")[0];
        for at in [Vec2::new(-657.0, -143.0), Vec2::new(862.0, -156.0)] {
            let jump = (across(at, 0.5) - across(at, 0.502)).abs();
            assert!(
                jump > period,
                "{jump} m: the old coordinate moved by less than a patch ({period} m) at {at}"
            );
        }
    }

    /// The fix: the noise takes the world's own coordinates on the planes the surface faces
    /// (`common.wesl`'s `biplanar_fbm`), which no normal turns. Neither layer builds one from the
    /// normal again.
    #[test]
    fn the_hulls_noise_takes_the_worlds_coordinates_and_not_one_built_from_the_normal() {
        const COMMON: &str = include_str!("../../../assets/shaders/weathering/common.wesl");
        assert!(
            !SHADER.contains("dot(world.xz, side)"),
            "an along-the-face coordinate"
        );
        assert!(!SHADER.contains("face_coords"));
        assert!(SHADER.contains("let at = vec3<f32>(world.x, height, world.z);"));
        assert!(SHADER.contains("biplanar_fbm(at, normal, 29.0, PATCH_PERIOD, 2, w)"));
        assert!(SHADER.contains("biplanar_fbm(at, normal, 11.0, 0.35, 2, w)"));
        let (_, fbm) = COMMON
            .split_once("fn biplanar_fbm(")
            .expect("common.wesl keeps biplanar_fbm");
        let (fbm, _) = fbm.split_once("\n}\n").expect("the function ends");
        assert!(fbm.contains("plane_shares(normal)") && fbm.contains("if share.x > 0.0 {"));
        assert_eq!(
            fbm.matches("fbm(world.").count(),
            3,
            "one fbm per plane, none for a plane the surface does not face"
        );
    }

    /// The shader's `metal_paint`, as the shader computes it from the shader's own numbers.
    fn metal_paint([red, green, blue]: [f32; 3]) -> f32 {
        let number = |name: &str| {
            let [from, to] = shader_numbers(SHADER, name)[..] else {
                panic!("{name} is not a pair")
            };
            (from, to)
        };
        let smoothstep = |(from, to): (f32, f32), x: f32| {
            let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        let high = red.max(green).max(blue);
        let low = red.min(green).min(blue);
        let saturation = (high - low) / high.max(1.0e-3);
        let green_lead = (green - red.max(blue)) / high.max(1.0e-3);
        let blue_lead = (blue - red.max(green)) / high.max(1.0e-3);
        let rubber = 1.0 - smoothstep(number("NOT_RUBBER"), high);
        let leaf = smoothstep(number("LEAF_SATURATION"), saturation)
            * smoothstep(number("LEAF_GREEN"), green_lead)
            * smoothstep(number("LEAF_BRIGHT"), high);
        let glass = smoothstep(number("GLASSY"), blue_lead)
            * (1.0 - smoothstep(number("GLASS_SATURATION"), saturation))
            * (1.0 - smoothstep(number("GLASS_BRIGHT"), high));
        (1.0 - rubber) * (1.0 - leaf) * (1.0 - glass)
    }

    /// Rubber, plant leaves and glass are not painted metal; paint of every colour the cars wear
    /// is, and so is rust the model has (linear colours, read off the vehicles' atlases:
    /// `ws_sedan` and `ws_crawler` of the workspace's `models/vehicles/medium`). Without the mask
    /// (the first version had none) the grown patches took the windows, the tyres and the crawler's
    /// grass tufts, and the chips turned the tyres' dark to silver.
    #[test]
    fn rubber_plants_and_glass_are_not_metal_and_every_paint_is() {
        let not_metal = [
            ("a tyre's sidewall", [0.034, 0.026, 0.019]),
            ("the underbody's black", [0.004, 0.003, 0.001]),
            ("a grass tuft", [0.26, 0.51, 0.03]),
            ("a yellow-green leaf", [0.30, 0.39, 0.05]),
            ("a pale yellow-green leaf", [0.51, 0.58, 0.13]),
            (
                "a window of the sedan's atlas (the median)",
                [0.078, 0.091, 0.102],
            ),
            (
                "a brighter window (its 90th percentile)",
                [0.15, 0.17, 0.19],
            ),
            ("a dark, cracked window", [0.10, 0.10, 0.115]),
        ];
        for (what, colour) in not_metal {
            let metal = metal_paint(colour);
            assert!(metal < 0.1, "{what} reads {metal} as metal");
        }
        let metal = [
            ("the model's own rust", [0.46, 0.13, 0.045]),
            ("the sedan's blue-grey paint", [0.156, 0.26, 0.305]),
            ("the crawler's pale grey-green paint", [0.58, 0.61, 0.49]),
            ("an olive paint", [0.10, 0.127, 0.06]),
            ("the crawler's olive-yellow hull", [0.20, 0.25, 0.10]),
            ("white paint", [0.70, 0.70, 0.68]),
            ("a neutral grey paint", [0.20, 0.20, 0.20]),
            // The review's pale blue-grey paints (the galosh's deck, the sedan's pale panels): a
            // cool grey like a window, but bright. 41 % of the galosh's pale texels read as glass
            // before `GLASS_BRIGHT` (the table in `doc/world-reference.md`).
            ("the galosh's pale deck", [0.43, 0.51, 0.58]),
            ("a pale blue-white panel", [0.40, 0.49, 0.61]),
        ];
        for (what, colour) in metal {
            let metal = metal_paint(colour);
            assert!(metal > 0.9, "{what} reads {metal} as metal");
        }
    }

    /// The grown patches are scaled by the mask and the model's own rust is not (it keys on a
    /// hue, which no rubber, plant or glass has), and a wreck state is mixed in by it.
    #[test]
    fn the_mask_scales_the_grown_patches_and_the_wreck_states_and_nothing_else() {
        assert!(SHADER.contains("let metal = metal_paint(base);"));
        assert!(SHADER.contains("smoothstep(edge, edge + PATCH_EDGE, blotch) * metal;"));
        assert!(SHADER.contains("let total = saturate(max(own, patches));"));
        for lane in ["color", "roughness", "metallic"] {
            assert!(
                SHADER.contains(&format!("m.{lane} = mix(s.{lane}, r.{lane}, metal);")),
                "the wreck's {lane} is mixed in by the mask"
            );
        }
    }

    /// The burn's gradient is a derivative of the colour that arrives, not of a computed value.
    #[test]
    fn the_burns_gradient_is_taken_of_the_raw_vertex_colour() {
        assert!(SHADER.contains("burn_slope_of_shade_edge(fwidth(in.color.r))"));
        assert!(!SHADER.contains("fwidth(burn)"));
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
