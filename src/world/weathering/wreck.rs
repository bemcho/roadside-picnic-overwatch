//! A wreck's metal in a procedural detail: the scorch and heat of lightning and a heat patch and
//! the etch of the witch's jelly (`shaders/weathering/wreck.wesl`), drawn through the vehicle
//! metal's extension (`HullMetal`) with a lane of the wreck's own.
//!
//! The vehicles' paint is one material per look, shared by every instance (`Weatherable::Hull`);
//! a wreck's look is its own, so each wreck gets materials of its own (at most `WRECK_CAP`, one
//! per source paint of its model) and its meshes carry `WreckLook` instead of the tag, which keeps
//! the shared swap's hands off them. The materials are held by the wreck's meshes alone: the wreck
//! going takes them. The bend, the morph targets and the scorch's vertex colours are untouched: the
//! swap is on the material, never the mesh.

use bevy::pbr::ExtendedMaterial;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::render::SurfaceDetail;
use crate::world::surface_sync::update_where;

use super::hull::{HullMaterial, HullMetal};
use super::shared::{PlainPaint, Weathering};

/// What a wreck's metal looks like after the anomaly that took it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WreckLookKind {
    /// Soot, blistered paint and a temper ring.
    Scorch,
    /// Etched paint under a glossy film.
    Jelly,
}

impl WreckLookKind {
    /// The lane's x (`LOOK_SCORCH` and `LOOK_JELLY` in `wreck.wesl`).
    fn code(self) -> f32 {
        match self {
            Self::Scorch => 1.0,
            Self::Jelly => 2.0,
        }
    }
}

/// The lane of `HullMetal::wreck`: x the look, y its amount (the scorch's 0 to 1, or the jelly's
/// sag in meters), z the wreck's own number from 0 to 1 (it moves where the shader reads its sets,
/// so no two wrecks share their blisters) and w the ground's height under the hull.
pub(crate) fn wreck_lane(look: WreckLookKind, amount: f32, own: f32, ground: f32) -> Vec4 {
    Vec4::new(look.code(), amount, own, ground)
}

/// Set on a wreck's model once its scene is ready: the lane its meshes are drawn with in a
/// procedural detail. A wreck without a look to show (a squash, a wring, a twist) has none and
/// keeps its plain paint.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(crate) struct WreckLook(pub Vec4);

/// Whether the surface detail changed or a wreck's look arrived since the last run.
fn wrecks_need_drawing(
    detail: Option<Res<SurfaceDetail>>,
    new: Query<(), Added<WreckLook>>,
) -> bool {
    detail.is_some_and(|detail| detail.is_changed()) || !new.is_empty()
}

/// A mesh of a wreck: the plain paint it wears (before the swap), the one it was spawned with
/// (kept for classic), and whether a wreck material draws it now.
type WreckMeshes<'w, 's> = Query<
    'w,
    's,
    (
        Option<&'static MeshMaterial3d<StandardMaterial>>,
        Option<&'static PlainPaint>,
        Has<MeshMaterial3d<HullMaterial>>,
    ),
>;

/// The wreck materials made so far for one wreck, by the plain paint each replaces: the meshes of
/// a wreck that share a paint share the material.
type MadeFor = HashMap<AssetId<StandardMaterial>, Handle<HullMaterial>>;

/// Draws each wreck's meshes through its own `HullMetal` materials in a procedural detail and with
/// their plain paint in classic. Run when the detail changes or a look arrives: a wreck's model
/// spawns its meshes (with their materials loaded) before it reports ready, which is when the look
/// is set.
fn weather_wrecks(
    (detail, server): (Res<SurfaceDetail>, Res<AssetServer>),
    (plain, mut paints): (Res<Assets<StandardMaterial>>, ResMut<Assets<HullMaterial>>),
    (looks, children, meshes): (Query<(Entity, &WreckLook)>, Query<&Children>, WreckMeshes),
    mut commands: Commands,
) {
    let detail = *detail;
    if detail != SurfaceDetail::Classic {
        update_where(
            &mut paints,
            |paint| paint.extension.detail() != detail,
            |paint| paint.extension.set_detail(detail),
        );
    }
    for (model, look) in &looks {
        let mut made = MadeFor::default();
        for mesh in children.iter_descendants(model) {
            let Ok((paint, kept, drawn)) = meshes.get(mesh) else {
                continue;
            };
            if detail == SurfaceDetail::Classic {
                if let (true, Some(kept)) = (drawn, kept) {
                    commands
                        .entity(mesh)
                        .remove::<MeshMaterial3d<HullMaterial>>()
                        .insert(MeshMaterial3d(kept.0.clone()));
                }
            } else if let Some(MeshMaterial3d(source)) = paint {
                // A material not loaded yet is skipped: a scene's are, before it is ready.
                let Some(wreck_paint) = made.get(&source.id()).cloned().or_else(|| {
                    let base = plain.get(source)?.clone();
                    let mut extension = HullMetal::drawn_at(&server, detail);
                    extension.wreck = look.0;
                    Some(paints.add(ExtendedMaterial { base, extension }))
                }) else {
                    continue;
                };
                made.insert(source.id(), wreck_paint.clone());
                commands
                    .entity(mesh)
                    .remove::<MeshMaterial3d<StandardMaterial>>()
                    .insert((MeshMaterial3d(wreck_paint), PlainPaint(source.clone())));
            }
        }
    }
}

/// Registers the swap of the wrecks' meshes (the family's `MaterialPlugin` and the weather's
/// water are `HullMetal`'s, registered with it).
pub(super) fn add_wreck_paint(app: &mut App) {
    app.add_systems(Update, weather_wrecks.run_if(wrecks_need_drawing));
}

#[cfg(test)]
mod tests {
    use bevy::asset::AssetPlugin;

    use super::*;

    const SHADER: &str = include_str!("../../../assets/shaders/weathering/wreck.wesl");

    fn scorch_lane() -> Vec4 {
        wreck_lane(WreckLookKind::Scorch, 0.8, 0.25, 12.5)
    }

    fn jelly_lane() -> Vec4 {
        wreck_lane(WreckLookKind::Jelly, 0.5, 0.75, 3.0)
    }

    /// An app with the wrecks' swap system and the stores it uses, at `detail`.
    fn app(detail: SurfaceDetail) -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .init_asset::<HullMaterial>()
            .insert_resource(detail);
        add_wreck_paint(&mut app);
        app
    }

    fn settle(app: &mut App) {
        for _ in 0..3 {
            app.update();
        }
    }

    fn set_detail(app: &mut App, detail: SurfaceDetail) {
        *app.world_mut().resource_mut::<SurfaceDetail>() = detail;
        settle(app);
    }

    fn plain_paint(app: &mut App) -> Handle<StandardMaterial> {
        app.world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial::default())
    }

    /// A wreck's model with `meshes` meshes under it, each wearing `paint`, as a scene's are.
    fn spawn_wreck(
        app: &mut App,
        look: Option<Vec4>,
        paint: &Handle<StandardMaterial>,
        meshes: usize,
    ) -> (Entity, Vec<Entity>) {
        let model = app.world_mut().spawn_empty().id();
        if let Some(lane) = look {
            app.world_mut().entity_mut(model).insert(WreckLook(lane));
        }
        let meshes = (0..meshes)
            .map(|_| {
                app.world_mut()
                    .spawn((MeshMaterial3d(paint.clone()), ChildOf(model)))
                    .id()
            })
            .collect();
        (model, meshes)
    }

    fn wreck_material(app: &App, mesh: Entity) -> Option<Handle<HullMaterial>> {
        app.world()
            .get::<MeshMaterial3d<HullMaterial>>(mesh)
            .map(|paint| paint.0.clone())
    }

    fn plain_of(app: &App, mesh: Entity) -> Option<Handle<StandardMaterial>> {
        app.world()
            .get::<MeshMaterial3d<StandardMaterial>>(mesh)
            .map(|paint| paint.0.clone())
    }

    fn lane_of(app: &App, material: &Handle<HullMaterial>) -> Vec4 {
        app.world()
            .resource::<Assets<HullMaterial>>()
            .get(material)
            .expect("the material is alive")
            .extension
            .wreck
    }

    fn made(app: &App) -> usize {
        app.world().resource::<Assets<HullMaterial>>().len()
    }

    #[test]
    fn a_procedural_detail_draws_a_wrecks_meshes_with_its_lane_and_classic_gives_the_paint_back() {
        let mut app = app(SurfaceDetail::Procedural);
        let paint = plain_paint(&mut app);
        let (_, meshes) = spawn_wreck(&mut app, Some(scorch_lane()), &paint, 1);
        settle(&mut app);
        let drawn = wreck_material(&app, meshes[0]).expect("a procedural detail draws the wreck");
        assert_eq!(lane_of(&app, &drawn), scorch_lane());
        // A strong handle held here would keep the material alive past the swap back.
        drop(drawn);
        assert_eq!(plain_of(&app, meshes[0]), None);
        assert_eq!(
            app.world()
                .get::<PlainPaint>(meshes[0])
                .map(|kept| kept.0.id()),
            Some(paint.id())
        );

        set_detail(&mut app, SurfaceDetail::Classic);
        assert_eq!(wreck_material(&app, meshes[0]), None);
        assert_eq!(
            plain_of(&app, meshes[0]).map(|plain| plain.id()),
            Some(paint.id())
        );
        // The material nobody draws goes with the swap back.
        assert_eq!(made(&app), 0);

        set_detail(&mut app, SurfaceDetail::Procedural);
        let again = wreck_material(&app, meshes[0]).expect("procedural draws it again");
        assert_eq!(lane_of(&app, &again), scorch_lane());
    }

    #[test]
    fn classic_draws_no_wreck_through_the_material() {
        let mut app = app(SurfaceDetail::Classic);
        let paint = plain_paint(&mut app);
        let (_, meshes) = spawn_wreck(&mut app, Some(jelly_lane()), &paint, 2);
        settle(&mut app);
        assert!(
            meshes
                .iter()
                .all(|&mesh| wreck_material(&app, mesh).is_none())
        );
        assert_eq!(made(&app), 0);
    }

    #[test]
    fn each_wreck_has_its_own_material_and_its_drop_frees_it() {
        let mut app = app(SurfaceDetail::Procedural);
        // Both wrecks' models share one source paint, as two wrecks of one hull do.
        let paint = plain_paint(&mut app);
        let (burnt, burnt_meshes) = spawn_wreck(&mut app, Some(scorch_lane()), &paint, 2);
        let (sunk, sunk_meshes) = spawn_wreck(&mut app, Some(jelly_lane()), &paint, 2);
        settle(&mut app);
        let burnt_paint = wreck_material(&app, burnt_meshes[0]).expect("drawn");
        let sunk_paint = wreck_material(&app, sunk_meshes[0]).expect("drawn");
        assert_ne!(burnt_paint, sunk_paint, "a wreck's material is its own");
        assert_eq!(lane_of(&app, &burnt_paint), scorch_lane());
        assert_eq!(lane_of(&app, &sunk_paint), jelly_lane());
        // The meshes of one wreck share the material of their paint.
        assert_eq!(wreck_material(&app, burnt_meshes[1]), Some(burnt_paint));
        assert_eq!(made(&app), 2);

        app.world_mut().entity_mut(burnt).despawn();
        settle(&mut app);
        assert_eq!(made(&app), 1, "the wreck's drop frees its material");
        let kept = wreck_material(&app, sunk_meshes[0]).expect("the other wreck keeps its own");
        assert_eq!(lane_of(&app, &kept), jelly_lane());
        assert!(app.world().get_entity(sunk).is_ok());
    }

    #[test]
    fn a_mesh_with_no_look_above_it_is_left_alone() {
        let mut app = app(SurfaceDetail::Procedural);
        let paint = plain_paint(&mut app);
        // A wreck that shows no look (a squash, a wring, a twist) and a mesh in no wreck.
        let (_, bare) = spawn_wreck(&mut app, None, &paint, 1);
        let loose = app.world_mut().spawn(MeshMaterial3d(paint.clone())).id();
        settle(&mut app);
        for mesh in [bare[0], loose] {
            assert_eq!(wreck_material(&app, mesh), None);
            assert_eq!(
                plain_of(&app, mesh).map(|plain| plain.id()),
                Some(paint.id())
            );
            assert!(app.world().get::<PlainPaint>(mesh).is_none());
        }
        assert_eq!(made(&app), 0);
    }

    #[test]
    fn a_look_that_arrives_after_the_detail_was_set_is_drawn_too() {
        let mut app = app(SurfaceDetail::Procedural);
        let paint = plain_paint(&mut app);
        let (model, meshes) = spawn_wreck(&mut app, None, &paint, 1);
        settle(&mut app);
        assert_eq!(wreck_material(&app, meshes[0]), None);
        // The scene reports ready: the look is set, with no change of detail to wake the system.
        app.world_mut()
            .entity_mut(model)
            .insert(WreckLook(jelly_lane()));
        settle(&mut app);
        let drawn = wreck_material(&app, meshes[0]).expect("drawn once its look arrived");
        assert_eq!(lane_of(&app, &drawn), jelly_lane());
    }

    #[test]
    fn the_unfiltered_control_reaches_a_wrecks_material() {
        let mut app = app(SurfaceDetail::Procedural);
        let paint = plain_paint(&mut app);
        let (_, meshes) = spawn_wreck(&mut app, Some(scorch_lane()), &paint, 1);
        settle(&mut app);
        set_detail(&mut app, SurfaceDetail::Unfiltered);
        let drawn = wreck_material(&app, meshes[0]).expect("still drawn");
        let paints = app.world().resource::<Assets<HullMaterial>>();
        let detail = paints.get(&drawn).map(|paint| paint.extension.detail());
        assert_eq!(detail, Some(SurfaceDetail::Unfiltered));
    }

    #[test]
    fn the_lane_names_each_look_as_the_shader_reads_it() {
        let numbers = |name| crate::surface::shader_numbers(SHADER, name)[0];
        assert_eq!(numbers("LOOK_SCORCH"), scorch_lane().x);
        assert_eq!(numbers("LOOK_JELLY"), jelly_lane().x);
        assert_eq!(scorch_lane(), Vec4::new(1.0, 0.8, 0.25, 12.5));
    }

    #[test]
    fn the_shader_recovers_the_burn_from_gt_vfxs_soot() {
        let soot = crate::surface::shader_numbers(SHADER, "SOOT")[0];
        // `scorch` makes the burn amount * (0.4 + 0.6 * blotch) and the shade 1 - SOOT * burn, with
        // its SOOT private: read through its output the shader's number must hand back a burn
        // between 0.4 * amount and the amount, reaching near it where the blotch peaks.
        for amount in [0.4_f32, 0.7, 1.0] {
            let (mut least, mut most) = (f32::MAX, f32::MIN);
            for x in 0..40 {
                for z in 0..40 {
                    let point = Vec3::new(x as f32 * 0.37, 1.0, z as f32 * 0.41);
                    let shade = gt_vfx::scorch(point, amount, 77)[0];
                    let burn = (1.0 - shade) / soot;
                    least = least.min(burn);
                    most = most.max(burn);
                }
            }
            assert!(least >= 0.4 * amount - 1e-3, "{amount}: burn from {least}");
            assert!(most <= amount + 1e-3, "{amount}: burn up to {most}");
            assert!(most > 0.9 * amount, "{amount}: the blotches reach {most}");
        }
    }

    #[test]
    fn the_shader_reads_the_sets_the_hull_binds_at_their_tiles() {
        let numbers = |name| crate::surface::shader_numbers(SHADER, name)[0];
        assert_eq!(
            numbers("PAINT_TILE"),
            gt_surface::bake::PAINTED_STEEL.tile_m
        );
        // `rust`, Roadside's own set (`surface/sets.rs`, 1.5 m: the spec's table).
        assert_eq!(numbers("RUST_TILE"), 1.5);
    }

    #[test]
    fn the_shader_takes_no_derivative_and_samples_with_gradients() {
        let code: String = SHADER
            .lines()
            .filter(|line| !line.trim_start().starts_with("//"))
            .collect::<Vec<_>>()
            .join("\n");
        for banned in [
            "dpdx",
            "dpdy",
            "fwidth",
            "textureSample(",
            "textureSampleBias",
        ] {
            assert!(!code.contains(banned), "wreck.wesl uses {banned}");
        }
    }
}
