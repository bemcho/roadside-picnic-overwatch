//! The Zone's model catalogue: every model the anomaly remains, the vehicle
//! wrecks and the ambient dressing spawn (spec 07 and `doc/Research-Ambient.txt`),
//! mapped to the file that serves it now.
//!
//! A prop's `model()` is what to spawn: a reused runtime model, a file of
//! its own under `models/zone/`, or, while that file is still awaited, a
//! stand-in that already exists, so no stream waits on a model. Procedural
//! items (decals, nut trails, cables, cairns' layout, particles, material
//! variants) have no file and are listed in `doc/world-reference.md`
//! (**Zone models**); the decals share one atlas, `ZoneDecal`.
//!
//! Every file under `models/zone/` is one primitive with one material, in
//! its node's identity frame, grounded at y = 0 and facing +Z (its length
//! along Z), so it loads with `load_single_primitive` and instances. Its far
//! tier has no texture and draws with the near tier's material.

use bevy::math::{Rect, Vec2};
use bevy::prelude::*;

use super::{
    CANISTERS, CLAWDRONE, DISCDRONE, GALOSH, HANGAR_REPAIR_STAND, MARSH_STUMP, MILITARY_HELICOPTER,
    SMALL_ROCK, VEHICLE_CRAWLER, VEHICLE_QUARRY, VEHICLE_SEDAN, VEHICLE_TRAIN, ZONE_ACOUSTIC_POLE,
    ZONE_AMPOULE_BUNDLE, ZONE_BIRD_CARCASS, ZONE_BOGIE_WRECK, ZONE_BOOT, ZONE_BOOT_PAIR,
    ZONE_BOOT_SOFTENED, ZONE_BOXCAR, ZONE_BURST_BOTTLES, ZONE_CANDLE_FIGURE,
    ZONE_CERAMIC_CONTAINER, ZONE_DOG_SKELETON, ZONE_FLATBED, ZONE_FLATTENED_BIRD, ZONE_GAS_MASK,
    ZONE_GAS_MASK_CRACKED, ZONE_HUMAN_SKELETON, ZONE_HYDRAULIC_LIFT, ZONE_LEAD_CANISTER,
    ZONE_MOTION_POLE, ZONE_PAPERS_AND_BOARDS, ZONE_PARTIAL_SKELETON, ZONE_PYLON, ZONE_RUBBER_SUIT,
    ZONE_SEARCHLIGHT, ZONE_STATION_WAGON, ZONE_TABLE_CLUTTER, ZONE_TANK_WAGON, ZONE_TANKER,
    ZONE_TOPPLED_PYLON, ZONE_WAREHOUSE, ZONE_WATCHTOWER, ZoneFiles,
};

/// Where a prop's model comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Origin {
    /// An existing runtime model in a new role, as it is.
    Reuse,
    /// An existing runtime model, deformed once where it spawns (design 4).
    Bend,
    /// Its own file, cut or restored from an existing scan by
    /// `tools/derive_zone_models.py`.
    Derived,
    /// Its own file, built in headless Blender by `tools/build_zone_props.py`.
    #[expect(dead_code, reason = "the Blender props land in the next change")]
    Blender,
    /// Its own file is planned (Blender or derived) but not built yet:
    /// `model()` is a stand-in until it lands.
    Pending,
    /// Wants a paid Tripo generation the user has not approved: `model()`
    /// is a stand-in until it is (`ZoneProp::awaited` names the file).
    AwaitingTripo,
}

/// What to spawn for a prop.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct ZoneModel {
    /// The model up close (`Scene0`, or mesh 0 with material 0).
    pub near: &'static str,
    /// A lighter mesh for afar, in the near model's frame and drawn with its
    /// material; `None` when the near model is the only tier.
    pub far: Option<&'static str>,
    /// Meters per model unit.
    pub scale: f32,
    /// The turn about Y that faces the model +Z.
    pub yaw: f32,
    pub origin: Origin,
}

/// Every model the Zone's remains and dressing spawn.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ZoneProp {
    // Anomaly remains and dropped gear (designs 3 and 4).
    CandleFigure,
    Boot,
    BootPair,
    BootSoftened,
    GasMask,
    GasMaskCracked,
    RubberSuit,
    CeramicContainer,
    LeadCanister,
    AmpouleBundle,
    BurstBottles,
    PapersAndBoards,
    HumanSkeleton,
    PartialSkeleton,
    DogSkeleton,
    BirdCarcass,
    FlattenedBird,
    // Vehicles left in the Zone; design 4 bends them into wrecks.
    Sedan,
    StationWagon,
    QuarryTruck,
    Crawler,
    Galosh,
    Helicopter,
    Discdrone,
    Clawdrone,
    // Rolling stock on the old railway.
    Boxcar,
    Tanker,
    TankWagon,
    Flatbed,
    BogieWreck,
    // Buildings, infrastructure and interiors.
    Warehouse,
    HydraulicLift,
    TableClutter,
    Pylon,
    ToppledPylon,
    Watchtower,
    Searchlight,
    AcousticPole,
    MotionPole,
    // Stalkers' marks.
    HollowStump,
    CairnStone,
}

/// Small gear and remains show as the Garage's canisters until built.
const SMALL_STAND_IN: ZoneModel = existing(CANISTERS, 0.5, 0.0, Origin::Pending);
/// Rolling stock shows as a short stretch of the train scan until built.
const CAR_STAND_IN: ZoneModel = existing(VEHICLE_TRAIN, 12.0, 0.0, Origin::Pending);
/// Machinery and masts show as the hangar's repair stand until built.
const RIG_STAND_IN: ZoneModel = existing(HANGAR_REPAIR_STAND, 3.0, 0.0, Origin::Pending);

const fn existing(near: &'static str, scale: f32, yaw: f32, origin: Origin) -> ZoneModel {
    ZoneModel {
        near,
        far: None,
        scale,
        yaw,
        origin,
    }
}

const fn tiered(files: ZoneFiles, scale: f32, origin: Origin) -> ZoneModel {
    ZoneModel {
        near: files.near,
        far: Some(files.far),
        scale,
        yaw: 0.0,
        origin,
    }
}

const fn stand_in(model: ZoneModel, origin: Origin) -> ZoneModel {
    ZoneModel { origin, ..model }
}

impl ZoneProp {
    pub const ALL: [Self; 41] = [
        Self::CandleFigure,
        Self::Boot,
        Self::BootPair,
        Self::BootSoftened,
        Self::GasMask,
        Self::GasMaskCracked,
        Self::RubberSuit,
        Self::CeramicContainer,
        Self::LeadCanister,
        Self::AmpouleBundle,
        Self::BurstBottles,
        Self::PapersAndBoards,
        Self::HumanSkeleton,
        Self::PartialSkeleton,
        Self::DogSkeleton,
        Self::BirdCarcass,
        Self::FlattenedBird,
        Self::Sedan,
        Self::StationWagon,
        Self::QuarryTruck,
        Self::Crawler,
        Self::Galosh,
        Self::Helicopter,
        Self::Discdrone,
        Self::Clawdrone,
        Self::Boxcar,
        Self::Tanker,
        Self::TankWagon,
        Self::Flatbed,
        Self::BogieWreck,
        Self::Warehouse,
        Self::HydraulicLift,
        Self::TableClutter,
        Self::Pylon,
        Self::ToppledPylon,
        Self::Watchtower,
        Self::Searchlight,
        Self::AcousticPole,
        Self::MotionPole,
        Self::HollowStump,
        Self::CairnStone,
    ];

    /// What to spawn for this prop now.
    pub const fn model(self) -> ZoneModel {
        use Origin::*;
        match self {
            Self::CandleFigure
            | Self::Boot
            | Self::BootPair
            | Self::BootSoftened
            | Self::GasMask
            | Self::GasMaskCracked
            | Self::RubberSuit
            | Self::CeramicContainer
            | Self::LeadCanister
            | Self::AmpouleBundle
            | Self::BurstBottles
            | Self::PapersAndBoards
            | Self::HumanSkeleton
            | Self::PartialSkeleton
            | Self::DogSkeleton
            | Self::BirdCarcass
            | Self::FlattenedBird
            | Self::TableClutter => SMALL_STAND_IN,
            // The yard's scales (`world::base::YARD_VEHICLES`, `galosh.rs`,
            // `helicopters.rs`, `wildlife::Kind::model`).
            Self::Sedan => existing(VEHICLE_SEDAN, 6.0, 0.0, Bend),
            Self::StationWagon => stand_in(existing(VEHICLE_SEDAN, 6.0, 0.0, Bend), AwaitingTripo),
            Self::QuarryTruck => existing(VEHICLE_QUARRY, 9.0, 0.0, Bend),
            Self::Crawler => existing(VEHICLE_CRAWLER, 8.0, 0.0, Bend),
            Self::Galosh => existing(GALOSH, 7.0, 0.0, Bend),
            Self::Helicopter => existing(MILITARY_HELICOPTER, 18.0, 0.0, Bend),
            Self::Discdrone => existing(DISCDRONE, 2.6, 0.0, Reuse),
            Self::Clawdrone => existing(CLAWDRONE, 2.0, 0.0, Reuse),
            // Cut from the train scan and scaled to meters by their width.
            Self::Boxcar => tiered(ZONE_BOXCAR, 1.0, Derived),
            Self::Tanker => tiered(ZONE_TANKER, 1.0, Derived),
            Self::TankWagon => tiered(ZONE_TANK_WAGON, 1.0, Derived),
            Self::BogieWreck => tiered(ZONE_BOGIE_WRECK, 1.0, Derived),
            Self::Flatbed => CAR_STAND_IN,
            // At the scale its generated collider (`world/pillars/warehouse.rs`)
            // was measured in: model units, the shed about 30 m across.
            Self::Warehouse => tiered(ZONE_WAREHOUSE, 30.0, Derived),
            Self::HydraulicLift
            | Self::Pylon
            | Self::ToppledPylon
            | Self::Watchtower
            | Self::Searchlight
            | Self::AcousticPole
            | Self::MotionPole => RIG_STAND_IN,
            // The marsh kit's small stump (`world::marsh`, 30 m per unit).
            Self::HollowStump => tiered(MARSH_STUMP, 30.0, Reuse),
            // The smallest rock, one unit across, at a fist-to-head size.
            Self::CairnStone => tiered(SMALL_ROCK, 0.3, Reuse),
        }
    }

    /// The file this prop will have once it is made, while `model()` shows
    /// a stand-in.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "the remains and placement streams consume it")
    )]
    pub const fn awaited(self) -> Option<ZoneFiles> {
        match self {
            Self::CandleFigure => Some(ZONE_CANDLE_FIGURE),
            Self::Boot => Some(ZONE_BOOT),
            Self::BootPair => Some(ZONE_BOOT_PAIR),
            Self::BootSoftened => Some(ZONE_BOOT_SOFTENED),
            Self::GasMask => Some(ZONE_GAS_MASK),
            Self::GasMaskCracked => Some(ZONE_GAS_MASK_CRACKED),
            Self::RubberSuit => Some(ZONE_RUBBER_SUIT),
            Self::CeramicContainer => Some(ZONE_CERAMIC_CONTAINER),
            Self::LeadCanister => Some(ZONE_LEAD_CANISTER),
            Self::AmpouleBundle => Some(ZONE_AMPOULE_BUNDLE),
            Self::BurstBottles => Some(ZONE_BURST_BOTTLES),
            Self::PapersAndBoards => Some(ZONE_PAPERS_AND_BOARDS),
            Self::HumanSkeleton => Some(ZONE_HUMAN_SKELETON),
            Self::PartialSkeleton => Some(ZONE_PARTIAL_SKELETON),
            Self::DogSkeleton => Some(ZONE_DOG_SKELETON),
            Self::BirdCarcass => Some(ZONE_BIRD_CARCASS),
            Self::FlattenedBird => Some(ZONE_FLATTENED_BIRD),
            Self::StationWagon => Some(ZONE_STATION_WAGON),
            Self::Flatbed => Some(ZONE_FLATBED),
            Self::HydraulicLift => Some(ZONE_HYDRAULIC_LIFT),
            Self::TableClutter => Some(ZONE_TABLE_CLUTTER),
            Self::Pylon => Some(ZONE_PYLON),
            Self::ToppledPylon => Some(ZONE_TOPPLED_PYLON),
            Self::Watchtower => Some(ZONE_WATCHTOWER),
            Self::Searchlight => Some(ZONE_SEARCHLIGHT),
            Self::AcousticPole => Some(ZONE_ACOUSTIC_POLE),
            Self::MotionPole => Some(ZONE_MOTION_POLE),
            _ => None,
        }
    }
}

/// Loads every made model's near mesh and material and its far mesh, so
/// what spawns on entering the Zone finds them ready. Reused models are
/// preloaded by the plugins that own them.
pub(crate) fn preload(server: &AssetServer) -> Vec<UntypedHandle> {
    let mut handles = Vec::new();
    for model in ZoneProp::ALL.map(ZoneProp::model) {
        if !matches!(model.origin, Origin::Derived | Origin::Blender) {
            continue;
        }
        let (mesh, material) = super::load_single_primitive(server, model.near);
        handles.extend([mesh.untyped(), material.untyped()]);
        if let Some(far) = model.far {
            handles.push(server.load::<Mesh>(far_mesh(far)).untyped());
        }
    }
    handles
}

/// A far tier's mesh, which draws with the near tier's material.
pub fn far_mesh(path: &'static str) -> bevy::asset::AssetPath<'static> {
    GltfAssetLabel::Primitive {
        mesh: 0,
        primitive: 0,
    }
    .from_asset(path)
}

/// The cells of the decal atlas (`ZONE_DECALS`), row by row from the top
/// left: each a square, its shape on a transparent ground.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the remains and placement streams consume it")
)]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ZoneDecal {
    /// A body pressed flat by a bald, arms out, in suit colours.
    PressedSilhouette,
    /// The dark star-shaped stain under a pressed body.
    StarStain,
    /// A lightning strike's branching fern scorch.
    FernScorch,
    /// The ash-grey outline a heat anomaly leaves on the grass.
    AshOutline,
    /// A grinder's black bitumen smear.
    BitumenSmear,
    /// An oil-film puddle, iridescent at its rim.
    IridescentPuddle,
    /// The dark hollow in a stash stump.
    StumpCavity,
    /// A painted stalker arrow: this way is walked.
    SymbolArrow,
    /// A painted cross in a circle: do not go on.
    SymbolDanger,
    /// A painted ring with a dot: something is hidden here.
    SymbolStash,
    /// A painted zigzag: an anomaly sits beyond.
    SymbolAnomaly,
}

/// Cells across (and down) the decal atlas.
pub const DECAL_GRID: u32 = 4;

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "the remains and placement streams consume it")
)]
impl ZoneDecal {
    pub const ALL: [Self; 11] = [
        Self::PressedSilhouette,
        Self::StarStain,
        Self::FernScorch,
        Self::AshOutline,
        Self::BitumenSmear,
        Self::IridescentPuddle,
        Self::StumpCavity,
        Self::SymbolArrow,
        Self::SymbolDanger,
        Self::SymbolStash,
        Self::SymbolAnomaly,
    ];

    /// The cell's UV rectangle in the atlas (v down, as glTF and Bevy read).
    pub fn uv(self) -> Rect {
        let index = self as u32;
        let size = 1.0 / DECAL_GRID as f32;
        let min = Vec2::new(
            (index % DECAL_GRID) as f32 * size,
            (index / DECAL_GRID) as f32 * size,
        );
        Rect::from_corners(min, min + Vec2::splat(size))
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use bevy::gltf::gltf::{Gltf, image::Source};
    use bevy::math::Vec3;

    use super::*;
    use crate::assets::ZONE_DECALS;

    /// What a GLB holds, read from its JSON and image headers.
    struct Glb {
        meshes: usize,
        primitives: usize,
        materials: usize,
        identity_nodes: bool,
        triangles: usize,
        min: Vec3,
        max: Vec3,
        /// The largest image edge, from each KTX2 header.
        texture: u32,
    }

    fn read(path: &str) -> Glb {
        let full = Path::new("assets").join(path);
        let bytes = std::fs::read(&full).unwrap_or_else(|_| panic!("{path} is in assets/"));
        let gltf = Gltf::from_slice_without_validation(&bytes).expect("a GLB");
        let mut glb = Glb {
            meshes: gltf.meshes().len(),
            primitives: gltf.meshes().map(|mesh| mesh.primitives().len()).sum(),
            materials: gltf.materials().len(),
            identity_nodes: gltf.nodes().all(|node| {
                let (t, r, s) = node.transform().decomposed();
                t == [0.0; 3] && r == [0.0, 0.0, 0.0, 1.0] && s == [1.0; 3]
            }),
            triangles: 0,
            min: Vec3::splat(f32::MAX),
            max: Vec3::splat(f32::MIN),
            texture: 0,
        };
        for primitive in gltf.meshes().flat_map(|mesh| mesh.primitives()) {
            let corners = primitive.bounding_box();
            glb.min = glb.min.min(Vec3::from(corners.min));
            glb.max = glb.max.max(Vec3::from(corners.max));
            glb.triangles += primitive.indices().map_or(0, |indices| indices.count() / 3);
        }
        for image in gltf.images() {
            let header = match image.source() {
                Source::View { view, mime_type } => {
                    assert_eq!(mime_type, "image/ktx2", "{path}: compressed last");
                    let blob = gltf.blob.as_deref().expect("a binary chunk");
                    blob[view.offset()..view.offset() + 28].to_vec()
                }
                Source::Uri { uri, .. } => {
                    let file = full.parent().expect("a folder").join(uri);
                    std::fs::read(&file).expect("the image beside the GLB")[..28].to_vec()
                }
            };
            assert_eq!(&header[1..7], b"KTX 20", "{path}: KTX2 images only");
            let width = u32::from_le_bytes(header[20..24].try_into().expect("4 bytes"));
            let height = u32::from_le_bytes(header[24..28].try_into().expect("4 bytes"));
            glb.texture = glb.texture.max(width).max(height);
        }
        glb
    }

    /// A made model's ceiling: near triangles, far triangles, texture edge.
    fn budget(prop: ZoneProp) -> (usize, usize, u32) {
        match prop {
            ZoneProp::Warehouse => (60_000, 6_000, 2048),
            ZoneProp::Boxcar
            | ZoneProp::Tanker
            | ZoneProp::TankWagon
            | ZoneProp::Flatbed
            | ZoneProp::BogieWreck
            | ZoneProp::Pylon
            | ZoneProp::ToppledPylon
            | ZoneProp::Watchtower
            | ZoneProp::HydraulicLift => (12_000, 1_500, 2048),
            _ => (3_000, 600, 1024),
        }
    }

    fn made(prop: ZoneProp) -> bool {
        matches!(prop.model().origin, Origin::Derived | Origin::Blender)
    }

    #[test]
    fn every_prop_is_listed_once_in_order() {
        for (index, prop) in ZoneProp::ALL.into_iter().enumerate() {
            assert_eq!(prop as usize, index, "{prop:?}");
        }
        assert_eq!(ZoneProp::ALL.len(), ZoneProp::CairnStone as usize + 1);
    }

    #[test]
    fn every_prop_has_a_model_on_disk() {
        for prop in ZoneProp::ALL {
            let model = prop.model();
            for path in [Some(model.near), model.far].into_iter().flatten() {
                assert!(Path::new("assets").join(path).is_file(), "{prop:?}: {path}");
            }
            assert!(model.scale > 0.0, "{prop:?}");
        }
    }

    #[test]
    fn awaited_props_show_a_stand_in_until_their_file_lands() {
        for prop in ZoneProp::ALL {
            let model = prop.model();
            let waiting = matches!(model.origin, Origin::Pending | Origin::AwaitingTripo);
            assert_eq!(waiting, prop.awaited().is_some(), "{prop:?}");
            if let Some(files) = prop.awaited() {
                assert!(files.near.starts_with("models/zone/medium/"), "{prop:?}");
                assert!(files.far.starts_with("models/zone/low/"), "{prop:?}");
                assert!(!model.near.starts_with("models/zone/"), "{prop:?}");
            }
        }
    }

    #[test]
    fn made_models_are_single_grounded_primitives() {
        for prop in ZoneProp::ALL.into_iter().filter(|&prop| made(prop)) {
            let model = prop.model();
            assert!(model.near.starts_with("models/zone/medium/"), "{prop:?}");
            let far = model.far.expect("made models have a far tier");
            assert!(far.starts_with("models/zone/low/"), "{prop:?}");
            for path in [model.near, far] {
                let glb = read(path);
                assert_eq!(
                    (glb.meshes, glb.primitives, glb.materials),
                    (1, 1, 1),
                    "{path}"
                );
                assert!(glb.identity_nodes, "{path}: positions carry the frame");
                // Decimation may lift a far tier's lowest points; never sink them.
                let size = glb.max - glb.min;
                assert!(
                    glb.min.y > -0.002 * size.max_element(),
                    "{path}: above ground"
                );
            }
            let near = read(model.near);
            let size = near.max - near.min;
            assert!(
                near.min.y < 0.002 * size.max_element(),
                "{prop:?}: grounded"
            );
            assert_eq!(read(far).texture, 0, "{far}: draws with the near material");
        }
    }

    #[test]
    fn made_models_share_one_frame_across_tiers() {
        for prop in ZoneProp::ALL.into_iter().filter(|&prop| made(prop)) {
            let model = prop.model();
            let near = read(model.near);
            let far = read(model.far.expect("a far tier"));
            let tolerance = 0.03 * (near.max - near.min).max_element();
            assert!(
                (near.min - far.min).abs().max_element() < tolerance
                    && (near.max - far.max).abs().max_element() < tolerance,
                "{prop:?}: near {}..{} far {}..{}",
                near.min,
                near.max,
                far.min,
                far.max
            );
        }
    }

    #[test]
    fn made_models_face_plus_z_along_their_length() {
        for prop in ZoneProp::ALL.into_iter().filter(|&prop| made(prop)) {
            let glb = read(prop.model().near);
            let size = glb.max - glb.min;
            assert!(size.z >= 0.98 * size.x, "{prop:?}: {size}");
            let middle = (glb.max + glb.min) * 0.5;
            assert!(
                middle.x.abs() < 0.1 * size.x && middle.z.abs() < 0.1 * size.z,
                "{prop:?}: centered on its footprint, {middle}"
            );
        }
    }

    #[test]
    fn made_models_keep_their_budgets() {
        for prop in ZoneProp::ALL.into_iter().filter(|&prop| made(prop)) {
            let (near_triangles, far_triangles, texture) = budget(prop);
            let model = prop.model();
            let near = read(model.near);
            let far = read(model.far.expect("a far tier"));
            assert!(
                near.triangles <= near_triangles,
                "{prop:?}: {}",
                near.triangles
            );
            assert!(
                far.triangles <= far_triangles,
                "{prop:?}: far {}",
                far.triangles
            );
            assert!(far.triangles < near.triangles, "{prop:?}: far is lighter");
            assert!(near.texture > 0 && near.texture <= texture, "{prop:?}");
        }
    }

    /// The warehouse's collider was generated from this very model long
    /// before it was loaded again: its pillars, sampled on a grid 0.03
    /// units apart, stand inside the model and span it.
    #[test]
    fn the_warehouse_collider_fits_its_restored_model() {
        struct Pillar {
            x: f32,
            z: f32,
            radius: f32,
            bottom: f32,
            top: f32,
        }
        const STEP: f32 = 0.03;
        let pillars: &[Pillar] = include!("../world/pillars/warehouse.rs");
        let glb = read(ZoneProp::Warehouse.model().near);
        let mut low = Vec3::splat(f32::MAX);
        let mut high = Vec3::splat(f32::MIN);
        for pillar in pillars {
            // A thin overhead slab samples as a pillar of no height.
            assert!(pillar.bottom <= pillar.top && pillar.radius > 0.0);
            let center = Vec3::new(pillar.x, pillar.top, pillar.z);
            low = low.min(center);
            high = high.max(center);
        }
        assert!(low.cmpge(glb.min - 0.005).all(), "{low} inside {}", glb.min);
        assert!(
            high.cmple(glb.max + 0.005).all(),
            "{high} inside {}",
            glb.max
        );
        assert!(
            low.x < glb.min.x + STEP && low.z < glb.min.z + STEP,
            "{low}"
        );
        assert!(
            high.x > glb.max.x - STEP && high.z > glb.max.z - STEP,
            "{high}"
        );
        assert!(
            high.y > glb.max.y - STEP,
            "the tallest pillar reaches the roof"
        );
    }

    /// The cars cut from the train scan stand in meters: as wide as a
    /// Soviet loading gauge allows and as tall as a car on its bogies.
    #[test]
    fn rolling_stock_is_cut_to_the_loading_gauge() {
        for prop in [
            ZoneProp::Boxcar,
            ZoneProp::Tanker,
            ZoneProp::TankWagon,
            ZoneProp::BogieWreck,
        ] {
            let model = prop.model();
            let glb = read(model.near);
            let size = (glb.max - glb.min) * model.scale;
            assert!(
                (2.7..=3.4).contains(&size.x),
                "{prop:?} is {} m wide",
                size.x
            );
            assert!(
                (2.0..=5.3).contains(&size.y),
                "{prop:?} is {} m tall",
                size.y
            );
        }
    }

    #[test]
    fn the_decal_atlas_is_a_compressed_square_of_the_grid() {
        let bytes = std::fs::read(Path::new("assets").join(ZONE_DECALS)).expect("the atlas");
        assert_eq!(&bytes[1..7], b"KTX 20", "KTX2");
        let width = u32::from_le_bytes(bytes[20..24].try_into().expect("4 bytes"));
        let height = u32::from_le_bytes(bytes[24..28].try_into().expect("4 bytes"));
        assert_eq!((width, height), (2048, 2048));
        assert_eq!(width % DECAL_GRID, 0, "whole cells");
    }

    #[test]
    fn decal_cells_tile_the_atlas_without_overlap() {
        let cells = ZoneDecal::ALL.map(ZoneDecal::uv);
        for (index, (decal, cell)) in ZoneDecal::ALL.iter().zip(cells).enumerate() {
            assert_eq!(*decal as usize, index);
            assert!(cell.min.cmpge(Vec2::ZERO).all() && cell.max.cmple(Vec2::ONE).all());
            for other in &cells[index + 1..] {
                assert!(cell.intersect(*other).is_empty(), "{decal:?}");
            }
        }
        assert!(ZoneDecal::ALL.len() <= (DECAL_GRID * DECAL_GRID) as usize);
    }
}
