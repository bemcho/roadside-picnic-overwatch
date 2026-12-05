//! Soot uses a shared material per source. Colloid uses a local surface plane
//! so only submerged fragments take on its gloss.

use std::collections::HashMap;

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use super::Terrain;
use super::downed::Downed;
use crate::assets;
use crate::zone::remains::Pose;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    Scorched,
    Sheen,
}

impl Look {
    fn of(pose: Pose) -> Option<Self> {
        match pose {
            Pose::Scorched => Some(Self::Scorched),
            Pose::HalfSunk => Some(Self::Sheen),
            _ => None,
        }
    }
}

fn soot(source: &StandardMaterial) -> StandardMaterial {
    let mut paint = source.clone();
    paint.base_color = paint.base_color.darker(0.65);
    paint.emissive *= 0.3;
    paint.perceptual_roughness = paint.perceptual_roughness.max(0.9);
    paint.metallic = 0.0;
    paint
}

pub(in crate::world) type ColloidMaterial = ExtendedMaterial<StandardMaterial, Colloid>;

#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub(in crate::world) struct Colloid {
    /// A plane in world space with Y as its dependent coordinate.
    #[uniform(100)]
    surface: Vec4,
}

impl MaterialExtension for Colloid {
    fn fragment_shader() -> ShaderRef {
        assets::COLLOID_SHADER.into()
    }

    fn deferred_fragment_shader() -> ShaderRef {
        assets::COLLOID_SHADER.into()
    }
}

impl Colloid {
    pub(super) const WET_LINE: f32 = 0.14;

    fn at(terrain: &Terrain, center: Vec2) -> Self {
        let height = |offset| terrain.mesh_height_at(center + offset);
        let x = height(Vec2::X * 0.5) - height(Vec2::NEG_X * 0.5);
        let z = height(Vec2::Y * 0.5) - height(Vec2::NEG_Y * 0.5);
        // Wetting line near the top of the opaque, moving skin.
        let level = height(Vec2::ZERO) + Self::WET_LINE - x * center.x - z * center.y;
        Self {
            surface: Vec4::new(x, -1.0, z, level),
        }
    }
}

/// The materials a dressed body swapped out, by mesh entity.
#[derive(Component)]
pub(super) struct Dressed {
    look: Look,
    pub(super) own: Vec<(Entity, Handle<StandardMaterial>)>,
}

type Soots = HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>>;
type Bodies<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static Transform,
        Option<&'static Downed>,
        Option<&'static Dressed>,
    ),
    Or<(With<Downed>, With<Dressed>)>,
>;

/// Swap materials once when a look changes. A body with no loaded mesh yet
/// is tried again next frame.
pub(in crate::world) fn dress_bodies(
    mut commands: Commands,
    terrain: Res<Terrain>,
    (mut materials, mut colloid): (
        ResMut<Assets<StandardMaterial>>,
        ResMut<Assets<ColloidMaterial>>,
    ),
    mut soots: Local<Soots>,
    bodies: Bodies,
    children: Query<&Children>,
    meshes: Query<&MeshMaterial3d<StandardMaterial>>,
) {
    for (body, at, down, dressed) in &bodies {
        let want = down.and_then(|down| Look::of(down.pose()));
        if dressed.map(|dressed| dressed.look) == want {
            continue;
        }
        let own = dressed.map_or_else(
            || {
                children
                    .iter_descendants(body)
                    .filter_map(|mesh| Some((mesh, meshes.get(mesh).ok()?.0.clone())))
                    .collect()
            },
            |dressed| dressed.own.clone(),
        );
        let Some(look) = want else {
            for (mesh, source) in own {
                commands
                    .entity(mesh)
                    .try_remove::<MeshMaterial3d<ColloidMaterial>>()
                    .try_insert(MeshMaterial3d(source));
            }
            commands.entity(body).try_remove::<Dressed>();
            continue;
        };
        if own.is_empty() || own.iter().any(|(_, source)| !materials.contains(source)) {
            continue;
        }
        let mut wet = HashMap::new();
        for (mesh, source) in &own {
            let mut mesh = commands.entity(*mesh);
            match look {
                Look::Scorched => {
                    let handle = soots.entry(source.id()).or_insert_with(|| {
                        let base = materials.get(source).expect("body material was checked");
                        let paint = soot(base);
                        materials.add(paint)
                    });
                    mesh.try_remove::<MeshMaterial3d<ColloidMaterial>>()
                        .try_insert(MeshMaterial3d(handle.clone()));
                }
                Look::Sheen => {
                    let handle = wet.entry(source.id()).or_insert_with(|| {
                        colloid.add(ColloidMaterial {
                            base: materials
                                .get(source)
                                .expect("body material was checked")
                                .clone(),
                            extension: Colloid::at(&terrain, at.translation.xz()),
                        })
                    });
                    mesh.try_remove::<MeshMaterial3d<StandardMaterial>>()
                        .try_insert(MeshMaterial3d(handle.clone()));
                }
            }
        }
        commands.entity(body).try_insert(Dressed { look, own });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn paint(rough: f32) -> StandardMaterial {
        StandardMaterial {
            base_color: Color::srgb(0.6, 0.5, 0.4),
            perceptual_roughness: rough,
            ..default()
        }
    }

    /// An app with two species' materials and a body of each kind to dress.
    struct Scene {
        app: App,
        dog_paint: Handle<StandardMaterial>,
        rig_paint: Handle<StandardMaterial>,
    }

    impl Scene {
        fn new() -> Self {
            let mut app = App::new();
            app.add_plugins((MinimalPlugins, AssetPlugin::default()))
                .init_asset::<StandardMaterial>()
                .init_asset::<ColloidMaterial>()
                .insert_resource(Terrain::new())
                .add_systems(Update, dress_bodies);
            let mut materials = app.world_mut().resource_mut::<Assets<StandardMaterial>>();
            let dog_paint = materials.add(paint(0.7));
            let rig_paint = materials.add(paint(0.5));
            Self {
                app,
                dog_paint,
                rig_paint,
            }
        }

        /// A body lying as `pose` with one mesh child wearing `paint`;
        /// returns the body and its mesh.
        fn body(&mut self, pose: Pose, paint: &Handle<StandardMaterial>) -> (Entity, Entity) {
            let body = self
                .app
                .world_mut()
                .spawn((Downed::remains(1.0, pose), Transform::default()))
                .id();
            let mesh = self
                .app
                .world_mut()
                .spawn(MeshMaterial3d(paint.clone()))
                .insert(ChildOf(body))
                .id();
            (body, mesh)
        }

        fn worn(&self, mesh: Entity) -> Handle<StandardMaterial> {
            self.app
                .world()
                .get::<MeshMaterial3d<StandardMaterial>>(mesh)
                .expect("a mesh has its material")
                .0
                .clone()
        }

        fn made(&self) -> usize {
            self.app
                .world()
                .resource::<Assets<StandardMaterial>>()
                .len()
        }
    }

    #[test]
    // Scorched bodies of one species share one darkened material, made
    // once; another species gets its own; neither is the original.
    fn scorched_bodies_share_one_cached_material_per_species() {
        let mut scene = Scene::new();
        let (dog_paint, rig_paint) = (scene.dog_paint.clone(), scene.rig_paint.clone());
        let (_, first) = scene.body(Pose::Scorched, &dog_paint);
        let (_, second) = scene.body(Pose::Scorched, &dog_paint);
        let (_, other) = scene.body(Pose::Scorched, &rig_paint);
        scene.app.update();
        assert_eq!(scene.worn(first), scene.worn(second));
        assert_ne!(scene.worn(first), dog_paint);
        assert_ne!(scene.worn(first), scene.worn(other));
        assert_ne!(scene.worn(other), rig_paint);
        let made = scene.made();
        assert_eq!(made, 2 + 2, "two sources and one look of each");
        let soot = scene.app.world().resource::<Assets<StandardMaterial>>();
        let dark = soot.get(&scene.worn(first)).unwrap().base_color.luminance();
        assert!(dark < soot.get(&dog_paint).unwrap().base_color.luminance());
        for _ in 0..5 {
            scene.app.update();
        }
        assert_eq!(scene.made(), made, "nothing is cloned again");
    }

    #[test]
    // A jelly's body gets the sheen, a glassy coat, apart from the soot;
    // a plainly felled body keeps its own paint.
    fn a_jellied_body_gets_the_sheen_and_a_felled_one_keeps_its_paint() {
        let mut scene = Scene::new();
        let dog_paint = scene.dog_paint.clone();
        let (body, sunk) = scene.body(Pose::HalfSunk, &dog_paint);
        let (_, burnt) = scene.body(Pose::Scorched, &dog_paint);
        let (_, felled) = scene.body(Pose::Felled, &dog_paint);
        scene.app.update();
        assert_eq!(scene.worn(felled), dog_paint);
        let world = scene.app.world();
        let handle = &world
            .get::<MeshMaterial3d<ColloidMaterial>>(sunk)
            .unwrap()
            .0;
        let coat = world
            .resource::<Assets<ColloidMaterial>>()
            .get(handle)
            .unwrap();
        let terrain = world.resource::<Terrain>();
        let height = terrain.mesh_height_at(Vec2::ZERO);
        let plane = coat.extension.surface;
        assert!(plane.dot(Vec4::new(0.0, height, 0.0, 1.0)) > 0.0);
        assert!(plane.dot(Vec4::new(0.0, height + 0.25, 0.0, 1.0)) < 0.0);
        let materials = world.resource::<Assets<StandardMaterial>>();
        assert_eq!(
            coat.base.perceptual_roughness,
            materials.get(&dog_paint).unwrap().perceptual_roughness
        );
        assert_ne!(scene.worn(burnt), dog_paint);
        assert!(
            world
                .get::<MeshMaterial3d<StandardMaterial>>(sunk)
                .is_none()
        );

        scene.app.world_mut().entity_mut(body).remove::<Downed>();
        scene.app.update();
        assert_eq!(scene.worn(sunk), dog_paint);
        assert!(
            scene
                .app
                .world()
                .get::<MeshMaterial3d<ColloidMaterial>>(sunk)
                .is_none()
        );
    }

    #[test]
    // A body that rises is given its own paint back.
    fn a_body_that_rises_wears_its_own_paint_again() {
        let mut scene = Scene::new();
        let dog_paint = scene.dog_paint.clone();
        let (body, mesh) = scene.body(Pose::Scorched, &dog_paint);
        scene.app.update();
        assert_ne!(scene.worn(mesh), dog_paint);
        scene.app.world_mut().entity_mut(body).remove::<Downed>();
        scene.app.update();
        assert_eq!(scene.worn(mesh), dog_paint);
        assert!(scene.app.world().get::<Dressed>(body).is_none());
    }

    #[test]
    // A body whose model is not there yet is dressed once it is.
    fn a_body_is_dressed_once_its_meshes_load() {
        let mut scene = Scene::new();
        let body = scene
            .app
            .world_mut()
            .spawn((Downed::remains(1.0, Pose::Scorched), Transform::default()))
            .id();
        scene.app.update();
        assert!(scene.app.world().get::<Dressed>(body).is_none());
        let dog_paint = scene.dog_paint.clone();
        let mesh = scene
            .app
            .world_mut()
            .spawn(MeshMaterial3d(dog_paint.clone()))
            .insert(ChildOf(body))
            .id();
        scene.app.update();
        assert_ne!(scene.worn(mesh), dog_paint);
    }

    #[test]
    // The real species have a white colour factor under their texture:
    // soot cuts it to 0.35 of full, not to black.
    fn soot_cuts_a_white_factor_to_grey() {
        let white = StandardMaterial::default();
        let soot = soot(&white);
        let grey = soot.base_color.luminance();
        assert!((grey - 0.35).abs() < 0.02, "got {grey}");
    }
}
