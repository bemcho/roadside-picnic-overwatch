//! B2 OWNS THIS FILE: the controller keeps B2's version at integration. This stub holds only the
//! names the wreck states (`wreck.rs`) are written against: the vehicle metal's extension
//! `HullMetal`, with its two lanes (the weather's water at binding 100, the wreck's look at 101),
//! its `HullMaterial` and its `Weathering` impl. B2's `HullMetal` also binds the `painted_steel` and
//! `rust` maps (102 to 108) and draws `shaders/weathering/hull.wesl`, which calls
//! `wreck::wreck_layers`.

use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{MaterialExtension, MaterialExtensionKey, MaterialExtensionPipeline};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

use crate::render::{SurfaceDetail, SurfaceKey};

use super::shared::{Weatherable, Weathered, Weathering};

pub(in crate::world) type HullMaterial = Weathered<HullMetal>;

const HULL_METAL_SHADER: &str = "shaders/weathering/hull.wesl";

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone, Default)]
#[bind_group_data(SurfaceKey)]
pub(in crate::world) struct HullMetal {
    pub(in crate::world) detail: SurfaceDetail,
    /// The weather's water: wet, puddles, raining (`surface_sync`).
    #[uniform(100)]
    pub(in crate::world) surface_weather: Vec4,
    /// A wreck's look: x 0 none, 1 scorch, 2 jelly; y the amount (the scorch's, or the jelly's sag
    /// in meters); z the wreck's own 0 to 1; w the ground's height under the hull. 0 for every
    /// vehicle that is not a wreck.
    #[uniform(101)]
    pub(in crate::world) wreck: Vec4,
}

impl From<&HullMetal> for SurfaceKey {
    fn from(hull: &HullMetal) -> Self {
        hull.detail.into()
    }
}

impl MaterialExtension for HullMetal {
    fn fragment_shader() -> ShaderRef {
        HULL_METAL_SHADER.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        HULL_METAL_SHADER.into()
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

impl Weathering for HullMetal {
    const FAMILY: Weatherable = Weatherable::Hull;

    fn drawn_at(_server: &AssetServer, detail: SurfaceDetail) -> Self {
        Self {
            detail,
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
