use std::f32::consts::PI;

use bevy::prelude::*;

use crate::assets;
use crate::assets::zone::ZoneProp;
use crate::world::dressing::{Look, Row};
use crate::world::terrain::BASE;
use crate::world::{Describe, Place, detail_range, range_scene_meshes};
use crate::zone::locker::Locker;

use super::{Collider, Pillar};

const SLAB: f32 = 0.03;
const WEST_WALL_INWARD: f32 = 1.415;
const PROP_LIGHT_INTENSITY: f32 = 6.4e6;
const POSTER_WIDTH: f32 = 5.25;
const POSTER_HEIGHT: f32 = 3.5;
/// The south wall's rib clears the sheet's face; the backing meets the wall.
const POSTER_AT: Vec3 = Vec3::new(-6.0, 2.28, -17.79);

struct Prop {
    model: &'static str,
    at: Vec3,
    yaw: f32,
    scale: f32,
    pillars: &'static [Pillar],
}

impl Prop {
    fn pose(&self) -> Transform {
        Transform::from_translation(self.at)
            .with_rotation(Quat::from_rotation_y(self.yaw))
            .with_scale(Vec3::splat(self.scale))
    }

    fn bundle(&self, server: &AssetServer) -> (WorldAssetRoot, Transform, Collider) {
        (
            WorldAssetRoot(server.load(GltfAssetLabel::Scene(0).from_asset(self.model))),
            self.pose(),
            Collider(self.pillars),
        )
    }

    fn spotlight(&self) -> (SpotLight, Transform) {
        let pose = self.pose();
        let target = pose.transform_point(Vec3::Y * 0.50);
        let lamp = target + Vec3::Y * 3.1 + pose.rotation * Vec3::Z * 1.95;
        (
            SpotLight {
                color: Color::srgb(1.0, 0.87, 0.71),
                intensity: PROP_LIGHT_INTENSITY,
                range: 5.8,
                inner_angle: 0.16,
                outer_angle: 0.34,
                ..default()
            },
            Transform::from_translation(lamp).looking_at(target, Vec3::Y),
        )
    }
}

const fn column(x: f32, z: f32, radius: f32, bottom: f32, top: f32) -> Pillar {
    Pillar {
        x,
        z,
        radius,
        bottom,
        top,
    }
}

// Coordinates are in the hangar frame; pillar dimensions are in model units.
const FURNITURE: &[Prop] = &[
    Prop {
        model: assets::HANGAR_WORKSHOP,
        at: Vec3::new(-10.98, SLAB, -8.65),
        yaw: WEST_WALL_INWARD,
        scale: 1.78,
        pillars: &[
            column(-0.23, 0.0, 0.17, 0.0, 0.52),
            column(0.0, 0.0, 0.20, 0.0, 0.52),
            column(0.23, 0.0, 0.17, 0.0, 0.52),
            column(-0.23, -0.13, 0.13, 0.73, 0.96),
            column(0.0, -0.13, 0.13, 0.73, 0.96),
            column(0.23, -0.13, 0.13, 0.73, 0.96),
        ],
    },
    Prop {
        model: assets::HANGAR_REPAIR_STAND,
        at: Vec3::new(-8.8, SLAB, -7.3),
        yaw: PI,
        scale: 1.40,
        pillars: &[
            column(-0.24, 0.0, 0.21, 0.0, 0.22),
            column(0.16, 0.0, 0.24, 0.0, 0.34),
            column(0.22, 0.0, 0.12, 0.22, 0.63),
            column(0.36, 0.0, 0.10, 0.60, 0.97),
        ],
    },
    Prop {
        model: assets::HANGAR_MAP_BOARD,
        at: Vec3::new(-4.9, 0.037, 3.8),
        yaw: 1.95,
        scale: 1.95,
        pillars: &[
            column(-0.34, -0.06, 0.09, 0.0, 0.70),
            column(0.34, -0.06, 0.09, 0.0, 0.70),
            column(-0.34, 0.07, 0.14, 0.34, 0.96),
            column(0.0, 0.07, 0.18, 0.34, 0.96),
            column(0.34, 0.07, 0.14, 0.34, 0.96),
        ],
    },
    Prop {
        model: assets::HANGAR_LAB,
        at: Vec3::new(10.95, SLAB, -8.6),
        yaw: -WEST_WALL_INWARD,
        scale: 1.82,
        pillars: &[
            column(-0.26, 0.0, 0.22, 0.0, 0.57),
            column(0.0, 0.0, 0.23, 0.0, 0.57),
            column(0.26, 0.0, 0.22, 0.0, 0.57),
            column(0.29, -0.07, 0.12, 0.51, 0.86),
        ],
    },
    Prop {
        model: assets::HANGAR_TABLE,
        at: Vec3::new(9.9, SLAB, -5.45),
        yaw: -0.17,
        scale: 1.81,
        pillars: &[
            column(0.0, -0.28, 0.21, 0.38, 0.51),
            column(0.0, 0.0, 0.22, 0.38, 0.51),
            column(0.0, 0.28, 0.21, 0.38, 0.51),
            column(-0.16, -0.39, 0.075, 0.0, 0.40),
            column(0.16, -0.39, 0.075, 0.0, 0.40),
            column(-0.16, 0.39, 0.075, 0.0, 0.40),
            column(0.16, 0.39, 0.075, 0.0, 0.40),
        ],
    },
    Prop {
        model: assets::HANGAR_TOILET,
        at: Vec3::new(9.7, SLAB, -16.85),
        yaw: -0.10,
        scale: 0.94,
        pillars: &[
            column(0.0, 0.19, 0.24, 0.0, 0.51),
            column(0.0, -0.10, 0.23, 0.0, 0.58),
            column(0.0, -0.27, 0.18, 0.42, 0.97),
        ],
    },
];

const TOOL_RACK: Prop = Prop {
    model: assets::HANGAR_TOOLS,
    at: Vec3::new(-12.305, 1.02, -11.205),
    yaw: WEST_WALL_INWARD,
    scale: 1.10,
    pillars: &[
        column(-0.41, -0.05, 0.12, -0.04, 0.95),
        column(-0.21, -0.05, 0.12, -0.04, 0.95),
        column(0.0, -0.05, 0.12, -0.04, 0.95),
        column(0.21, -0.05, 0.12, -0.04, 0.95),
        column(0.41, -0.05, 0.12, -0.04, 0.95),
    ],
};

/// The stash locker stands against the south wall facing the hall, just west of
/// the field-notes poster, so the briefing and the place to leave things are
/// one spot. It is past the west row's walkway line, clear of the central
/// aisle, the parked car's route and the tables. Hangar frame.
const LOCKER_AT: Vec3 = Vec3::new(-9.6, SLAB, -17.4);
const LOCKER_YAW: f32 = 0.0;
const LOCKER_SIZE: Vec3 = Vec3::new(1.0, 1.8, 0.5);
/// Three posts across the locker's width, in its own frame.
const LOCKER_PILLARS: &[Pillar] = &[
    column(-0.32, 0.0, 0.26, 0.0, 1.8),
    column(0.0, 0.0, 0.26, 0.0, 1.8),
    column(0.32, 0.0, 0.26, 0.0, 1.8),
];

fn locker_pose() -> Transform {
    Transform::from_translation(LOCKER_AT).with_rotation(Quat::from_rotation_y(LOCKER_YAW))
}

/// PLACEHOLDER until the Tripo locker lands (`todo-tripo3d.md`): a plain
/// steel cabinet of cuboids, double doors on the face that points into the hall.
fn spawn_locker(
    interior: &mut ChildSpawnerCommands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    // Light enamel and dark pulls keep the door hardware legible under the hangar lamps.
    let enamel = materials.add(StandardMaterial {
        base_color: Color::srgb(0.74, 0.77, 0.65),
        metallic: 0.0,
        perceptual_roughness: 0.58,
        ..default()
    });
    let dark = materials.add(StandardMaterial {
        base_color: Color::srgb(0.08, 0.08, 0.07),
        perceptual_roughness: 0.8,
        ..default()
    });
    let body = meshes.add(Cuboid::new(LOCKER_SIZE.x, LOCKER_SIZE.y, LOCKER_SIZE.z));
    let seam = meshes.add(Cuboid::new(0.022, LOCKER_SIZE.y - 0.1, 0.012));
    let handle = meshes.add(Cuboid::new(0.055, 0.27, 0.065));
    let front = LOCKER_SIZE.z / 2.0 + 0.006;
    interior
        .spawn((
            Locker,
            Name::new(crate::ui::text::LOCKER.title),
            Describe {
                place: Place::Locker,
                radius: 0.8,
                height: LOCKER_SIZE.y,
            },
            Collider(LOCKER_PILLARS),
            locker_pose(),
            Visibility::default(),
        ))
        .with_children(|locker| {
            locker.spawn((
                Mesh3d(body),
                MeshMaterial3d(enamel),
                Transform::from_xyz(0.0, LOCKER_SIZE.y / 2.0, 0.0),
            ));
            locker.spawn((
                Mesh3d(seam),
                MeshMaterial3d(dark.clone()),
                Transform::from_xyz(0.0, LOCKER_SIZE.y / 2.0, front),
            ));
            for side in [-1.0, 1.0] {
                locker.spawn((
                    Mesh3d(handle.clone()),
                    MeshMaterial3d(dark.clone()),
                    Transform::from_xyz(side * 0.10, 0.95, front + 0.03),
                ));
            }
        });
}

/// One loose prop at `x`, `z` in the hangar frame (the hall stands unturned on
/// its pad), `rise` above the floor under it.
const fn loose(prop: ZoneProp, x: f32, z: f32, rise: f32, yaw: f32) -> Row {
    Row::new(Look::Prop(prop), BASE.0 + x, BASE.1 + z, rise, yaw, 1.0)
}

/// The lab table's plank top in its model's units, measured from
/// `assets/models/props/medium/table.glb` under the two props that stand on
/// it: the plank surface lies at y 0.4999-0.5004 (the raised rim at the
/// table's middle reaches 0.5067). Its collision pillars stop at 0.51, a
/// few millimetres above the planks.
const TABLE_MODEL_TOP: f32 = 0.50;

/// The height of the lab table's top above the terrain pad the hall stands
/// on (not above the rendered floor plate) in meters: the table's own `SLAB`
/// lift and the planks at the table's 1.81 scale. A loose row's `rise` is
/// measured from the ground under it, so the table's lift is part of it;
/// reading the height from the pillars alone left both props sunk in the
/// top.
const TABLE_TOP: f32 = SLAB + TABLE_MODEL_TOP * 1.81;

/// The loose props of the hangar floor, its table and the west yard, which
/// the stalker takes with R and throws with J like a Zone prop
/// (`dressing::LOOSE_FIRST` ids). APPEND ONLY: a save holds an entry by its
/// index. Models are the Zone's own (`ZoneProp`, no new asset): small are the
/// boots, gas masks, ceramic and ampoule props; the two big ones, a lead
/// canister and boards, need a helper and stand solid (`loose_pillars`).
/// Budget: 24 small and 4 big, each one mesh instance and nothing per frame
/// at rest. They keep clear of the central aisle (x -2 to 7), the parked
/// car's route out, the carrier's bay and the stash locker's front, and in
/// the yard of the driveway, the pad and the parked machines; the layout
/// tests hold them to it.
pub(crate) const LOOSE_PROPS: &[Row] = &[
    // The west floor, between the artifact tables and the wall.
    loose(ZoneProp::Boot, -12.2, -3.2, 0.0, 0.8),
    loose(ZoneProp::BootPair, -11.0, -1.0, 0.0, 2.2),
    loose(ZoneProp::GasMask, -12.5, 1.6, 0.0, -0.6),
    loose(ZoneProp::CeramicContainer, -10.6, 3.2, 0.0, 0.0),
    loose(ZoneProp::AmpouleBundle, -12.0, 5.2, 0.0, 1.1),
    loose(ZoneProp::Boot, -10.2, 7.0, 0.0, -2.0),
    loose(ZoneProp::GasMask, -12.6, 9.0, 0.0, 2.7),
    loose(ZoneProp::BootPair, -10.8, 10.4, 0.0, 0.4),
    loose(ZoneProp::LeadCanister, -13.0, -0.4, 0.0, 0.0),
    loose(ZoneProp::PapersAndBoards, -12.9, 7.4, 0.0, 0.2),
    // Between the artifact tables, west and east.
    loose(ZoneProp::AmpouleBundle, -7.35, -3.0, 0.0, 0.5),
    loose(ZoneProp::CeramicContainer, -7.35, 5.0, 0.0, 1.7),
    loose(ZoneProp::Boot, 13.0, 5.0, 0.0, 3.0),
    loose(ZoneProp::GasMask, 13.0, 9.0, 0.0, -1.4),
    // Along the back wall and beside the walkway.
    loose(ZoneProp::BootPair, -3.4, -15.2, 0.0, 0.9),
    loose(ZoneProp::Boot, 9.0, -13.0, 0.0, -0.3),
    loose(ZoneProp::CeramicContainer, -3.2, -6.0, 0.0, 2.4),
    loose(ZoneProp::AmpouleBundle, -3.2, -1.0, 0.0, -1.0),
    // On the lab table.
    loose(ZoneProp::AmpouleBundle, 9.85, -5.15, TABLE_TOP, 0.3),
    loose(ZoneProp::GasMask, 9.95, -5.75, TABLE_TOP, -0.8),
    // The yard west of the hangar.
    loose(ZoneProp::Boot, -20.5, -6.5, 0.0, 1.3),
    loose(ZoneProp::GasMask, -22.5, -3.0, 0.0, -2.2),
    loose(ZoneProp::AmpouleBundle, -20.2, -0.5, 0.0, 0.6),
    loose(ZoneProp::BootPair, -23.0, 2.5, 0.0, 2.0),
    loose(ZoneProp::CeramicContainer, -20.8, 5.5, 0.0, 0.0),
    loose(ZoneProp::Boot, -22.6, 8.0, 0.0, -0.9),
    loose(ZoneProp::LeadCanister, -21.5, -9.0, 0.0, 0.0),
    loose(ZoneProp::PapersAndBoards, -20.0, 10.5, 0.0, 1.0),
];

/// What a big loose prop stands on, in its own frame and meters: a post for
/// the canister, a low slab for the boards. The small ones are stepped
/// through, as the Zone's are.
pub(crate) const fn loose_pillars(prop: ZoneProp) -> Option<&'static [Pillar]> {
    const CANISTER: &[Pillar] = &[column(0.0, 0.0, 0.18, 0.0, 0.55)];
    const BOARDS: &[Pillar] = &[column(0.0, 0.0, 0.35, 0.0, 0.08)];
    match prop {
        ZoneProp::LeadCanister => Some(CANISTER),
        ZoneProp::PapersAndBoards => Some(BOARDS),
        _ => None,
    }
}

pub(super) fn spawn_hangar_props(
    commands: &mut Commands,
    hall: Entity,
    server: &AssetServer,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
) {
    // The supplied tools are loose meshes; a backing secures them to the wall.
    let panel = meshes.add(Cuboid::new(1.07, 0.99, 0.065));
    let backing = materials.add(StandardMaterial {
        base_color: Color::srgb(0.22, 0.19, 0.15),
        perceptual_roughness: 0.90,
        ..default()
    });
    let poster = meshes.add(Rectangle::new(POSTER_WIDTH, POSTER_HEIGHT));
    let poster_back = meshes.add(Cuboid::new(POSTER_WIDTH + 0.08, POSTER_HEIGHT + 0.08, 0.25));
    let paper = materials.add(StandardMaterial {
        base_color_texture: Some(assets::load_hangar_poster(server)),
        perceptual_roughness: 0.96,
        ..default()
    });
    commands.entity(hall).with_children(|interior| {
        for prop in FURNITURE {
            interior
                .spawn((prop.bundle(server), detail_range(75.0, 15.0)))
                .observe(range_scene_meshes);
        }
        interior
            .spawn((TOOL_RACK.bundle(server), detail_range(75.0, 15.0)))
            .observe(range_scene_meshes)
            .with_child((
                Mesh3d(panel),
                MeshMaterial3d(backing.clone()),
                Transform::from_xyz(0.0, 0.455, -0.052),
            ));
        spawn_locker(interior, meshes, materials);
        for prop in FURNITURE.iter().chain([&TOOL_RACK]) {
            interior.spawn(prop.spotlight());
        }
        interior.spawn((
            Name::new(
                crate::ui::text::ANOMALY_POSTER
                    .lines()
                    .next()
                    .expect("the poster has a title"),
            ),
            Mesh3d(poster),
            MeshMaterial3d(paper),
            Transform::from_translation(POSTER_AT),
        ));
        interior.spawn((
            Mesh3d(poster_back),
            MeshMaterial3d(backing),
            Transform::from_translation(POSTER_AT - Vec3::Z * 0.13),
        ));
        interior.spawn(poster_lamp());
    });
}

/// The warm lamp before the poster, aimed at its middle. Its wide cone lights
/// the whole sheet and reaches the stash locker beside it.
fn poster_lamp() -> (SpotLight, Transform) {
    let lamp = POSTER_AT + Vec3::new(0.0, 1.1, 3.8);
    (
        SpotLight {
            color: Color::srgb(1.0, 0.87, 0.71),
            intensity: PROP_LIGHT_INTENSITY,
            range: 8.0,
            inner_angle: 0.7,
            outer_angle: 1.1,
            ..default()
        },
        Transform::from_translation(lamp).looking_at(POSTER_AT, Vec3::Y),
    )
}

#[cfg(test)]
pub(super) fn colliders() -> impl Iterator<Item = (Collider, GlobalTransform)> {
    FURNITURE
        .iter()
        .chain([&TOOL_RACK])
        .map(|prop| (Collider(prop.pillars), prop.pose().into()))
        .chain([(Collider(LOCKER_PILLARS), locker_pose().into())])
        .chain(LOOSE_PROPS.iter().filter_map(|row| {
            let Look::Prop(prop) = row.look else {
                return None;
            };
            let at = row.at - Vec2::from(BASE);
            Some((
                Collider(loose_pillars(prop)?),
                Transform::from_xyz(at.x, SLAB, at.y)
                    .with_rotation(Quat::from_rotation_y(row.yaw))
                    .into(),
            ))
        }))
}

/// Where a stalker stands to use the locker: 1 m in front of its middle.
#[cfg(test)]
pub(super) fn locker_front() -> Vec2 {
    locker_pose().transform_point(Vec3::Z).xz()
}

#[cfg(test)]
mod tests {
    use bevy::asset::{AssetPlugin, RenderAssetUsages};
    use bevy::ecs::system::RunSystemOnce;
    use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
    use bevy::mesh::VertexAttributeValues;
    use bevy::render::render_resource::TextureFormat;
    use bevy::world_serialization::WorldAsset;

    use super::*;
    use crate::world::{Body, PILLARS, posed_pillars};

    #[test]
    fn the_floor_shader_collects_oil_under_the_repair_stand() {
        let shader = include_str!("../../../assets/shaders/cutaway.wesl");
        let stand = FURNITURE
            .iter()
            .find(|prop| prop.model == assets::HANGAR_REPAIR_STAND)
            .expect("the hall has a repair stand");
        assert_eq!(
            crate::surface::shader_numbers(shader, "REPAIR_STAND"),
            [stand.at.x, stand.at.z]
        );
    }

    #[test]
    fn anomaly_poster_is_a_readable_wall_prop_with_a_clear_approach() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<WorldAsset>()
            .init_asset::<Image>()
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>();
        let hall = app
            .world_mut()
            .spawn((Transform::IDENTITY, Visibility::default()))
            .id();
        app.world_mut()
            .run_system_once(
                move |mut commands: Commands,
                      server: Res<AssetServer>,
                      mut meshes: ResMut<Assets<Mesh>>,
                      mut materials: ResMut<Assets<StandardMaterial>>| {
                    spawn_hangar_props(&mut commands, hall, &server, &mut meshes, &mut materials);
                },
            )
            .expect("spawn the actual hangar props");

        let title = crate::ui::text::ANOMALY_POSTER.lines().next().unwrap();
        let world = app.world_mut();
        let posters: Vec<_> = world
            .query::<(
                Entity,
                &Name,
                &Mesh3d,
                &MeshMaterial3d<StandardMaterial>,
                &Transform,
                &ChildOf,
            )>()
            .iter(world)
            .filter(|(_, name, _, _, _, _)| name.as_str() == title)
            .map(|(entity, _, mesh, paint, pose, parent)| {
                (
                    entity,
                    mesh.0.clone(),
                    paint.0.clone(),
                    *pose,
                    parent.parent(),
                )
            })
            .collect();
        assert_eq!(
            posters.len(),
            1,
            "one physical poster belongs in the hangar"
        );
        let (entity, mesh, paint, pose, parent) = &posters[0];
        assert_eq!(*parent, hall);
        assert!(world.get::<Node>(*entity).is_none());
        assert!(world.get::<Camera>(*entity).is_none());
        assert!(world.get::<Collider>(*entity).is_none());
        assert!(world.get::<crate::world::Describe>(*entity).is_none());

        let material = world
            .resource::<Assets<StandardMaterial>>()
            .get(paint)
            .unwrap();
        assert!(!material.unlit, "the paper must receive the hangar's light");
        let image = material
            .base_color_texture
            .as_ref()
            .expect("the poster has a baked image");
        let server = world.resource::<AssetServer>();
        let path = server
            .get_path(image.id())
            .expect("image has an asset path");
        assert_eq!(
            path.path(),
            std::path::Path::new("textures/hangar/anomaly_signatures.jpg")
        );
        assert!(std::path::Path::new("assets").join(path.path()).is_file());

        let mesh = world.resource::<Assets<Mesh>>().get(mesh).unwrap();
        let Some(VertexAttributeValues::Float32x3(vertices)) =
            mesh.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("poster needs a position for each corner");
        };
        let Some(VertexAttributeValues::Float32x3(normals)) =
            mesh.attribute(Mesh::ATTRIBUTE_NORMAL)
        else {
            panic!("poster needs a front face");
        };
        let Some(VertexAttributeValues::Float32x2(uvs)) = mesh.attribute(Mesh::ATTRIBUTE_UV_0)
        else {
            panic!("poster needs image coordinates");
        };
        assert_eq!(vertices.len(), 4);
        assert_eq!(vertices.len(), uvs.len());
        for (vertex, uv) in vertices.iter().zip(uvs) {
            assert!(
                (vertex[1] > 0.0 && uv[1] < 0.01) || (vertex[1] < 0.0 && uv[1] > 0.99),
                "the printed page must be upright"
            );
        }
        assert!(
            normals
                .iter()
                .all(|normal| (pose.rotation * Vec3::from_array(*normal)).z > 0.99),
            "the printed face must point into the hangar"
        );
        let corners: Vec<_> = vertices
            .iter()
            .map(|vertex| pose.transform_point(Vec3::from_array(*vertex)))
            .collect();
        let min = corners.iter().copied().reduce(Vec3::min).unwrap();
        let max = corners.iter().copied().reduce(Vec3::max).unwrap();
        assert!(max.x - min.x >= 4.0 && max.y - min.y >= 2.5);
        assert!(min.x >= -11.0 && max.x <= -2.0);
        assert!(min.y >= 0.5 && max.y < 6.5);
        assert!(min.z > -18.2 && max.z < -17.7);

        let wall = Collider(super::super::WALLS.as_slice());
        let wall_pose = GlobalTransform::IDENTITY;
        let body = Body {
            radius: 0.35,
            height: 1.8,
        };
        for step in 0..=50 {
            let x = min.x + (max.x - min.x) * step as f32 / 50.0;
            let at = Vec2::new(x, min.z);
            assert_ne!(
                PILLARS.push_out(at, 0.0, body, wall.posed(&wall_pose)),
                at,
                "the poster must stay within the existing wall's collision"
            );
        }

        let fixtures: Vec<_> = [(wall, wall_pose)]
            .into_iter()
            .chain(colliders())
            .chain(super::super::artifacts::colliders())
            .collect();
        let obstacles = || fixtures.iter().map(|(collider, pose)| (collider, pose));
        let reading_x = (min.x + max.x) * 0.5;
        for step in 0..=40 {
            let x = -1.0 + (reading_x + 1.0) * step as f32 / 40.0;
            let at = Vec2::new(x, -15.0);
            assert_eq!(
                PILLARS.push_out(at, 0.0, body, posed_pillars(obstacles())),
                at
            );
        }
        for step in 0..=18 {
            let at = Vec2::new(reading_x, -15.0 - step as f32 * 0.1);
            assert_eq!(
                PILLARS.push_out(at, 0.0, body, posed_pillars(obstacles())),
                at
            );
        }
    }

    /// The poster's ten rows as (kind, name, look, sound, behaviour).
    fn poster_rows() -> Vec<[&'static str; 5]> {
        crate::ui::text::ANOMALY_POSTER
            .lines()
            .filter_map(|line| {
                let fields: Vec<_> = line.split('|').collect();
                <[&str; 5]>::try_from(fields).ok()
            })
            .collect()
    }

    /// Whether `sound` gives `radius` as a whole number of metres from the
    /// anomaly's edge: the digits right before the phrase, read as one token,
    /// so an 18 m never passes for an 8 m.
    fn quotes_edge_radius(sound: &str, radius: f32) -> bool {
        let digits = format!("{radius:.0}");
        sound.match_indices(" m from its edge").any(|(at, _)| {
            sound[..at]
                .split(|c: char| !c.is_ascii_digit())
                .next_back()
                .is_some_and(|token| token == digits)
        })
    }

    /// Whether `kind`'s tell can be hidden at all, read from the predicate the
    /// Zone really uses: a kind is pale when `tells::shows_tell` shows nothing
    /// on some row of it.
    fn pale(kind: crate::zone::AnomalyKind) -> bool {
        (0..=u16::MAX).any(|index| !crate::zone::shows_tell(kind, index))
    }

    #[test]
    fn anomaly_poster_table_covers_every_kind_once_with_all_three_tells() {
        let rows: Vec<_> = crate::ui::text::ANOMALY_POSTER
            .lines()
            .map(|line| line.split('|').collect::<Vec<_>>())
            .filter(|fields| fields.len() == 5)
            .collect();
        assert_eq!(rows.len(), crate::zone::AnomalyKind::ALL.len());
        for kind in crate::zone::AnomalyKind::ALL {
            let tag = format!("{kind:?}");
            let matches: Vec<_> = rows.iter().filter(|fields| fields[0] == tag).collect();
            assert_eq!(matches.len(), 1, "missing or duplicated {kind:?}");
            assert!(
                matches[0][1..].iter().all(|field| !field.trim().is_empty()),
                "{kind:?} needs a name, look, sound and behaviour"
            );
        }
    }

    /// The poster names the hush `zone::senses::hush` really makes: every
    /// kind's insects radius, from its edge, with the birds added for the
    /// grinder, the bald and a bolt, and the insects' Zone-only home in the
    /// subtitle. A hush that outlives the moment it starts is not worded as
    /// that moment's own.
    #[test]
    fn anomaly_poster_hush_lines_quote_the_code() {
        use crate::zone::AnomalyKind;
        use crate::zone::senses::{Stir, hush};

        let poster = crate::ui::text::ANOMALY_POSTER;
        assert!(
            poster.contains("BIRDS AND INSECTS HUSH NEAR AN ANOMALY")
                && poster.contains("INSECTS IN THE ZONE ONLY"),
            "the poster must say which stems hush, and that the insects are the Zone's"
        );
        for kind in AnomalyKind::ALL {
            let stir = match kind {
                AnomalyKind::Lightning => Stir::Warning { left: 1.0 },
                AnomalyKind::MerryGhost => Stir::Active,
                _ => Stir::Armed,
            };
            let hush = hush(kind, stir);
            let row = poster_rows()
                .into_iter()
                .find(|fields| fields[0] == format!("{kind:?}"))
                .expect("every kind has a poster row");
            let sound = row[3].to_lowercase();
            assert!(
                quotes_edge_radius(&sound, hush.insects),
                "{kind:?}'s sound must give the insects' {:.0} m hush, got {sound:?}",
                hush.insects
            );
            if hush.birds > 0.0 {
                assert!(
                    sound.contains("both hush"),
                    "{kind:?} hushes the birds too; its sound must say both, got {sound:?}"
                );
            } else {
                assert!(
                    sound.contains("insects hush") && !sound.contains("both"),
                    "{kind:?} hushes only the insects; its sound must say so, got {sound:?}"
                );
            }
        }
        // The grinder hushes on while it settles, and a bolt's 30 m covers
        // its 1.5 s warning and the 5 s after it strikes.
        let sound = |kind: AnomalyKind| {
            poster_rows()
                .into_iter()
                .find(|fields| fields[0] == format!("{kind:?}"))
                .expect("every kind has a poster row")[3]
                .to_lowercase()
        };
        assert_eq!(
            hush(AnomalyKind::MeatGrinder, Stir::Fed { ago: 1.0 }),
            hush(AnomalyKind::MeatGrinder, Stir::Armed),
            "the grinder hushes the same while it settles"
        );
        assert!(
            !sound(AnomalyKind::MeatGrinder).contains("when armed"),
            "the grinder hushes on while it settles, so its sound must not gate the hush on being armed"
        );
        assert_eq!(
            hush(AnomalyKind::Lightning, Stir::Warning { left: 1.0 }),
            hush(AnomalyKind::Lightning, Stir::Struck { ago: 1.0 }),
            "a bolt hushes before and after it strikes"
        );
        assert!(
            sound(AnomalyKind::Lightning).contains("around each strike"),
            "a bolt hushes before and after it strikes, so its sound must say around each strike"
        );
    }

    /// A kind is hedged on the poster ("Some") exactly when
    /// `tells::shows_tell` can hide its tell: two rows in three of the pale
    /// kinds show no look at all, while the forces and the jelly always show
    /// theirs.
    #[test]
    fn anomaly_poster_says_no_more_than_the_eye_is_shown() {
        use crate::zone::AnomalyKind;

        for kind in AnomalyKind::ALL {
            let row = poster_rows()
                .into_iter()
                .find(|fields| fields[0] == format!("{kind:?}"))
                .expect("every kind has a poster row");
            let look = row[2];
            if pale(kind) {
                assert!(
                    look.starts_with("Some "),
                    "{kind:?} can hide its tell; its look must say so, got {look:?}"
                );
            } else {
                assert!(
                    !look.contains("Some "),
                    "{kind:?} always shows its tell; its look must not hedge, got {look:?}"
                );
            }
        }
    }

    #[test]
    fn anomaly_poster_texture_loads_and_tracks_the_compiled_copy() {
        let image = std::fs::read(
            std::path::Path::new("assets").join(crate::assets::HANGAR_ANOMALY_POSTER),
        )
        .expect("baked poster texture");
        let decoded = Image::from_buffer(
            &image,
            ImageType::Extension("jpg"),
            CompressedImageFormats::NONE,
            true,
            ImageSampler::default(),
            RenderAssetUsages::default(),
        )
        .expect("Bevy must decode the poster");
        assert!(decoded.width() >= 2048 && decoded.height() >= 1400);
        assert_eq!(
            decoded.texture_descriptor.format,
            TextureFormat::Rgba8UnormSrgb
        );
        assert!(image.starts_with(&[0xff, 0xd8, 0xff, 0xe0]));
        let offset = 4 + usize::from(u16::from_be_bytes([image[4], image[5]]));
        assert_eq!(
            image.get(offset..offset + 2),
            Some(&[0xff, 0xfe][..]),
            "poster texture lacks its copy fingerprint; rebake it"
        );
        let length = usize::from(u16::from_be_bytes([image[offset + 2], image[offset + 3]]));
        let comment = image
            .get(offset + 4..offset + 2 + length)
            .expect("complete JPEG comment");
        let hash = crate::ui::text::ANOMALY_POSTER
            .bytes()
            .fold(0xcbf29ce484222325_u64, |hash, byte| {
                (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
            });
        assert_eq!(
            comment,
            format!("ANOMALY_POSTER_FNV1A64={hash:016x}").as_bytes(),
            "poster copy changed; rebake its image"
        );
    }

    /// The locker body's footprint at `pose`, as (min, max) in the hall's
    /// plane; the yaw is a multiple of a quarter turn, so it is a plain rectangle.
    fn body_rect(pose: &Transform) -> (Vec2, Vec2) {
        let corners = [-1.0, 1.0].into_iter().flat_map(|sx| {
            [-1.0, 1.0].into_iter().map(move |sz| {
                pose.transform_point(Vec3::new(
                    sx * LOCKER_SIZE.x / 2.0,
                    0.0,
                    sz * LOCKER_SIZE.z / 2.0,
                ))
                .xz()
            })
        });
        corners.fold((Vec2::MAX, Vec2::MIN), |(lo, hi), c| (lo.min(c), hi.max(c)))
    }

    /// Whether the locker body at `pose` overlaps an artifact table's square
    /// top (the tables are `radius` wide each way from their centre).
    fn overlaps_a_table(pose: &Transform) -> bool {
        let (lo, hi) = body_rect(pose);
        super::super::artifacts::colliders().any(|(collider, table)| {
            let at = table.translation().xz();
            let half = collider.0[0].radius;
            lo.x < at.x + half && hi.x > at.x - half && lo.y < at.y + half && hi.y > at.y - half
        })
    }

    /// The pillar circles (centre, radius) of every collider but the locker's:
    /// the props, the tables and the hall's walls.
    fn other_circles() -> Vec<(Vec2, f32)> {
        colliders()
            .take(FURNITURE.len() + 1)
            .chain(super::super::artifacts::colliders())
            .chain([(
                Collider(super::super::WALLS.as_slice()),
                GlobalTransform::IDENTITY,
            )])
            .flat_map(|(collider, pose)| {
                collider
                    .0
                    .iter()
                    .map(|pillar| {
                        let at = pose.transform_point(Vec3::new(pillar.x, 0.0, pillar.z));
                        (at.xz(), pillar.radius)
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    fn post_circles(pose: &Transform) -> Vec<(Vec2, f32)> {
        LOCKER_PILLARS
            .iter()
            .map(|pillar| {
                let at = pose.transform_point(Vec3::new(pillar.x, 0.0, pillar.z));
                (at.xz(), pillar.radius)
            })
            .collect()
    }

    /// Whether a post of a locker at `pose` meets a prop, table or wall pillar.
    fn posts_meet_something(pose: &Transform) -> bool {
        let others = other_circles();
        post_circles(pose).into_iter().any(|(post, radius)| {
            others
                .iter()
                .any(|&(at, other)| post.distance(at) <= radius + other)
        })
    }

    #[test]
    // The locker's posts overlap no prop, table or wall pillar and its body no
    // table top; the check can fail (a locker on the first table or in the
    // south wall fails it), and the stalker can stand in front of it, within
    // F's reach.
    fn the_stash_locker_overlaps_no_table_or_prop_and_can_be_reached() {
        let pose = locker_pose();
        assert!(!posts_meet_something(&pose));
        assert!(!overlaps_a_table(&pose));
        let (_, first_table) = super::super::artifacts::colliders()
            .next()
            .expect("the showcase has a table");
        let on_a_table =
            Transform::from_translation(first_table.translation()).with_rotation(pose.rotation);
        assert!(overlaps_a_table(&on_a_table), "the check sees a table");
        let in_the_wall =
            Transform::from_xyz(LOCKER_AT.x, LOCKER_AT.y, -18.0).with_rotation(pose.rotation);
        assert!(posts_meet_something(&in_the_wall), "meets the wall");
        let front = locker_front();
        let body = Body {
            radius: 0.35,
            height: 1.8,
        };
        let fixtures: Vec<_> = colliders()
            .take(FURNITURE.len() + 1)
            .chain(super::super::artifacts::colliders())
            .collect();
        let obstacles = fixtures.iter().map(|(collider, pose)| (collider, pose));
        assert_eq!(
            PILLARS.push_out(front, 0.0, body, posed_pillars(obstacles)),
            front
        );
        assert!(front.distance(pose.translation.xz()) <= crate::zone::locker::REACH);
    }

    #[test]
    // The briefing and the place to leave things are one spot: the locker
    // stands against the south wall, facing the hall, a short step west of the
    // poster, past the west row's walkway line (x = -5.4 in
    // `shaders/cutaway.wesl`), so the central aisle stays clear.
    fn the_stash_locker_stands_by_the_poster_clear_of_the_aisle() {
        let pose = locker_pose();
        let (lo, hi) = body_rect(&pose);
        let poster_west_edge = POSTER_AT.x - POSTER_WIDTH / 2.0;
        let gap = poster_west_edge - hi.x;
        assert!((0.2..=1.0).contains(&gap), "{gap} m from the poster");
        assert!(
            (0.0..0.5).contains(&(lo.y - POSTER_AT.z)),
            "the back is against the south wall"
        );
        assert!((pose.rotation * Vec3::Z).z > 0.99, "it faces the hall");
        assert!(hi.x < -6.0, "west of the aisle and its walkway line");
    }

    #[test]
    // The poster's warm lamp still reaches the locker's face (its left and
    // right edges and its middle, at hand height): in range and well inside
    // the cone, as Bevy shapes it between the inner and outer angles.
    fn the_poster_lamp_reaches_the_locker_face() {
        let (lamp, at) = poster_lamp();
        let pose = locker_pose();
        for x in [-0.5, 0.0, 0.5] {
            let face = pose.transform_point(Vec3::new(x, 0.9, LOCKER_SIZE.z / 2.0));
            let to_face = face - at.translation;
            assert!(to_face.length() < lamp.range * 0.8, "x {x}: out of range");
            let angle = Vec3::from(at.forward()).angle_between(to_face);
            let (inner, outer) = (lamp.inner_angle.cos(), lamp.outer_angle.cos());
            let cone = ((angle.cos() - outer) / (inner - outer)).clamp(0.0, 1.0);
            assert!(cone.powi(2) > 0.3, "x {x}: {angle} rad off the axis");
        }
    }

    #[test]
    fn table_blocks_walking_but_leaves_the_space_between_its_legs_open() {
        let table = FURNITURE
            .iter()
            .find(|prop| prop.model == assets::HANGAR_TABLE)
            .expect("the hangar has a table");
        let pose = table.pose();
        let collider = Collider(table.pillars);
        let transform = GlobalTransform::from(pose);
        let push = |at, height| {
            PILLARS.push_out(
                at,
                0.0,
                Body {
                    radius: 0.35,
                    height,
                },
                collider.posed(&transform),
            )
        };
        let center = pose.translation.xz();
        assert_ne!(push(center, 1.8), center);
        assert_eq!(push(center, 0.5), center);
        let leg = pose.transform_point(Vec3::new(0.16, 0.0, 0.39)).xz();
        assert_ne!(push(leg, 0.5), leg);
    }

    /// Where a loose prop stands in the hangar frame.
    fn hall_at(row: &Row) -> Vec2 {
        row.at - Vec2::from(BASE)
    }

    /// The yard's props lie west of the hangar's outer wall (x -16.9).
    fn in_yard(row: &Row) -> bool {
        hall_at(row).x < -17.0
    }

    fn prop_of(row: &Row) -> ZoneProp {
        let Look::Prop(prop) = row.look else {
            panic!("a loose prop is a Zone prop");
        };
        prop
    }

    /// Every pillar circle (centre, radius in meters) of the hall's fixed
    /// furniture, rack, locker and the artifact tables.
    fn fixture_circles() -> Vec<(Vec2, f32)> {
        colliders()
            .take(FURNITURE.len() + 2)
            .chain(super::super::artifacts::colliders())
            .flat_map(|(collider, pose)| {
                let (scale, _, _) = pose.to_scale_rotation_translation();
                collider
                    .0
                    .iter()
                    .map(|pillar| {
                        let at = pose.transform_point(Vec3::new(pillar.x, 0.0, pillar.z));
                        (at.xz(), pillar.radius * scale.x)
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    #[test]
    // Every loose prop has a Zone model the kit builds (a baked row uses it),
    // a weight (small or big), the pillars that go with it (none for the small
    // ones, which are stepped through), an id no baked row holds, and the
    // table stays inside the budget of 40 small and 6 big.
    fn every_loose_prop_has_a_model_a_weight_and_a_budget() {
        use crate::world::dressing::{LOOSE_FIRST, baked_row};
        use crate::zone::inventory::Weight;
        let drawn: Vec<ZoneProp> = crate::world::prop_spots().map(|(prop, _)| prop).collect();
        let (mut small, mut big) = (0, 0);
        for (index, row) in LOOSE_PROPS.iter().enumerate() {
            let prop = prop_of(row);
            assert!(drawn.contains(&prop), "{prop:?} has no baked row: no look");
            assert!(Look::Prop(prop).solid().is_none(), "{prop:?} is no stone");
            let weight = crate::world::heft(prop).expect("a loose prop can be carried");
            assert_eq!(loose_pillars(prop).is_some(), weight == Weight::Big);
            match weight {
                Weight::Small => small += 1,
                Weight::Big => big += 1,
            }
            let id = LOOSE_FIRST + u16::try_from(index).expect("few props");
            assert_eq!(crate::world::carryable(id), Some((prop, weight)));
            assert_eq!(baked_row(id), Some(*row));
            assert_eq!(crate::world::baked_spot(id), Some(row.at));
        }
        assert!(small <= 40 && big <= 6, "{small} small, {big} big");
        assert!(small > 0 && big > 0);
        assert!(
            crate::world::dressing_row_count() < LOOSE_FIRST,
            "ids differ"
        );
        assert!(LOOSE_PROPS.len() < usize::from(u16::MAX - LOOSE_FIRST));
    }

    #[test]
    // No two loose props overlap, none stands on furniture, a table, the
    // locker or a wall, and the aisle, the parked car's route, the carrier's
    // bay, the locker's front and the stalker's start stay clear; the yard
    // ones keep off the driveway, the helipad and the parked machines.
    fn loose_props_overlap_nothing_and_keep_the_lanes_clear() {
        const ABOUT: f32 = 0.45;
        for (i, a) in LOOSE_PROPS.iter().enumerate() {
            for b in &LOOSE_PROPS[..i] {
                assert!(a.at.distance(b.at) >= 0.55, "{} meets {}", a.at, b.at);
            }
        }
        let car = crate::player::vehicle::parked_vehicle(Vec3::ZERO);
        let heading = (car.rotation * Vec3::Z).xz();
        let car_from = car.translation.xz() - heading * 3.0;
        let car_to = car.translation.xz() + heading * 14.0;
        let locker_front = locker_pose().transform_point(Vec3::Z).xz();
        let spawn = Vec2::new(
            crate::world::terrain::SPAWN.0,
            crate::world::terrain::SPAWN.1,
        ) - Vec2::from(BASE);
        let fixtures = fixture_circles();
        for row in LOOSE_PROPS {
            let at = hall_at(row);
            if in_yard(row) {
                assert!(crate::world::cordon::inside_yard(row.at), "{at} is outside");
                assert!(at.x < -18.5, "{at} crowds the hangar wall");
                assert!(at.x.abs() > 10.0, "{at} is on the driveway");
                assert!(row.at.distance(crate::world::rescue::PAD) > 20.0, "{at}");
                assert!(at.y.abs() < 14.0, "{at} is level with the hangar");
                continue;
            }
            assert!(
                !(-2.0 - ABOUT..=7.0 + ABOUT).contains(&at.x),
                "{at} in the aisle"
            );
            let along = (at - car_from)
                .dot(heading)
                .clamp(0.0, car_from.distance(car_to));
            assert!(
                at.distance(car_from + heading * along) > 3.0,
                "{at} on the car's route"
            );
            assert!(at.distance(locker_front) > 2.5, "{at} by the locker");
            assert!(at.distance(spawn) > 3.0, "{at} on the stalker's start");
            for wall in super::super::WALLS.iter() {
                assert!(
                    at.distance(Vec2::new(wall.x, wall.z)) > wall.radius + ABOUT,
                    "{at} in the wall"
                );
            }
            if row.rise > 0.0 {
                continue;
            }
            for &(post, radius) in &fixtures {
                assert!(at.distance(post) > radius + ABOUT, "{at} meets {post}");
            }
        }
    }

    #[test]
    // The two props on the lab table stand ON its rendered top, not inside
    // it: a loose row's rise is from the floor under it, so it is the table's
    // own lift (`SLAB`) plus the model's plank top at the table's 1.81 scale.
    // Reading the height from the collision pillars' 0.51 model units alone
    // (0.9231 m above the floor) left both bases 12 mm under the planks.
    fn the_props_on_the_table_stand_on_its_rendered_top() {
        let table = FURNITURE
            .iter()
            .find(|prop| prop.model == assets::HANGAR_TABLE)
            .expect("the hangar has a table");
        let pose = table.pose();
        // The rendered top in the hangar frame, from the same pose the game
        // draws the table with and the model's measured plank top.
        let top = pose.translation.y + TABLE_MODEL_TOP * pose.scale.y;
        assert!(
            (TABLE_TOP - top).abs() < 1e-4,
            "TABLE_TOP {TABLE_TOP} is not the rendered top {top}"
        );
        let terrain = crate::world::terrain::Terrain::new();
        // The hall stands on the terrain at `BASE`; a row's base in the hall
        // frame is the ground under it plus its rise.
        let floor = terrain.height_at(BASE.0, BASE.1);
        let mut on_it = 0;
        for row in LOOSE_PROPS.iter().filter(|row| row.rise > 0.0) {
            on_it += 1;
            let base = terrain.mesh_height_at(row.at) - floor + row.rise;
            assert!(
                (base - top).abs() < 0.002,
                "{}: base {base} is not on the top {top}",
                row.at
            );
            let rel = Quat::from_rotation_y(table.yaw).inverse()
                * (hall_at(row) - table.at.xz()).extend(0.0).xzy();
            assert!(rel.x.abs() < 0.35 && rel.z.abs() < 0.8, "{rel} off the top");
        }
        assert_eq!(on_it, 2);
    }

    #[test]
    // The hangar floor and the yard prop are on the level pad.
    fn loose_props_lie_on_level_ground() {
        let terrain = crate::world::terrain::Terrain::new();
        let floor = terrain.height_at(BASE.0, BASE.1);
        for row in LOOSE_PROPS {
            let ground = terrain.mesh_height_at(row.at);
            assert!((ground - floor).abs() < 0.25, "{} on a slope", row.at);
        }
    }
}
