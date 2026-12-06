//! The aim marker: while a throw is possible, the thing that would be thrown
//! — the nut, or the small thing J or R would throw — stands on the ground
//! where it comes down, the pointer's ground point held to `RANGE`. It is the
//! crispest model there is (an artifact's `uhd/` scan where it has one, else
//! its medium preview; a prop's kit mesh; the nut's mesh), half the size of
//! the side miniature it replaced, and keeps a readable size on screen at any
//! zoom (clamped). Past the range it shrinks, dims and pales. A plain marker:
//! its look depends on the range alone, it marks nothing of the world (no
//! anomaly, water or jelly changes it) and shows no arc.

use bevy::light::NotShadowCaster;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use bevy::world_serialization::{WorldAssetRoot, WorldInstanceReady};

use super::{Aim, NUT_SIZE, NUT_THICKNESS, NutLook, NutPouch, RANGE, Thrower, prepare_nuts};
use crate::assets::gpu_scans::GpuScans;
use crate::assets::{self, ARTIFACT_PREVIEWS, zone::ZoneProp};
use crate::player::{Driving, Galosh, Player, cast_to_ground};
use crate::states::{AppState, CutScene, InGamePhase, InventoryView};
use crate::ui::{Chosen, MapOverlay, map_is_open, thing_to_throw};
use crate::world::{DressingKit, Terrain, carryable};
use crate::zone::artifacts::ARTIFACTS;
use crate::zone::collect::{Collectible, Hoard};
use crate::zone::inventory::{Inventory, Weight};

/// The marker's translucency within range, and the share of it past the range.
const PREVIEW_ALPHA: f32 = 0.55;
const HELD_ALPHA: f32 = 0.5;
/// Past the range the marker shrinks to this share of its size.
const HELD_TIGHTEN: f32 = 0.7;
/// Its longest side as a share of the old ring's radius, doubled as a model is
/// one unit across: half of the side miniature it replaced.
const PREVIEW_SIZE: f32 = 0.25;
/// The old ring's on-screen radius: the size reference the marker is drawn to.
const RING_PX: f32 = 24.0;
const RING_MIN: f32 = 0.3;
const RING_MAX: f32 = 8.0;
/// Gap between the marker's base and the sampled surface.
const PREVIEW_LIFT: f32 = 0.02;
const HELD_PALE: Color = Color::srgb(0.55, 0.53, 0.48);
/// How far ahead of showing the aim asks `GpuScans` for an artifact's scan. A
/// positive distance is a wish, not a showing: `begin_plan` never stamps the
/// scan as shown, so it never makes a scan that shows leave (a scan wanted at
/// 0 m or shown within `KEEP_SECONDS`, or a pin), and it takes spare room or,
/// nearer than another ask, room from an eligible scan wanted further from
/// showing than this ask (`making_way`: unpinned, not shown for `KEEP_SECONDS`)
/// -- the normal queue discipline, not a held room. While the aim goes on
/// asking, its scan queues among the wanted by distance; once it stops asking
/// (the marker not drawn, nothing aimed) it asks for the scan no more, and a
/// scan nothing else wants and nothing ever stamped as showing is then the
/// first to leave (another world artifact or a hangar display can ask for the
/// same scan at 0 m, which stamps it shown and keeps it). The aim's own ask is
/// always ahead of showing, so it never stamps its own scan. The aim is one
/// scan at a time and nothing when nothing is aimed, so it never holds a scan
/// against the Zone past the frame it stops asking.
const AIM_SCAN_AHEAD: f32 = 1.0;

pub(in crate::zone) struct AimPlugin;

impl Plugin for AimPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            OnEnter(AppState::InGame),
            prepare_aim_look.after(prepare_nuts),
        )
        .add_systems(OnExit(AppState::InGame), clear_aim_look);
        add_aim_systems(app, place_aim_marker);
    }
}

/// Adds the aim's frame chain to `Update`: the game's one copy of it, and the
/// marker tests'. `shows` is the system that writes the marker
/// (`place_aim_marker` in the game, a stand-in in the marker tests); the
/// `marker_is_drawn` condition it runs under, the hide, the model swap, their
/// order, the map ordering and the game's guard are here.
///
/// The marker tests add the chain through this same function, so their app
/// builds the frame the game really runs: without the ordering below their
/// schedule refuses to build (the map's toggle and the marker's systems both
/// write `Visibility`).
fn add_aim_systems<M>(app: &mut App, shows: impl IntoSystem<(), (), M>) {
    app.add_systems(
        Update,
        (
            shows.run_if(marker_is_drawn),
            // Whenever the marker is not drawn, its model goes too: this
            // clears what it shows, and `swap_preview_model` (which runs
            // whether or not the marker is drawn) drops the child and the
            // scan handle with it.
            hide_aim_preview.run_if(not(marker_is_drawn)),
            swap_preview_model,
        )
            .chain()
            // The map's own M toggle and arrow slide (`ui::MapArrows`)
            // settle the map's visibility before the marker's run
            // conditions read it (`marker_is_drawn`), so the frame the
            // map opens the marker is already not drawn -- and the frame
            // it closes, drawn -- with nothing held for one frame: no
            // model child, no scene handle, no scan ask. Nothing in the
            // map's set is ordered after this chain, so there is no cycle.
            .after(crate::ui::MapArrows)
            .run_if(in_state(AppState::InGame)),
    );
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
/// so a target beyond the range, at another height, lands where the marker stands.
pub(in crate::zone) fn landing_point(terrain: &Terrain, from: Vec3, target: Vec3) -> Vec3 {
    let at = from.xz() + across(from, target);
    at.extend(terrain.mesh_height_at(at)).xzy()
}

/// Whether something can be thrown: a nut in the pouch or any small thing carried
/// (a big thing cannot be thrown, so it counts for nothing).
fn has_ammo(nuts_left: usize, small_carried: usize) -> bool {
    nuts_left > 0 || small_carried > 0
}

/// Where the marker stands for a throw from `stalker` toward `target`; nothing
/// when no throw is possible.
fn landing_at(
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

/// The old ring's radius in metres for the view's scale, the marker's size
/// reference: `RING_PX` on screen while that fits `RING_MIN..=RING_MAX`,
/// clamped both ways.
fn size_reference(pixels_per_metre: f32) -> f32 {
    (RING_PX / pixels_per_metre.max(f32::EPSILON)).clamp(RING_MIN, RING_MAX)
}

/// The marker's longest side in metres: `PREVIEW_SIZE` of the reference,
/// doubled as its model is one unit across; `HELD_TIGHTEN` past the range.
fn marker_size(reference: f32, style: Style) -> f32 {
    let size = reference * PREVIEW_SIZE * 2.0;
    if style.held {
        size * HELD_TIGHTEN
    } else {
        size
    }
}

/// Whether the pointer lies past the range, so the landing is held at the limit.
fn is_held(from: Vec3, target: Vec3) -> bool {
    (target - from).xz().length() > RANGE
}

/// How the marker looks: a function of the range limit alone, so no hidden
/// anomaly, water or jelly under the landing can change it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Style {
    /// The pointer lies past the range, so the landing is held at the limit.
    held: bool,
}

impl Style {
    /// The paint's translucency: dimmer past the range.
    fn alpha(self) -> f32 {
        if self.held {
            PREVIEW_ALPHA * HELD_ALPHA
        } else {
            PREVIEW_ALPHA
        }
    }

    /// The tint its own paint is multiplied by: paler and darker past the range.
    fn tint(self) -> Color {
        if self.held { HELD_PALE } else { Color::WHITE }
    }
}

fn marker_style(held: bool) -> Style {
    Style { held }
}

/// What the marker shows.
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

/// Which model of it: the `uhd/` scan the preview is a smaller copy of, or the
/// medium preview itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tier {
    Medium,
    Scan,
}

/// Everything that decides the model under the marker: a change is a rebuild.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shown {
    preview: Preview,
    tier: Tier,
    style: Style,
}

/// The `uhd/` scan the marker shows for `preview`, where the artifact's medium
/// preview is a smaller copy of one (`ArtifactKind::scan`, `ARTIFACT_SCANS`):
/// the nut, props, the stash flask and the other artifact kinds have none. The
/// Golden Sphere's `uhd/` file is the anomaly's hero scan, not its preview's.
fn scan_for(preview: Preview) -> Option<&'static str> {
    let Preview::Thing(item) = preview else {
        return None;
    };
    if item.hoard != Hoard::Artifact {
        return None;
    }
    ARTIFACTS
        .get(usize::from(item.id))
        .and_then(|row| row.kind.scan())
}

/// The tier `preview` shows with its scan resident on the GPU or not.
fn tier_for(preview: Preview, scans: &GpuScans) -> Tier {
    match scan_for(preview).and_then(|path| scans.scene(path)) {
        Some(_) => Tier::Scan,
        None => Tier::Medium,
    }
}

/// Asks `GpuScans` for the marker's scan this frame, so it is admitted into
/// spare room while the marker shows, and made to leave by a nearer ask. The
/// distance is positive (`AIM_SCAN_AHEAD`), so the ask is never stamped as a
/// showing and never makes a scan that shows leave; it may drop an eligible
/// scan wanted further from showing than 1 m, which is the normal queue
/// discipline. Once the aim stops asking, its scan is the first to leave only
/// if nothing else wants it and it was never stamped as showing: another world
/// artifact or a hangar display can ask for the same scan at 0 m, which stamps
/// it shown and keeps it. The aim's own ask never stamps it.
fn want_scan(scans: &mut GpuScans, preview: Preview) {
    if let Some(path) = scan_for(preview) {
        scans.want(path, AIM_SCAN_AHEAD);
    }
}

/// Sets what the marker shows, touching the component only when it differs, so
/// `swap_preview_model` runs once per change, never per frame. `None` while
/// nothing is aimed drops the model child, and with it the scene handle (a
/// held `uhd/` scan) and the ghost materials.
fn show(shown: &mut Mut<AimPreview>, next: Option<Shown>) {
    shown.set_if_neq(AimPreview(next));
}

/// The marker's inputs, built once: the nut's mesh, a stand-in sphere, one
/// preloaded handle per artifact kind and the translucent paints, in range and
/// past it.
#[derive(Resource)]
struct AimLook {
    nut: Handle<Mesh>,
    nut_paint: [Handle<StandardMaterial>; 2],
    /// The stand-in for a thing with no model of its own.
    sphere: Handle<Mesh>,
    hoards: [[Handle<StandardMaterial>; 2]; Hoard::ALL.len()],
    /// The artifacts' medium scenes, in `ARTIFACT_PREVIEWS` order: the files
    /// the hangar and `preload_game_assets` already hold. Their `uhd/` scans
    /// come through `GpuScans`, never the `AssetServer`.
    artifacts: [Handle<WorldAsset>; ARTIFACT_PREVIEWS.len()],
    /// The stash loot's flask (the lead canister's mesh), as `spawn_stashes` draws it.
    flask: Handle<Mesh>,
}

/// The one reused marker entity and what it shows now. Its model is a child,
/// replaced whenever `Shown` changes: a fresh mesh entity brings a fresh `Aabb`,
/// where a swapped `Mesh3d` would keep the old mesh's box. `None` while nothing
/// is aimed, so no model (and no scan handle) is held by a hidden marker.
#[derive(Component, Debug, PartialEq)]
struct AimPreview(Option<Shown>);

fn prepare_aim_look(
    mut commands: Commands,
    (mut meshes, mut materials): (ResMut<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
    (nuts, server): (Res<NutLook>, Res<AssetServer>),
) {
    let mut paints = |color: Color| {
        [false, true].map(|held| {
            materials.add(StandardMaterial {
                base_color: shaded(color, marker_style(held)),
                alpha_mode: AlphaMode::Blend,
                unlit: true,
                ..default()
            })
        })
    };
    let look = AimLook {
        // The hex nut's own mesh, in a translucent material of its own.
        nut: nuts.heap().0,
        nut_paint: paints(NEUTRAL_PAINT),
        sphere: meshes.add(Sphere::new(0.5)),
        hoards: Hoard::ALL.map(|hoard| paints(hoard_tint(hoard))),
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

/// Whether the marker is drawn: running, no cut scene, the map shut. The marker
/// follows it, so it never hangs frozen in the world. The two states exist only
/// in `AppState::InGame`, and Bevy evaluates every run condition of a system
/// (the `in_state` that guards it too), so outside the game they are optional
/// and mean "not drawn" rather than a panic at the splash.
fn marker_is_drawn(
    phase: Option<Res<State<InGamePhase>>>,
    scene: Option<Res<State<CutScene>>>,
    maps: Query<&Visibility, With<MapOverlay>>,
) -> bool {
    let (Some(phase), Some(scene)) = (phase, scene) else {
        return false;
    };
    *phase.get() == InGamePhase::Running && *scene.get() == CutScene::Off && !map_is_open(maps)
}

/// The marker is not shown while it is not drawn (paused, dead, a cut scene,
/// the map open): its visibility goes and what it shows is cleared, so
/// `swap_preview_model` drops the model child and the scene handle it holds.
fn hide_aim_preview(mut previews: Query<(&mut AimPreview, &mut Visibility)>) {
    for (mut shown, mut visibility) in &mut previews {
        show(&mut shown, None);
        visibility.set_if_neq(Visibility::Hidden);
    }
}

/// What a marker is made of.
enum Shape {
    /// The hex nut, laid flat.
    Nut,
    /// A stand-in sphere tinted for the hoard.
    Sphere(Hoard),
    /// An artifact's scene: its medium preview or its UHD scan.
    Scene(Handle<WorldAsset>),
    /// A mesh with the paint it is drawn with (`None`: the hoard's tint).
    Mesh(Handle<Mesh>, Option<Handle<StandardMaterial>>, Hoard),
}

impl AimLook {
    /// The medium model for `preview`; a sphere where the thing has none.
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

/// `base` at the marker's translucency, multiplied by `style`'s tint.
fn shaded(base: Color, style: Style) -> Color {
    let (base, tint) = (base.to_srgba(), style.tint().to_srgba());
    Color::srgba(
        base.red * tint.red,
        base.green * tint.green,
        base.blue * tint.blue,
        style.alpha(),
    )
}

/// The paint of a model: `source`, translucent and tinted by `style`.
fn ghosted(source: &StandardMaterial, style: Style) -> StandardMaterial {
    StandardMaterial {
        base_color: shaded(source.base_color, style),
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

/// Builds the model under the marker whenever what it shows changes. Each
/// model is one unit across, so the marker's own scale sets its size.
fn swap_preview_model(
    mut commands: Commands,
    previews: Query<(Entity, &AimPreview), Changed<AimPreview>>,
    (look, kit): (Option<Res<AimLook>>, Option<Res<DressingKit>>),
    scans: Option<Res<GpuScans>>,
    (meshes, mut materials): (Res<Assets<Mesh>>, ResMut<Assets<StandardMaterial>>),
) {
    let Some(look) = look else {
        return;
    };
    for (root, marker) in &previews {
        commands.entity(root).despawn_children();
        let Some(shown) = marker.0 else {
            continue;
        };
        let scan = match shown.tier {
            Tier::Scan => scan_for(shown.preview).and_then(|path| scans.as_ref()?.scene(path)),
            Tier::Medium => None,
        };
        let shape = match scan {
            Some(scene) => Shape::Scene(scene),
            None => look.shape(shown.preview, kit.as_deref()),
        };
        let (model, pose, paint) = match shape {
            Shape::Nut => (
                look.nut.clone(),
                nut_pose(),
                look.nut_paint[usize::from(shown.style.held)].clone(),
            ),
            Shape::Scene(scene) => {
                commands
                    .spawn((
                        ChildOf(root),
                        WorldAssetRoot(scene),
                        scene_pose(),
                        GhostStyle(shown.style),
                        NotShadowCaster,
                    ))
                    .observe(ghost_scene);
                continue;
            }
            Shape::Sphere(hoard) => (
                look.sphere.clone(),
                Transform::default(),
                tint_of(&look, hoard, shown.style),
            ),
            Shape::Mesh(mesh, source, hoard) => {
                let fit = meshes
                    .get(&mesh)
                    .and_then(mesh_bounds)
                    .and_then(|(min, max)| fit_unit(min, max));
                let paint = source
                    .and_then(|source| {
                        let copy = materials
                            .get(&source)
                            .map(|paint| ghosted(paint, shown.style))?;
                        Some(materials.add(copy))
                    })
                    .unwrap_or_else(|| tint_of(&look, hoard, shown.style));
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

fn tint_of(look: &AimLook, hoard: Hoard, style: Style) -> Handle<StandardMaterial> {
    let slot = Hoard::ALL.iter().position(|&h| h == hoard).unwrap_or(0);
    look.hoards[slot][usize::from(style.held)].clone()
}

/// The range style of the scene under the marker, for `ghost_scene` to paint
/// the scene's own materials by.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
struct GhostStyle(Style);

/// Once an artifact's scene is in, gives every mesh a translucent copy of its
/// own paint (one per source material), so the marker is the model seen through
/// a ghost, not a flat blob; past the range the copy is dimmed and paled. A
/// mesh with no paint of its own (no `MeshMaterial3d`, or a material not in the
/// assets) takes the neutral ghost instead, so no part of the marker is ever
/// left opaque, and nothing in it casts a shadow.
fn ghost_scene(
    ready: On<WorldInstanceReady>,
    mut commands: Commands,
    children: Query<&Children>,
    meshes: Query<&Mesh3d>,
    painted: Query<&MeshMaterial3d<StandardMaterial>>,
    styles: Query<&GhostStyle>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Ok(style) = styles.get(ready.entity).map(|style| style.0) else {
        return;
    };
    let mut fallback: Option<Handle<StandardMaterial>> = None;
    let mut ghosts: HashMap<AssetId<StandardMaterial>, Handle<StandardMaterial>> =
        HashMap::default();
    for entity in children.iter_descendants(ready.entity) {
        // Painted or not, nothing of the marker casts a shadow.
        commands.entity(entity).insert(NotShadowCaster);
        if meshes.get(entity).is_err() {
            continue;
        }
        let ghost = match painted.get(entity) {
            Ok(MeshMaterial3d(source)) => match ghosts.get(&source.id()) {
                Some(ghost) => ghost.clone(),
                None => match materials.get(source).map(|paint| ghosted(paint, style)) {
                    Some(copy) => {
                        let ghost = materials.add(copy);
                        ghosts.insert(source.id(), ghost.clone());
                        ghost
                    }
                    None => fallback
                        .get_or_insert_with(|| materials.add(ghost_fallback(style)))
                        .clone(),
                },
            },
            Err(_) => fallback
                .get_or_insert_with(|| materials.add(ghost_fallback(style)))
                .clone(),
        };
        commands.entity(entity).insert(MeshMaterial3d(ghost));
    }
}

/// The neutral paint of the marker's stand-in parts: the nut's mesh and a
/// scene mesh that brings no material of its own.
const NEUTRAL_PAINT: Color = Color::srgb(0.75, 0.76, 0.8);

/// The paint of a mesh with no material of its own in the marker's scene:
/// translucent, so an unresolved material never draws opaque and white over
/// the ghost.
fn ghost_fallback(style: Style) -> StandardMaterial {
    StandardMaterial {
        base_color: shaded(NEUTRAL_PAINT, style),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    }
}

fn pixels_per_metre(camera: &Camera, eye: &GlobalTransform, at: Vec3) -> Option<f32> {
    let here = camera.world_to_viewport(eye, at).ok()?;
    let aside = camera.world_to_viewport(eye, at + eye.right() * 1.0).ok()?;
    Some(here.distance(aside))
}

/// What the marker shows and where, decided from the stalker, the pointer and
/// the view's scale alone: nothing of the world under the landing (an anomaly,
/// water, jelly) is an input, so none can show through it.
#[derive(Debug, PartialEq)]
struct Marker {
    /// The landing point, on the rendered ground.
    centre: Vec3,
    style: Style,
    /// The old ring's radius in metres for the view's scale: the size
    /// reference the marker is drawn to.
    reference: f32,
}

fn marker_at(
    terrain: &Terrain,
    stalker: Vec3,
    (throws, ammo): (bool, bool),
    target: Option<Vec3>,
    pixels_per_metre: f32,
) -> Option<Marker> {
    let centre = landing_at(terrain, stalker, throws, ammo, target)?;
    let held = target.is_some_and(|target| is_held(stalker, target));
    Some(Marker {
        centre,
        style: marker_style(held),
        reference: size_reference(pixels_per_metre),
    })
}

/// Places the thing to be thrown at the landing point, and nothing else: where
/// the pointer's ground point is, held to the range, with the marker's own
/// model standing on the ground there.
fn place_aim_marker(
    (terrain, pouch, inventory): (Res<Terrain>, Res<NutPouch>, Res<Inventory>),
    mut scans: ResMut<GpuScans>,
    (window, cameras): (Single<&Window, With<PrimaryWindow>>, Aim),
    (stalkers, galoshes): (Thrower, Query<(), With<Galosh>>),
    (view, chosen): (Res<State<InventoryView>>, Res<Chosen>),
    // `Without<Player>` proves this `&mut Transform` disjoint from `Thrower`'s `&Transform`;
    // without it Bevy refuses the system (B0001) on the first frame.
    mut preview: Single<(&mut AimPreview, &mut Transform, &mut Visibility), Without<Player>>,
) {
    let (shown, pose, visibility) = &mut *preview;
    let placed = 'marker: {
        let Ok((stalker, driving)) = stalkers.single() else {
            break 'marker None;
        };
        let Ok((camera, eye)) = cameras.single() else {
            break 'marker None;
        };
        let target = pointer_ground(&terrain, &window, &cameras);
        let ammo = has_ammo(
            usize::from(pouch.remaining()),
            inventory.count(Weight::Small),
        );
        let throws = may_throw(driving, &galoshes);
        let Some(scale) = target
            .and_then(|at| landing_at(&terrain, stalker.translation, throws, ammo, Some(at)))
            .and_then(|centre| pixels_per_metre(camera, eye, centre))
        else {
            break 'marker None;
        };
        let Some(marker) = marker_at(&terrain, stalker.translation, (throws, ammo), target, scale)
        else {
            break 'marker None;
        };
        let thing = thing_to_throw(&view, &inventory, &chosen)
            .filter(|&item| Weight::of(item) == Weight::Small);
        let Some(kind) = preview_for(usize::from(pouch.remaining()), thing) else {
            break 'marker None;
        };
        Some((marker, kind))
    };
    match placed {
        Some((marker, kind)) => {
            // The crispest tier there is: ask for the artifact's `uhd/` scan
            // while it shows, and keep the medium preview until it is on the GPU.
            want_scan(&mut scans, kind);
            let tier = tier_for(kind, &scans);
            // Only a change touches the component, so `swap_preview_model` runs
            // once per change, never per frame.
            show(
                shown,
                Some(Shown {
                    preview: kind,
                    tier,
                    style: marker.style,
                }),
            );
            place_marker(&terrain, pose, &marker);
            visibility.set_if_neq(Visibility::Inherited);
        }
        None => {
            // Nothing is aimed: the model and any held scan go with it.
            show(shown, None);
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

/// The artifact scenes (medium previews and their `uhd/` scans alike) have
/// their origin at the base and their longest side one unit. Like the other
/// models, their base belongs half a unit below the marker's origin.
fn scene_pose() -> Transform {
    Transform::from_xyz(0.0, -0.5, 0.0)
}

/// Where a marker of `size` metres rests at `at`: on the ground, or on the
/// water's surface over a pond so it never sinks out of sight (the landing
/// point itself is on the ground).
fn rest_height(terrain: &Terrain, at: Vec2, size: f32) -> f32 {
    terrain.mesh_height_at(at) + terrain.water_depth_at(at.x, at.y) + size * 0.5 + PREVIEW_LIFT
}

/// Stands the marker on the ground at the landing point. Its model is one unit
/// across, so the scale is its size.
fn place_marker(terrain: &Terrain, pose: &mut Transform, marker: &Marker) {
    let at = marker.centre.xz();
    let size = marker_size(marker.reference, marker.style);
    pose.translation = at.extend(rest_height(terrain, at, size)).xzy();
    pose.scale = Vec3::splat(size);
}

#[cfg(test)]
mod tests {
    use bevy::asset::AssetPlugin;
    use bevy::gizmos::config::GizmoConfigStore;

    use super::super::{GRAVITY, lob};
    use super::*;
    use crate::zone::artifacts::ArtifactKind;

    /// What the marker shows while a nut is in the pouch.
    fn nut_shown() -> Shown {
        Shown {
            preview: Preview::Nut,
            tier: Tier::Medium,
            style: marker_style(false),
        }
    }

    /// The next `Shown` a test hands to the marker.
    #[derive(Resource, Default, Clone, Copy)]
    struct Next(Option<Shown>);

    /// Whether the test's map is to be open, read by its M toggle's stand-in.
    #[derive(Resource, Default)]
    struct MapWanted(bool);

    /// What `place_aim_marker` writes while a throw is possible, through the
    /// same `show` the system calls, with the same `Mut`: a write that reads
    /// the component through `DerefMut` would touch it every frame, and the
    /// change counter below would see it.
    fn show_next_marker(mut markers: Query<(&mut AimPreview, &mut Visibility)>, next: Res<Next>) {
        for (mut marker, mut visibility) in &mut markers {
            show(&mut marker, next.0);
            visibility.set_if_neq(match next.0 {
                Some(_) => Visibility::Inherited,
                None => Visibility::Hidden,
            });
        }
    }

    /// How many times `AimPreview` was touched since the counter was cleared.
    #[derive(Resource, Default)]
    struct Touches(usize);

    fn count_touches(markers: Query<(), Changed<AimPreview>>, mut touches: ResMut<Touches>) {
        touches.0 += markers.iter().count();
    }

    /// The marker's real system chain over a real app: the plugin's own
    /// `add_aim_systems` (the `marker_is_drawn` gate, the show-or-hide, the
    /// model swap, their order, the `ui::MapArrows` ordering and the game's
    /// guard), with a stand-in for `place_aim_marker` as the one system it
    /// takes -- that one needs the terrain, the camera and the look, and
    /// nothing else in the chain does. Showing builds a model child, hiding
    /// clears the component so the child, its scene handle and its materials
    /// go.
    ///
    /// The frame is built with ambiguity detection at `Error`, which the game
    /// itself leaves off: the map's toggle and the marker's systems both write
    /// `Visibility`, so the schedule refuses to build if the chain stops being
    /// ordered after the map's set (`ui::MapArrows`). The ordering is therefore
    /// proven by the schedule, not by a lucky run order.
    fn marker_app() -> (App, Entity) {
        use bevy::ecs::schedule::{LogLevel, ScheduleBuildSettings};

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_asset::<StandardMaterial>()
            .add_plugins(bevy::state::app::StatesPlugin)
            .init_state::<AppState>()
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .insert_resource(look_without_models())
            .init_resource::<Next>()
            .init_resource::<Touches>()
            .init_resource::<MapWanted>()
            .add_systems(Update, toggle_map_overlay.in_set(crate::ui::MapArrows));
        add_aim_systems(&mut app, show_next_marker);
        // After the frame's writes, whichever way the chain was ordered.
        app.add_systems(PostUpdate, count_touches);
        app.edit_schedule(Update, |schedule| {
            schedule.set_build_settings(ScheduleBuildSettings {
                ambiguity_detection: LogLevel::Error,
                ..default()
            });
        });
        let marker = app
            .world_mut()
            .spawn((AimPreview(None), Transform::default(), Visibility::Hidden))
            .id();
        app.world_mut().spawn((MapOverlay, Visibility::Hidden));
        app.world_mut()
            .resource_mut::<NextState<AppState>>()
            .set(AppState::InGame);
        app.update();
        app.update();
        (app, marker)
    }

    /// Whether the test's map is open, as `map_is_open` reads it.
    fn map_open(app: &mut App) -> bool {
        let world = app.world_mut();
        let mut maps = world.query_filtered::<&Visibility, With<MapOverlay>>();
        maps.single(world)
            .is_ok_and(|shown| *shown != Visibility::Hidden)
    }

    /// The test's stand-in for the M key: the real toggle's one write (the map
    /// overlay's `Visibility`), in the real map set, so the frame it opens is
    /// the frame the marker's chain must read it in.
    fn toggle_map_overlay(
        wanted: Res<MapWanted>,
        mut maps: Query<&mut Visibility, With<MapOverlay>>,
    ) {
        for mut visibility in &mut maps {
            visibility.set_if_neq(if wanted.0 {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            });
        }
    }

    fn model_children(app: &App, marker: Entity) -> Vec<Entity> {
        app.world()
            .get::<Children>(marker)
            .map(|children| children.to_vec())
            .unwrap_or_default()
    }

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

    fn landing(stalker: Vec3, pouch: u8, throws: bool, target: Option<Vec3>) -> Option<Vec3> {
        let terrain = Terrain::new();
        landing_at(&terrain, stalker, throws, pouch > 0, target)
    }

    #[test]
    fn the_marker_lies_where_the_nut_lands_inside_and_beyond_range() {
        let terrain = Terrain::new();
        let stalker = Vec3::new(40.0, terrain.mesh_height_at(Vec2::new(40.0, -20.0)), -20.0);
        let hand = stalker + Vec3::Y * 1.5;
        for metres in [4.0, 12.0, 30.0] {
            let at = stalker.xz() + Vec2::new(0.6, 0.8) * metres;
            let target = at.extend(terrain.mesh_height_at(at)).xzy();
            let found = landing(stalker, 5, true, Some(target)).expect("a landing");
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
    fn no_marker_when_no_throw_is_possible() {
        let stalker = Vec3::new(40.0, 0.0, -20.0);
        let target = Some(Vec3::new(44.0, 0.0, -20.0));
        assert!(landing(stalker, 5, true, target).is_some());
        assert!(landing(stalker, 0, true, target).is_none(), "pouch empty");
        assert!(landing(stalker, 5, false, target).is_none(), "in a car");
        assert!(
            landing(stalker, 5, true, None).is_none(),
            "pointer off the ground"
        );
    }

    fn flat(terrain: &Terrain, at: Vec2) -> Vec3 {
        at.extend(terrain.mesh_height_at(at)).xzy()
    }

    #[test]
    fn the_marker_stands_with_its_base_on_the_rendered_ground_at_the_landing_point() {
        let terrain = Terrain::new();
        // Find a steep dry spot: the steepest of a coarse sweep.
        let (mut steepest, mut at) = (0.0, Vec2::ZERO);
        for x in (-900..=900).step_by(40) {
            for z in (-900..=900).step_by(40) {
                let p = Vec2::new(x as f32, z as f32);
                if terrain.water_depth_at(p.x, p.y) != 0.0 {
                    continue;
                }
                let drop =
                    (terrain.mesh_height_at(p) - terrain.mesh_height_at(p + Vec2::X * 2.0)).abs();
                if drop > steepest {
                    (steepest, at) = (drop, p);
                }
            }
        }
        assert!(steepest > 0.15, "no dry slope found: {steepest}");
        let marker = Marker {
            centre: flat(&terrain, at),
            style: marker_style(false),
            reference: 0.6,
        };
        let mut pose = Transform::default();
        place_marker(&terrain, &mut pose, &marker);
        assert_eq!(
            pose.translation.xz(),
            marker.centre.xz(),
            "the landing point itself, not beside it"
        );
        let size = marker_size(marker.reference, marker.style);
        assert!((pose.scale - Vec3::splat(size)).length() < 1e-5);
        let base = pose.translation.y - size * 0.5;
        let ground = terrain.mesh_height_at(at);
        assert!(
            (base - ground - PREVIEW_LIFT).abs() < 1e-4,
            "base {base} over {ground}"
        );
    }

    #[test]
    fn the_marker_is_half_the_old_miniatures_size_and_keeps_the_size_law() {
        // The side miniature was one ring radius across; the marker is half of that.
        let reference = 0.8;
        assert!((marker_size(reference, marker_style(false)) - reference * 0.5).abs() < 1e-6);
        // Pixels per metre from over the shoulder (large) out to the whole map (tiny).
        for ppm in [400.0, 100.0, 30.0, 8.0, 2.0, 0.5, 0.05] {
            let unclamped = RING_PX / ppm;
            let fit = size_reference(ppm);
            assert!((RING_MIN..=RING_MAX).contains(&fit), "{ppm}: {fit}");
            let px = marker_size(fit, marker_style(false)) * ppm;
            if unclamped > RING_MIN && unclamped < RING_MAX {
                assert!(
                    (px - RING_PX * 0.5).abs() < 1e-3,
                    "{ppm}: {px} px, half the old miniature's {RING_PX} px"
                );
            } else {
                assert!((px - fit * 0.5 * ppm).abs() < 1e-3, "{ppm}: {px} px");
            }
        }
        assert!(size_reference(1e-6) <= RING_MAX, "far zoom clamps");
        assert!(size_reference(1e6) >= RING_MIN, "near zoom clamps");
    }

    #[test]
    fn past_the_range_the_landing_is_held_and_the_marker_shrinks_dims_and_pales() {
        let from = Vec3::new(10.0, 0.0, 10.0);
        assert!(!is_held(from, from + Vec3::X * (RANGE - 0.5)));
        assert!(is_held(from, from + Vec3::X * (RANGE + 0.5)));
        assert!(is_held(from, from + Vec3::new(30.0, 5.0, 40.0)));
        let (held, free) = (marker_style(true), marker_style(false));
        assert!(
            (marker_size(1.0, held) - marker_size(1.0, free) * HELD_TIGHTEN).abs() < 1e-6,
            "shrinks past the range"
        );
        assert_eq!(free.alpha(), PREVIEW_ALPHA);
        assert!((held.alpha() - PREVIEW_ALPHA * HELD_ALPHA).abs() < 1e-6);
        assert_eq!(free.tint(), Color::WHITE);
        assert_eq!(held.tint(), HELD_PALE, "paler and darker past the range");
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
    fn the_marker_looks_the_same_over_a_hidden_anomaly_water_or_dry() {
        // Nothing but the range reaches the look: the same stalker, the same
        // distance, over deep water and over dry land, inside and past the range.
        let terrain = Terrain::new();
        let (wet, dry) = wet_and_dry(&terrain);
        for metres in [4.0, RANGE - 0.1, RANGE + 6.0] {
            let look = |at: Vec2| {
                let stalker = flat(&terrain, at);
                let target = flat(&terrain, at + HEADING * metres);
                marker_at(&terrain, stalker, (true, true), Some(target), 40.0)
            };
            let (over_water, over_land) = (look(wet), look(dry));
            let (Some(water), Some(land)) = (over_water, over_land) else {
                panic!("no marker at {metres} m");
            };
            // The landing is wet: the look is the same although water lies under it.
            let landing = water.centre;
            assert!(
                terrain.water_depth_at(landing.x, landing.z) > 0.05,
                "{metres} m: the landing {landing} is dry"
            );
            assert_eq!(
                (water.style, water.reference),
                (land.style, land.reference),
                "{metres} m"
            );
        }
        let held = marker_at(
            &terrain,
            flat(&terrain, dry),
            (true, true),
            Some(flat(&terrain, dry + Vec2::X * 20.0)),
            40.0,
        );
        assert_eq!(
            held.map(|marker| marker.style),
            Some(marker_style(true)),
            "the check reaches the held state"
        );
    }

    #[test]
    fn the_marker_rests_on_the_water_not_under_it() {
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

    /// An app with the states the marker's conditions read, running
    /// `hide_aim_preview` as the plugin schedules it, and a visible marker.
    fn hiding_app() -> (App, Entity) {
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .init_state::<AppState>()
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .add_systems(Update, hide_aim_preview.run_if(not(marker_is_drawn)));
        let preview = app
            .world_mut()
            .spawn((
                AimPreview(Some(Shown {
                    preview: Preview::Nut,
                    tier: Tier::Medium,
                    style: marker_style(false),
                })),
                Visibility::Inherited,
            ))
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
    fn the_marker_conditions_do_not_panic_before_the_game_states_exist() {
        // The splash: `AppState` is not InGame, so neither sub-state resource exists.
        let mut app = App::new();
        app.add_plugins(bevy::state::app::StatesPlugin)
            .init_state::<AppState>()
            .add_sub_state::<InGamePhase>()
            .add_sub_state::<CutScene>()
            .add_systems(
                Update,
                (
                    (|| panic!("the marker is not drawn at the splash")).run_if(marker_is_drawn),
                    hide_aim_preview.run_if(not(marker_is_drawn)),
                )
                    .run_if(in_state(AppState::InGame)),
            );
        assert!(app.world().get_resource::<State<InGamePhase>>().is_none());
        app.update();
        app.update();
    }

    #[test]
    fn the_marker_hides_in_each_state_it_is_not_drawn() {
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
    fn the_marker_is_the_nut_first_else_the_thing_to_throw() {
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

    /// A carried artifact of `kind`: the first baked row of that kind.
    fn carried(kind: ArtifactKind) -> Preview {
        let id = u16::try_from(
            ARTIFACTS
                .iter()
                .position(|row| row.kind == kind)
                .expect("a baked row of every kind but the Golden Sphere"),
        )
        .expect("the table holds under 65 536 rows");
        Preview::Thing(Collectible {
            hoard: Hoard::Artifact,
            id,
        })
    }

    #[test]
    fn each_artifact_kind_shows_its_uhd_scan_where_it_has_one() {
        // The six whose medium preview is a smaller copy of a native 4K scan.
        // The Golden Sphere's `uhd/` file is the Sphere anomaly's hero scan
        // (listed in `UhdFiles` only on exceptional GPUs), not its preview's;
        // its medium preview already carries its native 4K maps.
        let table = [
            (ArtifactKind::DeathLamp, None),
            (ArtifactKind::GoldenSphere, None),
            (ArtifactKind::Itcher, None),
            (ArtifactKind::LobsterEyes, None),
            (ArtifactKind::SpinningRing, None),
            (ArtifactKind::Sponge, None),
            (ArtifactKind::WhiteRing, None),
            (ArtifactKind::WrigglingMagnet, None),
            (ArtifactKind::BlackSpark, Some(assets::ARTIFACT_SCANS[0])),
            (ArtifactKind::Bracelet, Some(assets::ARTIFACT_SCANS[1])),
            (ArtifactKind::Empty, Some(assets::ARTIFACT_SCANS[2])),
            (ArtifactKind::FullEmpty, Some(assets::ARTIFACT_SCANS[3])),
            (ArtifactKind::PinsNeedles, Some(assets::ARTIFACT_SCANS[4])),
            (ArtifactKind::SoSo, Some(assets::ARTIFACT_SCANS[5])),
        ];
        let scans = GpuScans::new(1 << 30);
        for (kind, expected) in table {
            assert_eq!(kind.scan(), expected, "{kind:?}'s scan");
            if kind == ArtifactKind::GoldenSphere {
                continue; // never a baked row: a big thing, never thrown
            }
            let preview = carried(kind);
            assert_eq!(scan_for(preview), expected, "{kind:?}");
            assert_eq!(tier_for(preview, &scans), Tier::Medium, "{kind:?}");
        }
        assert_eq!(scan_for(Preview::Nut), None, "the nut is a mesh");
        assert_eq!(
            scan_for(Preview::Thing(Collectible {
                hoard: Hoard::Stash,
                id: 0,
            })),
            None,
            "the stash flask"
        );
        let stone = (0..crate::world::dressing_row_count())
            .find(|&row| carryable(row).is_some())
            .expect("a carryable prop");
        assert_eq!(
            scan_for(Preview::Thing(Collectible {
                hoard: Hoard::Prop,
                id: stone,
            })),
            None,
            "props have no uhd/ tier"
        );
    }

    #[test]
    fn an_artifact_shows_its_scan_only_once_it_is_resident() {
        let preview = carried(ArtifactKind::BlackSpark);
        let path = assets::ARTIFACT_SCANS[0];
        let mut scans = GpuScans::new(1 << 30);
        scans.estimate(path, 10 << 20);
        assert_eq!(tier_for(preview, &scans), Tier::Medium, "off the GPU");
        // What `GpuScans::load` and the render world would leave.
        scans.insert_resident(path, Handle::default());
        assert_eq!(tier_for(preview, &scans), Tier::Scan, "on the GPU");
    }

    #[test]
    fn the_marker_asks_for_the_artifact_scans_and_no_other_model() {
        assert!(
            AIM_SCAN_AHEAD > 0.0,
            "the aim must ask ahead of showing, never as a showing"
        );
        let mut scans = GpuScans::new(1 << 30);
        let path = assets::ARTIFACT_SCANS[0];
        scans.estimate(path, 10 << 20);
        want_scan(&mut scans, carried(ArtifactKind::BlackSpark));
        assert_eq!(scans.plan(3.0).load, [path], "into room that is free");
        assert_eq!(
            scans.last_shown(path),
            None,
            "an ask ahead of showing is never stamped as a showing"
        );

        let mut nut = GpuScans::new(1 << 30);
        want_scan(&mut nut, Preview::Nut);
        assert!(nut.plan(0.0).load.is_empty(), "the nut is a mesh, no scan");
    }

    #[test]
    fn a_scan_asked_ahead_makes_way_while_wanted_and_is_first_to_leave_once_released() {
        // Leg 1: while the aim goes on asking (it asks every frame it is drawn,
        // at 1 m), a scan that shows now (0 m) is nearer, so the aim's scan --
        // never shown, so never inside its `KEEP_SECONDS` -- leaves at once,
        // not after that hold.
        let path = assets::ARTIFACT_SCANS[0];
        let mut scans = GpuScans::new(300 << 20);
        // The estimate must fit the budget: admission is sized by the file
        // times the GPU's expansion until a load measures it.
        scans.estimate(path, 100 << 20);
        want_scan(&mut scans, carried(ArtifactKind::BlackSpark));
        assert_eq!(scans.plan(0.0).load, [path]);
        scans.measured(path, Some(200 << 20));
        scans.insert_resident(path, Handle::default());

        let site = "site";
        scans.estimate(site, 100 << 20);
        scans.want(site, 0.0);
        // The aim asks again this frame, as `place_aim_marker` does while the
        // marker is drawn: dropped while still actively wanted, not released.
        want_scan(&mut scans, carried(ArtifactKind::BlackSpark));
        let admission = scans.plan(1.0);
        assert_eq!(
            (admission.evict, admission.load),
            (vec![path], vec![site]),
            "leg 1: the scan wanted at 1 m made way at once for one that shows now"
        );
        assert_eq!(
            scans.last_shown(path),
            None,
            "leg 1: the aim's ask was a wish, never stamped as shown"
        );

        // Leg 2: while the aim asks, its scan queues as wanted, not as a scan
        // nobody wants: an eligible scan that is nobody's and has shown goes
        // first, and the aim keeps its room. Without this frame's ask the aim's
        // scan (never shown, so the oldest) would be the one to go.
        let mut scans = GpuScans::new(300 << 20);
        let idle = "idle";
        scans.estimate(idle, 100 << 20);
        scans.want(idle, 0.0);
        assert_eq!(scans.plan(0.0).load, [idle]);
        scans.measured(idle, Some(100 << 20));
        scans.insert_resident(idle, Handle::default());
        scans.estimate(path, 100 << 20);
        want_scan(&mut scans, carried(ArtifactKind::BlackSpark));
        assert_eq!(scans.plan(1.0).load, [path]);
        scans.measured(path, Some(100 << 20));
        scans.insert_resident(path, Handle::default());

        scans.estimate(site, 70 << 20);
        scans.want(site, 0.0);
        // The aim asks again in this frame, so its scan is still wanted.
        want_scan(&mut scans, carried(ArtifactKind::BlackSpark));
        let admission = scans.plan(130.0);
        assert_eq!(
            (admission.evict, admission.load),
            (vec![idle], vec![site]),
            "leg 2: the aim's scan, still wanted at 1 m, was not the first to leave"
        );

        // Leg 3: once the aim stops asking (the marker hidden or nothing aimed),
        // its scan is wanted by nobody and never shown, so it is the first to
        // leave: before an unwanted scan that has shown and is past
        // `KEEP_SECONDS`, even though both are eligible.
        let mut scans = GpuScans::new(300 << 20);
        let old = "old";
        scans.estimate(old, 100 << 20);
        scans.want(old, 0.0);
        assert_eq!(scans.plan(0.0).load, [old]);
        scans.measured(old, Some(100 << 20));
        scans.insert_resident(old, Handle::default());
        scans.estimate(path, 100 << 20);
        want_scan(&mut scans, carried(ArtifactKind::BlackSpark));
        assert_eq!(scans.plan(1.0).load, [path]);
        scans.measured(path, Some(100 << 20));
        scans.insert_resident(path, Handle::default());

        // A site scan that shows now (its file sized so only one scan need go)
        // needs room, two minutes past the other one's showing: both are
        // eligible, and the never-shown aim's scan goes first.
        scans.estimate(site, 70 << 20);
        scans.want(site, 0.0);
        let admission = scans.plan(130.0);
        assert_eq!(
            (admission.evict, admission.load),
            (vec![path], vec![site]),
            "leg 3: once it stops asking, the never-shown aim's scan leaves first"
        );
        assert_eq!(
            scans.last_shown(old),
            Some(0.0),
            "leg 3: the ever-shown scan kept its room"
        );
    }

    #[test]
    fn a_scan_asked_at_zero_is_stamped_and_kept_for_two_minutes() {
        // The old aim's ask, for contrast: it showed, so it held the room.
        let path = assets::ARTIFACT_SCANS[0];
        let mut scans = GpuScans::new(300 << 20);
        scans.estimate(path, 100 << 20);
        scans.want(path, 0.0);
        assert_eq!(scans.plan(0.0).load, [path]);
        scans.measured(path, Some(200 << 20));
        scans.insert_resident(path, Handle::default());
        assert_eq!(scans.last_shown(path), Some(0.0), "stamped as shown");

        let site = "site";
        scans.estimate(site, 100 << 20);
        scans.want(site, 0.0);
        let admission = scans.plan(10.0); // well inside KEEP_SECONDS
        assert!(
            admission.evict.is_empty() && admission.load.is_empty(),
            "a shown scan keeps its room for two minutes"
        );
    }

    #[test]
    fn an_aim_with_no_room_waits_instead_of_making_a_shown_scan_leave() {
        let site = "site";
        let mut scans = GpuScans::new(300 << 20);
        scans.estimate(site, 100 << 20);
        scans.want(site, 0.0);
        assert_eq!(scans.plan(0.0).load, [site]);
        scans.measured(site, Some(250 << 20));
        scans.insert_resident(site, Handle::default());

        let path = assets::ARTIFACT_SCANS[0];
        scans.estimate(path, 100 << 20);
        scans.want(site, 0.0); // it goes on showing
        want_scan(&mut scans, carried(ArtifactKind::BlackSpark));
        let admission = scans.plan(5.0);
        assert!(
            admission.evict.is_empty() && admission.load.is_empty(),
            "the aim waits for room; the shown site keeps its own"
        );
        assert_eq!(scans.last_shown(site), Some(5.0));
        assert_eq!(scans.last_shown(path), None);
    }

    #[test]
    fn what_the_marker_shows_is_written_only_when_it_changes() {
        #[derive(Resource, Default)]
        struct Rebuilds(usize);

        let free = Shown {
            preview: Preview::Thing(Collectible {
                hoard: Hoard::Artifact,
                id: 0,
            }),
            tier: Tier::Medium,
            style: marker_style(false),
        };
        let mut app = App::new();
        app.init_resource::<Rebuilds>();
        app.init_resource::<Next>();
        app.world_mut()
            .spawn((AimPreview(None), Visibility::Hidden));
        app.add_systems(
            Update,
            (
                show_next_marker,
                |markers: Query<&AimPreview, Changed<AimPreview>>, mut count: ResMut<Rebuilds>| {
                    count.0 += markers.iter().count();
                },
            )
                .chain(),
        );
        app.world_mut().resource_mut::<Next>().0 = Some(free);
        for _ in 0..3 {
            app.update();
        }
        assert_eq!(
            app.world().resource::<Rebuilds>().0,
            1,
            "one rebuild for the first model, none while it stays the same"
        );
        app.world_mut().resource_mut::<Next>().0 = Some(Shown {
            style: marker_style(true),
            ..free
        });
        app.update();
        assert_eq!(
            app.world().resource::<Rebuilds>().0,
            2,
            "a change of the range style rebuilds once"
        );
        app.world_mut().resource_mut::<Next>().0 = Some(Shown {
            tier: Tier::Scan,
            ..free
        });
        app.update();
        assert_eq!(
            app.world().resource::<Rebuilds>().0,
            3,
            "the scan landing rebuilds once"
        );
    }

    #[test]
    fn hiding_the_marker_drops_its_model_and_the_scene_it_holds() {
        let (mut app, marker) = marker_app();
        // What `place_aim_marker` writes while a throw is possible.
        app.world_mut().resource_mut::<Next>().0 = Some(nut_shown());
        app.update();
        let model = model_children(&app, marker);
        assert_eq!(model.len(), 1, "one model under the marker");
        assert!(app.world().get::<Mesh3d>(model[0]).is_some());
        assert!(app.world().get::<NotShadowCaster>(model[0]).is_some());

        // Paused: not drawn, so the marker clears and the model goes with it.
        app.world_mut()
            .resource_mut::<NextState<InGamePhase>>()
            .set(InGamePhase::Paused);
        app.update(); // applies the state
        app.update(); // hides
        assert_eq!(
            app.world().get::<AimPreview>(marker),
            Some(&AimPreview(None)),
            "nothing is aimed: what it shows is cleared"
        );
        assert_eq!(
            app.world().get::<Visibility>(marker),
            Some(&Visibility::Hidden)
        );
        assert!(
            model_children(&app, marker).is_empty() && app.world().get_entity(model[0]).is_err(),
            "the model child and the handles it held are gone"
        );

        // The clear happened once: a second hidden frame touches nothing.
        app.world_mut().resource_mut::<Touches>().0 = 0;
        app.update();
        assert_eq!(
            app.world().resource::<Touches>().0,
            0,
            "the hidden marker is not rewritten every frame"
        );
    }

    #[test]
    fn opening_the_map_clears_the_marker_and_its_model_in_the_same_frame() {
        // The marker's chain comes from the plugin's own `add_aim_systems` in
        // `marker_app`, and that app refuses a schedule in which the map's
        // toggle and the marker's systems are unordered (both write
        // `Visibility`): without the ordering the frame cannot even build, so
        // the same-frame reads below are not a lucky run order. It is the
        // frame the map opens that is checked: the marker, its preview and the
        // model (and scan handle) it holds go with it.
        let (mut app, marker) = marker_app();
        app.world_mut().resource_mut::<Next>().0 = Some(nut_shown());
        app.update();
        assert!(!map_open(&mut app), "the map starts shut");
        assert_eq!(visibility(&app, marker), Visibility::Inherited, "drawn");
        assert_eq!(model_children(&app, marker).len(), 1, "with its model");

        app.world_mut().resource_mut::<MapWanted>().0 = true;
        app.update();
        assert!(map_open(&mut app), "the map opens in this frame");
        assert_eq!(
            visibility(&app, marker),
            Visibility::Hidden,
            "the marker hides in it"
        );
        assert_eq!(
            app.world().get::<AimPreview>(marker),
            Some(&AimPreview(None)),
            "and what it shows is cleared in it"
        );
        assert!(
            model_children(&app, marker).is_empty(),
            "so its model child and the scan handle it held are dropped in it"
        );

        // And the frame the map shuts, the marker comes back in that frame.
        app.world_mut().resource_mut::<MapWanted>().0 = false;
        app.update();
        assert!(!map_open(&mut app), "the map shuts in this frame");
        assert_eq!(
            visibility(&app, marker),
            Visibility::Inherited,
            "the marker is drawn again in it"
        );
        assert_eq!(
            model_children(&app, marker).len(),
            1,
            "with its model back in it"
        );
    }

    #[test]
    fn the_aim_registers_no_gizmo_group() {
        let mut app = App::new();
        app.add_plugins(AimPlugin);
        assert!(
            !app.world().contains_resource::<GizmoConfigStore>(),
            "the ring and its centre dot are gone"
        );
    }

    fn look_without_models() -> AimLook {
        AimLook {
            nut: Handle::default(),
            nut_paint: std::array::from_fn(|_| Handle::default()),
            sphere: Handle::default(),
            hoards: std::array::from_fn(|_| std::array::from_fn(|_| Handle::default())),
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
    fn a_marker_model_is_fitted_to_one_unit_and_grounded() {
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
    fn the_flat_nut_marker_is_grounded() {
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
        let in_range = marker_style(false);
        let ghost = ghosted(&source, in_range);
        assert_eq!(ghost.alpha_mode, AlphaMode::Blend);
        assert_eq!(ghost.base_color.alpha(), PREVIEW_ALPHA);
        assert_eq!(ghost.base_color_texture, Some(texture));
        // The sRGB round trip leaves 0.19999999 for 0.2, so compare by value.
        assert!((ghost.base_color.to_srgba().red - 0.2).abs() < 1e-6);

        // Past the range the copy is dimmed by the pale tint and its alpha drops.
        let past = ghosted(&source, marker_style(true));
        assert!((past.base_color.alpha() - PREVIEW_ALPHA * HELD_ALPHA).abs() < 1e-6);
        let (past, in_range) = (past.base_color.to_srgba(), ghost.base_color.to_srgba());
        for (dimmed, full) in [
            (past.red, in_range.red),
            (past.green, in_range.green),
            (past.blue, in_range.blue),
        ] {
            assert!(dimmed < full, "{dimmed} must be dimmer than {full}");
        }
    }

    #[test]
    fn a_scene_mesh_the_ghost_cannot_paint_is_never_left_opaque_or_casting() {
        use bevy::world_serialization::{WorldAsset, WorldInstanceSpawner};

        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<StandardMaterial>();
        let texture = Handle::<Image>::default();
        let source = app
            .world_mut()
            .resource_mut::<Assets<StandardMaterial>>()
            .add(StandardMaterial {
                base_color: Color::srgb(0.2, 0.4, 0.6),
                base_color_texture: Some(texture.clone()),
                ..default()
            });
        // The instantiated scene: one painted mesh, one whose material is not
        // in the assets, one with no material at all, and a node with no mesh.
        let painted = app
            .world_mut()
            .spawn((Mesh3d(Handle::default()), MeshMaterial3d(source.clone())))
            .id();
        let unresolved = app
            .world_mut()
            .spawn((
                Mesh3d(Handle::default()),
                MeshMaterial3d(Handle::<StandardMaterial>::default()),
            ))
            .id();
        let bare = app.world_mut().spawn(Mesh3d(Handle::default())).id();
        let node = app.world_mut().spawn(()).id();
        let mut root = app.world_mut().spawn(GhostStyle(marker_style(false)));
        root.observe(ghost_scene);
        let root = root.id();
        app.world_mut()
            .entity_mut(root)
            .add_children(&[painted, unresolved, bare, node]);
        let instance_id = WorldInstanceSpawner::default().spawn(Handle::<WorldAsset>::default());
        app.world_mut().trigger(WorldInstanceReady {
            entity: root,
            instance_id,
        });
        app.world_mut().flush();
        app.update();

        let ghost_of = |entity: Entity| {
            app.world()
                .get::<MeshMaterial3d<StandardMaterial>>(entity)
                .expect("a painted mesh")
                .0
                .clone()
        };
        let paint = |ghost: &Handle<StandardMaterial>| {
            app.world()
                .resource::<Assets<StandardMaterial>>()
                .get(ghost)
                .expect("the ghost paint is in the assets")
                .clone()
        };
        let ghost = paint(&ghost_of(painted));
        assert_ne!(ghost_of(painted), source, "a copy, not the source");
        assert_eq!(ghost.alpha_mode, AlphaMode::Blend);
        assert!((ghost.base_color.alpha() - PREVIEW_ALPHA).abs() < 1e-6);
        assert_eq!(ghost.base_color_texture, Some(texture), "the paint kept");
        // A material that is not in the assets, and no material at all, both
        // take one shared fallback; neither is left opaque or white.
        assert_eq!(ghost_of(unresolved), ghost_of(bare));
        assert_ne!(ghost_of(bare), Handle::default());
        let fallback = paint(&ghost_of(bare));
        assert_eq!(fallback.alpha_mode, AlphaMode::Blend);
        assert!((fallback.base_color.alpha() - PREVIEW_ALPHA).abs() < 1e-6);
        for entity in [painted, unresolved, bare, node] {
            assert!(
                app.world().get::<NotShadowCaster>(entity).is_some(),
                "nothing of the marker casts a shadow"
            );
        }
    }
}
