use std::f32::consts::{FRAC_PI_2, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::world::Wind;

use super::NUT_SIZE;

const DIRECTIONS: usize = 8;
const HEIGHT: f32 = 0.30;
const SCREEN_HEIGHT: f32 = 11.0;
const MAX_MAGNIFICATION: f32 = 6.0;

pub(super) struct RagMeshes([[Handle<Mesh>; DIRECTIONS]; 2]);

impl RagMeshes {
    pub(super) fn new(meshes: &mut Assets<Mesh>) -> Self {
        let mut nut = Mesh::from(Extrusion::new(RegularPolygon::new(NUT_SIZE, 6), 0.021))
            .rotated_by(Quat::from_rotation_x(FRAC_PI_2))
            .translated_by(Vec3::Y * 0.011);
        nut.insert_attribute(
            Mesh::ATTRIBUTE_COLOR,
            vec![[0.18, 0.19, 0.20, 1.0]; nut.count_vertices()],
        );
        Self(std::array::from_fn(|bend| {
            std::array::from_fn(|direction| {
                let mut mesh = nut.clone();
                mesh.merge(&strip(
                    TAU * direction as f32 / DIRECTIONS as f32,
                    if bend == 0 { 0.042 } else { 0.115 },
                ))
                .expect("the rag and the nut use indexed triangles");
                meshes.add(mesh)
            })
        }))
    }

    pub(super) fn neutral(&self) -> &Handle<Mesh> {
        &self.0[0][0]
    }

    pub(super) fn ticking(&self, wind: Wind, order: u32) -> &Handle<Mesh> {
        let (bend, direction) = variant(wind, order);
        &self.0[bend][direction]
    }
}

fn variant(wind: Wind, order: u32) -> (usize, usize) {
    let phase = wind.seconds * 7.0 + order as f32 * 2.4;
    let angle = wind.direction().to_angle() + 0.60 * phase.sin();
    let direction = (angle * (DIRECTIONS as f32 / TAU)).round() as i32;
    let bend = usize::from(wind.strength() * (0.78 + 0.22 * phase.cos()) > 0.27);
    (bend, direction.rem_euclid(DIRECTIONS as i32) as usize)
}

fn strip(angle: f32, bend: f32) -> Mesh {
    let along = Vec2::from_angle(angle);
    let across = along.perp();
    let mut positions = Vec::new();
    let mut colors = Vec::new();
    let mut uv = Vec::new();
    let mut indices = Vec::new();
    for (row, (height, half_width, tone)) in [
        (0.018, 0.018, 0.66),
        (0.085, 0.052, 0.88),
        (0.184, 0.056, 0.97),
        (HEIGHT, 0.038, 0.86),
    ]
    .into_iter()
    .enumerate()
    {
        let t = height / HEIGHT;
        for side in [-1.0_f32, 1.0] {
            let edge = along * (0.022 + bend * t * t + side * t * 0.018)
                + across * (t * t * 0.025 + side * half_width);
            positions.push([edge.x, height - side * t * 0.009, edge.y]);
            let tone = tone - f32::from(side < 0.0) * 0.04;
            colors.push([tone, tone * 0.97, tone * 0.88, 1.0]);
            uv.push([(side + 1.0) * 0.5, t]);
        }
        if row > 0 {
            let end = row as u32 * 2;
            indices.extend([end - 2, end - 1, end, end - 1, end + 1, end]);
        }
    }
    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, colors);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    mesh.insert_indices(Indices::U32(indices));
    mesh.compute_smooth_normals();
    mesh
}

pub(super) fn scale(depth: f32, screen_y: f32, fov: f32) -> f32 {
    let screen = screen_y / (2.0 * (fov * 0.5).tan());
    (SCREEN_HEIGHT * depth.max(0.0) / (HEIGHT * screen)).clamp(1.0, MAX_MAGNIFICATION)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rag_keeps_enough_screen_height_without_growing_infinitely() {
        let fov = std::f32::consts::FRAC_PI_4;
        assert_eq!(scale(4.0, 720.0, fov), 1.0);
        let scale = |depth| scale(depth, 720.0, fov);
        for depth in [35.0, 90.0, 120.0] {
            let pixels = HEIGHT * scale(depth) * 720.0 / (2.0 * depth * (fov * 0.5).tan());
            assert!(pixels >= 10.9, "{pixels} pixels at {depth} m");
        }
        assert_eq!(scale(1800.0), MAX_MAGNIFICATION);
    }

    #[test]
    fn wind_changes_rag_azimuth_bend_and_flutter() {
        let mut air = Wind {
            velocity: Vec2::X * 5.0,
            ..default()
        };
        let (bend, angle) = variant(air, 0);
        assert_eq!(bend, 1);
        air.velocity = -air.velocity;
        assert_eq!(variant(air, 0).1, (angle + DIRECTIONS / 2) % DIRECTIONS);
        air.seconds = 0.22;
        assert_ne!(variant(air, 0).1, (angle + DIRECTIONS / 2) % DIRECTIONS);
        air.velocity = Vec2::ZERO;
        assert_eq!(variant(air, 0).0, 0);
    }
}
