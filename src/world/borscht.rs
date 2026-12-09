//! The Borscht's windows, lit warm from dusk: a glowing pane over the glass
//! of each window on its front, posed with the scan, fading in as the
//! daylight goes. Chapter 1's epilogue looks at this front in the evening.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use gt_atmos::Atmos;

use super::sites::borscht_pose;
use super::{WorldClock, WorldRoot};

/// The front's window glass in the scan's model units (x, y centre and its
/// width, height), measured from `models/landmarks/uhd/tavern-harmont.glb`
/// (an orthographic render of its +Z side, 1 mm a pixel).
const PANES: [(Vec2, Vec2); 4] = [
    (Vec2::new(-0.1365, 0.153), Vec2::new(0.077, 0.080)),
    (Vec2::new(0.062, 0.153), Vec2::new(0.077, 0.080)),
    (Vec2::new(-0.1365, -0.070), Vec2::new(0.077, 0.065)),
    (Vec2::new(0.062, -0.070), Vec2::new(0.077, 0.065)),
];
/// Just in front of the glass (raycast at z 0.338), behind the frames.
const PANE_DEPTH: f32 = 0.3395;
/// Lamplight through old glass, in nits, scaled by the camera's exposure (it
/// shows as the daylight goes and the exposure opens toward EV 9). Added over
/// the scan's own glass, so its frames and grime still show.
const GLOW: LinearRgba = LinearRgba::rgb(1.0, 0.55, 0.2);
const GLOW_NITS: f32 = 700.0;

/// The panes' shared material, dimmed and brightened with the daylight.
#[derive(Resource)]
pub(super) struct BorschtGlow(Handle<StandardMaterial>);

pub(super) fn spawn_borscht_windows(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let glow = materials.add(StandardMaterial {
        base_color: Color::BLACK,
        emissive: LinearRgba::BLACK,
        alpha_mode: AlphaMode::Add,
        // Physical: the default (0.0) leaves emissive out of the exposure.
        emissive_exposure_weight: 1.0,
        ..default()
    });
    commands.insert_resource(BorschtGlow(glow.clone()));
    let front = commands
        .spawn((
            WorldRoot,
            Name::new("Borscht windows"),
            borscht_pose(),
            Visibility::default(),
        ))
        .id();
    for (centre, size) in PANES {
        commands.spawn((
            ChildOf(front),
            Mesh3d(meshes.add(Rectangle::from_size(size))),
            MeshMaterial3d(glow.clone()),
            Transform::from_translation(centre.extend(PANE_DEPTH)),
            NotShadowCaster,
        ));
    }
}

/// How brightly the windows burn: dark by day, full once the sun is down.
fn window_glow(daylight: f32) -> f32 {
    (1.0 - daylight).clamp(0.0, 1.0)
}

/// Fades the windows with the daylight, touching the material only when the
/// glow has moved.
pub(super) fn light_borscht_windows(
    clock: Res<WorldClock>,
    atmos: Res<Atmos>,
    glow: Option<Res<BorschtGlow>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut was: Local<Option<f32>>,
) {
    let Some(glow) = glow else {
        return;
    };
    let now = window_glow(atmos.daylight(&clock));
    if was.is_some_and(|was| (was - now).abs() < 0.02) {
        return;
    }
    *was = Some(now);
    if let Some(mut pane) = materials.get_mut(&glow.0) {
        pane.emissive = GLOW * (GLOW_NITS * now);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_windows_are_dark_at_noon_and_lit_at_midnight() {
        let sun = Atmos::default().sun;
        assert!(window_glow(sun.daylight(12.0)) < 0.05);
        assert!(window_glow(sun.daylight(0.0)) > 0.95);
    }
}
