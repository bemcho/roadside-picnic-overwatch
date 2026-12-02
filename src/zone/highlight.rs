//! K highlights every anomaly in the Zone, found or not, for testing (as V
//! lifts the shroud): its footprint traced in a thin glowing line over the
//! ground and its kind's name above it. It changes nothing else: nothing is
//! found by it and nothing of it is saved.

use std::f32::consts::{PI, TAU};

use bevy::gizmos::config::{GizmoConfig, GizmoConfigGroup, GizmoLineConfig};
use bevy::prelude::*;

use super::anomalies::{Anomaly, Link};
use crate::player::PlayerCamera;
use crate::states::{AppState, InGamePhase};
use crate::ui::text;
use crate::world::Terrain;

/// Whether every anomaly is highlighted (K).
#[derive(States, Default, Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Highlight {
    #[default]
    Off,
    On,
}

/// Points on a highlighted outline.
const OUTLINE_POINTS: usize = 48;
/// How far over the ground the outline runs, and the name floats.
const OUTLINE_LIFT: f32 = 0.15;
const NAME_LIFT: f32 = 2.5;
/// Bright enough to bloom: it is a testing aid, not part of the Zone.
const GLOW: LinearRgba = LinearRgba::rgb(4.0, 0.5, 2.6);

/// The gizmo group the outlines are drawn with: at the near plane, so they
/// show through hills and the weather (the fog pass marches no fog in front
/// of them). Only the shroud hides them, when the camera itself hangs over
/// unsurveyed ground; V lifts it.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct HighlightGizmos;

/// A kind's name floating over the anomaly it names.
#[derive(Component)]
pub(super) struct HighlightName(Entity);

pub(super) struct HighlightPlugin;

impl Plugin for HighlightPlugin {
    fn build(&self, app: &mut App) {
        app.init_state::<Highlight>()
            .insert_gizmo_config(
                HighlightGizmos,
                GizmoConfig {
                    line: GizmoLineConfig {
                        width: 2.5,
                        ..default()
                    },
                    depth_bias: -1.0,
                    ..default()
                },
            )
            .add_systems(
                Update,
                toggle_highlight.run_if(in_state(InGamePhase::Running)),
            )
            .add_systems(OnEnter(Highlight::On), name_anomalies)
            .add_systems(OnExit(Highlight::On), clear_names)
            .add_systems(OnExit(AppState::InGame), turn_off_highlight)
            .add_systems(
                Update,
                (draw_outlines, place_names)
                    .run_if(in_state(AppState::InGame))
                    .run_if(in_state(Highlight::On)),
            );
    }
}

/// The outline of an anomaly's footprint, as offsets on the ground from its
/// centre: a circle as far as it reaches, or, for a bolt linked to a partner
/// `across` away, round the whole gap between the poles. Every shape drawn
/// from a footprint (this highlight, the map's pencil) goes through here.
pub(crate) fn footprint_outline(
    anomaly: &Anomaly,
    across: Option<Vec2>,
    points: usize,
) -> Vec<Vec2> {
    let radius = anomaly.radius;
    let Some(across) = across else {
        return (0..points)
            .map(|i| Vec2::from_angle(i as f32 / points as f32 * TAU) * radius)
            .collect();
    };
    // Half a circle round each pole, the far sides joined along the gap.
    let side = across.normalize_or(Vec2::X).perp();
    let half = (points / 2).max(1);
    let arc = move |centre: Vec2, from: Vec2| {
        (0..=half).map(move |i| {
            centre + from.rotate(Vec2::from_angle(i as f32 / half as f32 * PI)) * radius
        })
    };
    arc(Vec2::ZERO, side).chain(arc(across, -side)).collect()
}

fn toggle_highlight(
    keys: Res<ButtonInput<KeyCode>>,
    highlight: Res<State<Highlight>>,
    mut next: ResMut<NextState<Highlight>>,
) {
    if keys.just_pressed(KeyCode::KeyK) {
        next.set(match highlight.get() {
            Highlight::Off => Highlight::On,
            Highlight::On => Highlight::Off,
        });
    }
}

/// Leaving the game puts the highlight out, names and all.
fn turn_off_highlight(mut next: ResMut<NextState<Highlight>>) {
    next.set(Highlight::Off);
}

/// Hangs a name over every anomaly.
fn name_anomalies(mut commands: Commands, anomalies: Query<(Entity, &Anomaly)>) {
    for (entity, anomaly) in &anomalies {
        commands.spawn((
            HighlightName(entity),
            Text::new(text::ANOMALY_NAMES[anomaly.kind as usize]),
            TextFont {
                font_size: FontSize::Px(15.0),
                ..default()
            },
            TextColor(Color::srgb(1.0, 0.55, 0.9)),
            TextShadow::default(),
            Node {
                position_type: PositionType::Absolute,
                ..default()
            },
            // Under the map and the menus.
            GlobalZIndex(5),
            Visibility::Hidden,
        ));
    }
}

fn clear_names(mut commands: Commands, names: Query<Entity, With<HighlightName>>) {
    for name in &names {
        commands.entity(name).despawn();
    }
}

/// Traces every footprint over the ground. Each frame, not once: the
/// shimmers drift, and this is a testing aid that is off in play.
fn draw_outlines(
    mut gizmos: Gizmos<HighlightGizmos>,
    terrain: Res<Terrain>,
    anomalies: Query<(&Anomaly, &Transform, Option<&Link>)>,
) {
    for (anomaly, pose, link) in &anomalies {
        let centre = pose.translation.xz();
        let outline = footprint_outline(anomaly, link.map(|link| link.0 - centre), OUTLINE_POINTS);
        let over_ground = |offset: &Vec2| {
            let at = centre + *offset;
            at.extend(terrain.mesh_height_at(at) + OUTLINE_LIFT).xzy()
        };
        let closed = outline.iter().chain(outline.first());
        gizmos.linestrip(closed.map(over_ground), GLOW);
    }
}

/// Keeps each name over its anomaly on screen, hidden while it is behind
/// the camera.
fn place_names(
    cameras: Query<(&Camera, &GlobalTransform), With<PlayerCamera>>,
    anomalies: Query<&GlobalTransform, With<Anomaly>>,
    mut names: Query<(&HighlightName, &ComputedNode, &mut Node, &mut Visibility)>,
) {
    let Ok((camera, eye)) = cameras.single() else {
        return;
    };
    for (name, size, mut node, mut shown) in &mut names {
        let on_screen = anomalies.get(name.0).ok().and_then(|at| {
            camera
                .world_to_viewport(eye, at.translation() + Vec3::Y * NAME_LIFT)
                .ok()
        });
        let Some(at) = on_screen else {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        let half = size.size() * size.inverse_scale_factor() / 2.0;
        node.left = Val::Px(at.x - half.x);
        node.top = Val::Px(at.y - half.y);
        shown.set_if_neq(Visibility::Inherited);
    }
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;
    use crate::zone::anomalies::{AnomalyKind, Discoveries, Found, segment_offset};

    #[test]
    fn an_outline_traces_the_footprint_and_a_bolts_gap() {
        let bald = Anomaly {
            radius: 6.0,
            ..Anomaly::new(AnomalyKind::MosquitoBald, 0)
        };
        let ring = footprint_outline(&bald, None, 32);
        assert_eq!(ring.len(), 32);
        assert!(ring.iter().all(|p| (p.length() - 6.0).abs() < 1e-4));
        let bolt = Anomaly::new(AnomalyKind::Lightning, 1);
        let across = Vec2::new(10.0, 4.0);
        let gap = footprint_outline(&bolt, Some(across), 32);
        for p in &gap {
            let edge = segment_offset(*p, Vec2::ZERO, across).length();
            assert!((edge - bolt.radius).abs() < 1e-3, "on the edge: {edge}");
        }
        let along = across.normalize();
        let far = gap.iter().map(|p| p.dot(along)).fold(f32::MIN, f32::max);
        let near = gap.iter().map(|p| p.dot(along)).fold(f32::MAX, f32::min);
        assert!(
            (far - (across.length() + bolt.radius)).abs() < 1e-3,
            "round the partner"
        );
        assert!((near + bolt.radius).abs() < 1e-3, "and round this pole");
    }

    #[test]
    fn k_highlights_every_anomaly_and_k_again_clears_them() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Discoveries>()
            .init_state::<Highlight>()
            .add_systems(Update, toggle_highlight)
            .add_systems(OnEnter(Highlight::On), name_anomalies)
            .add_systems(OnExit(Highlight::On), clear_names);
        let world = app.world_mut();
        let found = world
            .spawn((Anomaly::new(AnomalyKind::MosquitoBald, 0), Found))
            .id();
        let heat = world.spawn(Anomaly::new(AnomalyKind::HeatPatch, 1)).id();
        let bolt = world
            .spawn((Anomaly::new(AnomalyKind::Lightning, 2), Link(Vec2::X)))
            .id();
        let press_k = |app: &mut App| {
            let mut keys = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
            keys.release(KeyCode::KeyK);
            keys.clear();
            keys.press(KeyCode::KeyK);
            app.update();
            app.world_mut()
                .resource_mut::<ButtonInput<KeyCode>>()
                .clear();
            app.update();
        };
        let named = |app: &mut App| {
            let world = app.world_mut();
            let mut named: Vec<Entity> = world
                .query::<&HighlightName>()
                .iter(world)
                .map(|name| name.0)
                .collect();
            named.sort();
            named
        };
        press_k(&mut app);
        let mut every = vec![found, heat, bolt];
        every.sort();
        assert_eq!(named(&mut app), every, "one name per anomaly");
        let world = app.world_mut();
        let still_found: Vec<Entity> = world
            .query_filtered::<Entity, With<Found>>()
            .iter(world)
            .collect();
        assert_eq!(still_found, vec![found], "nothing found by it");
        assert!(
            world.resource::<Discoveries>().0.is_empty(),
            "nothing saved"
        );
        press_k(&mut app);
        assert!(named(&mut app).is_empty(), "K again clears them");
    }
}
