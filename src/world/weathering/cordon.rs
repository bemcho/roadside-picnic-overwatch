//! The cordon's concrete in a procedural detail (`shaders/weathering/cordon.wesl`): the baked box
//! with a tone and stains of its own on each panel, grime and moss at its foot, the baked `concrete`
//! set's grain and the weather. The box's own atlas, normal map and relief parallax stay: the shader
//! starts from `pbr_input_from_standard_material`.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use crate::assets;
use crate::render::{SurfaceDetail, SurfaceKey};
use crate::world::base::concrete_maps;

use super::shared::{Weatherable, Weathered, Weathering};

pub(in crate::world) type CordonMaterial = Weathered<CordonConcrete>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
#[bind_group_data(SurfaceKey)]
pub(in crate::world) struct CordonConcrete {
    pub(in crate::world) detail: SurfaceDetail,
    /// The weather's water: wet, puddles, raining (`surface_sync`).
    #[uniform(100)]
    pub(in crate::world) surface_weather: Vec4,
    /// The baked `concrete` set: colour, tangent normal, then AO, roughness, height and the crack
    /// field (`tools/encode_surface_maps.py`), the hangar apron's maps.
    #[texture(101)]
    #[sampler(102)]
    albedo: Handle<Image>,
    #[texture(103)]
    normal: Handle<Image>,
    #[texture(104)]
    surface: Handle<Image>,
}

impl From<&CordonConcrete> for SurfaceKey {
    fn from(concrete: &CordonConcrete) -> Self {
        concrete.detail.into()
    }
}

impl MaterialExtension for CordonConcrete {
    fn fragment_shader() -> ShaderRef {
        assets::CORDON_CONCRETE_SHADER.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        assets::CORDON_CONCRETE_SHADER.into()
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

impl Weathering for CordonConcrete {
    const FAMILY: Weatherable = Weatherable::Cordon;

    fn drawn_at(server: &AssetServer, detail: SurfaceDetail) -> Self {
        let (albedo, normal, surface) = concrete_maps(server);
        Self {
            detail,
            albedo,
            normal,
            surface,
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

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bevy::asset::AssetPlugin;

    use super::*;

    #[test]
    fn the_shader_normalises_by_the_baked_concrete_sets_own_numbers() {
        let shader = include_str!("../../../assets/shaders/weathering/cordon.wesl");
        let numbers = |name| crate::surface::shader_numbers(shader, name);
        let concrete = gt_surface::bake::CONCRETE;
        assert_eq!(numbers("CONCRETE_TILE"), [concrete.tile_m]);
        let [red, green, blue] = concrete.albedo;
        let luma = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
        let mean = numbers("CONCRETE_MEAN_LUMA")[0];
        assert!(
            (mean - luma).abs() < 5e-4,
            "the shader divides by {mean}, the set's mean is {luma}"
        );
    }

    /// A layer costs nothing where its weight is 0: the stain's blotch, the moss patches and the
    /// rain streaks sit inside a branch on their weight. A version that ran them on every
    /// fragment has none of these three lines.
    #[test]
    fn a_layer_is_skipped_where_its_weight_is_zero() {
        let shader = include_str!("../../../assets/shaders/weathering/cordon.wesl");
        for (guard, layer) in [
            ("if hanging > 0.0 {", "let blotch = fbm("),
            (
                "if zone_face * foot > 0.0 {",
                "let patches = smoothstep(-0.05, 0.2, fbm(",
            ),
            ("if surface_weather.z > 0.0 {", "streaks = rain_streaks("),
        ] {
            let at = |text: &str| {
                shader
                    .find(text)
                    .unwrap_or_else(|| panic!("`{text}` is gone"))
            };
            let (guarded, layered) = (at(guard), at(layer));
            assert!(
                guarded < layered && layered - guarded < 200,
                "`{layer}` runs under `{guard}`"
            );
        }
    }

    #[test]
    fn the_concrete_binds_the_sets_maps_the_apron_is_poured_from() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>();
        let server = app.world().resource::<AssetServer>();
        let concrete = CordonConcrete::drawn_at(server, SurfaceDetail::Procedural);
        assert_eq!(concrete.detail(), SurfaceDetail::Procedural);
        let paths = [&concrete.albedo, &concrete.normal, &concrete.surface]
            .map(|map| map.path().map(|path| path.path()));
        let expected = [
            assets::SURFACE_CONCRETE_ALBEDO,
            assets::SURFACE_CONCRETE_NORMAL,
            assets::SURFACE_CONCRETE_SURFACE,
        ]
        .map(|path| Some(Path::new(path)));
        assert_eq!(paths, expected);
    }
}
