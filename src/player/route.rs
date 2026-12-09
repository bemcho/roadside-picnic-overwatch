//! The thin line on the ground that shows the exact route of a point-and-click order:
//! from where the stalker (or the car they drive) stands, through every pathfound
//! waypoint still ahead, to the last ring. It shrinks as waypoints are reached and
//! goes with the order.

use bevy::gizmos::AppGizmoBuilder;
use bevy::gizmos::config::{GizmoConfig, GizmoConfigGroup, GizmoLineConfig};
use bevy::prelude::*;
use gt_path::{RouteLine, RouteRules};

use crate::states::AppState;
use crate::world::Terrain;

use super::Player;
use super::orders::{MoveOrder, ORDER_COLOR, sync_order_markers};

/// How the line is sampled by `gt_path::RouteLine`. `step`: meters between the points of
/// the line, close enough to follow hills. `max_steps`: at most this many steps in one leg,
/// so a click across the map stays cheap. `lift`: how far the line floats above the ground
/// (or the water over it), in meters.
const ROUTE: RouteRules = RouteRules {
    step: 2.0,
    max_steps: 64,
    lift: 0.08,
};
/// The line's width in pixels: thin at every zoom.
const ROUTE_WIDTH: f32 = 2.0;
/// Pulls the line 1 % of its distance toward the camera, so a shallow view does not bury it in the
/// ground, while walls and buildings in front of it still hide it.
const ROUTE_DEPTH_BIAS: f32 = -0.01;
/// How opaque the line is, in the order rings' colour.
const ROUTE_ALPHA: f32 = 0.8;

/// The gizmo group the route is drawn with, to give it its own width and depth bias.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct RouteGizmos;

pub(super) struct RoutePlugin;

impl Plugin for RoutePlugin {
    fn build(&self, app: &mut App) {
        app.insert_gizmo_config(
            RouteGizmos,
            GizmoConfig {
                line: GizmoLineConfig {
                    width: ROUTE_WIDTH,
                    ..default()
                },
                depth_bias: ROUTE_DEPTH_BIAS,
                ..default()
            },
        )
        // Not only while running: a gizmo is drawn each frame it is submitted, so the line would vanish
        // under the pause menu while the rings stay.
        .add_systems(
            Update,
            draw_order_route
                .after(sync_order_markers)
                .run_if(in_state(AppState::InGame)),
        );
    }
}

/// The height the line lies at: the ground, or the water over it where the stalker wades (as the
/// locator ring is).
fn surface(terrain: &Terrain) -> impl Fn([f32; 2]) -> f32 + '_ {
    move |at| terrain.mesh_height_at(Vec2::from(at)) + terrain.water_depth_at(at[0], at[1])
}

/// Draws the route of the player's order while it lasts.
fn draw_order_route(
    mut gizmos: Gizmos<RouteGizmos>,
    terrain: Res<Terrain>,
    mut line: Local<RouteLine>,
    players: Query<(&Transform, &MoveOrder), With<Player>>,
) {
    let Ok((stalker, order)) = players.single() else {
        return;
    };
    let waypoints = order.waypoint_slice();
    line.refresh(waypoints, ROUTE, surface(&terrain));
    if waypoints.is_empty() {
        return;
    }
    gizmos.linestrip(
        line.from(
            stalker.translation.xz().to_array(),
            ROUTE,
            surface(&terrain),
        )
        .map(Vec3::from),
        ORDER_COLOR.with_alpha(ROUTE_ALPHA),
    );
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod trace;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_route_lies_on_the_ground_or_the_water_above_it() {
        let terrain = Terrain::new();
        let (from, to) = (Vec2::new(40.0, -40.0), Vec2::new(70.0, -10.0));
        let line = gt_path::drape(from.to_array(), to.to_array(), ROUTE, surface(&terrain))
            .map(Vec3::from)
            .collect::<Vec<_>>();
        assert!(line.len() > 10);
        for point in &line {
            let at = point.xz();
            let ground = terrain.mesh_height_at(at) + terrain.water_depth_at(at.x, at.y);
            assert!((point.y - ground - ROUTE.lift).abs() < 1e-4, "{point}");
        }
        assert_eq!(line[0].xz(), from);
        assert_eq!(line.last().unwrap().xz(), to);
    }

    #[test]
    fn the_route_is_laid_with_roadsides_numbers() {
        assert_eq!(
            ROUTE,
            RouteRules {
                step: 2.0,
                max_steps: 64,
                lift: 0.08
            }
        );
    }
}
