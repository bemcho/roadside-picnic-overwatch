//! The site buildings' and the checkpoints' scans in a procedural detail
//! (`shaders/weathering/masonry.wesl`): the scan's own colour, with the grain of a wall set
//! (`concrete` or `plaster`) on its walls and of `bitumen` on its roofs, projected on the world,
//! stains, grime and moss, and the weather by the way each face looks. The scans are one atlas
//! each and already carry their bricks, courses and windows, so the sets only lighten and darken
//! the colour they have (`common.wesl`'s `modulate`).
//!
//! A scan is tagged and drawn the frame it spawns (`weather_scan`, on its scene's
//! `WorldInstanceReady`); the stand-ins are tagged where they are spawned. Every scan of a kind
//! shares one extended material (`PaintCache`), so a re-stream makes none.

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
use crate::world::base::concrete_maps;

use super::shared::{PaintShop, Weatherable, Weathered, Weathering, weatherable};

pub(in crate::world) type MasonryMaterial = Weathered<Masonry>;

/// Which baked set the walls of a building take their grain from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::world) enum Walls {
    /// Silos, substations, the garage, the motor pool, the roundhouse, the factories and the
    /// checkpoints.
    #[default]
    Concrete,
    /// Rendered walls: the Institute, the taverns, the school, the houses and the cemetery.
    Plaster,
}

/// What differs from one scan to the next: its walls' set and where its floor lies. It is part of
/// the tag, so each kind of building gets the material it needs.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::world) struct SiteLook {
    pub(in crate::world) walls: Walls,
    /// The floor's height in the scan's own units (`Ground::Level` in `sites.rs`), which the
    /// shader takes through the mesh's transform to tell a roof from a step.
    pub(in crate::world) floor: f32,
}

/// The root of a scene whose meshes are a building's scan, to be drawn as `look` says once it has
/// spawned. (The stand-ins are tagged where they spawn.)
#[derive(Component, Clone, Copy, Debug)]
pub(in crate::world) struct MasonryScan(pub(in crate::world) SiteLook);

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
#[bind_group_data(SurfaceKey)]
pub(in crate::world) struct Masonry {
    pub(in crate::world) detail: SurfaceDetail,
    /// The weather's water: wet, puddles, raining (`surface_sync`).
    #[uniform(100)]
    pub(in crate::world) surface_weather: Vec4,
    /// x: the floor in the scan's units, y: 1 for plaster walls and 0 for concrete (the shader
    /// knows each set's tile and mean).
    #[uniform(101)]
    site: Vec4,
    /// The walls' set: colour, tangent normal, then AO, roughness, height and the extra channel
    /// (`tools/encode_surface_maps.py`).
    #[texture(102)]
    #[sampler(103)]
    wall_albedo: Handle<Image>,
    #[texture(104)]
    wall_normal: Handle<Image>,
    #[texture(105)]
    wall_surface: Handle<Image>,
    /// The roofs' set, `bitumen`, sampled with the walls' sampler (every set loads the same way).
    #[texture(106)]
    roof_albedo: Handle<Image>,
    #[texture(107)]
    roof_normal: Handle<Image>,
    #[texture(108)]
    roof_surface: Handle<Image>,
}

impl From<&Masonry> for SurfaceKey {
    fn from(masonry: &Masonry) -> Self {
        masonry.detail.into()
    }
}

impl MaterialExtension for Masonry {
    fn fragment_shader() -> ShaderRef {
        assets::MASONRY_SHADER.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        assets::MASONRY_SHADER.into()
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

/// A set's three maps (`tools/encode_surface_maps.py`), loaded as the hangar's sets are.
fn set_maps(
    server: &AssetServer,
    [albedo, normal, surface]: [&'static str; 3],
) -> [Handle<Image>; 3] {
    [
        assets::load_repeating(server, albedo, true),
        assets::load_repeating(server, normal, false),
        assets::load_repeating(server, surface, false),
    ]
}

impl Walls {
    fn maps(self, server: &AssetServer) -> [Handle<Image>; 3] {
        match self {
            Self::Concrete => {
                let (albedo, normal, surface) = concrete_maps(server);
                [albedo, normal, surface]
            }
            Self::Plaster => set_maps(
                server,
                [
                    assets::SURFACE_PLASTER_ALBEDO,
                    assets::SURFACE_PLASTER_NORMAL,
                    assets::SURFACE_PLASTER_SURFACE,
                ],
            ),
        }
    }

    /// The `site.y` lane the shader reads the set from.
    fn lane(self) -> f32 {
        match self {
            Self::Concrete => 0.0,
            Self::Plaster => 1.0,
        }
    }
}

impl Weathering for Masonry {
    /// Any look names the family; each mesh's own is read by `drawn_for`.
    const FAMILY: Weatherable = Weatherable::Masonry(SiteLook {
        walls: Walls::Concrete,
        floor: 0.0,
    });

    fn drawn_at(server: &AssetServer, detail: SurfaceDetail) -> Self {
        Self::for_look(server, detail, SiteLook::default())
    }

    fn drawn_for(server: &AssetServer, detail: SurfaceDetail, tag: Weatherable) -> Self {
        match tag {
            Weatherable::Masonry(look) => Self::for_look(server, detail, look),
            _ => Self::drawn_at(server, detail),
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

impl Masonry {
    fn for_look(server: &AssetServer, detail: SurfaceDetail, look: SiteLook) -> Self {
        let [wall_albedo, wall_normal, wall_surface] = look.walls.maps(server);
        let [roof_albedo, roof_normal, roof_surface] = set_maps(
            server,
            [
                assets::SURFACE_BITUMEN_ALBEDO,
                assets::SURFACE_BITUMEN_NORMAL,
                assets::SURFACE_BITUMEN_SURFACE,
            ],
        );
        Self {
            detail,
            site: Vec4::new(look.floor, look.walls.lane(), 0.0, 0.0),
            wall_albedo,
            wall_normal,
            wall_surface,
            roof_albedo,
            roof_normal,
            roof_surface,
            ..default()
        }
    }
}

/// Tags every mesh of a building's scan the frame its scene is ready and draws it as the
/// detail says, so it is never shown plain first in a procedural detail. In classic it is only
/// tagged, and the paint stays.
pub(super) fn weather_scan(
    ready: On<WorldInstanceReady>,
    scans: Query<&MasonryScan>,
    children: Query<&Children>,
    paints: Query<&MeshMaterial3d<StandardMaterial>>,
    mut shop: PaintShop<Masonry>,
    mut commands: Commands,
) {
    let Ok(&MasonryScan(look)) = scans.get(ready.entity) else {
        return;
    };
    for mesh in children.iter_descendants(ready.entity) {
        let Ok(paint) = paints.get(mesh) else {
            continue;
        };
        let (tag, plain) = weatherable(Weatherable::Masonry(look), &paint.0);
        commands.entity(mesh).insert((tag, plain.clone()));
        shop.settle(&mut commands, mesh, tag, &plain, false);
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bevy::asset::AssetPlugin;
    use bevy::world_serialization::{WorldAsset, WorldAssetRoot, WorldSerializationPlugin};

    use super::*;
    use crate::surface::sets::{BITUMEN, PLASTER};
    use crate::world::weathering::{PlainPaint, add_family};

    /// The luminance of a set's mean albedo, as the shader divides by it.
    fn luma([red, green, blue]: [f32; 3]) -> f32 {
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    }

    #[test]
    fn the_shader_normalises_by_each_sets_own_numbers() {
        let shader = include_str!("../../../assets/shaders/weathering/masonry.wesl");
        let numbers = |name: &str| crate::surface::shader_numbers(shader, name);
        let concrete = gt_surface::bake::CONCRETE;
        for (name, recipe) in [
            ("CONCRETE", concrete),
            ("PLASTER", PLASTER),
            ("BITUMEN", BITUMEN),
        ] {
            assert_eq!(numbers(&format!("{name}_TILE")), [recipe.tile_m], "{name}");
            let mean = numbers(&format!("{name}_MEAN_LUMA"))[0];
            let set = luma(recipe.albedo);
            assert!(
                (mean - set).abs() < 5e-4,
                "{name}: the shader divides by {mean}, the set's mean is {set}"
            );
        }
    }

    #[test]
    fn the_shader_reads_the_look_as_the_material_writes_it() {
        // The two lanes of `site`: the shader's plaster test is `site.y > 0.5`.
        let shader = include_str!("../../../assets/shaders/weathering/masonry.wesl");
        assert!(shader.contains("site.y > 0.5"));
        assert_eq!(Walls::Concrete.lane(), 0.0);
        assert_eq!(Walls::Plaster.lane(), 1.0);
    }

    /// A wet bitumen roof glosses under the set's micro-normals, so the final roughness widens by
    /// their unresolved variance (Toksvig, from the tap's length) and by the geometry's normal
    /// turning within a pixel, both taken from reads the fragment makes anyway. Without them the
    /// shader's roughness left the lighting unguarded and none of these lines existed.
    #[test]
    fn the_shader_guards_its_highlights_against_sparkle() {
        let shader = include_str!("../../../assets/shaders/weathering/masonry.wesl");
        assert!(shader.contains("biplanar_tilt_toksvig_grad(normal_map"));
        assert!(shader.contains("specular_aa(roughen(roughness, variance), normal_dx, normal_dy)"));
        let (top, _) = shader
            .split_once("let normal = normalize(")
            .expect("the fragment");
        assert!(
            top.contains("let normal_dx = dpdx(in.world_normal);"),
            "taken at the top"
        );
    }

    fn drawn(look: SiteLook) -> Masonry {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let server = app.world().resource::<AssetServer>();
        Masonry::drawn_for(
            server,
            SurfaceDetail::Procedural,
            Weatherable::Masonry(look),
        )
    }

    fn paths(maps: [&Handle<Image>; 3]) -> [Option<&Path>; 3] {
        maps.map(|map| map.path().map(|path| path.path()))
    }

    #[test]
    fn a_plaster_building_binds_plaster_walls_and_bitumen_roofs() {
        let masonry = drawn(SiteLook {
            walls: Walls::Plaster,
            floor: -0.25,
        });
        assert_eq!(
            paths([
                &masonry.wall_albedo,
                &masonry.wall_normal,
                &masonry.wall_surface
            ]),
            [
                assets::SURFACE_PLASTER_ALBEDO,
                assets::SURFACE_PLASTER_NORMAL,
                assets::SURFACE_PLASTER_SURFACE,
            ]
            .map(|path| Some(Path::new(path)))
        );
        assert_eq!(
            paths([
                &masonry.roof_albedo,
                &masonry.roof_normal,
                &masonry.roof_surface
            ]),
            [
                assets::SURFACE_BITUMEN_ALBEDO,
                assets::SURFACE_BITUMEN_NORMAL,
                assets::SURFACE_BITUMEN_SURFACE,
            ]
            .map(|path| Some(Path::new(path)))
        );
        assert_eq!(masonry.site, Vec4::new(-0.25, 1.0, 0.0, 0.0));
    }

    #[test]
    fn a_concrete_building_binds_the_concrete_the_apron_is_poured_from() {
        let masonry = drawn(SiteLook {
            walls: Walls::Concrete,
            floor: -0.485,
        });
        assert_eq!(
            paths([
                &masonry.wall_albedo,
                &masonry.wall_normal,
                &masonry.wall_surface
            ]),
            [
                assets::SURFACE_CONCRETE_ALBEDO,
                assets::SURFACE_CONCRETE_NORMAL,
                assets::SURFACE_CONCRETE_SURFACE,
            ]
            .map(|path| Some(Path::new(path)))
        );
        assert_eq!(masonry.site, Vec4::new(-0.485, 0.0, 0.0, 0.0));
    }

    #[test]
    fn a_family_is_named_by_any_look_and_by_nothing_else() {
        let plaster = Weatherable::Masonry(SiteLook {
            walls: Walls::Plaster,
            floor: 1.0,
        });
        assert!(Masonry::draws(plaster));
        assert!(Masonry::draws(Masonry::FAMILY));
        assert!(!Masonry::draws(Weatherable::Cordon));
        assert!(!Masonry::draws(Weatherable::Hull));
    }
    const PLASTERED: SiteLook = SiteLook {
        walls: Walls::Plaster,
        floor: -0.25,
    };

    /// An app that spawns world instances and swaps a building's tagged scans, at `detail`.
    fn app(detail: SurfaceDetail) -> App {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            WorldSerializationPlugin,
        ))
        .init_asset::<Image>()
        .init_asset::<StandardMaterial>()
        .init_asset::<MasonryMaterial>()
        .insert_resource(detail);
        add_family::<Masonry>(&mut app);
        app.add_observer(weather_scan);
        app
    }

    fn scan_scene(app: &mut App) -> Handle<WorldAsset> {
        app.world_mut()
            .resource_mut::<Assets<WorldAsset>>()
            .add(WorldAsset::new(World::new()))
    }

    /// A scan root of `look` (none: a scene that is not a building) with `meshes` meshes wearing
    /// `paint`, as the glTF loader leaves them. Returns the meshes.
    fn spawn_scan(
        app: &mut App,
        scene: &Handle<WorldAsset>,
        look: Option<SiteLook>,
        paint: &Handle<StandardMaterial>,
        meshes: usize,
    ) -> (Entity, Vec<Entity>) {
        let mut root = app.world_mut().spawn(WorldAssetRoot(scene.clone()));
        if let Some(look) = look {
            root.insert(MasonryScan(look));
        }
        let root = root.id();
        let meshes = (0..meshes)
            .map(|_| {
                app.world_mut()
                    .spawn((MeshMaterial3d(paint.clone()), ChildOf(root)))
                    .id()
            })
            .collect();
        (root, meshes)
    }

    fn settle(app: &mut App) {
        for _ in 0..3 {
            app.update();
        }
    }

    fn plain_paint(app: &mut App) -> Handle<StandardMaterial> {
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default())
    }

    fn extended(app: &App, mesh: Entity) -> Option<Handle<MasonryMaterial>> {
        app.world()
            .get::<MeshMaterial3d<MasonryMaterial>>(mesh)
            .map(|paint| paint.0.clone())
    }

    fn made(app: &App) -> usize {
        app.world().resource::<Assets<MasonryMaterial>>().len()
    }

    #[test]
    fn a_streamed_site_is_swapped_once_and_reuses_its_material() {
        let mut app = app(SurfaceDetail::Procedural);
        let scene = scan_scene(&mut app);
        let paint = plain_paint(&mut app);
        let (first, meshes) = spawn_scan(&mut app, &scene, Some(PLASTERED), &paint, 2);
        settle(&mut app);
        let shared = extended(&app, meshes[0]).expect("the scan is drawn as soon as it is ready");
        assert_eq!(
            extended(&app, meshes[1]).map(|paint| paint.id()),
            Some(shared.id())
        );
        assert!(
            app.world()
                .get::<MeshMaterial3d<StandardMaterial>>(meshes[0])
                .is_none()
        );
        assert_eq!(made(&app), 1, "one material for a kind's scan");
        let material = app.world().resource::<Assets<MasonryMaterial>>();
        let site = material
            .get(&shared)
            .map(|material| material.extension.site);
        assert_eq!(site, Some(Vec4::new(-0.25, 1.0, 0.0, 0.0)), "its look");

        // The same kind streams in again (another placement, or the scan came back) while the
        // first still stands: it finds the material and makes none.
        let (_, again) = spawn_scan(&mut app, &scene, Some(PLASTERED), &paint, 1);
        settle(&mut app);
        assert_eq!(
            extended(&app, again[0]).map(|paint| paint.id()),
            Some(shared.id())
        );
        assert_eq!(made(&app), 1);

        // The first streams out: the material stays for the one still standing.
        app.world_mut().despawn(first);
        settle(&mut app);
        assert_eq!(made(&app), 1);
    }

    #[test]
    fn classic_swaps_no_site_and_a_later_procedural_detail_draws_it() {
        let mut app = app(SurfaceDetail::Classic);
        let scene = scan_scene(&mut app);
        let paint = plain_paint(&mut app);
        let (_, meshes) = spawn_scan(&mut app, &scene, Some(PLASTERED), &paint, 1);
        settle(&mut app);
        assert!(extended(&app, meshes[0]).is_none());
        assert_eq!(
            app.world()
                .get::<MeshMaterial3d<StandardMaterial>>(meshes[0])
                .map(|paint| paint.0.id()),
            Some(paint.id())
        );
        assert_eq!(made(&app), 0, "classic makes no material and loads no set");
        // The scan is tagged all the same, for a later change of detail.
        assert_eq!(
            app.world().get::<Weatherable>(meshes[0]),
            Some(&Weatherable::Masonry(PLASTERED))
        );
        assert!(app.world().get::<PlainPaint>(meshes[0]).is_some());

        app.insert_resource(SurfaceDetail::Procedural);
        settle(&mut app);
        assert!(extended(&app, meshes[0]).is_some());
        assert_eq!(made(&app), 1);
    }

    #[test]
    fn a_scene_that_is_not_a_building_is_left_alone() {
        let mut app = app(SurfaceDetail::Procedural);
        let scene = scan_scene(&mut app);
        let paint = plain_paint(&mut app);
        let (_, meshes) = spawn_scan(&mut app, &scene, None, &paint, 1);
        settle(&mut app);
        assert!(extended(&app, meshes[0]).is_none());
        assert!(app.world().get::<Weatherable>(meshes[0]).is_none());
        assert_eq!(made(&app), 0);
    }

    #[test]
    fn kinds_with_other_walls_get_materials_of_their_own() {
        let mut app = app(SurfaceDetail::Procedural);
        let scene = scan_scene(&mut app);
        let (house, silos) = (plain_paint(&mut app), plain_paint(&mut app));
        let (_, plastered) = spawn_scan(&mut app, &scene, Some(PLASTERED), &house, 1);
        let concrete = SiteLook {
            walls: Walls::Concrete,
            floor: -0.485,
        };
        let (_, poured) = spawn_scan(&mut app, &scene, Some(concrete), &silos, 1);
        settle(&mut app);
        let (house, silos) = (
            extended(&app, plastered[0]).expect("drawn"),
            extended(&app, poured[0]).expect("drawn"),
        );
        assert_ne!(house.id(), silos.id());
        let drawn = app.world().resource::<Assets<MasonryMaterial>>();
        let lanes = |paint: &Handle<MasonryMaterial>| drawn.get(paint).map(|m| m.extension.site);
        assert_eq!(lanes(&house), Some(Vec4::new(-0.25, 1.0, 0.0, 0.0)));
        assert_eq!(lanes(&silos), Some(Vec4::new(-0.485, 0.0, 0.0, 0.0)));
    }
}
