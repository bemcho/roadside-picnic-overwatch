//! The camera inside a cut scene's interior set (the Borscht's hall, under
//! the town: `story/borscht.rs`). Indoors it sees only the set's render
//! layer, lit by the set's own lamps (Bevy keeps a view's lights to its
//! layers, so the sun and the moon stay out), at a fixed indoor exposure,
//! with its fogs cleared. The sky and fog systems leave an indoor camera
//! alone. The fog components stay on the camera, cleared, rather than come
//! off: the fog pass's pipelines are built for the view's layout, and a view
//! that lost its distance fog mid-scene failed validation. Leaving gives back
//! the layers, the fogs and the sky camera marker as they were; `light_the_sky`
//! takes the exposure up again from the next frame.

use bevy::camera::Exposure;
use bevy::camera::visibility::RenderLayers;
use bevy::pbr::{DistanceFog, FogFalloff};
use bevy::prelude::*;
use gt_atmos::SkyCamera;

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
    /// The sky lit the camera (`SkyCamera`), which it does not indoors.
    sky: bool,
}

type Camera<'a> = (
    &'a Indoors,
    Option<&'a RenderLayers>,
    Option<&'a mut GroundFog>,
    Option<&'a mut DistanceFog>,
    Option<&'a Outdoors>,
    &'a mut Exposure,
    Has<SkyCamera>,
);

pub(super) fn go_indoors(
    entered: On<Insert<Indoors>>,
    mut commands: Commands,
    mut cameras: Query<Camera>,
) {
    let Ok((indoors, layers, mut fog, mut distance_fog, kept, mut exposure, sky)) =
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
            sky,
        });
    }
    commands
        .entity(entered.entity)
        .insert(RenderLayers::layer(indoors.layer))
        .remove::<SkyCamera>();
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
    if kept.sky {
        camera.insert(SkyCamera);
    }
    match kept.layers.take() {
        Some(layers) => camera.insert(layers),
        None => camera.remove::<RenderLayers>(),
    };
    camera.remove::<Outdoors>();
}

#[cfg(test)]
mod tests {
    use super::*;

    use crate::player::PlayerCamera;
    use crate::world::ground_fog::camera_distance_fog;

    fn indoor_app() -> App {
        let mut app = App::new();
        app.add_observer(go_indoors).add_observer(go_outdoors);
        app
    }

    #[test]
    fn an_interior_takes_the_sky_off_the_camera_and_gives_it_back() {
        let mut app = indoor_app();
        let lit = app
            .world_mut()
            .spawn((
                PlayerCamera,
                SkyCamera,
                Exposure { ev100: 13.0 },
                camera_distance_fog(),
            ))
            .id();
        // A camera the sky never lit stays so.
        let plain = app
            .world_mut()
            .spawn((PlayerCamera, Exposure { ev100: 13.0 }))
            .id();
        let set = Indoors {
            layer: 5,
            ev100: 7.0,
        };
        app.world_mut().entity_mut(lit).insert(set);
        app.world_mut().entity_mut(plain).insert(set);
        assert!(!app.world().entity(lit).contains::<SkyCamera>());

        // A second set entered before the first is left (a new exposure):
        // what was outdoors is kept from the first entry, not read again from
        // a camera that has already lost its sky.
        app.world_mut().entity_mut(lit).insert(Indoors {
            layer: 6,
            ev100: 8.0,
        });
        assert!(!app.world().entity(lit).contains::<SkyCamera>());

        app.world_mut().entity_mut(lit).remove::<Indoors>();
        app.world_mut().entity_mut(plain).remove::<Indoors>();
        assert!(app.world().entity(lit).contains::<SkyCamera>());
        assert!(!app.world().entity(plain).contains::<SkyCamera>());

        // And a whole second visit takes it off and gives it back again.
        app.world_mut().entity_mut(lit).insert(set);
        assert!(!app.world().entity(lit).contains::<SkyCamera>());
        app.world_mut().entity_mut(lit).remove::<Indoors>();
        assert!(app.world().entity(lit).contains::<SkyCamera>());
    }
}
