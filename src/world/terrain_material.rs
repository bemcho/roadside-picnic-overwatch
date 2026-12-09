//! Tiling ground layers, blended in world space by the terrain shader.

use bevy::image::{ImageAddressMode, ImageSampler};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{
    ExtendedMaterial, MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError, TextureFormat,
};
use bevy::shader::ShaderRef;

use crate::assets::{self, load_repeating};
use crate::render::{SurfaceDetail, SurfaceKey};
use crate::zone::influence::GroundInfluence;

use super::cordon::PERIMETER_X;
use super::roads::RoadNetwork;

pub(super) type TerrainMaterial = ExtendedMaterial<StandardMaterial, GroundLayers>;

/// How far inside the Perimeter the Zone's asphalt starts to give way to the old road
/// kit, and where it is all kit.
const OLD_ROAD_FROM: f32 = 20.0;
const OLD_ROAD_FULL: f32 = 35.0;
/// The kit strip's period along the road and its width across, in metres, as
/// tools/bake_road_kit.py printed them (STRIP_PERIOD, STRIP_WIDTH).
const OLD_ROAD_PERIOD: f32 = 60.2789;
const OLD_ROAD_WIDTH: f32 = 17.8677;

const FOG_SETTINGS_EPSILON: f32 = 0.25;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
#[bind_group_data(SurfaceKey)]
pub(super) struct GroundLayers {
    pub(super) detail: SurfaceDetail,
    #[texture(100)]
    #[sampler(101)]
    grass_albedo: Handle<Image>,
    #[texture(102)]
    grass_normal: Handle<Image>,
    #[texture(103)]
    grass_surface: Handle<Image>,
    #[texture(104)]
    earth_albedo: Handle<Image>,
    #[texture(105)]
    earth_normal: Handle<Image>,
    #[texture(106)]
    earth_surface: Handle<Image>,
    #[texture(107)]
    road_surface: Handle<Image>,
    #[uniform(108)]
    road_bounds: Vec4,
    #[uniform(109)]
    fog_settings: Vec4,
    #[texture(110)]
    asphalt_albedo: Handle<Image>,
    #[texture(111)]
    asphalt_normal: Handle<Image>,
    #[texture(112)]
    asphalt_surface: Handle<Image>,
    #[texture(113)]
    asphalt_crack: Handle<Image>,
    #[texture(114)]
    rock_albedo: Handle<Image>,
    #[texture(115)]
    rock_normal: Handle<Image>,
    #[texture(116)]
    rock_surface: Handle<Image>,
    #[texture(117)]
    old_road_albedo: Handle<Image>,
    #[texture(118)]
    old_road_normal: Handle<Image>,
    #[texture(119)]
    old_road_height: Handle<Image>,
    #[texture(120, sample_type = "u_int")]
    road_legs: Handle<Image>,
    #[texture(121, sample_type = "float", filterable = false)]
    leg_table: Handle<Image>,
    #[uniform(122)]
    old_road_band: Vec4,
    #[texture(123)]
    influence: Handle<Image>,
    #[uniform(124)]
    influence_grid: Vec4,
    /// The weather's water: wet, puddles, raining (`surface_sync`).
    #[uniform(125)]
    pub(super) surface_weather: Vec4,
    /// The balds' mud: only the procedural surfaces load it (`DetailMaps`).
    #[texture(126)]
    mud_albedo: Handle<Image>,
    #[texture(127)]
    mud_normal: Handle<Image>,
    #[texture(128)]
    mud_surface: Handle<Image>,
}

/// The files of the maps that change with the `SurfaceDetail`: albedo, normal
/// and surface of each set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct DetailMaps {
    /// The open ground's grass and earth (`assets::ground_maps`).
    ground: assets::GroundMaps,
    asphalt: [&'static str; 3],
    /// None where the shader has no mud set to read: classic.
    mud: Option<[&'static str; 3]>,
}

impl DetailMaps {
    fn of(detail: SurfaceDetail) -> Self {
        let ground = assets::ground_maps(detail);
        if detail == SurfaceDetail::Classic {
            Self {
                ground,
                asphalt: [
                    assets::TERRAIN_ASPHALT_ALBEDO,
                    assets::TERRAIN_ASPHALT_NORMAL,
                    assets::TERRAIN_ASPHALT_SURFACE,
                ],
                mud: None,
            }
        } else {
            Self {
                ground,
                asphalt: [
                    assets::SURFACE_ASPHALT_ALBEDO,
                    assets::SURFACE_ASPHALT_NORMAL,
                    assets::SURFACE_ASPHALT_SURFACE,
                ],
                mud: Some([
                    assets::SURFACE_MUD_ALBEDO,
                    assets::SURFACE_MUD_NORMAL,
                    assets::SURFACE_MUD_SURFACE,
                ]),
            }
        }
    }
}

impl GroundLayers {
    /// Draws the ground at `detail`: loads the maps it reads and lets the
    /// other detail's go. Does nothing when it is the detail in force, and
    /// loads nothing when the maps are the same ones (procedural and unfiltered).
    pub(super) fn set_detail(&mut self, detail: SurfaceDetail, server: &AssetServer) {
        if self.detail == detail {
            return;
        }
        if DetailMaps::of(self.detail) == DetailMaps::of(detail) {
            self.detail = detail;
        } else {
            // The new maps are not preloaded on a switch at run time: the terrain waits
            // for them (a material with an unloaded image is not drawn).
            info!(
                "Surfaces: loading the {detail:?} ground maps; the ground draws once they are in"
            );
            self.draw_ground_at(server, detail);
        }
    }

    /// Draws the ground at `detail`: the shader's variant and every map that
    /// follows it (`assets::ground_maps`: today's swatches in classic, else the
    /// baked `grass` and `soil` sets; the asphalt and the mud). Both the shader's
    /// tile sizes and these maps follow the detail together, or the ground would
    /// be drawn at the wrong scale.
    pub(super) fn draw_ground_at(&mut self, server: &AssetServer, detail: SurfaceDetail) {
        self.detail = detail;
        self.load_maps(DetailMaps::of(detail), server);
    }

    fn load_maps(&mut self, maps: DetailMaps, server: &AssetServer) {
        let load = |path, is_srgb| assets::load_repeating(server, path, is_srgb);
        let [albedo, normal, surface] = maps.ground.grass;
        self.grass_albedo = load(albedo, true);
        self.grass_normal = load(normal, false);
        self.grass_surface = load(surface, false);
        let [albedo, normal, surface] = maps.ground.earth;
        self.earth_albedo = load(albedo, true);
        self.earth_normal = load(normal, false);
        self.earth_surface = load(surface, false);
        let [albedo, normal, surface] = maps.asphalt;
        self.asphalt_albedo = load(albedo, true);
        self.asphalt_normal = load(normal, false);
        self.asphalt_surface = load(surface, false);
        // Without a set the bindings hold the default 1 x 1 image, never read.
        let [albedo, normal, surface] = maps.mud.map_or([None; 3], |paths| paths.map(Some));
        let load_mud = |path: Option<&'static str>, is_srgb| {
            path.map_or_else(Handle::default, |path| load(path, is_srgb))
        };
        self.mud_albedo = load_mud(albedo, true);
        self.mud_normal = load_mud(normal, false);
        self.mud_surface = load_mud(surface, false);
    }
}

impl From<&GroundLayers> for SurfaceKey {
    fn from(layers: &GroundLayers) -> Self {
        layers.detail.into()
    }
}

impl MaterialExtension for GroundLayers {
    fn fragment_shader() -> ShaderRef {
        assets::TERRAIN_SHADER.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        assets::TERRAIN_SHADER.into()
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

pub(super) fn load_terrain_material(
    server: &AssetServer,
    roads: &RoadNetwork,
    influence: &GroundInfluence,
    images: &mut Assets<Image>,
    detail: SurfaceDetail,
) -> TerrainMaterial {
    let load = |path, is_srgb| load_repeating(server, path, is_srgb);
    let (road_surface, road_bounds) = roads.surface_texture();
    let (road_legs, leg_table) = roads.leg_frame();
    let mut material = TerrainMaterial {
        base: StandardMaterial {
            // The terrain shader applies distance fog with a low-ground mask.
            fog_enabled: false,
            perceptual_roughness: 1.0,
            ..default()
        },
        extension: GroundLayers {
            detail,
            grass_albedo: Handle::default(),
            grass_normal: Handle::default(),
            grass_surface: Handle::default(),
            earth_albedo: Handle::default(),
            earth_normal: Handle::default(),
            earth_surface: Handle::default(),
            road_surface: images.add(road_surface),
            road_bounds,
            fog_settings: Vec4::ZERO,
            asphalt_albedo: Handle::default(),
            asphalt_normal: Handle::default(),
            asphalt_surface: Handle::default(),
            asphalt_crack: load(assets::TERRAIN_ASPHALT_CRACK, false),
            rock_albedo: load(assets::TERRAIN_ROCK_ALBEDO, true),
            rock_normal: load(assets::TERRAIN_ROCK_NORMAL, false),
            rock_surface: load(assets::TERRAIN_ROCK_SURFACE, false),
            old_road_albedo: load(assets::TERRAIN_OLD_ROAD_ALBEDO, true),
            old_road_normal: load(assets::TERRAIN_OLD_ROAD_NORMAL, false),
            old_road_height: load(assets::TERRAIN_OLD_ROAD_HEIGHT, false),
            road_legs: images.add(road_legs),
            leg_table: images.add(leg_table),
            old_road_band: old_road_band(),
            influence: influence.image.clone(),
            influence_grid: GroundInfluence::grid(),
            surface_weather: Vec4::ZERO,
            mud_albedo: Handle::default(),
            mud_normal: Handle::default(),
            mud_surface: Handle::default(),
        },
    };
    material.extension.draw_ground_at(server, detail);
    material
}

/// Where the Zone's old road shows, for the shader: the x at which it starts and the
/// x at which it is complete (it grows toward -x), then the strip's period and width.
fn old_road_band() -> Vec4 {
    Vec4::new(
        PERIMETER_X - OLD_ROAD_FROM,
        PERIMETER_X - OLD_ROAD_FULL,
        OLD_ROAD_PERIOD,
        OLD_ROAD_WIDTH,
    )
}

pub(super) fn update_terrain_fog_settings(
    materials: &mut Assets<TerrainMaterial>,
    handle: &Handle<TerrainMaterial>,
    fog_top: f32,
    fog_height: f32,
) {
    let Some(material) = materials.get(handle) else {
        return;
    };
    if (material.extension.fog_settings.x - fog_top).abs() < FOG_SETTINGS_EPSILON
        && (material.extension.fog_settings.y - fog_height).abs() < FOG_SETTINGS_EPSILON
    {
        return;
    }
    if let Some(mut material) = materials.get_mut(handle) {
        material.extension.fog_settings = Vec4::new(fog_top, fog_height, 0.0, 0.0);
    }
}

/// Builds mip chains for new repeating or anisotropically filtered images that arrive
/// without them: the procedural textures and small tiling PNGs. GLB textures ship with
/// precompiled mips (`tools/compress_glb_textures.py`), so they are skipped.
pub(super) fn mipmap_filtered_textures(
    mut events: MessageReader<AssetEvent<Image>>,
    mut images: ResMut<Assets<Image>>,
) {
    for event in events.read() {
        let (AssetEvent::Added { id } | AssetEvent::Modified { id }) = *event else {
            continue;
        };
        if images.get(id).is_some_and(needs_mipmaps)
            && let Some(mut image) = images.get_mut(id)
        {
            generate_mipmaps(&mut image);
        }
    }
}

fn needs_mipmaps(image: &Image) -> bool {
    image.texture_descriptor.mip_level_count == 1
        && image.data.is_some()
        && matches!(
            &image.sampler,
            ImageSampler::Descriptor(sampler)
                if sampler.address_mode_u == ImageAddressMode::Repeat
                    || sampler.anisotropy_clamp > 1
        )
}

fn generate_mipmaps(image: &mut Image) {
    let format = image.texture_descriptor.format;
    if !matches!(
        format,
        TextureFormat::Rgba8Unorm | TextureFormat::Rgba8UnormSrgb
    ) {
        return;
    }
    let (mut width, mut height) = (image.width() as usize, image.height() as usize);
    let Some(data) = image.data.as_mut() else {
        return;
    };
    let decode: [f32; 256] = std::array::from_fn(|i| {
        let v = i as f32 / 255.0;
        if format.is_srgb() {
            LinearRgba::from(Srgba::rgb(v, v, v)).red
        } else {
            v
        }
    });
    let mut offset = 0;
    while width > 1 || height > 1 {
        let next_offset = data.len();
        let (next_width, next_height) = ((width / 2).max(1), (height / 2).max(1));
        for y in 0..next_height {
            for x in 0..next_width {
                let samples = [
                    (2 * x, 2 * y),
                    ((2 * x + 1).min(width - 1), 2 * y),
                    (2 * x, (2 * y + 1).min(height - 1)),
                    ((2 * x + 1).min(width - 1), (2 * y + 1).min(height - 1)),
                ];
                for channel in 0..4 {
                    let mut value = samples
                        .iter()
                        .map(|&(sx, sy)| {
                            let v = data[offset + (sy * width + sx) * 4 + channel];
                            if channel == 3 {
                                v as f32 / 255.0
                            } else {
                                decode[v as usize]
                            }
                        })
                        .sum::<f32>()
                        * 0.25;
                    if format.is_srgb() && channel < 3 {
                        value = Srgba::from(LinearRgba::rgb(value, value, value)).red;
                    }
                    data.push((value * 255.0).round() as u8);
                }
            }
        }
        (width, height) = (next_width, next_height);
        offset = next_offset;
        image.texture_descriptor.mip_level_count += 1;
    }
}

#[cfg(test)]
/// A `const NAME: f32 = value;` of the terrain shader.
pub(in crate::world) fn shader_const(name: &str) -> f32 {
    let source = include_str!("../../assets/shaders/terrain.wesl");
    let declaration = format!("const {name}: f32 = ");
    let value = source
        .split_once(&declaration)
        .and_then(|(_, rest)| rest.split_once(';'))
        .unwrap_or_else(|| panic!("shader constant {name} is missing"))
        .0;
    value
        .trim()
        .parse()
        .unwrap_or_else(|_| panic!("shader constant {name} is not a number: {value}"))
}

#[cfg(test)]
mod tests {
    use bevy::asset::{AssetPlugin, RenderAssetUsages};
    use bevy::render::render_resource::{Extent3d, TextureDimension};

    use super::*;

    #[test]
    fn old_road_band_starts_20_m_inside_and_completes_at_35_m() {
        let band = old_road_band();
        assert_eq!(band.x, 680.0);
        assert_eq!(band.y, 665.0);
        // The strip tools/bake_road_kit.py printed: its period along the road and width across.
        assert_eq!(band.z, 60.2789);
        assert_eq!(band.w, 17.8677);
    }

    /// The path each of the ground's six maps was loaded from.
    fn ground_paths(layers: &GroundLayers) -> [Option<String>; 6] {
        [
            &layers.grass_albedo,
            &layers.grass_normal,
            &layers.grass_surface,
            &layers.earth_albedo,
            &layers.earth_normal,
            &layers.earth_surface,
        ]
        .map(|handle| handle.path().map(ToString::to_string))
    }

    #[test]
    fn the_ground_maps_follow_the_detail() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let server = app.world().resource::<AssetServer>().clone();
        let paths_at = |detail| {
            let mut layers = GroundLayers::default();
            layers.draw_ground_at(&server, detail);
            assert_eq!(layers.detail, detail);
            ground_paths(&layers)
        };
        let classic = paths_at(SurfaceDetail::Classic);
        assert_eq!(
            classic[3].as_deref(),
            Some(assets::TERRAIN_EARTH_ALBEDO),
            "classic keeps today's swatches"
        );
        assert!(
            classic
                .iter()
                .flatten()
                .all(|path| !path.starts_with("textures/surface/")),
            "classic loads none of the baked sets: {classic:?}"
        );
        for detail in [SurfaceDetail::Procedural, SurfaceDetail::Unfiltered] {
            let procedural = paths_at(detail);
            assert_eq!(procedural[0].as_deref(), Some(assets::SURFACE_GRASS_ALBEDO));
            assert_eq!(
                procedural[2].as_deref(),
                Some(assets::SURFACE_GRASS_SURFACE)
            );
            assert_eq!(procedural[3].as_deref(), Some(assets::SURFACE_SOIL_ALBEDO));
            assert_eq!(procedural[4].as_deref(), Some(assets::SURFACE_SOIL_NORMAL));
        }
    }

    #[test]
    fn only_the_procedural_ground_reads_the_mud_and_asphalt_sets() {
        let classic = DetailMaps::of(SurfaceDetail::Classic);
        assert_eq!(classic.mud, None);
        assert!(
            classic
                .asphalt
                .iter()
                .all(|p| p.starts_with("textures/terrain/asphalt_"))
        );
        for detail in [SurfaceDetail::Procedural, SurfaceDetail::Unfiltered] {
            let maps = DetailMaps::of(detail);
            assert!(
                maps.asphalt
                    .iter()
                    .all(|p| p.starts_with("textures/surface/asphalt_"))
            );
            let mud = maps.mud.expect("the mud set");
            assert!(mud.iter().all(|p| p.starts_with("textures/surface/mud_")));
        }
        // The crack decal is today's, whatever the detail.
        assert_eq!(
            assets::TERRAIN_ASPHALT_CRACK,
            "textures/terrain/asphalt_crack.ktx2"
        );
    }

    #[test]
    fn a_detail_change_swaps_the_maps_it_reads() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let server = app.world().resource::<AssetServer>().clone();
        let path =
            |handle: &Handle<Image>| server.get_path(handle.id()).map(|path| path.to_string());
        let nothing = Handle::<Image>::default().id();

        let mut layers = GroundLayers::default();
        layers.set_detail(SurfaceDetail::Procedural, &server);
        assert_eq!(
            path(&layers.asphalt_albedo).as_deref(),
            Some(assets::SURFACE_ASPHALT_ALBEDO)
        );
        assert_eq!(
            path(&layers.mud_surface).as_deref(),
            Some(assets::SURFACE_MUD_SURFACE)
        );

        // The unfiltered control reads the same maps: nothing is loaded again.
        let before = layers.mud_albedo.id();
        layers.set_detail(SurfaceDetail::Unfiltered, &server);
        assert_eq!(layers.mud_albedo.id(), before);

        layers.set_detail(SurfaceDetail::Classic, &server);
        assert_eq!(
            path(&layers.asphalt_albedo).as_deref(),
            Some(assets::TERRAIN_ASPHALT_ALBEDO)
        );
        assert_eq!(
            [
                layers.mud_albedo.id(),
                layers.mud_normal.id(),
                layers.mud_surface.id()
            ],
            [nothing; 3],
            "classic loads no mud"
        );
    }

    #[test]
    fn the_wet_ground_leaves_the_hangars_shell_alone() {
        // The shader's box round the hangar, which hides the ground under it,
        // is centred on the pad (the walls are checked in `base.rs`).
        let (x, z) = crate::world::terrain::BASE;
        assert_eq!((shader_const("HALL_X"), shader_const("HALL_Z")), (x, z));
    }

    #[test]
    fn crack_decals_fit_inside_their_cells() {
        // A decal turned any way, shifted by the jitter, must stay inside its cell, or the
        // neighbouring cell's pixels would cut it off at a straight edge.
        let (cell, size, jitter) = (
            shader_const("CRACK_CELL"),
            shader_const("CRACK_SIZE"),
            shader_const("CRACK_JITTER"),
        );
        assert!(
            size * std::f32::consts::SQRT_2 / 2.0 + jitter / 2.0 <= cell / 2.0,
            "a {size} m decal jittered by {jitter} m leaves its {cell} m cell"
        );
    }

    #[test]
    fn mipmaps_opt_in_for_anisotropic_clamped_atlases() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .add_systems(Update, mipmap_filtered_textures);
        let baseline = Image::new_fill(
            Extent3d {
                width: 3,
                height: 2,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            &[128, 128, 255, 255],
            TextureFormat::Rgba8Unorm,
            RenderAssetUsages::default(),
        );
        let mut atlas = baseline.clone();
        atlas.sampler = ImageSampler::Descriptor(bevy::image::ImageSamplerDescriptor {
            anisotropy_clamp: 8,
            ..bevy::image::ImageSamplerDescriptor::linear()
        });
        let mut images = app.world_mut().resource_mut::<Assets<Image>>();
        let ordinary = images.add(baseline);
        let filtered = images.add(atlas);

        // Asset events are flushed after Update, so the system sees them a frame later.
        app.update();
        app.update();
        let images = app.world().resource::<Assets<Image>>();
        let levels = |handle| {
            images
                .get(handle)
                .expect("test image")
                .texture_descriptor
                .mip_level_count
        };
        assert_eq!(levels(&ordinary), 1);
        assert_eq!(levels(&filtered), 2);
    }

    #[test]
    fn mipmaps_average_color_in_linear_space_but_preserve_data_maps() {
        for (format, expected) in [
            (TextureFormat::Rgba8UnormSrgb, 188),
            (TextureFormat::Rgba8Unorm, 128),
        ] {
            let mut image = Image::new(
                Extent3d {
                    width: 2,
                    height: 2,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                vec![
                    0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 255,
                ],
                format,
                RenderAssetUsages::default(),
            );
            generate_mipmaps(&mut image);
            assert_eq!(image.texture_descriptor.mip_level_count, 2);
            let data = image.data.expect("mip pixels");
            assert_eq!(data.len(), 20);
            assert_eq!(&data[16..], &[expected, expected, expected, 255]);
        }
    }

    #[test]
    fn mipmaps_extend_to_one_pixel_for_square_and_narrow_images() {
        for (width, height) in [(4, 4), (1, 4), (4, 1)] {
            let mut image = Image::new_fill(
                Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                &[128, 128, 255, 255],
                TextureFormat::Rgba8Unorm,
                RenderAssetUsages::default(),
            );
            generate_mipmaps(&mut image);
            assert_eq!(image.texture_descriptor.mip_level_count, 3);
            let pixels = (width * height + (width / 2).max(1) * (height / 2).max(1) + 1) as usize;
            let data = image.data.expect("mip pixels");
            assert_eq!(data.len(), pixels * 4);
            assert!(
                data.as_chunks::<4>()
                    .0
                    .iter()
                    .all(|p| *p == [128, 128, 255, 255])
            );
        }
    }
}
