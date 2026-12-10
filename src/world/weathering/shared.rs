//! What every family of weathered paint shares: the tag a mesh carries, the plain paint it gets back
//! in classic, and the swap that draws it through a family's extended material in a procedural
//! detail.
//!
//! A family is an extension of `StandardMaterial` (`Weathering`): the cordon's now, the site
//! buildings', the vehicles' and the wrecks' later. A mesh of the family spawns with a `StandardMaterial`
//! (so classic draws today's pixels by construction, loads none of the new maps and costs nothing),
//! its `Weatherable` tag and its `PlainPaint`; `weather_new_paint` and `follow_surface_detail`
//! swap it to the extended material while the detail is procedural and put the plain paint back
//! when it turns classic. One extended material is made for each source paint (`PaintCache`), so
//! the instances of a paint share it and a re-stream makes none.

use std::marker::PhantomData;

use bevy::ecs::system::SystemParam;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::render::SurfaceDetail;
use crate::world::surface_sync::update_where;

use super::masonry::SiteLook;

/// A family's material: the plain paint's base with the family's extension on it.
pub(in crate::world) type Weathered<E> = ExtendedMaterial<StandardMaterial, E>;

/// The family of weathered paint a mesh belongs to, which says which extension draws it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub(in crate::world) enum Weatherable {
    /// The cordon's concrete box.
    Cordon,
    /// A building's scan: plaster or concrete walls and bitumen roofs, as the look says.
    Masonry(SiteLook),
    /// A vehicle's hull and a wreck's.
    Hull,
}

/// The `StandardMaterial` a weatherable mesh was spawned with, kept while an extended one draws it
/// and put back in classic.
#[derive(Component, Clone, Debug)]
pub(in crate::world) struct PlainPaint(pub Handle<StandardMaterial>);

/// What a mesh of `paint` spawns with to be weathered by `family`; spawn it beside
/// `MeshMaterial3d(paint)`.
pub(in crate::world) fn weatherable(
    family: Weatherable,
    paint: &Handle<StandardMaterial>,
) -> (Weatherable, PlainPaint) {
    (family, PlainPaint(paint.clone()))
}

/// A tagged mesh, its plain paint, and whether the family's extended material draws it now.
type Painted<E> = (
    Entity,
    &'static Weatherable,
    &'static PlainPaint,
    Has<MeshMaterial3d<Weathered<E>>>,
);

/// One family of weathered paint: an extension of `StandardMaterial`, what it draws at a detail and
/// the two lanes the game writes into it.
pub(in crate::world) trait Weathering: MaterialExtension + Clone {
    /// The tag of the meshes this family draws (a family whose tag carries data names it by any
    /// value of it).
    const FAMILY: Weatherable;

    /// The extension drawing a paint at `detail`, with its maps loading.
    fn drawn_at(server: &AssetServer, detail: SurfaceDetail) -> Self;

    /// The extension drawing a paint at `detail` for a mesh wearing `tag`, which a family that
    /// differs from mesh to mesh by its data (the buildings' walls) reads.
    fn drawn_for(server: &AssetServer, detail: SurfaceDetail, _tag: Weatherable) -> Self {
        Self::drawn_at(server, detail)
    }

    /// Whether this family draws the meshes wearing `tag`.
    fn draws(tag: Weatherable) -> bool {
        std::mem::discriminant(&tag) == std::mem::discriminant(&Self::FAMILY)
    }

    fn detail(&self) -> SurfaceDetail;

    fn set_detail(&mut self, detail: SurfaceDetail);

    /// The weather's water as `surface_sync` writes it: wet, puddles, raining.
    fn water(&self) -> Vec4;

    fn set_water(&mut self, water: Vec4);
}

/// The extended material made for each source paint. It holds ids, not handles: a material is
/// kept alive by the meshes that draw it, so a scan that streams out takes its textures with it,
/// and one still standing is found again.
#[derive(Resource)]
pub(in crate::world) struct PaintCache<E: Weathering> {
    made: HashMap<AssetId<StandardMaterial>, AssetId<Weathered<E>>>,
    family: PhantomData<fn() -> E>,
}

impl<E: Weathering> Default for PaintCache<E> {
    fn default() -> Self {
        Self {
            made: HashMap::default(),
            family: PhantomData,
        }
    }
}

/// The stores a plain paint is turned into its family's extended one from.
#[derive(SystemParam)]
pub(in crate::world) struct PaintShop<'w, E: Weathering> {
    detail: Res<'w, SurfaceDetail>,
    server: Res<'w, AssetServer>,
    plain: Res<'w, Assets<StandardMaterial>>,
    paints: ResMut<'w, Assets<Weathered<E>>>,
    cache: ResMut<'w, PaintCache<E>>,
}

impl<E: Weathering> PaintShop<'_, E> {
    /// The extended material drawing `plain`: the one made for it that is still alive, else a new
    /// one for a mesh wearing `tag`. `None` while the plain paint is not loaded: such a mesh is
    /// left plain and tried again only when the detail changes (`weather_new_paint` sees a mesh
    /// once, the frame it appears), which the vehicles', scans' and wrecks' ready scenes never
    /// hit, their materials being loaded with them.
    fn paint_for(&mut self, plain: &PlainPaint, tag: Weatherable) -> Option<Handle<Weathered<E>>> {
        let source = plain.0.id();
        if let Some(&made) = self.cache.made.get(&source)
            && let Some(paint) = self.paints.get_strong_handle(made)
        {
            return Some(paint);
        }
        let base = self.plain.get(&plain.0)?.clone();
        let extension = E::drawn_for(&self.server, *self.detail, tag);
        let paint = self.paints.add(ExtendedMaterial { base, extension });
        let paints = &self.paints;
        self.cache.made.retain(|_, made| paints.contains(*made));
        self.cache.made.insert(source, paint.id());
        Some(paint)
    }

    /// Draws one mesh tagged `tag` as the detail says: through the extended material in a
    /// procedural detail, as its plain paint in classic. `drawn` is whether it wears the extended
    /// one now.
    pub(in crate::world) fn settle(
        &mut self,
        commands: &mut Commands,
        entity: Entity,
        tag: Weatherable,
        plain: &PlainPaint,
        drawn: bool,
    ) {
        if *self.detail == SurfaceDetail::Classic {
            if drawn {
                restore_paint::<E>(commands, entity, plain);
            }
        } else if !drawn && let Some(paint) = self.paint_for(plain, tag) {
            swap_paint::<E>(commands, entity, paint);
        }
    }
}

/// Draws `entity` through the family's extended material `paint`; its `PlainPaint` stays. The
/// swaps are `try_` commands: a mesh that despawns in `Update` (a streamed chunk, a wreck's
/// remains) before the command applies is not an error.
pub(in crate::world) fn swap_paint<E: Weathering>(
    commands: &mut Commands,
    entity: Entity,
    paint: Handle<Weathered<E>>,
) {
    commands
        .entity(entity)
        .try_remove::<MeshMaterial3d<StandardMaterial>>()
        .try_insert(MeshMaterial3d(paint));
}

/// Gives `entity` back its plain paint.
pub(in crate::world) fn restore_paint<E: Weathering>(
    commands: &mut Commands,
    entity: Entity,
    plain: &PlainPaint,
) {
    commands
        .entity(entity)
        .try_remove::<MeshMaterial3d<Weathered<E>>>()
        .try_insert(MeshMaterial3d(plain.0.clone()));
}

/// Draws every mesh of the family at the new detail. Run it when `SurfaceDetail` changes. The
/// materials already made follow a change between the procedural details (the control draws
/// without the footprint's fade).
pub(in crate::world) fn follow_surface_detail<E: Weathering>(
    mut shop: PaintShop<E>,
    painted: Query<Painted<E>>,
    mut commands: Commands,
) {
    let detail = *shop.detail;
    if detail != SurfaceDetail::Classic {
        update_where(
            &mut shop.paints,
            |paint| paint.extension.detail() != detail,
            |paint| paint.extension.set_detail(detail),
        );
    }
    for (entity, &tag, plain, drawn) in &painted {
        if E::draws(tag) {
            shop.settle(&mut commands, entity, tag, plain, drawn);
        }
    }
}

/// Draws a mesh of the family at the detail in force the frame it appears, so a wall chunk or a
/// scan that streams in is not drawn plain first. A mesh a family's own observer has drawn
/// already is left as it is.
pub(in crate::world) fn weather_new_paint<E: Weathering>(
    mut shop: PaintShop<E>,
    new: Query<Painted<E>, Added<Weatherable>>,
    mut commands: Commands,
) {
    for (entity, &tag, plain, drawn) in &new {
        if E::draws(tag) {
            shop.settle(&mut commands, entity, tag, plain, drawn);
        }
    }
}

/// Registers what a family needs besides its `MaterialPlugin`: the cache and the systems that
/// keep its meshes in step with the detail. The weather's uniform follows in `surface_sync`.
pub(in crate::world) fn add_family<E: Weathering>(app: &mut App) {
    app.init_resource::<PaintCache<E>>().add_systems(
        Update,
        (
            follow_surface_detail::<E>.run_if(resource_exists_and_changed::<SurfaceDetail>),
            weather_new_paint::<E>,
        ),
    );
}
