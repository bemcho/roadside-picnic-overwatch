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

#[cfg(test)]
mod tests {
    use bevy::prelude::*;

    use crate::surface::shader_numbers;

    const COMMON: &str = include_str!("../../../assets/shaders/weathering/common.wesl");

    /// The body of one function of `common.wesl`.
    fn function(name: &str) -> &'static str {
        let (_, rest) = COMMON
            .split_once(&format!("fn {name}("))
            .unwrap_or_else(|| panic!("common.wesl keeps {name}"));
        rest.split_once("\n}\n").expect("the function ends").0
    }

    /// `plane_shares` before `weathering-fix-5`, in Rust: the weakest axis is dropped by a
    /// comparison and a plane's share is kept whole above the cutoff.
    fn old_plane_shares(normal: Vec3) -> Vec3 {
        let power = normal
            .abs()
            .powf(shader_numbers(COMMON, "PLANE_SHARPNESS")[0]);
        let drop_x = power.x <= power.y && power.x <= power.z;
        let drop_y = !drop_x && power.y <= power.z;
        let kept = power
            * Vec3::new(
                if drop_x { 0.0 } else { 1.0 },
                if drop_y { 0.0 } else { 1.0 },
                if drop_x || drop_y { 1.0 } else { 0.0 },
            );
        kept / kept.element_sum().max(1.0e-6)
    }

    /// `plane_shares` as the shader has it now, in Rust (the same constants, read from it).
    fn plane_shares(normal: Vec3) -> Vec3 {
        let power = normal
            .abs()
            .powf(shader_numbers(COMMON, "PLANE_SHARPNESS")[0]);
        let weight = power - Vec3::splat(power.min_element()) + Vec3::splat(1.0e-6);
        let cutoff = shader_numbers(COMMON, "PLANE_CUTOFF")[0];
        let share = (weight / weight.element_sum() - Vec3::splat(cutoff)).max(Vec3::ZERO);
        share / share.element_sum()
    }

    /// What a surface taking `value[i]` from plane i reads where the planes' shares are `share`:
    /// `biplanar_fbm`'s sum over the planes it taps (the callers' `used` divides by the shares' sum
    /// of the planes with a share above `above`: the old form's cutoff, 0 for the new one).
    fn blended(share: Vec3, value: Vec3, above: f32) -> f32 {
        let taken = Vec3::select(share.cmpgt(Vec3::splat(above)), share, Vec3::ZERO);
        taken.dot(value) / taken.element_sum().max(1.0e-6)
    }

    /// The largest step of `blended` between two neighbouring normals on an arc from `from` to
    /// `to`, and the arc's angle between neighbours, in radians.
    fn largest_step(shares: fn(Vec3) -> Vec3, above: f32, from: Vec3, to: Vec3) -> (f32, f32) {
        const STEPS: usize = 40_000;
        // Planes that read very differently, so a share handed to the wrong plane shows.
        let value = Vec3::new(0.1, 0.9, 0.5);
        let at = |t: f32| shares(from.normalize().lerp(to.normalize(), t).normalize());
        let mut step: f32 = 0.0;
        let mut last = blended(at(0.0), value, above);
        for i in 1..=STEPS {
            let now = blended(at(i as f32 / STEPS as f32), value, above);
            step = step.max((now - last).abs());
            last = now;
        }
        (step, from.angle_between(to) / STEPS as f32)
    }

    /// The arcs of normals that cross a plane's cutoff and the tie of the two smaller components
    /// (the plane picked changes there in the old form), away from the cube's diagonal where the
    /// three planes tie and any blend is steep: a face across a tilted facet, the corner of a
    /// rounded body, a vehicle yawed 45 degrees.
    const ARCS: [(Vec3, Vec3); 5] = [
        // the cutoff of the weakest plane: x grows from 0 on a face that looks along z
        (Vec3::new(0.0, 0.45, 1.0), Vec3::new(0.9, 0.45, 1.0)),
        // the tie of the two smaller components, at a wide and at a narrow margin from the diagonal
        (Vec3::new(0.2, 0.9, 1.0), Vec3::new(0.9, 0.2, 1.0)),
        (Vec3::new(0.6, 0.85, 1.0), Vec3::new(0.85, 0.6, 1.0)),
        // a vertical face turning from looking along x to looking along z (the streaks' input)
        (Vec3::new(1.0, 0.0, 0.2), Vec3::new(0.2, 0.0, 1.0)),
        (Vec3::new(0.0, 1.0, 0.3), Vec3::new(0.7, 1.0, 0.3)),
    ];

    /// B1 of the round 1 review: the plane blend must be continuous in the normal. The old form had
    /// two steps: a plane holding 0.02 of the weight was dropped whole at the cutoff (a step of
    /// 0.02 times the planes' difference), and where the two smaller components tie the middle
    /// plane's whole share went to the other one (a step of that share times the difference: 0.12
    /// at 0.8 of the largest component, 0.32 near the diagonal), which is seam lines on a rounded
    /// corner and a stipple on a car yawed 45 degrees. Fails with the old `plane_shares`.
    #[test]
    fn the_plane_blend_has_no_step_at_the_cutoff_or_at_the_tie_of_the_smaller_components() {
        // A smooth blend moves by its slope times the arc's step: the new form's steepest slope on
        // these arcs is under 2 (measured offline), the old form's is 270 to 9,000 (the steps).
        for (from, to) in ARCS {
            let (step, angle) = largest_step(plane_shares, 0.0, from, to);
            assert!(
                step < 10.0 * angle,
                "{step} per {angle} rad from {from} to {to}"
            );
        }
        let worst = ARCS
            .iter()
            .map(|&(from, to)| {
                let (step, angle) = largest_step(
                    old_plane_shares,
                    shader_numbers(COMMON, "PLANE_CUTOFF")[0],
                    from,
                    to,
                );
                step / angle
            })
            .fold(0.0, f32::max);
        assert!(worst > 100.0, "the old form's steepest slope {worst}");
    }

    /// The look of a flat face does not change: a face that looks along one axis takes only that
    /// plane, whole, as before, and a face a little off an axis (a plane under the cutoff) too.
    #[test]
    fn a_face_on_an_axis_takes_that_plane_whole_as_before() {
        for normal in [Vec3::X, Vec3::Y, Vec3::Z, -Vec3::X, -Vec3::Z] {
            assert_eq!(plane_shares(normal), normal.abs());
            assert_eq!(plane_shares(normal), old_plane_shares(normal));
        }
        for normal in [
            Vec3::new(0.1, 0.0, 1.0),
            Vec3::new(0.05, 0.2, 1.0),
            Vec3::new(0.0, 0.1, 1.0),
        ] {
            let normal = normal.normalize();
            assert!(
                (plane_shares(normal) - Vec3::Z).abs().max_element() < 1.0e-6,
                "{normal}"
            );
        }
        // And where they tie, nothing is NaN: the three planes a third each.
        let diagonal = plane_shares(Vec3::ONE.normalize());
        assert!(
            (diagonal - Vec3::splat(1.0 / 3.0)).abs().max_element() < 1.0e-5,
            "{diagonal}"
        );
    }

    /// The form of the continuous blend, pinned in the shader: the weakest axis's power is taken off
    /// all three (no comparison picks a plane) and the cutoff is taken off every share, and the
    /// callers tap a plane whose share is above 0.
    #[test]
    fn plane_shares_take_off_the_weakest_power_and_the_cutoff_and_the_callers_tap_what_is_left() {
        let shares = function("plane_shares");
        assert!(shares.contains("min(power.x, min(power.y, power.z))"));
        assert!(shares.contains("- vec3<f32>(PLANE_CUTOFF)"));
        assert!(
            !shares.contains("<=") && !shares.contains("select("),
            "a plane picked by comparison"
        );
        assert!(
            !COMMON.contains("> PLANE_CUTOFF"),
            "a plane dropped whole at the cutoff"
        );
        for name in [
            "biplanar_grad",
            "biplanar_fbm",
            "biplanar_tilt_toksvig_grad",
        ] {
            assert!(function(name).contains("if share.x > 0.0 {"), "{name}");
        }
    }

    /// The old streak coordinate in Rust: the position along the face, built from the normal's
    /// azimuth, as `rain_streaks` first drew it. Documents the cause; it describes the old code.
    fn across_from_the_normal(at: Vec2, azimuth: f32) -> f32 {
        let normal = Vec2::from_angle(azimuth);
        let side = Vec2::new(-normal.y, normal.x);
        at.dot(side) / side.length().max(1.0e-3)
    }

    /// At the Zone's distances (the convoy at x -657, the yard fence at 868) one low-poly facet or
    /// a scan's noisy normal (a turn of 0.002 rad) moved the old coordinate by many streak widths,
    /// so every pixel drew its own streak (a stipple); near the origin it moved by a fraction.
    #[test]
    fn a_streak_coordinate_built_from_the_normal_jumps_by_many_widths_at_the_zones_distances() {
        let width = shader_numbers(COMMON, "STREAK_WIDTH")[0];
        let jump_in_widths = |at: Vec2| {
            (across_from_the_normal(at, 0.0) - across_from_the_normal(at, 0.002)).abs() / width
        };
        for (at, least) in [
            (Vec2::new(-657.0, -143.0), 10.0),
            (Vec2::new(868.0, -62.0), 14.0),
        ] {
            let jumped = jump_in_widths(at);
            assert!(jumped > least, "{jumped} widths at {at}");
        }
        let near_the_origin = jump_in_widths(Vec2::new(17.0, 5.0));
        assert!(near_the_origin < 0.5, "{near_the_origin} widths at 17");
    }

    /// `across_the_face` in Rust: the world's horizontal coordinate of the vertical plane the face
    /// looks at most (`at` is the position's (x, z), the normal's (x, z) its azimuth's cosine and
    /// sine).
    fn across_the_face(at: Vec2, azimuth: f32) -> f32 {
        let normal = Vec2::from_angle(azimuth);
        if normal.x.abs() >= normal.y.abs() {
            at.y
        } else {
            at.x
        }
    }

    /// B2 of the round 1 review: the masonry's stain columns and the cordon's stains used the same
    /// coordinate as the streaks did, built from the normal. At the sites' distances (the Institute
    /// at x 853, the yard at 868, the convoy at -657) a turn of 0.002 rad moved it by 1.1 to 5.5
    /// columns (more at the larger x and on a taller lattice), so the 4x difference of the Garage and the brick factory showed chevrons and the
    /// Institute a stipple. The world's coordinate does not move at all with the turn. The old
    /// formula is `across_from_the_normal`, so this describes the old code (it passes with or
    /// without the shader change; the pin below is the one that fails).
    #[test]
    fn a_stain_coordinate_from_the_world_does_not_move_with_a_small_turn_of_the_normal() {
        let columns = [
            shader_numbers(
                include_str!("../../../assets/shaders/weathering/masonry.wesl"),
                "STAIN_COLUMN",
            )[0],
            shader_numbers(
                include_str!("../../../assets/shaders/weathering/cordon.wesl"),
                "STAIN_COLUMN",
            )[0],
        ];
        for column in columns {
            for at in [
                Vec2::new(853.0, 480.0),
                Vec2::new(868.0, -62.0),
                Vec2::new(-657.0, -143.0),
            ] {
                // Well away from the 45 degrees where the face changes the plane it looks at.
                for azimuth in [0.0, 0.7, 1.2, 2.5] {
                    let old = (across_from_the_normal(at, azimuth)
                        - across_from_the_normal(at, azimuth + 0.002))
                    .abs();
                    let new =
                        (across_the_face(at, azimuth) - across_the_face(at, azimuth + 0.002)).abs();
                    assert_eq!(
                        new, 0.0,
                        "the world's coordinate at {at}, azimuth {azimuth}"
                    );
                    assert!(
                        old / column > 1.0,
                        "{} columns at {at}, azimuth {azimuth}",
                        old / column
                    );
                }
            }
        }
    }

    /// No weathering shader builds an along-the-face coordinate from the normal's azimuth: not the
    /// `side` vector `(-n.z, n.x)`, not `dot(world.xz, side)`, not an `atan`. It was the hull's (fix
    /// 3), the rain's (fix 4) and the masonry's and the cordon's (fix 5). Fails with the stain
    /// columns of `masonry.wesl` and `cordon.wesl` as they were.
    #[test]
    fn no_weathering_shader_builds_a_coordinate_from_the_normals_azimuth() {
        let shaders = [
            ("common", COMMON),
            (
                "cordon",
                include_str!("../../../assets/shaders/weathering/cordon.wesl"),
            ),
            (
                "hull",
                include_str!("../../../assets/shaders/weathering/hull.wesl"),
            ),
            (
                "masonry",
                include_str!("../../../assets/shaders/weathering/masonry.wesl"),
            ),
            (
                "wreck",
                include_str!("../../../assets/shaders/weathering/wreck.wesl"),
            ),
        ];
        for (name, source) in shaders {
            let code: String = source
                .lines()
                .map(|line| line.split("//").next().unwrap_or(""))
                .collect::<Vec<_>>()
                .join("\n");
            assert!(!code.contains("dot(world.xz"), "{name}: dot(world.xz, ...)");
            for word in code.split(|c: char| !c.is_alphanumeric() && c != '_') {
                assert!(
                    !matches!(word, "side" | "atan" | "atan2"),
                    "{name}: `{word}`"
                );
            }
        }
    }

    /// The columns and the streaks are laid on the world's coordinates, through the two shared
    /// functions: the masonry's dirt on `vertical_fbm`, the cordon's stains and moss on
    /// `across_the_face`, the rain on `vertical_fbm` (fails without the change).
    #[test]
    fn the_columns_streaks_and_stains_take_their_coordinate_from_the_shared_world_functions() {
        let masonry = include_str!("../../../assets/shaders/weathering/masonry.wesl");
        assert!(masonry.contains("vertical_fbm(world, normal, 61.0 * seed, height / STAIN_STRETCH, STAIN_COLUMN, 2, 2.0 * w)"));
        let cordon = include_str!("../../../assets/shaders/weathering/cordon.wesl");
        assert!(cordon.contains("let across = across_the_face(world, normal);"));
        let vertical = function("vertical_fbm");
        assert!(vertical.contains("plane_shares(vec3<f32>(normal.x, 0.0, normal.z))"));
        assert!(vertical.contains("fbm(vec2<f32>(world.z + offset, up), period, octaves, w)"));
        assert!(vertical.contains("fbm(vec2<f32>(world.x + offset, up), period, octaves, w)"));
        assert_eq!(vertical.matches("fbm(").count(), 2, "one per plane");
        assert!(!vertical.contains("dpdx") && !vertical.contains("dpdy"));
        assert!(
            function("across_the_face")
                .contains("select(world.x, world.z, abs(normal.x) >= abs(normal.z))")
        );
    }

    /// The streaks: the world's coordinate through `vertical_fbm`, the same width, stretch, fade,
    /// smoothstep and vertical weight as before. A version that builds the coordinate from the
    /// normal again fails this and the pin above.
    #[test]
    fn the_rain_streaks_take_the_worlds_coordinates_and_not_one_built_from_the_normal() {
        let streaks = function("rain_streaks");
        assert!(
            !streaks.contains("side") && !streaks.contains("dot(world.xz"),
            "an along-the-face coordinate"
        );
        assert!(streaks.contains(
            "vertical_fbm(world, normal, 0.0, world.y / STREAK_STRETCH, STREAK_WIDTH, 2, 2.0 * w)"
        ));
        assert!(streaks.contains("smoothstep(0.45, 0.7, streaks)"));
        assert!(
            streaks.contains("1.0 - smoothstep(0.3, 0.6, abs(normal.y))"),
            "none on a face that looks up"
        );
        assert!(!streaks.contains("dpdx") && !streaks.contains("dpdy"));
        assert_eq!(shader_numbers(COMMON, "STREAK_WIDTH"), [0.12]);
        assert_eq!(shader_numbers(COMMON, "STREAK_STRETCH"), [12.0]);
    }
}
