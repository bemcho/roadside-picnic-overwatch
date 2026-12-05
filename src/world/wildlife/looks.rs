//! How the anomalies leave a body looking (`zone::remains::Pose`). Heat and
//! a bolt scorch it dark; a jelly coats it in colloid. Each look is one
//! material made once per source material (so once per species) and cached;
//! a body swaps its handles for it while it lies and gets its own back if
//! it rises, so no body or frame clones a material.

use std::collections::HashMap;

use bevy::prelude::*;

use super::downed::Downed;
use crate::zone::remains::Pose;

/// A look an anomaly gives a body.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Look {
    Scorched,
    Sheen,
}

impl Look {
    pub(super) fn of(pose: Pose) -> Option<Self> {
        match pose {
            Pose::Scorched => Some(Self::Scorched),
            Pose::HalfSunk => Some(Self::Sheen),
            _ => None,
        }
    }

    /// `source` as this look has it.
    fn paint(self, source: &StandardMaterial) -> StandardMaterial {
        let mut paint = source.clone();
        match self {
            Self::Scorched => {
                // Soot: dark, dull and no longer glowing as it did.
                paint.base_color = paint.base_color.darker(0.65);
                paint.emissive *= 0.3;
                paint.perceptual_roughness = paint.perceptual_roughness.max(0.9);
                paint.metallic = 0.0;
            }
            Self::Sheen => {
                // Wet colloid: a bright glassy coat over a cool, greener body.
                paint.base_color = paint.base_color.mix(&Color::srgb(0.25, 0.45, 0.4), 0.3);
                paint.perceptual_roughness = paint.perceptual_roughness.min(0.35);
                paint.clearcoat = 1.0;
                paint.clearcoat_perceptual_roughness = 0.06;
                paint.reflectance = 0.8;
            }
        }
        paint
    }
}

/// A body wearing a look: the materials it swapped out, by mesh entity.
#[derive(Component)]
pub(super) struct Dressed {
    look: Look,
    own: Vec<(Entity, Handle<StandardMaterial>)>,
}

/// The made looks, by the material they were made from.
type Made = HashMap<(AssetId<StandardMaterial>, Look), Handle<StandardMaterial>>;

/// Bodies lying or dressed, with what they wear.
type Bodies<'w, 's> = Query<
    'w,
    's,
    (Entity, Option<&'static Downed>, Option<&'static Dressed>),
    Or<(With<Downed>, With<Dressed>)>,
>;

/// Dresses each body in the look its pose calls for, and undresses one
/// that rises or lies otherwise. A body whose model is not there yet is
/// tried again next frame.
pub(in crate::world) fn dress_bodies(
    mut commands: Commands,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut made: Local<Made>,
    bodies: Bodies,
    children: Query<&Children>,
    mut meshes: Query<&mut MeshMaterial3d<StandardMaterial>>,
) {
    for (body, down, dressed) in &bodies {
        let want = down.and_then(|down| Look::of(down.pose()));
        if dressed.map(|dressed| dressed.look) == want {
            continue;
        }
        if let Some(dressed) = dressed {
            for (mesh, own) in &dressed.own {
                if let Ok(mut worn) = meshes.get_mut(*mesh) {
                    worn.0 = own.clone();
                }
            }
            commands.entity(body).try_remove::<Dressed>();
        }
        let Some(look) = want else {
            continue;
        };
        let own: Vec<_> = children
            .iter_descendants(body)
            .filter_map(|mesh| Some((mesh, meshes.get(mesh).ok()?.0.clone())))
            .collect();
        // Not yet loaded, or a material not there yet: try again next frame.
        if own.is_empty() || own.iter().any(|(_, source)| !materials.contains(source)) {
            continue;
        }
        for (mesh, source) in &own {
            let Ok(mut worn) = meshes.get_mut(*mesh) else {
                continue;
            };
            worn.0 = made
                .entry((source.id(), look))
                .or_insert_with(|| {
                    let paint = materials.get(source).map(|source| look.paint(source));
                    materials.add(paint.unwrap_or_default())
                })
                .clone();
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
            let body = self.app.world_mut().spawn(Downed::remains(1.0, pose)).id();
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
        let (_, sunk) = scene.body(Pose::HalfSunk, &dog_paint);
        let (_, burnt) = scene.body(Pose::Scorched, &dog_paint);
        let (_, felled) = scene.body(Pose::Felled, &dog_paint);
        scene.app.update();
        assert_eq!(scene.worn(felled), dog_paint);
        assert_ne!(scene.worn(sunk), scene.worn(burnt));
        let materials = scene.app.world().resource::<Assets<StandardMaterial>>();
        let coat = materials.get(&scene.worn(sunk)).unwrap();
        assert!(coat.clearcoat > 0.9 && coat.perceptual_roughness <= 0.35);
        assert_eq!(materials.get(&scene.worn(burnt)).unwrap().clearcoat, 0.0);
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
            .spawn(Downed::remains(1.0, Pose::Scorched))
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
        let soot = Look::Scorched.paint(&white);
        let grey = soot.base_color.luminance();
        assert!((grey - 0.35).abs() < 0.02, "got {grey}");
    }
}
