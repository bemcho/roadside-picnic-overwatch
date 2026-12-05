//! K highlights every anomaly in the Zone, found or not, for testing (as V
//! lifts the shroud): its footprint traced in a thin glowing line over the
//! ground and its kind's name above it; and every artifact still lying
//! there, with a small ring on the ground and its name, in a colour apart.
//! It changes nothing else: nothing is
//! found by it and nothing of it is saved.

use std::f32::consts::PI;

use bevy::gizmos::config::{GizmoConfig, GizmoConfigGroup, GizmoLineConfig};
use bevy::prelude::*;

use super::anomalies::{Anomaly, Link};
use super::artifacts::ZoneArtifact;
use super::collect::{Claimed, Collectible};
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
/// An artifact's ring: green-cyan, apart from the anomalies' magenta, and its radius.
const ARTIFACT_GLOW: LinearRgba = LinearRgba::rgb(0.4, 4.0, 2.0);
const ARTIFACT_NAME: Color = Color::srgb(0.5, 1.0, 0.8);
const RING_RADIUS: f32 = 0.9;

/// The gizmo group the outlines are drawn with: at the near plane, so they
/// show through hills and the weather (the fog pass marches no fog in front
/// of them). Only the shroud hides them, when the camera itself hangs over
/// unsurveyed ground; F7 lifts it.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct HighlightGizmos;

/// A name floating over the anomaly or artifact it names.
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
            .add_systems(OnEnter(Highlight::On), (name_anomalies, name_artifacts))
            .add_systems(OnExit(Highlight::On), clear_names)
            .add_systems(OnExit(AppState::InGame), turn_off_highlight)
            .add_systems(
                Update,
                (draw_outlines, draw_artifact_rings, place_names)
                    .run_if(in_state(AppState::InGame))
                    .run_if(in_state(Highlight::On)),
            );
    }
}

/// The outline of an anomaly's footprint, as offsets on the ground from its
/// centre: its own outline (`Footprint::outline`), or, for a bolt linked to
/// a partner `across` away, round the whole gap between the poles. Every shape drawn
/// from a footprint (this highlight, the map's pencil) goes through here.
pub(crate) fn footprint_outline(
    anomaly: &Anomaly,
    across: Option<Vec2>,
    points: usize,
) -> Vec<Vec2> {
    let footprint = anomaly.footprint();
    let Some(across) = across else {
        return footprint.outline(points);
    };
    // Half its outline round each pole, the far sides joined along the gap.
    let side = across.normalize_or(Vec2::X).perp();
    let half = (points / 2).max(1);
    let arc = move |centre: Vec2, from: Vec2| {
        (0..=half).map(move |i| {
            let bearing = from.rotate(Vec2::from_angle(i as f32 / half as f32 * PI));
            centre + bearing * footprint.reach_toward(bearing)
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
        let name = text::ANOMALY_NAMES[anomaly.kind as usize];
        commands.spawn(floating_name(entity, name, Color::srgb(1.0, 0.55, 0.9)));
    }
}

/// Hangs a name over every artifact still lying in the Zone (not one taken).
fn name_artifacts(
    mut commands: Commands,
    artifacts: Query<(Entity, &ZoneArtifact, &Collectible)>,
    claimed: Res<Claimed>,
) {
    for (entity, artifact, &collectible) in &artifacts {
        if !claimed.contains(collectible) {
            let name = text::ARTIFACT_COPY[artifact.kind.index()].title;
            commands.spawn(floating_name(entity, name, ARTIFACT_NAME));
        }
    }
}

fn floating_name(target: Entity, name: &'static str, color: Color) -> impl Bundle {
    (
        HighlightName(target),
        Text::new(name),
        TextFont {
            font_size: FontSize::Px(15.0),
            ..default()
        },
        TextColor(color),
        Node {
            position_type: PositionType::Absolute,
            ..default()
        },
        // Under the map and the menus.
        GlobalZIndex(5),
        Visibility::Hidden,
    )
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

/// Rings every artifact still lying on the ground, in its own colour.
fn draw_artifact_rings(
    mut gizmos: Gizmos<HighlightGizmos>,
    terrain: Res<Terrain>,
    claimed: Res<Claimed>,
    artifacts: Query<(&GlobalTransform, &Collectible), With<ZoneArtifact>>,
) {
    for (pose, &collectible) in &artifacts {
        if claimed.contains(collectible) {
            continue;
        }
        let centre = pose.translation().xz();
        let ring = (0..=OUTLINE_POINTS).map(|i| {
            let at = centre
                + Vec2::from_angle(i as f32 / OUTLINE_POINTS as f32 * 2.0 * PI) * RING_RADIUS;
            at.extend(terrain.mesh_height_at(at) + OUTLINE_LIFT).xzy()
        });
        gizmos.linestrip(ring, ARTIFACT_GLOW);
    }
}

/// What K marks: anomalies and artifacts.
type Marked = Or<(With<Anomaly>, With<ZoneArtifact>)>;

/// Gap in logical pixels kept between two stacked label rows.
const ROW_GAP: f32 = 2.0;

/// A label's screen box: top-left corner and size, in logical pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct LabelBox {
    min: Vec2,
    size: Vec2,
}

impl LabelBox {
    fn overlaps(&self, other: &LabelBox) -> bool {
        self.min.x < other.min.x + other.size.x
            && other.min.x < self.min.x + self.size.x
            && self.min.y < other.min.y + other.size.y
            && other.min.y < self.min.y + self.size.y
    }
}

/// How far down (logical pixels) each box must move so none overlaps an
/// earlier one. The boxes come in priority order: the first never moves and
/// each later one steps down by whole rows until it is clear, so the result
/// depends only on the order and the boxes, and a box that overlaps nothing
/// stays put.
fn stack_rows(boxes: &[LabelBox]) -> Vec<f32> {
    let mut placed: Vec<LabelBox> = Vec::with_capacity(boxes.len());
    let mut shifts = Vec::with_capacity(boxes.len());
    for label in boxes {
        let row = label.size.y + ROW_GAP;
        let mut shift = 0.0;
        let mut moved = *label;
        while placed.iter().any(|other| moved.overlaps(other)) {
            shift += row;
            moved.min.y = label.min.y + shift;
        }
        placed.push(moved);
        shifts.push(shift);
    }
    shifts
}

/// Keeps each name over its anomaly (or an artifact's below its ring) on
/// screen, hidden while it is behind the camera, with overlapping names
/// stacked into rows: anomalies keep their place, artifacts step down.
fn place_names(
    cameras: Query<(&Camera, &GlobalTransform), With<PlayerCamera>>,
    marked: Query<(&GlobalTransform, Option<&Collectible>), Marked>,
    claimed: Res<Claimed>,
    mut names: Query<(
        Entity,
        &HighlightName,
        &ComputedNode,
        &mut Node,
        &mut Visibility,
    )>,
) {
    let Ok((camera, eye)) = cameras.single() else {
        return;
    };
    // (artifact?, target, label, box): sorted so the order is the same every frame.
    let mut shown: Vec<(bool, Entity, Entity, LabelBox)> = Vec::new();
    for (label, name, size, _, mut visibility) in &mut names {
        // An artifact taken while K is on loses its name.
        let on_screen = marked.get(name.0).ok().and_then(|(at, item)| {
            if item.is_some_and(|&item| claimed.contains(item)) {
                return None;
            }
            // An artifact's name sits at its ring, an anomaly's floats over it.
            let lift = if item.is_some() { 0.0 } else { NAME_LIFT };
            let at = camera
                .world_to_viewport(eye, at.translation() + Vec3::Y * lift)
                .ok()?;
            Some((item.is_some(), at))
        });
        let Some((is_artifact, at)) = on_screen else {
            visibility.set_if_neq(Visibility::Hidden);
            continue;
        };
        let size = size.size() * size.inverse_scale_factor();
        // Below the ring for an artifact, centred over the point for an anomaly.
        let min = if is_artifact {
            Vec2::new(at.x - size.x / 2.0, at.y + ROW_GAP)
        } else {
            at - size / 2.0
        };
        shown.push((is_artifact, name.0, label, LabelBox { min, size }));
    }
    shown.sort_by_key(|&(is_artifact, target, ..)| (is_artifact, target));
    let boxes: Vec<LabelBox> = shown.iter().map(|shown| shown.3).collect();
    for ((_, _, label, label_box), shift) in shown.iter().zip(stack_rows(&boxes)) {
        if let Ok((_, _, _, mut node, mut visibility)) = names.get_mut(*label) {
            node.left = Val::Px(label_box.min.x);
            node.top = Val::Px(label_box.min.y + shift);
            visibility.set_if_neq(Visibility::Inherited);
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::state::app::StatesPlugin;

    use super::*;
    use crate::zone::anomalies::{AnomalyKind, Discoveries, Found, segment_offset};
    use crate::zone::artifacts::ArtifactKind;
    use crate::zone::collect::Hoard;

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

    fn label(x: f32, y: f32) -> LabelBox {
        LabelBox {
            min: Vec2::new(x, y),
            size: Vec2::new(80.0, 18.0),
        }
    }

    #[test]
    fn overlapping_labels_are_separated_and_clear_ones_stay() {
        let boxes = [
            label(100.0, 100.0),
            label(110.0, 105.0),
            label(400.0, 300.0),
        ];
        let shifts = stack_rows(&boxes);
        assert_eq!(shifts[0], 0.0, "the first never moves");
        assert!(shifts[1] > 0.0, "the overlapping one steps down");
        assert_eq!(shifts[2], 0.0, "a clear one stays put");
        let moved = LabelBox {
            min: Vec2::new(110.0, 105.0 + shifts[1]),
            ..boxes[1]
        };
        assert!(!moved.overlaps(&boxes[0]));
        // Three on one spot make three rows.
        let pile = stack_rows(&[label(0.0, 0.0), label(0.0, 0.0), label(0.0, 0.0)]);
        assert_eq!(pile[2], 2.0 * pile[1]);
    }

    #[test]
    fn stacking_is_stable_under_a_small_camera_move() {
        let at = |dx: f32| {
            [
                label(100.0 + dx, 100.0),
                label(110.0 + dx, 108.0 + dx / 10.0),
            ]
        };
        assert_eq!(stack_rows(&at(0.0)), stack_rows(&at(1.5)));
    }

    #[test]
    fn k_highlights_every_anomaly_and_k_again_clears_them() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, StatesPlugin))
            .init_resource::<ButtonInput<KeyCode>>()
            .init_resource::<Discoveries>()
            .init_resource::<Claimed>()
            .init_state::<Highlight>()
            .add_systems(Update, toggle_highlight)
            .add_systems(OnEnter(Highlight::On), (name_anomalies, name_artifacts))
            .add_systems(OnExit(Highlight::On), clear_names);
        let world = app.world_mut();
        let found = world
            .spawn((Anomaly::new(AnomalyKind::MosquitoBald, 0), Found))
            .id();
        let heat = world.spawn(Anomaly::new(AnomalyKind::HeatPatch, 1)).id();
        let bolt = world
            .spawn((Anomaly::new(AnomalyKind::Lightning, 2), Link(Vec2::X)))
            .id();
        let artifact = |id, kind| {
            (
                ZoneArtifact {
                    kind,
                    body: Entity::PLACEHOLDER,
                },
                Collectible {
                    hoard: Hoard::Artifact,
                    id,
                },
            )
        };
        let lying = world.spawn(artifact(0, ArtifactKind::DeathLamp)).id();
        let taken_row = artifact(1, ArtifactKind::Empty);
        let taken = world.spawn(taken_row).id();
        world.resource_mut::<Claimed>().claim(taken_row.1);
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
        let mut every = vec![found, heat, bolt, lying];
        every.sort();
        assert_eq!(
            named(&mut app),
            every,
            "one name per anomaly and per artifact still lying, none for the taken"
        );
        assert!(!named(&mut app).contains(&taken));
        let world = app.world_mut();
        let color_of = |world: &mut World, target| {
            world
                .query::<(&HighlightName, &TextColor)>()
                .iter(world)
                .find(|(name, _)| name.0 == target)
                .map(|(_, color)| color.0)
        };
        assert_ne!(
            color_of(world, lying),
            color_of(world, heat),
            "colours apart"
        );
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
        assert!(named(&mut app).is_empty(), "K again clears both kinds");
    }
}
