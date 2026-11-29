//! The Institute's marked road (вешки): iron poles with red discs, numbered
//! from the Perimeter gate along the broken highway. Expeditions fly marker to
//! marker; past the last, the twenty-seventh, 122 m short of the Garage, no
//! road is marked and the stalker finds his own way with nuts.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::world::{Describe, Place, Terrain, chapter_one_road, in_zone};

/// Numbered poles along the road.
pub(crate) const MARKERS: usize = 27;
/// From the last marker to the Garage, as Kirill measured it.
const LAST_TO_GARAGE: f32 = 122.0;
/// The poles stand on the road's right shoulder, off its middle line.
const SHOULDER: f32 = 9.5;
const POLE_HEIGHT: f32 = 2.6;
const POLE_RADIUS: f32 = 0.04;
const DISC_RADIUS: f32 = 0.28;

/// The road from the Perimeter gate on: the part the markers number.
pub(crate) fn marked_road() -> Vec<Vec2> {
    chapter_one_road()
        .iter()
        .copied()
        .skip_while(|&at| !in_zone(at - Vec2::X))
        .collect()
}

/// A point `distance` meters along a polyline, and its heading there.
pub(crate) fn along(points: &[Vec2], distance: f32) -> (Vec2, Vec2) {
    let mut left = distance.max(0.0);
    for pair in points.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let leg = a.distance(b);
        if left <= leg || pair[1] == points[points.len() - 1] {
            let heading = (b - a).normalize_or(Vec2::NEG_Y);
            return (a + heading * left.min(leg), heading);
        }
        left -= leg;
    }
    (points[0], Vec2::NEG_Y)
}

pub(crate) fn length(points: &[Vec2]) -> f32 {
    points
        .windows(2)
        .map(|pair| pair[0].distance(pair[1]))
        .sum()
}

/// The middle of the road at marker `number` (1 to `MARKERS`), and its heading.
pub(crate) fn marker(number: usize) -> (Vec2, Vec2) {
    let road = marked_road();
    let spacing = (length(&road) - LAST_TO_GARAGE) / MARKERS as f32;
    along(&road, spacing * number as f32)
}

/// Where marker `number`'s pole stands, on the right shoulder.
pub(crate) fn pole(number: usize) -> Vec2 {
    let (middle, heading) = marker(number);
    // Right of the heading, with y up: (-z, x) in the ground plane.
    middle + Vec2::new(-heading.y, heading.x) * SHOULDER
}

pub(super) fn spawn_markers(
    mut commands: Commands,
    terrain: Res<Terrain>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    roots: Query<Entity, With<super::ZoneRoot>>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    let iron = materials.add(StandardMaterial {
        base_color: Color::srgb(0.16, 0.15, 0.14),
        metallic: 0.8,
        perceptual_roughness: 0.6,
        ..default()
    });
    let red = materials.add(StandardMaterial {
        base_color: Color::srgb(0.75, 0.06, 0.04),
        perceptual_roughness: 0.5,
        ..default()
    });
    let pole_mesh = meshes.add(Cylinder::new(POLE_RADIUS, POLE_HEIGHT));
    let disc = meshes.add(Cylinder::new(DISC_RADIUS, 0.02));
    for number in 1..=MARKERS {
        let at = pole(number);
        let (_, heading) = marker(number);
        let ground = terrain.mesh_height_at(at);
        // The disc faces along the road; the last one is bigger.
        let size = if number == MARKERS { 1.5 } else { 1.0 };
        let facing = Quat::from_rotation_y(heading.x.atan2(heading.y))
            * Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        commands.spawn((
            Transform::from_xyz(at.x, ground + POLE_HEIGHT / 2.0, at.y),
            Mesh3d(pole_mesh.clone()),
            MeshMaterial3d(iron.clone()),
            Describe {
                place: Place::Marker,
                radius: 0.6,
                height: POLE_HEIGHT / 2.0,
            },
            ChildOf(root),
            children![(
                Transform::from_xyz(0.0, POLE_HEIGHT / 2.0 - DISC_RADIUS * size, 0.0)
                    .with_rotation(facing)
                    .with_scale(Vec3::splat(size)),
                Mesh3d(disc.clone()),
                MeshMaterial3d(red.clone()),
                NotShadowCaster,
            )],
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_marker_stands_122_m_short_of_the_garage() {
        let road = marked_road();
        let (last, _) = marker(MARKERS);
        let (garage, _) = along(&road, length(&road));
        assert!(in_zone(road[0] - Vec2::X), "starts at the Perimeter gate");
        assert!((length(&road) - LAST_TO_GARAGE - length_to(&road, last)).abs() < 0.5);
        assert!(last.distance(garage) <= LAST_TO_GARAGE + 0.5);
        // Evenly spaced: about 30 m apart over the 0.9 km to the Garage.
        let gap = marker(2).0.distance(marker(1).0);
        assert!((25.0..35.0).contains(&gap), "{gap}");
    }

    fn length_to(points: &[Vec2], at: Vec2) -> f32 {
        let mut walked = 0.0;
        for pair in points.windows(2) {
            let leg = pair[0].distance(pair[1]);
            if (pair[0].distance(at) + at.distance(pair[1]) - leg).abs() < 0.01 {
                return walked + pair[0].distance(at);
            }
            walked += leg;
        }
        walked
    }
}
