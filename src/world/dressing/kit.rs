//! What each look draws with: its near and far meshes and its material,
//! built once on entering the Zone from the preloaded files.

use bevy::asset::{LoadState, UntypedAssetId};
use bevy::camera::visibility::VisibilityRange;
use bevy::ecs::system::SystemParam;
use bevy::gltf::GltfMaterial;
use bevy::light::NotShadowCaster;
use bevy::pbr::gltf::standard_material_from_gltf_material;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::world_serialization::WorldAssetRoot;

use crate::assets::{
    self, MARSH_STUMP, PreloadedAssets, TREE_DEAD, TREE_DEAD_CARD, VEGETATION_DEAD_FOREST,
    VEGETATION_MUD_BOG, VEGETATION_SLIME_DITCH, ZONE_DECALS,
    zone::{ZoneDecal, ZoneProp},
};

use super::super::weathering::{Weatherable, weatherable};
use super::super::{STRATEGY_REACH, range_scene_meshes};
use super::rows::ROWS;
use super::{Look, Reach};
use crate::world::collision::Pillar;

/// The fade between tiers, and past the far one, in meters.
const FADE: f32 = 10.0;
/// The side of a nut of an old trail (`zone::nuts`' size).
const NUT_SIZE: f32 = 0.035;
/// Pale wormwood: the last of the shrub set.
const WORMWOOD: &assets::PlantModel = &assets::SHRUBS[5];

/// The files a look loads; nuts and marks are built here instead.
struct Files {
    near: &'static str,
    far: Option<&'static str>,
}

impl Look {
    /// The family of weathered paint that draws this look in a procedural detail: the vehicles'
    /// hulls. Every other look keeps its plain paint.
    fn weathering(self) -> Option<Weatherable> {
        match self {
            Self::Prop(prop) if prop.is_vehicle() => Some(Weatherable::Hull),
            _ => None,
        }
    }

    fn files(self) -> Option<Files> {
        let (near, far) = match self {
            // The stump's UHD scan streams only through `GpuScans`; its
            // medium file is what its collider was sampled from.
            Self::Prop(ZoneProp::HollowStump) => (MARSH_STUMP.far, None),
            Self::Prop(prop) => (prop.model().near, prop.model().far),
            Self::Weed => (WORMWOOD.near, Some(WORMWOOD.far)),
            // The canopy's dead tree: its middle tier, then its crown card.
            Self::GlassyTree => (TREE_DEAD, Some(TREE_DEAD_CARD)),
            Self::MudBog => (VEGETATION_MUD_BOG, None),
            Self::OilBog => (VEGETATION_SLIME_DITCH, None),
            Self::DeadGrove => (VEGETATION_DEAD_FOREST, None),
            Self::Nut | Self::Symbol(_) => return None,
        };
        Some(Files { near, far })
    }
}

/// The looks the baked rows use, each once.
fn used_looks() -> Vec<Look> {
    let mut looks: Vec<Look> = Vec::new();
    let seeded = crate::zone::remains::seeded::PIECES
        .iter()
        .map(|piece| piece.row.look);
    for look in ROWS.iter().map(|row| row.look).chain(seeded) {
        if !looks.contains(&look) {
            looks.push(look);
        }
    }
    looks
}

/// Loads every file the rows' looks draw with, so the splash waits for them.
pub(super) fn preload_dressing(server: Res<AssetServer>, mut preloaded: ResMut<PreloadedAssets>) {
    for look in used_looks() {
        let Some(files) = look.files() else { continue };
        if look == Look::DeadGrove {
            let scene = server.load::<WorldAsset>(GltfAssetLabel::Scene(0).from_asset(files.near));
            preloaded.0.push(scene.untyped());
            continue;
        }
        let (mesh, material) = assets::load_single_primitive(&server, files.near);
        preloaded.0.extend([mesh.untyped(), material.untyped()]);
        if let Some(far) = files.far {
            let (mesh, material) = assets::load_single_primitive(&server, far);
            preloaded.0.push(mesh.untyped());
            if !matches!(look, Look::Prop(_)) {
                preloaded.0.push(material.untyped());
            }
        }
    }
    preloaded
        .0
        .push(server.load::<Image>(ZONE_DECALS).untyped());
}

/// How a look draws.
enum Draw {
    Mesh {
        near: Handle<Mesh>,
        /// The far tier and its paint: the near tier's for a catalogue
        /// prop (its far file is untextured), its own for a weed or a tree.
        far: Option<(Handle<Mesh>, Handle<StandardMaterial>)>,
        material: Handle<StandardMaterial>,
    },
    /// A multipart model (the dead grove).
    Scene(Handle<WorldAsset>),
}

/// One look, ready to spawn.
pub(crate) struct LookKit {
    draw: Draw,
    reach: Reach,
    /// Whether its near tier casts shadows: hand-sized items' would not
    /// show, and they are the many (far tiers never cast, as the canopy's
    /// crown cards).
    casts: bool,
    /// The weathered paint that draws it in a procedural detail, if it has one; both tiers
    /// carry the tag and share one extended material per paint (`world::weathering`).
    weathering: Option<Weatherable>,
    /// The collider's ground footprint, in model units (grounding).
    pub footprint: Option<Rect>,
    /// The collider's extent, in model units (the tooltip's reach).
    pub size: Option<Vec3>,
}

impl LookKit {
    /// Gives `item` its meshes, each tier in its distance band.
    pub fn draw(&self, item: &mut EntityCommands) {
        let (near, far) = self.reach.ranges();
        if !self.casts {
            item.insert(NotShadowCaster);
        }
        match &self.draw {
            Draw::Mesh {
                near: mesh,
                far: None,
                material,
            } => {
                item.insert((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    band(None, far),
                ));
                self.weather(item, material);
            }
            Draw::Mesh {
                near: mesh,
                far: Some((far_mesh, far_paint)),
                material,
            } => {
                item.insert((
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material.clone()),
                    band(None, near),
                ));
                self.weather(item, material);
                item.with_children(|parent| {
                    let mut far_tier = parent.spawn((
                        Mesh3d(far_mesh.clone()),
                        MeshMaterial3d(far_paint.clone()),
                        band(Some(near), far),
                        NotShadowCaster,
                    ));
                    self.weather(&mut far_tier, far_paint);
                });
            }
            Draw::Scene(scene) => {
                item.insert((WorldAssetRoot(scene.clone()), band(None, far)))
                    .observe(range_scene_meshes);
            }
        }
    }

    /// Tags a tier for the look's weathered paint, if it has one.
    fn weather(&self, tier: &mut EntityCommands, paint: &Handle<StandardMaterial>) {
        if let Some(family) = self.weathering {
            tier.insert(weatherable(family, paint));
        }
    }
}

/// A tier's distance band past the tactical reach: from `start` (none for
/// the nearest tier) to `end`, each with a fade.
pub(super) fn band(start: Option<f32>, end: f32) -> VisibilityRange {
    let reach = |distance: f32| distance + STRATEGY_REACH;
    VisibilityRange {
        start_margin: start.map_or(0.0..0.0, |start| reach(start) - FADE..reach(start)),
        end_margin: reach(end)..reach(end) + FADE,
        use_aabb: true,
    }
}

/// Every used look, built.
#[derive(Resource)]
pub(crate) struct DressingKit(HashMap<Look, LookKit>);

impl DressingKit {
    #[cfg(test)]
    pub fn test_kit(look: Look) -> Self {
        Self(HashMap::from_iter([(
            look,
            LookKit {
                draw: Draw::Mesh {
                    near: Handle::default(),
                    far: None,
                    material: Handle::default(),
                },
                reach: look.reach(),
                casts: false,
                weathering: look.weathering(),
                footprint: look.solid().map(|solid| footprint(solid.pillars)),
                size: None,
            },
        )]))
    }

    #[cfg(test)]
    pub(super) fn test_seeded_kit(extra: impl IntoIterator<Item = Look>) -> Self {
        Self(
            crate::zone::remains::seeded::PIECES
                .iter()
                .map(|piece| piece.row.look)
                .chain(extra)
                .flat_map(|look| {
                    let mut kit = Self::test_kit(look);
                    if let Look::Prop(prop) = look
                        && prop.model().far.is_some()
                        && let Some(LookKit {
                            draw: Draw::Mesh { far, .. },
                            ..
                        }) = kit.0.get_mut(&look)
                    {
                        *far = Some((Handle::default(), Handle::default()));
                    }
                    kit.0
                })
                .collect(),
        )
    }

    /// The look's kit; `None` when its file failed to load.
    pub fn look(&self, look: Look) -> Option<&LookKit> {
        self.0.get(&look)
    }

    /// A catalogue prop's near mesh with its paint, for what only needs the
    /// shape (the throw aim marker); `None` for a look with no single mesh.
    pub fn prop_mesh(&self, prop: ZoneProp) -> Option<(Handle<Mesh>, Handle<StandardMaterial>)> {
        match &self.look(Look::Prop(prop))?.draw {
            Draw::Mesh { near, material, .. } => Some((near.clone(), material.clone())),
            Draw::Scene(_) => None,
        }
    }
}

#[derive(SystemParam)]
pub(super) struct KitInputs<'w> {
    server: Res<'w, AssetServer>,
    sources: Res<'w, Assets<GltfMaterial>>,
    meshes: ResMut<'w, Assets<Mesh>>,
    materials: ResMut<'w, Assets<StandardMaterial>>,
}

impl KitInputs<'_> {
    /// Builds every used look. A file that failed to load is an error that
    /// names it; its rows do not spawn.
    pub fn build(mut self) -> DressingKit {
        let mut kit = HashMap::default();
        for look in used_looks() {
            match self.draw(look) {
                Ok(draw) => {
                    let pillars = look.solid().map(|solid| solid.pillars);
                    kit.insert(
                        look,
                        LookKit {
                            draw,
                            reach: look.reach(),
                            casts: look.reach() != Reach::Small,
                            weathering: look.weathering(),
                            footprint: pillars.map(footprint),
                            size: pillars.map(extent).or(Some(SMALL_SIZE)),
                        },
                    );
                }
                Err(path) => error!("zone dressing: {look:?} has no model: {path} failed to load"),
            }
        }
        DressingKit(kit)
    }

    fn draw(&mut self, look: Look) -> Result<Draw, &'static str> {
        match look {
            Look::Nut => Ok(self.nut()),
            Look::Symbol(decal) => Ok(self.symbol(decal)),
            Look::DeadGrove => {
                let path = VEGETATION_DEAD_FOREST;
                let scene = self
                    .server
                    .load::<WorldAsset>(GltfAssetLabel::Scene(0).from_asset(path));
                self.loaded(scene.id().untyped(), path)?;
                Ok(Draw::Scene(scene))
            }
            _ => {
                let files = look.files().ok_or("no file")?;
                let (near, source) = assets::load_single_primitive(&self.server, files.near);
                self.loaded(near.id().untyped(), files.near)?;
                let source = self.sources.get(&source).ok_or(files.near)?;
                let material = paint(&mut self.materials, look, source);
                let far = match files.far {
                    Some(path) => {
                        let (mesh, source) = assets::load_single_primitive(&self.server, path);
                        self.loaded(mesh.id().untyped(), path)?;
                        let paint = if matches!(look, Look::Prop(_)) {
                            material.clone()
                        } else {
                            let source = self.sources.get(&source).ok_or(path)?;
                            paint(&mut self.materials, look, source)
                        };
                        Some((mesh, paint))
                    }
                    None => None,
                };
                Ok(Draw::Mesh {
                    near,
                    far,
                    material,
                })
            }
        }
    }

    fn loaded(&self, id: UntypedAssetId, path: &'static str) -> Result<(), &'static str> {
        match self.server.get_load_state(id) {
            Some(LoadState::Failed(_)) | None => Err(path),
            _ => Ok(()),
        }
    }

    /// An old nut, rusted dull: unlike a fresh throw it does not glint.
    fn nut(&mut self) -> Draw {
        Draw::Mesh {
            near: self
                .meshes
                .add(Extrusion::new(RegularPolygon::new(NUT_SIZE, 6), NUT_SIZE)),
            far: None,
            material: self.materials.add(StandardMaterial {
                base_color: Color::srgb(0.36, 0.24, 0.16),
                metallic: 0.6,
                perceptual_roughness: 0.7,
                ..default()
            }),
        }
    }

    /// A painted mark: the decal atlas's cell on a quad facing +Z.
    fn symbol(&mut self, decal: ZoneDecal) -> Draw {
        let cell = decal.uv();
        let mut quad = Mesh::from(Rectangle::new(1.0, 1.0));
        if let Some(bevy::mesh::VertexAttributeValues::Float32x2(uvs)) =
            quad.attribute_mut(Mesh::ATTRIBUTE_UV_0)
        {
            for uv in uvs.iter_mut() {
                *uv = (cell.min + Vec2::from(*uv) * cell.size()).into();
            }
        }
        Draw::Mesh {
            near: self.meshes.add(quad),
            far: None,
            material: self.materials.add(StandardMaterial {
                base_color_texture: Some(self.server.load(ZONE_DECALS)),
                alpha_mode: AlphaMode::Mask(0.5),
                perceptual_roughness: 0.9,
                double_sided: true,
                cull_mode: None,
                ..default()
            }),
        }
    }
}

/// A file's own paint, the glassy tree's glazed.
fn paint(
    materials: &mut Assets<StandardMaterial>,
    look: Look,
    source: &GltfMaterial,
) -> Handle<StandardMaterial> {
    let mut material = standard_material_from_gltf_material(source);
    if look == Look::GlassyTree {
        glaze(&mut material);
    }
    materials.add(material)
}

/// Turns the dead tree's bark to the Zone's cold glass.
fn glaze(material: &mut StandardMaterial) {
    material.base_color = Color::srgb(0.62, 0.74, 0.80);
    material.perceptual_roughness = 0.08;
    material.metallic = 0.0;
    material.reflectance = 0.9;
    material.clearcoat = 1.0;
    material.clearcoat_perceptual_roughness = 0.05;
}

/// The tooltip's reach for what has no collider: hand-sized, in meters.
const SMALL_SIZE: Vec3 = Vec3::new(0.6, 0.4, 0.6);

/// The pillars' ground rectangle.
pub(super) fn footprint(pillars: &[Pillar]) -> Rect {
    pillars.iter().fold(Rect::EMPTY, |rect, pillar| {
        let center = Vec2::new(pillar.x, pillar.z);
        rect.union(Rect::from_center_half_size(
            center,
            Vec2::splat(pillar.radius),
        ))
    })
}

/// The pillars' extent: across, up and along.
fn extent(pillars: &[Pillar]) -> Vec3 {
    let size = footprint(pillars).size();
    let top = pillars.iter().map(|pillar| pillar.top).fold(0.0, f32::max);
    Vec3::new(size.x, top, size.y)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::weathering::PlainPaint;

    /// The entity `look`'s kit draws, and the children of it.
    fn drawn(kit: &DressingKit, look: Look) -> (World, Entity) {
        let mut world = World::new();
        let item = world.spawn_empty().id();
        let look_kit = kit.look(look).expect("the kit has the look");
        look_kit.draw(&mut world.commands().entity(item));
        world.flush();
        (world, item)
    }

    fn tier_tags(world: &World, item: Entity) -> Vec<Option<Weatherable>> {
        let children = world
            .get::<Children>(item)
            .map(|children| children.iter().collect::<Vec<_>>())
            .unwrap_or_default();
        std::iter::once(item)
            .chain(children)
            .map(|tier| world.get::<Weatherable>(tier).copied())
            .collect()
    }

    #[test]
    fn vehicle_looks_get_hull_metal_and_other_looks_do_not() {
        for prop in ZoneProp::ALL {
            let expected = prop.is_vehicle().then_some(Weatherable::Hull);
            assert_eq!(Look::Prop(prop).weathering(), expected, "{prop:?}");
        }
        for look in [
            Look::Weed,
            Look::GlassyTree,
            Look::MudBog,
            Look::DeadGrove,
            Look::Nut,
        ] {
            assert_eq!(look.weathering(), None, "{look:?}");
        }
    }

    #[test]
    fn a_vehicle_draws_both_its_tiers_with_the_hull_tag_and_its_plain_paint() {
        let wagon = Look::Prop(ZoneProp::StationWagon);
        let kit = DressingKit::test_seeded_kit([wagon]);
        let (world, item) = drawn(&kit, wagon);
        assert_eq!(
            tier_tags(&world, item),
            [Some(Weatherable::Hull), Some(Weatherable::Hull)],
            "the near tier and the far one"
        );
        assert!(world.get::<PlainPaint>(item).is_some());
        assert!(
            world
                .get::<MeshMaterial3d<StandardMaterial>>(item)
                .is_some()
        );

        // A one-tier vehicle (the sedan) too.
        let sedan = Look::Prop(ZoneProp::Sedan);
        let kit = DressingKit::test_kit(sedan);
        let (world, item) = drawn(&kit, sedan);
        assert_eq!(tier_tags(&world, item), [Some(Weatherable::Hull)]);
    }

    #[test]
    fn a_look_that_is_not_a_vehicle_keeps_its_plain_paint() {
        let boot = Look::Prop(ZoneProp::Boot);
        let kit = DressingKit::test_seeded_kit([boot]);
        let (world, item) = drawn(&kit, boot);
        assert_eq!(tier_tags(&world, item), [None, None]);
        assert!(world.get::<PlainPaint>(item).is_none());
    }
}
