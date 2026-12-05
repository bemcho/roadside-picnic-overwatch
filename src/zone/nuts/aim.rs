//! The aim reticle: while a throw is possible, a ring with a small centre dot
//! lies on the ground where a nut (or any carried small thing, thrown with J or
//! R) would come down, the pointer's ground point held to `RANGE`. The ring
//! follows the rendered ground and keeps about the same size on screen at any
//! zoom (clamped); past the range it tightens, dims and goes dashed. Beside it
//! a small translucent miniature shows what would be thrown: the nut while the
//! pouch has one, else the small thing J would throw. A plain reticle: its
//! look depends on the range alone, it marks nothing of the world (no
//! anomaly, water or jelly changes it) and shows no arc.

use bevy::gizmos::config::{GizmoConfig, GizmoConfigGroup, GizmoLineConfig};
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use super::{Aim, NutPouch, RANGE, Thrower};
use crate::player::{Driving, Galosh, Player, cast_to_ground};
use crate::states::{CutScene, InGamePhase, InventoryView};
use crate::ui::{Chosen, map_is_open, thing_to_throw};
use crate::world::Terrain;
use crate::zone::collect::{Collectible, Hoard};
use crate::zone::inventory::{Inventory, Weight};

const HELD_TIGHTEN: f32 = 0.7;
const DOT: f32 = 0.1;
const PREVIEW_ALPHA: f32 = 0.55;
/// The miniature sits this many ring radii to the side and is this fraction of one.
const PREVIEW_SIDE: f32 = 2.0;
const PREVIEW_SIZE: f32 = 0.3;
const RING_PX: f32 = 24.0;
const RING_MIN: f32 = 0.3;
const RING_MAX: f32 = 8.0;
const SEGMENTS: usize = 40;
/// How far over the ground the cross lies; the pale strokes ride a little higher.
const LIFT: f32 = 0.05;
const PALE_LIFT: f32 = 0.02;
const DARK: Color = Color::srgb(0.04, 0.04, 0.05);
const PALE: Color = Color::srgb(0.9, 0.88, 0.8);
const HELD_PALE: Color = Color::srgb(0.55, 0.53, 0.48);

/// The gizmo groups the cross is drawn with, at the near plane like K's
/// outlines so the ground never hides it: a wide dark stroke under a thin pale one.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct AimDark;
#[derive(Default, Reflect, GizmoConfigGroup)]
struct AimPale;

pub(in crate::zone) struct AimPlugin;

impl Plugin for AimPlugin {
    fn build(&self, app: &mut App) {
        let strokes = |width| GizmoConfig {
            line: GizmoLineConfig { width, ..default() },
            depth_bias: -1.0,
            ..default()
        };
        app.insert_gizmo_config(AimDark, strokes(5.0))
            .insert_gizmo_config(AimPale, strokes(2.0))
            .add_systems(Startup, prepare_aim_look)
            .add_systems(
                Update,
                draw_aim_reticle
                    .run_if(in_state(InGamePhase::Running))
                    .run_if(in_state(CutScene::Off))
                    .run_if(not(map_is_open)),
            );
    }
}

/// The horizontal way a throw from `from` toward `to` covers: no farther than `RANGE`.
pub(super) fn across(from: Vec3, to: Vec3) -> Vec2 {
    (to - from).xz().clamp_length_max(RANGE)
}

/// The stalker throws on foot or from the galosh's deck, not from inside a car's armor.
pub(in crate::zone) fn may_throw(
    driving: Option<&Driving>,
    galoshes: &Query<(), With<Galosh>>,
) -> bool {
    driving.is_none_or(|driving| galoshes.contains(driving.0))
}

/// Where the pointer meets the ground, if it does.
pub(super) fn pointer_ground(terrain: &Terrain, window: &Window, cameras: &Aim) -> Option<Vec3> {
    let cursor = window.cursor_position()?;
    let (camera, eye) = cameras.single().ok()?;
    let ray = camera.viewport_to_world(eye, cursor).ok()?;
    cast_to_ground(terrain, ray)
}

/// Where a throw from `from` toward `target` comes down: held to `RANGE`, on
/// the rendered ground the flying nut lands on. Throwing aims at this point,
/// so a target beyond the range, at another height, lands where the cross lies.
pub(in crate::zone) fn landing_point(terrain: &Terrain, from: Vec3, target: Vec3) -> Vec3 {
    let at = from.xz() + across(from, target);
    at.extend(terrain.mesh_height_at(at)).xzy()
}

/// Whether something can be thrown: a nut in the pouch or any small thing carried
/// (a big thing cannot be thrown, so it counts for nothing).
fn has_ammo(nuts_left: usize, small_carried: usize) -> bool {
    nuts_left > 0 || small_carried > 0
}

/// Where the cross lies for a throw from `stalker` toward `target`; nothing
/// when no throw is possible.
fn cross_at(
    terrain: &Terrain,
    stalker: Vec3,
    throws: bool,
    ammo: bool,
    target: Option<Vec3>,
) -> Option<Vec3> {
    if !throws || !ammo {
        return None;
    }
    Some(landing_point(terrain, stalker, target?))
}

/// Ring points on the rendered ground: each one at its own `mesh_height_at`,
/// so the ring follows a slope instead of cutting into it.
fn ring_points(terrain: &Terrain, centre: Vec2, radius: f32) -> [Vec3; SEGMENTS] {
    std::array::from_fn(|i| {
        let turn = std::f32::consts::TAU * i as f32 / SEGMENTS as f32;
        let at = centre + Vec2::from_angle(turn) * radius;
        at.extend(terrain.mesh_height_at(at) + LIFT).xzy()
    })
}

/// The ring's radius in metres for the view's scale: `RING_PX` on screen
/// while that fits `RING_MIN..=RING_MAX`, clamped both ways; tighter at the range limit.
fn ring_radius(pixels_per_metre: f32, held: bool) -> f32 {
    let radius = (RING_PX / pixels_per_metre.max(f32::EPSILON)).clamp(RING_MIN, RING_MAX);
    if held { radius * HELD_TIGHTEN } else { radius }
}

/// Whether the pointer lies past the range, so the landing is held at the limit.
fn is_held(from: Vec3, target: Vec3) -> bool {
    (target - from).xz().length() > RANGE
}

/// How the ring looks: a function of the range limit alone, so no hidden
/// anomaly, water or jelly under the landing can change it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Style {
    pale: Color,
    dashed: bool,
}

fn reticle_style(held: bool) -> Style {
    if held {
        Style {
            pale: HELD_PALE,
            dashed: true,
        }
    } else {
        Style {
            pale: PALE,
            dashed: false,
        }
    }
}

/// What the miniature beside the ring shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Preview {
    Nut,
    Thing(Hoard),
}

/// G's nut while the pouch has one, else the small thing J would throw.
fn preview_for(nuts_left: usize, thing: Option<Collectible>) -> Option<Preview> {
    if nuts_left > 0 {
        return Some(Preview::Nut);
    }
    thing.map(|item| Preview::Thing(item.hoard))
}

/// The translucent miniatures, built once: one shared mesh and material per kind.
#[derive(Resource)]
struct AimLook {
    nut: (Handle<Mesh>, Handle<StandardMaterial>),
    thing: Handle<Mesh>,
    hoards: [Handle<StandardMaterial>; 3],
}

/// The one reused miniature entity and what it shows now.
#[derive(Component)]
struct AimPreview(Option<Preview>);

fn prepare_aim_look(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut ghost = |color: Color| {
        materials.add(StandardMaterial {
            base_color: color.with_alpha(PREVIEW_ALPHA),
            alpha_mode: AlphaMode::Blend,
            unlit: true,
            ..default()
        })
    };
    let look = AimLook {
        nut: (
            meshes.add(Extrusion::new(RegularPolygon::new(1.0, 6), 1.0)),
            ghost(Color::srgb(0.75, 0.76, 0.8)),
        ),
        thing: meshes.add(Sphere::new(1.0)),
        hoards: [
            ghost(Color::srgb(0.95, 0.8, 0.35)),
            ghost(Color::srgb(0.6, 0.65, 0.7)),
            ghost(Color::srgb(0.65, 0.55, 0.45)),
        ],
    };
    commands.spawn((
        AimPreview(None),
        Transform::default(),
        Visibility::Hidden,
        NotShadowCaster,
    ));
    commands.insert_resource(look);
}

impl AimLook {
    fn of(&self, preview: Preview) -> (Handle<Mesh>, Handle<StandardMaterial>) {
        match preview {
            Preview::Nut => self.nut.clone(),
            Preview::Thing(hoard) => {
                let slot = Hoard::ALL.iter().position(|&h| h == hoard).unwrap_or(0);
                (self.thing.clone(), self.hoards[slot].clone())
            }
        }
    }
}

/// How many screen pixels one metre spans at `at`, along the camera's right.
fn pixels_per_metre(camera: &Camera, eye: &GlobalTransform, at: Vec3) -> Option<f32> {
    let here = camera.world_to_viewport(eye, at).ok()?;
    let aside = camera.world_to_viewport(eye, at + eye.right() * 1.0).ok()?;
    Some(here.distance(aside))
}

/// Strokes a closed ring of points.
fn stroke_ring<G: GizmoConfigGroup>(
    gizmos: &mut Gizmos<G>,
    ring: &[Vec3; SEGMENTS],
    lift: f32,
    color: Color,
    step: usize,
) {
    for i in (0..SEGMENTS).step_by(step) {
        let (from, to) = (ring[i], ring[(i + 1) % SEGMENTS]);
        gizmos.line(from + Vec3::Y * lift, to + Vec3::Y * lift, color);
    }
}

/// The aim ring with its centre dot and, beside it, a translucent miniature
/// of the thing to be thrown.
fn draw_aim_reticle(
    (mut dark, mut pale): (Gizmos<AimDark>, Gizmos<AimPale>),
    (terrain, pouch, inventory): (Res<Terrain>, Res<NutPouch>, Res<Inventory>),
    (window, cameras): (Single<&Window, With<PrimaryWindow>>, Aim),
    (stalkers, galoshes): (Thrower, Query<(), With<Galosh>>),
    (view, chosen): (Res<State<InventoryView>>, Res<Chosen>),
    (look, mut commands): (Option<Res<AimLook>>, Commands),
    // `Without<Player>` proves this `&mut Transform` disjoint from `Thrower`'s `&Transform`;
    // without it Bevy refuses the system (B0001) on the first frame.
    mut preview: Single<
        (Entity, &mut AimPreview, &mut Transform, &mut Visibility),
        Without<Player>,
    >,
) {
    let (entity, shown, pose, visibility) = &mut *preview;
    **visibility = Visibility::Hidden;
    let Ok((stalker, driving)) = stalkers.single() else {
        return;
    };
    let target = pointer_ground(&terrain, &window, &cameras);
    let throws = may_throw(driving, &galoshes);
    let ammo = has_ammo(
        usize::from(pouch.remaining()),
        inventory.count(Weight::Small),
    );
    let Some(centre) = cross_at(&terrain, stalker.translation, throws, ammo, target) else {
        return;
    };
    let held = target.is_some_and(|target| is_held(stalker.translation, target));
    let Ok((camera, eye)) = cameras.single() else {
        return;
    };
    let Some(scale) = pixels_per_metre(camera, eye, centre) else {
        return;
    };
    let radius = ring_radius(scale, held);
    let style = reticle_style(held);
    let ring = ring_points(&terrain, centre.xz(), radius);
    // A dashed ring skips every other segment.
    let step = if style.dashed { 2 } else { 1 };
    stroke_ring(&mut dark, &ring, LIFT, DARK, step);
    stroke_ring(&mut pale, &ring, LIFT + PALE_LIFT, style.pale, step);
    let dot = ring_points(&terrain, centre.xz(), radius * DOT);
    stroke_ring(&mut pale, &dot, LIFT + PALE_LIFT, style.pale, 1);

    let Some(look) = look else {
        return;
    };
    let thing = thing_to_throw(&view, &inventory, &chosen)
        .filter(|&item| Weight::of(item) == Weight::Small);
    let Some(kind) = preview_for(usize::from(pouch.remaining()), thing) else {
        return;
    };
    if shown.0 != Some(kind) {
        let (mesh, material) = look.of(kind);
        commands
            .entity(*entity)
            .insert((Mesh3d(mesh), MeshMaterial3d(material)));
        shown.0 = Some(kind);
    }
    // Beside the ring, on the camera's right, hovering a little over the ground.
    let side = Vec2::new(eye.right().x, eye.right().z).normalize_or(Vec2::X);
    let at = centre.xz() + side * radius * PREVIEW_SIDE;
    let size = radius * PREVIEW_SIZE;
    pose.translation = at.extend(terrain.mesh_height_at(at) + size + LIFT).xzy();
    pose.scale = Vec3::splat(size);
    **visibility = Visibility::Inherited;
}

#[cfg(test)]
mod tests {
    use super::super::{GRAVITY, lob};
    use super::*;

    /// Where a nut thrown with `velocity` from `from` comes down to `floor`.
    fn lands(from: Vec3, mut velocity: Vec3, floor: f32) -> Vec3 {
        let mut at = from;
        let dt = 1.0 / 240.0;
        while at.y > floor || velocity.y > 0.0 {
            velocity.y -= GRAVITY * dt;
            at += velocity * dt;
        }
        at
    }

    fn cross(stalker: Vec3, pouch: u8, throws: bool, target: Option<Vec3>) -> Option<Vec3> {
        let terrain = Terrain::new();
        cross_at(&terrain, stalker, throws, pouch > 0, target)
    }

    #[test]
    fn the_cross_lies_where_the_nut_lands_inside_and_beyond_range() {
        let terrain = Terrain::new();
        let stalker = Vec3::new(40.0, terrain.mesh_height_at(Vec2::new(40.0, -20.0)), -20.0);
        let hand = stalker + Vec3::Y * 1.5;
        for metres in [4.0, 12.0, 30.0] {
            let at = stalker.xz() + Vec2::new(0.6, 0.8) * metres;
            let target = at.extend(terrain.mesh_height_at(at)).xzy();
            let found = cross(stalker, 5, true, Some(target)).expect("a cross");
            // The throw aims at the landing point, as `throw_nut` does.
            let aimed = landing_point(&terrain, stalker, target);
            let landed = lands(hand, lob(hand, aimed), found.y);
            assert!(
                found.xz().distance(landed.xz()) < 0.2,
                "{metres} m: {found}"
            );
            let along = found.xz().distance(stalker.xz());
            assert!(
                (along - metres.min(RANGE)).abs() < 1e-3,
                "{metres} m: {along}"
            );
        }
    }

    #[test]
    fn any_nut_or_small_thing_is_ammo_and_a_big_one_alone_is_not() {
        assert!(has_ammo(3, 0), "nuts only");
        assert!(has_ammo(0, 1), "a small thing only");
        assert!(has_ammo(3, 2), "both");
        assert!(!has_ammo(0, 0), "neither, a big thing alone included");
    }

    #[test]
    fn no_cross_when_no_throw_is_possible() {
        let stalker = Vec3::new(40.0, 0.0, -20.0);
        let target = Some(Vec3::new(44.0, 0.0, -20.0));
        assert!(cross(stalker, 5, true, target).is_some());
        assert!(cross(stalker, 0, true, target).is_none(), "pouch empty");
        assert!(cross(stalker, 5, false, target).is_none(), "in a car");
        assert!(
            cross(stalker, 5, true, None).is_none(),
            "pointer off the ground"
        );
    }

    fn flat(terrain: &Terrain, at: Vec2) -> Vec3 {
        at.extend(terrain.mesh_height_at(at)).xzy()
    }

    #[test]
    fn the_ring_hugs_the_rendered_ground_on_a_slope() {
        let terrain = Terrain::new();
        // Find a steep spot: the steepest of a coarse sweep.
        let (mut steepest, mut at) = (0.0, Vec2::ZERO);
        for i in 0..200 {
            let p = Vec2::new(-900.0 + i as f32 * 9.0, 300.0);
            let drop =
                (terrain.mesh_height_at(p) - terrain.mesh_height_at(p + Vec2::X * 2.0)).abs();
            if drop > steepest {
                (steepest, at) = (drop, p);
            }
        }
        assert!(steepest > 0.3, "no slope found: {steepest}");
        let ring = ring_points(&terrain, at, 1.0);
        for point in ring {
            let ground = terrain.mesh_height_at(point.xz());
            assert!(
                (point.y - ground - LIFT).abs() < 1e-4,
                "{point} over {ground}"
            );
            assert!((point.xz().distance(at) - 1.0).abs() < 1e-4);
        }
        let lo = ring.iter().map(|p| p.y).fold(f32::MAX, f32::min);
        let hi = ring.iter().map(|p| p.y).fold(f32::MIN, f32::max);
        assert!(hi - lo > 0.05, "a flat ring on a slope: {}", hi - lo);
    }

    #[test]
    fn the_ring_keeps_its_screen_size_within_its_clamp() {
        // Pixels per metre from over the shoulder (large) out to the whole map (tiny).
        for ppm in [400.0, 100.0, 30.0, 8.0, 2.0, 0.5, 0.05] {
            let r = ring_radius(ppm, false);
            assert!((RING_MIN..=RING_MAX).contains(&r), "{ppm}: {r}");
            let px = r * ppm;
            if (RING_PX / ppm) > RING_MIN && (RING_PX / ppm) < RING_MAX {
                assert!((px - RING_PX).abs() < 1e-3, "{ppm}: {px} px");
            }
        }
        assert!(ring_radius(1e-6, false) <= RING_MAX, "far zoom clamps");
        assert!(ring_radius(1e6, false) >= RING_MIN, "near zoom clamps");
    }

    #[test]
    fn past_the_range_the_landing_is_held_and_the_ring_tightens_and_dashes() {
        let from = Vec3::new(10.0, 0.0, 10.0);
        assert!(!is_held(from, from + Vec3::X * (RANGE - 0.5)));
        assert!(is_held(from, from + Vec3::X * (RANGE + 0.5)));
        assert!(is_held(from, from + Vec3::new(30.0, 5.0, 40.0)));
        assert!(ring_radius(50.0, true) < ring_radius(50.0, false));
        let (held, free) = (reticle_style(true), reticle_style(false));
        assert!(held.dashed && !free.dashed);
        assert_ne!(held.pale, free.pale, "dimmer when held");
    }

    #[test]
    fn the_reticle_looks_the_same_over_a_hidden_anomaly_water_or_dry() {
        // The style is a function of the range limit alone: no anomaly, water
        // or jelly is an input, so none can be given away.
        let terrain = Terrain::new();
        let water = Vec2::new(-300.0, 100.0);
        let from = flat(&terrain, water - Vec2::X * 4.0);
        let over_water = flat(&terrain, water);
        let over_land = flat(&terrain, Vec2::new(44.0, -20.0));
        let near = |target: Vec3| is_held(from, from + (target - from).normalize() * 4.0);
        assert_eq!(
            reticle_style(near(over_water)),
            reticle_style(near(over_land))
        );
    }

    #[test]
    fn the_miniature_is_the_nut_first_else_the_thing_to_throw() {
        let item = |hoard| Collectible { hoard, id: 3 };
        assert_eq!(preview_for(0, None), None);
        assert_eq!(preview_for(4, None), Some(Preview::Nut));
        assert_eq!(
            preview_for(0, Some(item(Hoard::Artifact))),
            Some(Preview::Thing(Hoard::Artifact))
        );
        assert_eq!(
            preview_for(2, Some(item(Hoard::Prop))),
            Some(Preview::Nut),
            "G's nut shows while the pouch has one"
        );
    }
}
