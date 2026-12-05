//! The aim reticle: while a throw is possible, a ring with a small centre dot
//! lies on the ground where a nut (or any carried small thing, thrown with J or
//! R) would come down, the pointer's ground point held to `RANGE`. The ring
//! follows the rendered ground and keeps about the same size on screen at any
//! zoom (clamped); past the range it tightens, dims and goes dashed. Beside it
//! a small translucent miniature shows what would be thrown: the nut while the
//! pouch has one, else the small thing J would throw, as its own model
//! (an artifact's medium scene, a prop's kit mesh, the stash flask). A plain reticle: its
//! look depends on the range alone, it marks nothing of the world (no
//! anomaly, water or jelly changes it) and shows no arc.

use bevy::gizmos::config::{GizmoConfig, GizmoConfigGroup, GizmoLineConfig};
use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy::world_serialization::{WorldAssetRoot, WorldInstanceReady};

use super::{Aim, NUT_SIZE, NUT_THICKNESS, NutLook, NutPouch, RANGE, Thrower, prepare_nuts};
use crate::assets::{self, ARTIFACT_PREVIEWS, zone::ZoneProp};
use crate::player::{Driving, Galosh, Player, cast_to_ground};
use crate::states::{AppState, CutScene, InGamePhase, InventoryView};
use crate::ui::{Chosen, MapOverlay, map_is_open, thing_to_throw};
use crate::world::{DressingKit, Terrain, carryable};
use crate::zone::artifacts::ARTIFACTS;
use crate::zone::collect::{Collectible, Hoard};
use crate::zone::inventory::{Inventory, Weight};

const HELD_TIGHTEN: f32 = 0.7;
const DOT: f32 = 0.1;
const PREVIEW_ALPHA: f32 = 0.55;
/// The miniature sits this many ring radii to the side and is this fraction of one.
const PREVIEW_SIDE: f32 = 2.0;
const PREVIEW_SIZE: f32 = 0.5;
const RING_PX: f32 = 24.0;
const RING_MIN: f32 = 0.3;
const RING_MAX: f32 = 8.0;
const SEGMENTS: usize = 36;
/// Segments per dash, and per gap, of a dashed ring.
const DASH: usize = 3;
/// How far over the ground the cross lies; the pale strokes ride a little higher.
const LIFT: f32 = 0.05;
const PALE_LIFT: f32 = 0.02;
/// Gap between the miniature's base and the sampled surface.
const PREVIEW_LIFT: f32 = 0.02;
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
            .add_systems(
                OnEnter(AppState::InGame),
                prepare_aim_look.after(prepare_nuts),
            )
            .add_systems(OnExit(AppState::InGame), clear_aim_look)
            .add_systems(
                Update,
                (
                    (draw_aim_reticle, swap_preview_model)
                        .chain()
                        .run_if(reticle_is_drawn),
                    // Whenever the reticle is not drawn, the miniature goes too.
                    hide_aim_preview.run_if(not(reticle_is_drawn)),
                )
                    .run_if(in_state(AppState::InGame)),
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
    Thing(Collectible),
}

/// G's nut while the pouch has one, else the small thing J would throw.
fn preview_for(nuts_left: usize, thing: Option<Collectible>) -> Option<Preview> {
    if nuts_left > 0 {
        return Some(Preview::Nut);
    }
    thing.map(Preview::Thing)
}

/// The translucent miniatures' inputs, built once: the nut's mesh, a
/// stand-in sphere and one preloaded handle per artifact kind.
#[derive(Resource)]
struct AimLook {
    nut: (Handle<Mesh>, Handle<StandardMaterial>),
    /// The stand-in for a thing with no model of its own.
    sphere: Handle<Mesh>,
    hoards: [Handle<StandardMaterial>; Hoard::ALL.len()],
    /// The artifacts' medium scenes, in `ARTIFACT_PREVIEWS` order: the files
    /// the hangar and `preload_game_assets` already hold, never a 4K scan.
    artifacts: [Handle<WorldAsset>; ARTIFACT_PREVIEWS.len()],
    /// The stash loot's flask (the lead canister's mesh), as `spawn_stashes` draws it.
    flask: Handle<Mesh>,
}

/// The one reused miniature entity and what it shows now. Its model is a
/// child, replaced whenever `Preview` changes: a fresh mesh entity brings a
/// fresh `Aabb`, where a swapped `Mesh3d` would keep the old mesh's box.
#[derive(Component)]
struct AimPreview(Option<Preview>);

fn prepare_aim_look(
    mut commands: Commands,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    (nuts, server): (Res<NutLook>, Res<AssetServer>),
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
        // The hex nut's own mesh, in a translucent material of its own.
        nut: (nuts.heap().0, ghost(Color::srgb(0.75, 0.76, 0.8))),
        sphere: meshes.add(Sphere::new(0.5)),
        hoards: Hoard::ALL.map(|hoard| ghost(hoard_tint(hoard))),
        artifacts: ARTIFACT_PREVIEWS
            .map(|path| server.load(GltfAssetLabel::Scene(0).from_asset(path))),
        flask: assets::load_single_primitive(&server, ZoneProp::LeadCanister.model().near).0,
    };
    commands.spawn((
        AimPreview(None),
        Transform::default(),
        Visibility::Hidden,
        NotShadowCaster,
    ));
    commands.insert_resource(look);
}

/// The tint of the sphere standing for a thing of this hoard with no model.
fn hoard_tint(hoard: Hoard) -> Color {
    match hoard {
        Hoard::Artifact => Color::srgb(0.95, 0.8, 0.35),
        Hoard::Stash => Color::srgb(0.6, 0.65, 0.7),
        Hoard::Prop => Color::srgb(0.65, 0.55, 0.45),
    }
}

fn clear_aim_look(mut commands: Commands, previews: Query<Entity, With<AimPreview>>) {
    for preview in &previews {
        commands.entity(preview).despawn();
    }
    commands.remove_resource::<AimLook>();
}

/// Whether the reticle is drawn: running, no cut scene, the map shut. The
/// miniature follows it, so it never hangs frozen in the world. The two states
/// exist only in `AppState::InGame`, and Bevy evaluates every run condition of a
/// system (the `in_state` that guards it too), so outside the game they are
/// optional and mean "not drawn" rather than a panic at the splash.
fn reticle_is_drawn(
    phase: Option<Res<State<InGamePhase>>>,
    scene: Option<Res<State<CutScene>>>,
    maps: Query<&Visibility, With<MapOverlay>>,
) -> bool {
    let (Some(phase), Some(scene)) = (phase, scene) else {
        return false;
    };
    *phase.get() == InGamePhase::Running && *scene.get() == CutScene::Off && !map_is_open(maps)
}

/// The miniature is not shown while the reticle is not drawn (paused, dead,
/// a cut scene, the map open).
fn hide_aim_preview(mut previews: Query<&mut Visibility, With<AimPreview>>) {
    for mut visibility in &mut previews {
        visibility.set_if_neq(Visibility::Hidden);
    }
}

/// What a miniature is made of.
enum Shape {
    /// The hex nut, laid flat.
    Nut,
    /// A stand-in sphere tinted for the hoard.
    Sphere(Hoard),
    /// An artifact's medium scene.
    Scene(Handle<WorldAsset>),
    /// A mesh with the paint it is drawn with (`None`: the hoard's tint).
    Mesh(Handle<Mesh>, Option<Handle<StandardMaterial>>, Hoard),
}

impl AimLook {
    /// The model for `preview`; a sphere where the thing has none.
    fn shape(&self, preview: Preview, kit: Option<&DressingKit>) -> Shape {
        let Preview::Thing(item) = preview else {
            return Shape::Nut;
        };
        let stand_in = Shape::Sphere(item.hoard);
        match item.hoard {
            Hoard::Artifact => ARTIFACTS
                .get(usize::from(item.id))
                .and_then(|row| self.artifacts.get(row.kind.index()))
                .map_or(stand_in, |scene| Shape::Scene(scene.clone())),
            Hoard::Stash => Shape::Mesh(self.flask.clone(), None, item.hoard),
            Hoard::Prop => carryable(item.id)
                .and_then(|(prop, _)| kit?.prop_mesh(prop))
                .map_or(stand_in, |(mesh, paint)| {
                    Shape::Mesh(mesh, Some(paint), item.hoard)
                }),
        }
    }
}

/// The paint of a miniature: `source`, translucent.
fn ghosted(source: &StandardMaterial) -> StandardMaterial {
    StandardMaterial {
        base_color: source.base_color.with_alpha(PREVIEW_ALPHA),
        alpha_mode: AlphaMode::Blend,
        ..source.clone()
    }
}

/// The smallest and largest corner of a mesh's vertices.
fn mesh_bounds(mesh: &Mesh) -> Option<(Vec3, Vec3)> {
    let positions = mesh.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?;
    let first = Vec3::from(*positions.first()?);
    Some(positions.iter().fold((first, first), |(min, max), &p| {
        (min.min(Vec3::from(p)), max.max(Vec3::from(p)))
    }))
}

/// The pose that centres the box `min..max` horizontally with its bottom at
/// -0.5 and its longest side one unit; `None` for a box with no size.
fn fit_unit(min: Vec3, max: Vec3) -> Option<Transform> {
    let longest = (max - min).max_element();
    (longest > f32::EPSILON).then(|| {
        let scale = longest.recip();
        let centre = (min + max) * 0.5;
        let base = Vec3::new(centre.x, min.y, centre.z);
        Transform::from_translation(-base * scale - Vec3::Y * 0.5).with_scale(Vec3::splat(scale))
    })
}

/// Lay the extruded nut flat, one unit across, with its bottom at -0.5.
fn nut_pose() -> Transform {
    let scale = (2.0 * NUT_SIZE).recip();
    Transform::from_xyz(0.0, NUT_THICKNESS * scale * 0.5 - 0.5, 0.0)
        .with_rotation(Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2))
        .with_scale(Vec3::splat(scale))
}

/// Builds the model under the miniature whenever what it shows changes.
/// Each model is one unit across, so the miniature's own scale sets its size.
fn swap_preview_model(
    mut commands: Commands,
    previews: Query<(Entity, &AimPreview), Changed<AimPreview>>,
    (look, kit): (Option<Res<AimLook>>, Option<Res<DressingKit>>),
    (meshes, mut materials): (Res<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
) {
    let Some(look) = look else {
        return;
    };
    for (root, shown) in &previews {
        commands.entity(root).despawn_children();
        let Some(preview) = shown.0 else {
            continue;
        };
        let shape = look.shape(preview, kit.as_deref());
        let (model, pose, paint) = match shape {
            Shape::Nut => (look.nut.0.clone(), nut_pose(), look.nut.1.clone()),
            Shape::Scene(scene) => {
                commands
                    .spawn((
                        ChildOf(root),
                        WorldAssetRoot(scene),
                        scene_pose(),
                        NotShadowCaster,
                    ))
                    .observe(ghost_scene);
                continue;
            }
            Shape::Sphere(hoard) => (
                look.sphere.clone(),
                Transform::default(),
                tint_of(&look, hoard),
            ),
            Shape::Mesh(mesh, source, hoard) => {
                let fit = meshes
                    .get(&mesh)
                    .and_then(mesh_bounds)
                    .and_then(|(min, max)| fit_unit(min, max));
                let paint = source
                    .and_then(|source| materials.get(&source).map(ghosted))
                    .map(|ghost| materials.add(ghost))
                    .unwrap_or_else(|| tint_of(&look, hoard));
                (mesh, fit.unwrap_or_default(), paint)
            }
        };
        commands.spawn((
            ChildOf(root),
            Mesh3d(model),
            MeshMaterial3d(paint),
            pose,
            NotShadowCaster,
        ));
    }
}

fn tint_of(look: &AimLook, hoard: Hoard) -> Handle<StandardMaterial> {
    let slot = Hoard::ALL.iter().position(|&h| h == hoard).unwrap_or(0);
    look.hoards[slot].clone()
}

/// Once an artifact's scene is in, gives every mesh a translucent copy of
/// its own paint (one per source material), so the miniature is the model
/// seen through a ghost, not a flat blob.
fn ghost_scene(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    painted: Query<&MeshMaterial3d<StandardMaterial>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let mut ghosts: HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>> =
        HashMap::default();
    for entity in children.iter_descendants(ready.entity) {
        let Ok(MeshMaterial3d(source)) = painted.get(entity) else {
            continue;
        };
        let ghost = match ghosts.get(&source.id()) {
            Some(ghost) => ghost.clone(),
            None => {
                let Some(copy) = materials.get(source).map(ghosted) else {
                    continue;
                };
                let ghost = materials.add(copy);
                ghosts.insert(source.id(), ghost.clone());
                ghost
            }
        };
        commands
            .entity(entity)
            .insert((MeshMaterial3d(ghost), NotShadowCaster));
    }
}

/// How many screen pixels one metre spans at `at`, along the camera's right.
fn pixels_per_metre(camera: &Camera, eye: &GlobalTransform, at: Vec3) -> Option<f32> {
    let here = camera.world_to_viewport(eye, at).ok()?;
    let aside = camera.world_to_viewport(eye, at + eye.right() * 1.0).ok()?;
    Some(here.distance(aside))
}

/// Strokes a closed ring of points, in dashes of `DASH` segments with gaps as long when `dashed`.
fn stroke_ring<G: GizmoConfigGroup>(
    gizmos: &mut Gizmos<G>,
    ring: &[Vec3; SEGMENTS],
    lift: f32,
    color: Color,
    dashed: bool,
) {
    for i in (0..SEGMENTS).filter(|i| !dashed || (i / DASH).is_multiple_of(2)) {
        let (from, to) = (ring[i], ring[(i + 1) % SEGMENTS]);
        gizmos.line(from + Vec3::Y * lift, to + Vec3::Y * lift, color);
    }
}

/// What the ring looks like and where, decided from the stalker, the pointer
/// and the view's scale alone: nothing of the world under the landing (an
/// anomaly, water, jelly) is an input, so none can show through it.
#[derive(Debug, PartialEq)]
struct Reticle {
    centre: Vec3,
    held: bool,
    radius: f32,
    style: Style,
}

fn reticle(
    terrain: &Terrain,
    stalker: Vec3,
    (throws, ammo): (bool, bool),
    target: Option<Vec3>,
    pixels_per_metre: f32,
) -> Option<Reticle> {
    let centre = cross_at(terrain, stalker, throws, ammo, target)?;
    let held = target.is_some_and(|target| is_held(stalker, target));
    Some(Reticle {
        centre,
        held,
        radius: ring_radius(pixels_per_metre, held),
        style: reticle_style(held),
    })
}

/// Draws the ring with its centre dot.
fn draw_ring(
    (dark, pale): (&mut Gizmos<AimDark>, &mut Gizmos<AimPale>),
    terrain: &Terrain,
    ring: &Reticle,
) {
    let points = ring_points(terrain, ring.centre.xz(), ring.radius);
    let dashed = ring.style.dashed;
    stroke_ring(dark, &points, LIFT, DARK, dashed);
    stroke_ring(pale, &points, LIFT + PALE_LIFT, ring.style.pale, dashed);
    let dot = ring_points(terrain, ring.centre.xz(), ring.radius * DOT);
    stroke_ring(dark, &dot, LIFT, DARK, false);
    stroke_ring(pale, &dot, LIFT + PALE_LIFT, ring.style.pale, false);
}

/// The aim ring with its centre dot and, beside it, a translucent miniature
/// of the thing to be thrown.
fn draw_aim_reticle(
    (mut dark, mut pale): (Gizmos<AimDark>, Gizmos<AimPale>),
    (terrain, pouch, inventory): (Res<Terrain>, Res<NutPouch>, Res<Inventory>),
    (window, cameras): (Single<&Window, With<PrimaryWindow>>, Aim),
    (stalkers, galoshes): (Thrower, Query<(), With<Galosh>>),
    (view, chosen): (Res<State<InventoryView>>, Res<Chosen>),
    // `Without<Player>` proves this `&mut Transform` disjoint from `Thrower`'s `&Transform`;
    // without it Bevy refuses the system (B0001) on the first frame.
    mut preview: Single<(&mut AimPreview, &mut Transform, &mut Visibility), Without<Player>>,
) {
    let (shown, pose, visibility) = &mut *preview;
    let placed = 'reticle: {
        let Ok((stalker, driving)) = stalkers.single() else {
            break 'reticle None;
        };
        let Ok((camera, eye)) = cameras.single() else {
            break 'reticle None;
        };
        let target = pointer_ground(&terrain, &window, &cameras);
        let ammo = has_ammo(
            usize::from(pouch.remaining()),
            inventory.count(Weight::Small),
        );
        let throws = may_throw(driving, &galoshes);
        let Some(scale) = target
            .and_then(|at| cross_at(&terrain, stalker.translation, throws, ammo, Some(at)))
            .and_then(|centre| pixels_per_metre(camera, eye, centre))
        else {
            break 'reticle None;
        };
        let Some(ring) = reticle(&terrain, stalker.translation, (throws, ammo), target, scale)
        else {
            break 'reticle None;
        };
        draw_ring((&mut dark, &mut pale), &terrain, &ring);
        let thing = thing_to_throw(&view, &inventory, &chosen)
            .filter(|&item| Weight::of(item) == Weight::Small);
        let Some(kind) = preview_for(usize::from(pouch.remaining()), thing) else {
            break 'reticle None;
        };
        // Only a change touches the component, so `swap_preview_model` runs once per change.
        if shown.0 != Some(kind) {
            shown.0 = Some(kind);
        }
        Some((ring, eye.right()))
    };
    match placed {
        Some((ring, right)) => {
            place_preview(&terrain, pose, &ring, right);
            visibility.set_if_neq(Visibility::Inherited);
        }
        None => {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

/// The artifact scenes have their origin at the base and their longest side
/// one unit. Like the other models, their base belongs half a unit below
/// the miniature's origin.
fn scene_pose() -> Transform {
    Transform::from_xyz(0.0, -0.5, 0.0)
}

/// Where a miniature of `size` metres rests at `at`: on the ground, or on
/// the water's surface over a pond so it never sinks out of sight (the ring
/// stays on the ground).
fn rest_height(terrain: &Terrain, at: Vec2, size: f32) -> f32 {
    terrain.mesh_height_at(at) + terrain.water_depth_at(at.x, at.y) + size * 0.5 + PREVIEW_LIFT
}

/// Puts the miniature beside the ring, on the camera's right, a little over
/// the ground. Its model is one unit across: the scale is its size.
fn place_preview(terrain: &Terrain, pose: &mut Transform, ring: &Reticle, right: Dir3) {
    let side = Vec2::new(right.x, right.z).normalize_or(Vec2::X);
    let at = ring.centre.xz() + side * ring.radius * PREVIEW_SIDE;
    let size = ring.radius * PREVIEW_SIZE * 2.0;
    pose.translation = at.extend(rest_height(terrain, at, size)).xzy();
    pose.scale = Vec3::splat(size);
}

#[cfg(test)]
mod tests {
    use super::super::{GRAVITY, lob};
    use super::*;

    #[test]
    fn a_base_origin_scene_stands_on_the_ground_not_half_a_model_above_it() {
        // The root's origin sits size / 2 above the ground; the scene's base is at its origin.
        let size = 2.0;
        let base =
            rest_height(&Terrain::new(), Vec2::ZERO, size) + scene_pose().translation.y * size;
        let ground = Terrain::new().mesh_height_at(Vec2::ZERO);
        assert!(
            (base - ground - PREVIEW_LIFT).abs() < 1e-4,
            "scene base {base} must be the ground {ground} plus the lift"
        );
    }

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

    /// The way the water tests aim from their spot.
    const HEADING: Vec2 = Vec2::new(0.6, 0.8);

    /// A deep-water spot whose landings along `HEADING` (4 m, just inside the
    /// range, the range itself) are wet too, and a dry one, on the real terrain.
    fn wet_and_dry(terrain: &Terrain) -> (Vec2, Vec2) {
        let spots = || {
            (-1500..1500).step_by(25).flat_map(|x| {
                (-1500..1500)
                    .step_by(25)
                    .map(move |z| Vec2::new(x as f32, z as f32))
            })
        };
        let wet = spots().find(|at| {
            terrain.water_depth_at(at.x, at.y) > 0.5
                && [4.0, RANGE - 0.1, RANGE].iter().all(|metres| {
                    let landing = *at + HEADING * *metres;
                    terrain.water_depth_at(landing.x, landing.y) > 0.05
                })
        });
        let dry = spots().find(|at| terrain.water_depth_at(at.x, at.y) == 0.0);
        (
            wet.expect("a lake wider than the range somewhere"),
            dry.expect("dry land somewhere"),
        )
    }

    #[test]
    fn the_reticle_looks_the_same_over_a_hidden_anomaly_water_or_dry() {
        // Nothing but the range reaches the style: the same stalker, the same
        // distance, over deep water and over dry land, inside and past the range.
        let terrain = Terrain::new();
        let (wet, dry) = wet_and_dry(&terrain);
        for metres in [4.0, RANGE - 0.1, RANGE + 6.0] {
            let look = |at: Vec2| {
                let stalker = flat(&terrain, at);
                let target = flat(&terrain, at + HEADING * metres);
                reticle(&terrain, stalker, (true, true), Some(target), 40.0)
            };
            let (over_water, over_land) = (look(wet), look(dry));
            let (Some(water), Some(land)) = (over_water, over_land) else {
                panic!("no reticle at {metres} m");
            };
            // The landing is wet: the look is the same although water lies under it.
            let landing = water.centre;
            assert!(
                terrain.water_depth_at(landing.x, landing.z) > 0.05,
                "{metres} m: the landing {landing} is dry"
            );
            assert_eq!(
                (water.held, water.radius, water.style),
                (land.held, land.radius, land.style),
                "{metres} m"
            );
        }
        let held = reticle(
            &terrain,
            flat(&terrain, dry),
            (true, true),
            Some(flat(&terrain, dry + Vec2::X * 20.0)),
            40.0,
        );
        assert_eq!(
            held.map(|r| r.held),
            Some(true),
            "the check reaches the held state"
        );
    }

    #[test]
    fn the_miniature_rests_on_the_water_not_under_it() {
        let terrain = Terrain::new();
        let (wet, dry) = wet_and_dry(&terrain);
        let size = 0.4;
        let depth = terrain.water_depth_at(wet.x, wet.y);
        assert!(depth > 0.5);
        let surface = terrain.mesh_height_at(wet) + depth;
        let wet_rest = rest_height(&terrain, wet, size);
        assert!(
            (wet_rest - (surface + size * 0.5 + PREVIEW_LIFT)).abs() < 1e-4,
            "{wet_rest} over a surface at {surface}"
        );
        let dry_rest = rest_height(&terrain, dry, size);
        assert!(
            (dry_rest - (terrain.mesh_height_at(dry) + size * 0.5 + PREVIEW_LIFT)).abs() < 1e-4
        );
    }

    /// An app with the states the reticle's conditions read, running `hide_aim_preview`
    /// as the plugin schedules it, and a visible miniature.
    fn hiding_app() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .init_state::<AppState>()
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .add_systems(Update, hide_aim_preview.run_if(not(reticle_is_drawn)));
        let preview = app
            .world_mut()
            .spawn((AimPreview(Some(Preview::Nut)), Visibility::Inherited))
            .id();
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::InGame);
        app.update();
        app.update();
        (app, preview)
    }

    fn visibility(app: &App, preview: Entity) -> Visibility {
        *app.world().get::<Visibility>(preview).expect("visibility")
    }

    #[test]
    fn the_reticle_conditions_do_not_panic_before_the_game_states_exist() {
        // The splash: `AppState` is not InGame, so neither sub-state resource exists.
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .init_state::<AppState>()
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .add_systems(
                Update,
                (
                    (|| panic!("the reticle is not drawn at the splash")).run_if(reticle_is_drawn),
                    hide_aim_preview.run_if(not(reticle_is_drawn)),
                )
                    .run_if(in_state(AppState::InGame)),
            );
        assert!(app.world().get_resource::<State<InGamePhase>>().is_none());
        app.update();
        app.update();
    }

    #[test]
    fn the_miniature_hides_in_each_state_the_reticle_is_not_drawn() {
        let (mut app, preview) = hiding_app();
        assert_eq!(
            visibility(&app, preview),
            Visibility::Inherited,
            "running, no scene, no map: drawn"
        );
        let settle = |app: &mut App| {
            app.update();
            app.update();
        };
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Paused);
        settle(&mut app);
        assert_eq!(visibility(&app, preview), Visibility::Hidden, "paused");
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Running);
        app.world_mut()
            .entity_mut(preview)
            .insert(Visibility::Inherited);
        settle(&mut app);
        assert_eq!(visibility(&app, preview), Visibility::Inherited, "resumed");
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Dead);
        settle(&mut app);
        assert_eq!(visibility(&app, preview), Visibility::Hidden, "dead");
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Running);
        app.world_mut()
            .entity_mut(preview)
            .insert(Visibility::Inherited);
        settle(&mut app);
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Playing);
        settle(&mut app);
        assert_eq!(visibility(&app, preview), Visibility::Hidden, "a cut scene");
        app.world_mut()
            .resource_mut::<NextState<CutScene>>()
            .set(CutScene::Off);
        app.world_mut()
            .entity_mut(preview)
            .insert(Visibility::Inherited);
        settle(&mut app);
        assert_eq!(visibility(&app, preview), Visibility::Inherited);
        let map = app
            .world_mut()
            .spawn((MapOverlay, Visibility::Visible))
            .id();
        settle(&mut app);
        assert_eq!(
            visibility(&app, preview),
            Visibility::Hidden,
            "the map open"
        );
        app.world_mut().entity_mut(map).insert(Visibility::Hidden);
        app.world_mut()
            .entity_mut(preview)
            .insert(Visibility::Inherited);
        settle(&mut app);
        assert_eq!(
            visibility(&app, preview),
            Visibility::Inherited,
            "the map shut"
        );
    }

    #[test]
    fn the_miniature_is_the_nut_first_else_the_thing_to_throw() {
        let item = |hoard| Collectible { hoard, id: 3 };
        assert_eq!(preview_for(0, None), None);
        assert_eq!(preview_for(4, None), Some(Preview::Nut));
        assert_eq!(
            preview_for(0, Some(item(Hoard::Artifact))),
            Some(Preview::Thing(item(Hoard::Artifact)))
        );
        assert_eq!(
            preview_for(2, Some(item(Hoard::Prop))),
            Some(Preview::Nut),
            "G's nut shows while the pouch has one"
        );
    }

    fn look_without_models() -> AimLook {
        AimLook {
            nut: (Handle::default(), Handle::default()),
            sphere: Handle::default(),
            hoards: std::array::from_fn(|_| Handle::default()),
            artifacts: std::array::from_fn(|_| Handle::default()),
            flask: Handle::default(),
        }
    }

    #[test]
    fn each_kind_of_thing_gets_its_own_model_or_a_stand_in() {
        let look = look_without_models();
        let thing = |hoard, id| Preview::Thing(Collectible { hoard, id });
        assert!(matches!(look.shape(Preview::Nut, None), Shape::Nut));
        assert!(matches!(
            look.shape(thing(Hoard::Artifact, 0), None),
            Shape::Scene(_)
        ));
        assert!(
            matches!(
                look.shape(thing(Hoard::Artifact, u16::MAX), None),
                Shape::Sphere(Hoard::Artifact)
            ),
            "no such row"
        );
        assert!(matches!(
            look.shape(thing(Hoard::Stash, 0), None),
            Shape::Mesh(..)
        ));
        assert!(
            matches!(
                look.shape(thing(Hoard::Prop, u16::MAX), None),
                Shape::Sphere(Hoard::Prop)
            ),
            "no such prop row"
        );
        let stone = (0..crate::world::dressing_row_count())
            .find(|&row| carryable(row).is_some())
            .expect("a carryable prop");
        assert!(
            matches!(
                look.shape(thing(Hoard::Prop, stone), None),
                Shape::Sphere(Hoard::Prop)
            ),
            "the kit not built yet: the stand-in"
        );
    }

    #[test]
    fn a_miniature_model_is_fitted_to_one_unit_and_grounded() {
        let min = Vec3::new(1.0, 2.0, -3.0);
        for size in [
            Vec3::new(4.0, 1.0, 2.0),
            Vec3::new(2.0, 4.0, 1.0),
            Vec3::splat(2.0),
        ] {
            let fit = fit_unit(min, min + size).expect("a fit");
            let bottom = fit.transform_point(min);
            let top = fit.transform_point(min + size);
            assert!((bottom.y + 0.5).abs() < 1e-4, "bottom of {size:?}");
            assert!(((top - bottom).max_element() - 1.0).abs() < 1e-4);
            assert!((bottom.x + top.x).abs() < 1e-4);
            assert!((bottom.z + top.z).abs() < 1e-4);
        }
        assert!(
            fit_unit(Vec3::ONE, Vec3::ONE).is_none(),
            "a point has no size"
        );
        let cuboid = Mesh::from(Cuboid::new(2.0, 1.0, 1.0));
        assert_eq!(
            mesh_bounds(&cuboid),
            Some((Vec3::new(-1.0, -0.5, -0.5), Vec3::new(1.0, 0.5, 0.5)))
        );
    }

    #[test]
    fn the_flat_nut_miniature_is_grounded() {
        let mesh = super::super::bare_nut_mesh();
        let (min, max) = mesh_bounds(&mesh).expect("nut bounds");
        let pose = nut_pose();
        let bottom = pose.transform_point(min).y.min(pose.transform_point(max).y);
        assert!((bottom + 0.5).abs() < 1e-4, "nut bottom {bottom}");
    }

    #[test]
    fn the_ghost_keeps_the_models_paint_and_turns_it_translucent() {
        let texture = Handle::<Image>::default();
        let source = StandardMaterial {
            base_color: Color::srgb(0.2, 0.4, 0.6),
            base_color_texture: Some(texture.clone()),
            ..default()
        };
        let ghost = ghosted(&source);
        assert_eq!(ghost.alpha_mode, AlphaMode::Blend);
        assert_eq!(ghost.base_color.alpha(), PREVIEW_ALPHA);
        assert_eq!(ghost.base_color_texture, Some(texture));
        assert_eq!(ghost.base_color.to_srgba().red, 0.2);
    }
}
