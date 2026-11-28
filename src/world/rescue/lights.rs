//! The helipad's lights: a ring of green studs set into its edge, an amber
//! beacon flashing at each corner, and a floodlight over the middle like the
//! Institute's roof pads have. They burn day and night and cast no shadows;
//! the night's lower exposure makes them glow.

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use super::super::WorldRoot;
use super::super::base::PENDANT_POWER;
use super::{PAD, PAD_SIDE};

/// Studs along each edge (a corner's beacon takes the first), and how far in
/// from the edge they sit.
const STUDS_PER_SIDE: usize = 8;
const INSET: f32 = 0.45;
/// A stud's and a beacon's radius and height over the slab.
const STUD: (f32, f32) = (0.14, 0.08);
const BEACON: (f32, f32) = (0.2, 0.22);
/// Emissive in physical units for the daytime exposure (EV 13): the studs as
/// bright as the guns' laser spot, the beacons' flash brighter still.
const STUD_GLOW: f32 = 20_000.0;
const BEACON_GLOW: f32 = 60_000.0;
const GREEN: LinearRgba = LinearRgba::rgb(0.1, 1.0, 0.25);
const AMBER: LinearRgba = LinearRgba::rgb(1.0, 0.45, 0.04);
/// Beacon flashes a second, and the share of each it stays lit.
const FLASH_RATE: f32 = 0.8;
const FLASH_ON: f32 = 0.3;
/// The floodlight's height over the pad: the helicopter rises through it.
const FLOOD_HEIGHT: f32 = 16.0;
const WARM: Color = Color::srgb(1.0, 0.90, 0.78);

/// The corner beacons' shared glow, switched as they flash.
#[derive(Resource)]
pub(in crate::world) struct Beacons(Handle<StandardMaterial>);

/// Where the lamps stand around the pad's edge: each corner first, then its side's studs.
fn edge_lamps() -> impl Iterator<Item = (Vec2, bool)> {
    let half = PAD_SIDE / 2.0 - INSET;
    let corners = [
        Vec2::new(-half, -half),
        Vec2::new(half, -half),
        Vec2::new(half, half),
        Vec2::new(-half, half),
    ];
    (0..4).flat_map(move |side| {
        let (from, to) = (corners[side], corners[(side + 1) % 4]);
        (0..STUDS_PER_SIDE).map(move |k| {
            let at = from.lerp(to, k as f32 / STUDS_PER_SIDE as f32);
            (PAD + at, k == 0)
        })
    })
}

fn lit(color: LinearRgba, glow: f32) -> StandardMaterial {
    StandardMaterial {
        base_color: Color::srgb(0.05, 0.05, 0.05),
        emissive: color * glow,
        perceptual_roughness: 0.3,
        ..default()
    }
}

/// Lays the lamps on the pad's slab, its top at `top`.
pub(super) fn spawn_pad_lights(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    top: f32,
) {
    let root = commands
        .spawn((
            WorldRoot,
            Name::new("Helipad lights"),
            Transform::IDENTITY,
            Visibility::default(),
        ))
        .id();
    let stud = (
        meshes.add(Cylinder::new(STUD.0, STUD.1)),
        materials.add(lit(GREEN, STUD_GLOW)),
    );
    let beacon_glow = materials.add(lit(AMBER, BEACON_GLOW));
    let beacon = (
        meshes.add(Cylinder::new(BEACON.0, BEACON.1)),
        beacon_glow.clone(),
    );
    for (at, corner) in edge_lamps() {
        let ((mesh, material), height) = if corner {
            (&beacon, BEACON.1)
        } else {
            (&stud, STUD.1)
        };
        commands.spawn((
            ChildOf(root),
            Mesh3d(mesh.clone()),
            MeshMaterial3d(material.clone()),
            Transform::from_xyz(at.x, top + height / 2.0, at.y),
            NotShadowCaster,
        ));
    }
    let reach = (PAD_SIDE / 2.0) * std::f32::consts::SQRT_2;
    commands.spawn((
        ChildOf(root),
        SpotLight {
            color: WARM,
            intensity: PENDANT_POWER * FLOOD_HEIGHT * FLOOD_HEIGHT,
            range: FLOOD_HEIGHT + 9.0,
            radius: 0.5,
            outer_angle: (reach / FLOOD_HEIGHT).atan(),
            inner_angle: 0.5,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(PAD.x, top + FLOOD_HEIGHT, PAD.y).looking_to(Vec3::NEG_Y, Vec3::Z),
    ));
    commands.insert_resource(Beacons(beacon_glow));
}

/// Whether the beacons are lit `seconds` into the game.
fn flashing(seconds: f32) -> bool {
    (seconds * FLASH_RATE).fract() < FLASH_ON
}

/// Flashes the corner beacons, touching their material only when they switch.
pub(in crate::world) fn flash_pad_beacons(
    time: Res<Time>,
    beacons: Option<Res<Beacons>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut was: Local<Option<bool>>,
) {
    let Some(beacons) = beacons else {
        return;
    };
    let on = flashing(time.elapsed_secs());
    if *was == Some(on) {
        return;
    }
    *was = Some(on);
    if let Some(mut glow) = materials.get_mut(&beacons.0) {
        glow.emissive = if on {
            AMBER * BEACON_GLOW
        } else {
            LinearRgba::BLACK
        };
    }
}

#[cfg(test)]
mod tests {
    use super::super::on_pad;
    use super::*;

    #[test]
    fn lamps_ring_the_pad_inside_its_edge_with_a_beacon_at_each_corner() {
        let lamps: Vec<_> = edge_lamps().collect();
        assert_eq!(lamps.len(), 4 * STUDS_PER_SIDE);
        assert_eq!(lamps.iter().filter(|(_, corner)| *corner).count(), 4);
        for (at, _) in &lamps {
            assert!(on_pad(*at), "{at}");
            let edge = PAD_SIDE / 2.0 - (*at - PAD).abs().max_element();
            assert!((edge - INSET).abs() < 0.001, "{at} sits off the ring");
        }
        let lit = (0..100).filter(|i| flashing(*i as f32 * 0.0125)).count();
        assert!((25..=35).contains(&lit), "lit {lit} of 100");
    }
}
