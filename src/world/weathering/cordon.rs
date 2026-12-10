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
