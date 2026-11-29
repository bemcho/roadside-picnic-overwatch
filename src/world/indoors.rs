//! The camera inside a cut scene's interior set (the Borscht's hall, under
//! the town: `story/borscht.rs`). Indoors it sees only the set's render
//! layer, lit by the set's own lamps (Bevy keeps a view's lights to its
//! layers, so the sun and the moon stay out), at a fixed indoor exposure,
//! with its fogs cleared. The sky and fog systems leave an indoor camera
//! alone. The fog components stay on the camera, cleared, rather than come
//! off: the fog pass's pipelines are built for the view's layout, and a view
//! that lost its distance fog mid-scene failed validation. Leaving gives back
//! the layers and the fogs as they were; `light_the_sky` takes the exposure
//! up again from the next frame.

use bevy::camera::Exposure;
use bevy::camera::visibility::RenderLayers;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;

use super::ground_fog::{GroundFog, clear_ground_fog};

/// Farther than anything in a set: distance fog that never shows.
const NO_FOG: f32 = 1.0e6;

/// The camera is in an interior set on `layer`, at `ev100`.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Indoors {
    pub layer: usize,
    pub ev100: f32,
}

/// What the camera had outdoors, kept while it is indoors.
#[derive(Component)]
pub(super) struct Outdoors {
    layers: Option<RenderLayers>,
    fog: Option<GroundFog>,
    distance_fog: Option<DistanceFog>,
}

type Camera<'a> = (
    &'a Indoors,
    Option<&'a RenderLayers>,
    Option<&'a mut GroundFog>,
    Option<&'a mut DistanceFog>,
    Option<&'a Outdoors>,
    &'a mut Exposure,
);

pub(super) fn go_indoors(
    entered: On<Insert<Indoors>>,
    mut commands: Commands,
    mut cameras: Query<Camera>,
) {
    let Ok((indoors, layers, mut fog, mut distance_fog, kept, mut exposure)) =
        cameras.get_mut(entered.entity)
    else {
        return;
    };
    // Already indoors (a new set or exposure): keep what was outdoors.
    if kept.is_none() {
        commands.entity(entered.entity).insert(Outdoors {
            layers: layers.cloned(),
            fog: fog.as_deref().copied(),
            distance_fog: distance_fog.as_deref().cloned(),
        });
    }
    commands
        .entity(entered.entity)
        .insert(RenderLayers::layer(indoors.layer));
    exposure.ev100 = indoors.ev100;
    if let Some(fog) = fog.as_deref_mut() {
        clear_ground_fog(fog);
    }
    if let Some(fog) = distance_fog.as_deref_mut() {
        fog.falloff = FogFalloff::Linear {
            start: NO_FOG,
            end: NO_FOG * 2.0,
        };
    }
}

pub(super) fn go_outdoors(
    left: On<Remove<Indoors>>,
    mut commands: Commands,
    mut cameras: Query<(
        &mut Outdoors,
        Option<&mut GroundFog>,
        Option<&mut DistanceFog>,
    )>,
) {
    let Ok((mut kept, fog, distance_fog)) = cameras.get_mut(left.entity) else {
        return;
    };
    if let (Some(mut fog), Some(outdoors)) = (fog, kept.fog.take()) {
        *fog = outdoors;
    }
    if let (Some(mut fog), Some(outdoors)) = (distance_fog, kept.distance_fog.take()) {
        *fog = outdoors;
    }
    let mut camera = commands.entity(left.entity);
    match kept.layers.take() {
        Some(layers) => camera.insert(layers),
        None => camera.remove::<RenderLayers>(),
    };
    camera.remove::<Outdoors>();
}
