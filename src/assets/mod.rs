//! Asset path constants.
//!
//! All asset handles are loaded through `AssetServer` using these paths.
//! Never scatter inline string literals for asset paths across systems.
//!
//! The `#[expect(dead_code)]` markers are intentional: these constants are
//! the project's forward-looking contract for asset locations. When a module
//! starts using one, the compiler will demand the attribute be removed.

use bevy::gltf::{DefaultGltfImageSampler, GltfLoaderSettings, GltfMaterial};
use bevy::image::{ImageAddressMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::shader::Shader;

use crate::render::SurfaceDetail;
#[cfg(not(target_arch = "wasm32"))]
use crate::states::AppState;

pub mod gpu_scans;
use gpu_scans::{GpuTier, TierLevel};

#[cfg(all(test, not(target_arch = "wasm32")))]
mod ram_trace;

pub const SPLASH_HANGAR: &str = "textures/splash/hangar.png";
/// The player's stalker: the soldier scan, rigged by `tools/rig_stalker.py`.
pub const STALKER_MODEL: &str = "models/soldier/uhd/soldier_rigged.glb";
pub const TERRAIN_SHADER: &str = "shaders/terrain.wesl";
pub const WATER_SHADER: &str = "shaders/water.wesl";
pub const COLLOID_SHADER: &str = "shaders/colloid.wesl";
pub const CUTAWAY_SHADER: &str = "shaders/cutaway.wesl";
pub const CORDON_CONCRETE_SHADER: &str = "shaders/weathering/cordon.wesl";
pub const MASONRY_SHADER: &str = "shaders/weathering/masonry.wesl";
pub const HULL_METAL_SHADER: &str = "shaders/weathering/hull.wesl";
pub const RAMP_CUT_SHADER: &str = "shaders/ramp_cut.wesl";
pub const GROUND_FOG_SHADER: &str = "shaders/ground_fog.wesl";
pub const LEAF_FALL_SHADER: &str = "shaders/leaf_fall.wesl";
pub const PLANT_WIND_SHADER: &str = "shaders/plant_wind.wesl";
pub const LASER_BEAM_SHADER: &str = "shaders/laser_beam.wesl";
pub const FERROFLUID_SHADER: &str = "shaders/ferrofluid.wesl";
pub const GOLDEN_SPHERE_SHADER: &str = "shaders/golden_sphere.wesl";
pub const TERRAIN_GRASS_ALBEDO: &str = "textures/terrain/grass_albedo.png";
pub const TERRAIN_GRASS_NORMAL: &str = "textures/terrain/grass_normal.png";
pub const TERRAIN_GRASS_SURFACE: &str = "textures/terrain/grass_surface.png";
pub const TERRAIN_EARTH_ALBEDO: &str = "textures/terrain/earth_albedo.png";
pub const TERRAIN_EARTH_NORMAL: &str = "textures/terrain/earth_normal.png";
pub const TERRAIN_EARTH_SURFACE: &str = "textures/terrain/earth_surface.png";
/// The old asphalt's grain set and crack decal (`tools/prepare_asphalt_textures.py`).
pub const TERRAIN_ASPHALT_ALBEDO: &str = "textures/terrain/asphalt_albedo.ktx2";
pub const TERRAIN_ASPHALT_NORMAL: &str = "textures/terrain/asphalt_normal.ktx2";
pub const TERRAIN_ASPHALT_SURFACE: &str = "textures/terrain/asphalt_surface.ktx2";
pub const TERRAIN_ASPHALT_CRACK: &str = "textures/terrain/asphalt_crack.ktx2";
/// The road kit's strip, laid along the Zone's asphalt (tools/bake_road_kit.py).
pub const TERRAIN_OLD_ROAD_ALBEDO: &str = "textures/terrain/old_road_albedo.ktx2";
pub const TERRAIN_OLD_ROAD_NORMAL: &str = "textures/terrain/old_road_normal.ktx2";
pub const TERRAIN_OLD_ROAD_HEIGHT: &str = "textures/terrain/old_road_height.ktx2";
/// The rock steep ground is dressed in (`tools/prepare_rock_textures.py`).
pub const TERRAIN_ROCK_ALBEDO: &str = "textures/terrain/rock_albedo.ktx2";
pub const TERRAIN_ROCK_NORMAL: &str = "textures/terrain/rock_normal.ktx2";
pub const TERRAIN_ROCK_SURFACE: &str = "textures/terrain/rock_surface.ktx2";
/// The open ground's baked soil and grass (`gt_surface::bake`), which the procedural
/// detail draws in place of the swatches above.
pub const SURFACE_SOIL_ALBEDO: &str = "textures/surface/soil_albedo.ktx2";
pub const SURFACE_SOIL_NORMAL: &str = "textures/surface/soil_normal.ktx2";
pub const SURFACE_SOIL_SURFACE: &str = "textures/surface/soil_surface.ktx2";
pub const SURFACE_GRASS_ALBEDO: &str = "textures/surface/grass_albedo.ktx2";
pub const SURFACE_GRASS_NORMAL: &str = "textures/surface/grass_normal.ktx2";
pub const SURFACE_GRASS_SURFACE: &str = "textures/surface/grass_surface.ktx2";

/// The paths of the open ground's grass and earth maps: albedo, normal, surface.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GroundMaps {
    pub grass: [&'static str; 3],
    pub earth: [&'static str; 3],
}

/// The ground maps a detail draws: the 128 px swatches in classic, else the baked
/// `grass` and `soil` sets. Classic loads none of the new maps.
pub fn ground_maps(detail: SurfaceDetail) -> GroundMaps {
    if detail == SurfaceDetail::Classic {
        GroundMaps {
            grass: [
                TERRAIN_GRASS_ALBEDO,
                TERRAIN_GRASS_NORMAL,
                TERRAIN_GRASS_SURFACE,
            ],
            earth: [
                TERRAIN_EARTH_ALBEDO,
                TERRAIN_EARTH_NORMAL,
                TERRAIN_EARTH_SURFACE,
            ],
        }
    } else {
        GroundMaps {
            grass: [
                SURFACE_GRASS_ALBEDO,
                SURFACE_GRASS_NORMAL,
                SURFACE_GRASS_SURFACE,
            ],
            earth: [
                SURFACE_SOIL_ALBEDO,
                SURFACE_SOIL_NORMAL,
                SURFACE_SOIL_SURFACE,
            ],
        }
    }
}

/// The hangar floor's steel plates (`tools/prepare_hangar_floor.py`).
pub const HANGAR_FLOOR_ALBEDO: &str = "textures/hangar/floor_albedo.png";
pub const HANGAR_FLOOR_NORMAL: &str = "textures/hangar/floor_normal.png";
pub const HANGAR_FLOOR_SURFACE: &str = "textures/hangar/floor_surface.png";
// The baked surface sets (`gt_surface::bake`, `tools/encode_surface_maps.py`):
// albedo, normal, and a surface map packing AO, roughness, height and the set's
// own channel (the plates' tread, the paint's chip field, the concrete's cracks).
// The steel plates are the hangar floor's from the procedural detail on.
pub const SURFACE_STEEL_PLATE_ALBEDO: &str = "textures/surface/steel_plate_albedo.ktx2";
pub const SURFACE_STEEL_PLATE_NORMAL: &str = "textures/surface/steel_plate_normal.ktx2";
pub const SURFACE_STEEL_PLATE_SURFACE: &str = "textures/surface/steel_plate_surface.ktx2";
pub const SURFACE_PAINTED_STEEL_ALBEDO: &str = "textures/surface/painted_steel_albedo.ktx2";
pub const SURFACE_PAINTED_STEEL_NORMAL: &str = "textures/surface/painted_steel_normal.ktx2";
pub const SURFACE_PAINTED_STEEL_SURFACE: &str = "textures/surface/painted_steel_surface.ktx2";
pub const SURFACE_CONCRETE_ALBEDO: &str = "textures/surface/concrete_albedo.ktx2";
pub const SURFACE_CONCRETE_NORMAL: &str = "textures/surface/concrete_normal.ktx2";
pub const SURFACE_CONCRETE_SURFACE: &str = "textures/surface/concrete_surface.ktx2";
/// The hangar shell's grime in its own UVs: its base colour's luminance, blurred and normalised
/// (`tools/prepare_hangar_textures.py --shell-grime`), read by the procedural walls.
pub const HANGAR_SHELL_GRIME: &str = "textures/hangar/shell_grime.ktx2";

/// The balds' mud (1K maps) and the roads' asphalt (the crack decal stays
/// `TERRAIN_ASPHALT_CRACK`); loaded only by the procedural surfaces.
pub const SURFACE_MUD_ALBEDO: &str = "textures/surface/mud_albedo.ktx2";
pub const SURFACE_MUD_NORMAL: &str = "textures/surface/mud_normal.ktx2";
pub const SURFACE_MUD_SURFACE: &str = "textures/surface/mud_surface.ktx2";
pub const SURFACE_ASPHALT_ALBEDO: &str = "textures/surface/asphalt_albedo.ktx2";
pub const SURFACE_ASPHALT_NORMAL: &str = "textures/surface/asphalt_normal.ktx2";
pub const SURFACE_ASPHALT_SURFACE: &str = "textures/surface/asphalt_surface.ktx2";
/// Roadside's own sets (`src/surface/sets.rs`; the bake writes them after the stock ones). The
/// weathering materials load them: the buildings' plaster and bitumen, the hulls' rust.
pub const SURFACE_PLASTER_ALBEDO: &str = "textures/surface/plaster_albedo.ktx2";
pub const SURFACE_PLASTER_NORMAL: &str = "textures/surface/plaster_normal.ktx2";
pub const SURFACE_PLASTER_SURFACE: &str = "textures/surface/plaster_surface.ktx2";
pub const SURFACE_BITUMEN_ALBEDO: &str = "textures/surface/bitumen_albedo.ktx2";
pub const SURFACE_BITUMEN_NORMAL: &str = "textures/surface/bitumen_normal.ktx2";
pub const SURFACE_BITUMEN_SURFACE: &str = "textures/surface/bitumen_surface.ktx2";
pub const SURFACE_RUST_ALBEDO: &str = "textures/surface/rust_albedo.ktx2";
pub const SURFACE_RUST_NORMAL: &str = "textures/surface/rust_normal.ktx2";
pub const SURFACE_RUST_SURFACE: &str = "textures/surface/rust_surface.ktx2";
/// Typewritten anomaly field notes, baked by `tools/bake_hangar_poster.py`.
pub const HANGAR_ANOMALY_POSTER: &str = "textures/hangar/anomaly_signatures.jpg";
pub const VEGETATION_DEAD_FOREST: &str = "models/vegetation/medium/dead_forest.glb";
pub const VEGETATION_OVERGROWTH: &str = "models/vegetation/medium/overgrowth.glb";
pub const VEGETATION_MUD_BOG: &str = "models/vegetation/medium/mud_bog.glb";
pub const VEGETATION_SLIME_DITCH: &str = "models/vegetation/medium/slime_ditch.glb";
pub const TREE_SMALL_CARD: &str = "models/trees/low/tree_small.glb";
pub const TREE_BIRCH_CARD: &str = "models/trees/low/tree_birch.glb";
pub const TREE_DEAD_CARD: &str = "models/trees/low/tree_dead.glb";
pub const TREE_SMALL: &str = "models/trees/medium/tree_small.glb";
pub const TREE_BIRCH: &str = "models/trees/medium/tree_birch.glb";
pub const TREE_DEAD: &str = "models/trees/medium/tree_dead.glb";
pub const TREE_SMALL_UHD: &str = "models/trees/uhd/tree_small.glb";
pub const TREE_BIRCH_UHD: &str = "models/trees/uhd/tree_birch.glb";
pub const TREE_DEAD_UHD: &str = "models/trees/uhd/tree_dead.glb";
pub const FROSTWOLF: &str = "models/animals/medium/frostwolf.glb";
pub const HEXADEER: &str = "models/animals/medium/hexadeer.glb";
pub const SKYGLIDER: &str = "models/animals/medium/skyglider.glb";
pub const VENOM_CHAMELEON: &str = "models/animals/medium/venomchameleon.glb";
pub const HAWK: &str = "models/birds/medium/hawk.glb";
pub const HERON: &str = "models/birds/medium/heron.glb";
pub const OWL: &str = "models/birds/medium/owl.glb";
pub const RAVEN: &str = "models/birds/medium/raven.glb";
pub const SPARROW: &str = "models/birds/medium/sparrow.glb";
pub const BOVINE: &str = "models/mutants/medium/bovine.glb";
pub const CHIMERA: &str = "models/mutants/medium/chimera.glb";
pub const FLESHDEER: &str = "models/mutants/medium/fleshdeer.glb";
pub const FERAL_DOG: &str = "models/mutants/medium/feral_dog.glb";
/// Zone machines (`tools/prepare_zone_machine.py`), sharing `textures/zone_machine_basecolor.ktx2`.
pub const MECHASTAG: &str = "models/mutants/medium/mechastag.glb";
pub const CLAWDRONE: &str = "models/mutants/medium/clawdrone.glb";
pub const DISCDRONE: &str = "models/mutants/medium/discdrone.glb";
pub const BASE_HANGAR: &str = "models/hangar/medium/hangar.glb";
pub const BASE_VEHICLE: &str = "models/vehicles/medium/armored_vehicle.glb";
/// The stalkers' car repainted white with a UN roof marking, for the Perimeter patrol.
pub const UN_VEHICLE: &str = "models/vehicles/medium/un_armored_vehicle.glb";
/// The Institute's hover platform (Tripo, 4K), bow along model +X (`player/vehicle/galosh.rs`).
pub const GALOSH: &str = "models/vehicles/medium/galosh.glb";
/// The Garage's canisters, under the silver cobweb in Chapter 1 (Tripo, 4K).
pub const CANISTERS: &str = "models/props/medium/canisters.glb";
/// Harmont's traffic (`player/vehicle/traffic.rs`): the wheels are separate
/// nodes (`tools/split_vehicle_wheels.py`).
pub const STREET_SWEEPER: &str = "models/vehicles/medium/street-sweeper.glb";
pub const TRAFFIC_SEDAN: &str = "models/vehicles/medium/sedan-traffic.glb";
/// Three vehicles pulled out of one fused Tripo scan
/// (`tools/extract_fused_vehicles.py`), full resolution.
pub const TRAFFIC_AMBULANCE: &str = "models/vehicles/medium/ambulance-traffic.glb";
pub const TRAFFIC_FIRE_TRUCK: &str = "models/vehicles/medium/fire-truck-traffic.glb";
pub const TRAFFIC_PANEL_VAN: &str = "models/vehicles/medium/panel-van-traffic.glb";
/// The one 4096² atlas those three refer to by URI
/// (`compress_glb_textures.py --external-images`): loaded once for all three.
pub const TRAFFIC_EMERGENCY_ATLAS: &str =
    "models/vehicles/medium/textures/vintage_emergency_vehicles_3d_model_basecolor.ktx2";
/// The Institute's tracked carrier (`player/vehicle/carrier.rs`) and its two
/// helicopters (`world/helicopters.rs`): wheels and rotors are separate nodes
/// (`tools/split_moving_parts.py`).
pub const INSTITUTE_CARRIER: &str = "models/vehicles/medium/institute_carrier.glb";
pub const INSTITUTE_HELICOPTER: &str = "models/vehicles/medium/institute_helicopter.glb";
pub const MILITARY_HELICOPTER: &str = "models/vehicles/medium/military_helicopter.glb";
/// The yard's rescue helicopter (`world/rescue.rs`), split the same way, and
/// its pad's steel plates and markings (`tools/bake_helipad.py`).
pub const RESCUE_HELICOPTER: &str = "models/vehicles/medium/rescue_helicopter.glb";
pub const HELIPAD_ALBEDO: &str = "textures/helipad/pad_albedo.png";
pub const HELIPAD_NORMAL: &str = "textures/helipad/pad_normal.png";
pub const HELIPAD_SURFACE: &str = "textures/helipad/pad_surface.png";
/// The Perimeter guns (`world/turrets.rs`): a static `Base`, a `Head` yawing
/// about +Y with the `Barrels` (spinning about +Z) and an empty `Muzzle`
/// (`tools/split_moving_parts.py`). The `_FAR` tiers show beyond 150 m.
pub const GATLING_TURRET: &str = "models/props/medium/gatling_turret.glb";
pub const NAVAL_TURRET: &str = "models/props/medium/naval_turret.glb";
pub const GATLING_TURRET_FAR: &str = "models/props/low/gatling_turret.glb";
pub const NAVAL_TURRET_FAR: &str = "models/props/low/naval_turret.glb";
/// The UN marking for the patrol car's flanks: blue on a transparent ground.
pub const UN_DECAL: &str = "textures/decals/un_flank.png";
/// The M map's sheet: the painted Harmont map (`doc/Roadside_map.jpg`) on the
/// whole world (`tools/bake_world_map.py`).
pub const UI_MAP: &str = "textures/ui/roadside_map_world.png";
pub const VEHICLE_CRAWLER: &str = "models/vehicles/medium/vehicle-crawler.glb";
pub const VEHICLE_QUARRY: &str = "models/vehicles/medium/vehicle-quarry.glb";
pub const VEHICLE_SEDAN: &str = "models/vehicles/medium/vehicle-sedan.glb";
pub const VEHICLE_TRAIN: &str = "models/vehicles/medium/vehicle-train.glb";
/// The long walls repeat one baked box thousands of times: its colour and normal
/// carry the UHD scan's relief, `CORDON_WALL_DEPTH` shifts it with the view, and
/// the razor wire is a separate cut-out strip (`tools/bake_cordon_wall.py`).
pub const CORDON_WALL_BOX: &str = "models/sites/medium/site-cordon-wall-box.glb";
pub const CORDON_WALL_WIRE: &str = "models/sites/medium/site-cordon-wall-wire.glb";
/// The sandbag row along the wall's foot: a block cut from the scan, repeated.
pub const CORDON_WALL_SANDBAGS: &str = "models/sites/medium/site-cordon-wall-sandbags.glb";
pub const CORDON_WALL_DEPTH: &str = "textures/cordon/wall_depth.ktx2";
pub const SITE_CHECKPOINT: &str = "models/sites/uhd/site-checkpoint.glb";
pub const HANGAR_LAB: &str = "models/props/medium/lab.glb";
pub const HANGAR_MAP_BOARD: &str = "models/props/medium/mapboard.glb";
pub const HANGAR_REPAIR_STAND: &str = "models/props/medium/repairstand.glb";
pub const HANGAR_TABLE: &str = "models/props/medium/table.glb";
pub const HANGAR_TOILET: &str = "models/props/medium/toilet.glb";
pub const HANGAR_TOOLS: &str = "models/props/medium/tools.glb";
pub const HANGAR_WORKSHOP: &str = "models/props/medium/workshop.glb";

/// An imported plant's far, near and full-scan models, in one shared frame.
pub struct PlantModel {
    pub far: &'static str,
    pub near: &'static str,
    pub full: Option<&'static str>,
}

macro_rules! plant {
    ($name:literal) => {
        plant!($name, Some(concat!("models/plants/uhd/", $name, ".glb")))
    };
    ($name:literal, $full:expr) => {
        PlantModel {
            far: concat!("models/plants/low/", $name, ".glb"),
            near: concat!("models/plants/medium/", $name, ".glb"),
            full: $full,
        }
    };
}

// Ragweed's and henbane's scans carry no textures, so they have no full scan.
pub const DRY_WEEDS: [PlantModel; 3] = [
    plant!("drygrass"),
    plant!("dandelion"),
    plant!("ragweed", None),
];
pub const GLOWWEEDS: [PlantModel; 1] = [plant!("glowweed")];
pub const DAMP_WEEDS: [PlantModel; 4] = [
    plant!("hogweed"),
    plant!("burdock"),
    plant!("henbane", None),
    plant!("thistle"),
];
pub const SHRUBS: [PlantModel; 6] = [
    plant!("shrub"),
    plant!("bramble"),
    plant!("dogrose"),
    plant!("elder"),
    plant!("juniper"),
    plant!("wormwood"),
];
pub const THORNBUSHES: [PlantModel; 1] = [plant!("thornbush")];
/// The cordon guards: soldiers rigged like the stalker by `tools/rig_stalker.py`.
pub const GUARDS: [&str; 4] = [
    "models/soldiers/medium/soldier-f1.glb",
    "models/soldiers/medium/soldier-f2.glb",
    "models/soldiers/medium/soldier-m1.glb",
    "models/soldiers/medium/soldier-m2.glb",
];
/// New Harmont's townsfolk, rigged like the guards and indexed by their role.
pub const TOWNSFOLK: [&str; 3] = [
    "models/townsfolk/medium/scientist.glb",
    "models/townsfolk/medium/factory-worker.glb",
    "models/townsfolk/medium/construction-worker.glb",
];
/// Their far tiers: the same skeleton and clips on a ~17k-triangle mesh with no
/// textures of its own (drawn with the near model's material). The 4.8k-triangle
/// construction worker is light enough to be his own far tier.
pub const TOWNSFOLK_FAR: [&str; 3] = [
    "models/townsfolk/low/scientist.glb",
    "models/townsfolk/low/factory-worker.glb",
    "models/townsfolk/medium/construction-worker.glb",
];
/// The Borscht's hall, a cut-scene set for Chapter 1's evening (`story/borscht.rs`):
/// a streamed UHD scan, asked for only while the evening plays.
pub const BORSCHT_HALL: &str = "models/borscht/uhd/hall.glb";
/// The Borscht's people that evening, in `story::borscht::Who` order.
pub const BORSCHT_PEOPLE: [&str; 8] = [
    "models/borscht/medium/red.glb",
    "models/borscht/medium/ernest.glb",
    "models/borscht/medium/noonan.glb",
    "models/borscht/medium/gutalin.glb",
    "models/borscht/medium/creon.glb",
    "models/borscht/medium/guta.glb",
    "models/borscht/medium/stalker.glb",
    "models/borscht/medium/waitress.glb",
];
/// The native 4K scans of the six showcase artifacts whose previews are
/// 1536 px, streamed through `GpuScans` within 8 m of their tables. The other
/// eight previews already carry their native 4K maps and show close up too.
pub const ARTIFACT_SCANS: [&str; 6] = [
    "models/artifacts/uhd/blackspark.glb",
    "models/artifacts/uhd/bracelet.glb",
    "models/artifacts/uhd/empty.glb",
    "models/artifacts/uhd/fullempty.glb",
    "models/artifacts/uhd/pinsneedles.glb",
    "models/artifacts/uhd/soso.glb",
];
pub const ARTIFACT_PREVIEWS: [&str; 14] = [
    "models/artifacts/medium/artifact-death-lamp.glb",
    "models/artifacts/medium/artifact-golden-sphere.glb",
    "models/artifacts/medium/artifact-itcher.glb",
    "models/artifacts/medium/artifact-lobster-eyes.glb",
    "models/artifacts/medium/artifact-spinning-ring.glb",
    "models/artifacts/medium/artifact-sponge.glb",
    "models/artifacts/medium/artifact-white-ring.glb",
    "models/artifacts/medium/artifact-wriggling-magnet.glb",
    "models/artifacts/medium/blackspark.glb",
    "models/artifacts/medium/bracelet.glb",
    "models/artifacts/medium/empty.glb",
    "models/artifacts/medium/fullempty.glb",
    "models/artifacts/medium/pinsneedles.glb",
    "models/artifacts/medium/soso.glb",
];
/// The Golden Sphere's UHD scan, streamed through `GpuScans` on exceptional GPUs.
pub const GOLDEN_SPHERE_UHD: &str = "models/artifacts/uhd/artifact-golden-sphere.glb";

/// Root folder for textures and materials.
#[expect(dead_code)]
pub const TEXTURES: &str = "textures";

/// Root folder for audio files.
#[expect(dead_code)]
pub const AUDIO: &str = "audio";

/// Root folder for fonts.
#[expect(dead_code)]
pub const FONTS: &str = "fonts";

#[derive(Resource, Default)]
pub(crate) struct PreloadedAssets(pub Vec<UntypedHandle>);

/// Every UHD file the game can show, in fill order (nearest the spawn first).
pub use gt_stream::RamFiles as UhdFiles;

/// Where a UHD scan loads from: RAM when filled, else `assets/`.
pub use gt_stream::from_ram as uhd;

/// The RAM fill behind the splash, with Roadside's words in its log lines. Added
/// before `DefaultPlugins`: it registers the `ram` asset source.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn ram_fill() -> gt_stream::RamFillPlugin<AppState> {
    gt_stream::RamFillPlugin {
        log_noun: "UHD file",
        log_nouns: "UHD files",
        ..gt_stream::RamFillPlugin::new(AppState::Loading)
    }
}

/// Set before any Startup asset loads: glTF samplers are fixed when loaded.
pub(super) fn configure_gltf_sampler(
    tier: Res<GpuTier>,
    sampler: Option<Res<DefaultGltfImageSampler>>,
) {
    if tier.level() == TierLevel::Ultra
        && let Some(sampler) = sampler
    {
        sampler.set(&gltf_sampler(tier.level()));
    }
}

fn gltf_sampler(level: TierLevel) -> ImageSamplerDescriptor {
    ImageSamplerDescriptor {
        anisotropy_clamp: anisotropy(level, 1),
        ..ImageSamplerDescriptor::linear()
    }
}

fn anisotropy(level: TierLevel, existing: u16) -> u16 {
    if level == TierLevel::Ultra {
        16
    } else {
        existing
    }
}

pub(crate) fn preload_game_assets(
    server: Res<AssetServer>,
    mut assets: ResMut<PreloadedAssets>,
    tier: Res<GpuTier>,
    detail: Res<SurfaceDetail>,
) {
    let level = tier.level();
    let scenes = [
        STALKER_MODEL,
        VEGETATION_DEAD_FOREST,
        VEGETATION_OVERGROWTH,
        VEGETATION_MUD_BOG,
        VEGETATION_SLIME_DITCH,
        HANGAR_LAB,
        HANGAR_MAP_BOARD,
        HANGAR_REPAIR_STAND,
        HANGAR_TABLE,
        HANGAR_TOILET,
        HANGAR_TOOLS,
        HANGAR_WORKSHOP,
        VEHICLE_CRAWLER,
        VEHICLE_QUARRY,
        VEHICLE_SEDAN,
        VEHICLE_TRAIN,
    ];
    let albedo = [
        TERRAIN_GRASS_ALBEDO,
        TERRAIN_EARTH_ALBEDO,
        TERRAIN_ASPHALT_ALBEDO,
        TERRAIN_OLD_ROAD_ALBEDO,
        TERRAIN_ROCK_ALBEDO,
        HANGAR_FLOOR_ALBEDO,
        HELIPAD_ALBEDO,
    ];
    let data_maps = [
        TERRAIN_GRASS_NORMAL,
        TERRAIN_GRASS_SURFACE,
        TERRAIN_EARTH_NORMAL,
        TERRAIN_EARTH_SURFACE,
        TERRAIN_ASPHALT_NORMAL,
        TERRAIN_ASPHALT_SURFACE,
        TERRAIN_ASPHALT_CRACK,
        TERRAIN_OLD_ROAD_NORMAL,
        TERRAIN_OLD_ROAD_HEIGHT,
        TERRAIN_ROCK_NORMAL,
        TERRAIN_ROCK_SURFACE,
        HANGAR_FLOOR_NORMAL,
        HANGAR_FLOOR_SURFACE,
        HELIPAD_NORMAL,
        HELIPAD_SURFACE,
    ];
    assets.0.extend(scenes.map(|path| {
        server
            .load::<WorldAsset>(GltfAssetLabel::Scene(0).from_asset(path))
            .untyped()
    }));
    assets.0.extend(ARTIFACT_PREVIEWS.map(|path| {
        server
            .load::<WorldAsset>(GltfAssetLabel::Scene(0).from_asset(path))
            .untyped()
    }));
    assets.0.extend(zone::preload(&server));
    let (golden_sphere, gold) = load_single_primitive(&server, ARTIFACT_PREVIEWS[1]);
    assets.0.extend([golden_sphere.untyped(), gold.untyped()]);
    let (hangar, hangar_paint) = load_single_primitive(&server, BASE_HANGAR);
    assets.0.extend([hangar.untyped(), hangar_paint.untyped()]);
    for vehicle in [
        BASE_VEHICLE,
        UN_VEHICLE,
        STREET_SWEEPER,
        TRAFFIC_SEDAN,
        TRAFFIC_AMBULANCE,
        TRAFFIC_FIRE_TRUCK,
        TRAFFIC_PANEL_VAN,
        INSTITUTE_CARRIER,
        INSTITUTE_HELICOPTER,
        MILITARY_HELICOPTER,
        RESCUE_HELICOPTER,
        GATLING_TURRET,
        NAVAL_TURRET,
        GATLING_TURRET_FAR,
        NAVAL_TURRET_FAR,
        GALOSH,
        CANISTERS,
    ] {
        assets
            .0
            .push(load_vehicle_scene_with_tier(&server, vehicle, level).untyped());
    }
    assets
        .0
        .push(load_vehicle_atlas(&server, TRAFFIC_EMERGENCY_ATLAS, level).untyped());
    assets.0.push(server.load::<Image>(UN_DECAL).untyped());
    assets.0.push(server.load::<Image>(UI_MAP).untyped());
    assets.0.push(load_hangar_poster(&server).untyped());
    assets
        .0
        .extend(albedo.map(|path| load_repeating_with_tier(&server, path, true, level).untyped()));
    assets.0.extend(
        data_maps.map(|path| load_repeating_with_tier(&server, path, false, level).untyped()),
    );
    // The hall's floor draws the baked plates, and the procedural ground its maps in
    // place of the swatches' (loaded all the same, so a switch to classic finds them):
    // only a procedural detail loads the baked ones.
    if *detail != SurfaceDetail::Classic {
        let [albedo, normal, surface] = hangar_floor_maps(*detail);
        assets.0.extend([
            load_repeating_with_tier(&server, albedo, true, level).untyped(),
            load_repeating_with_tier(&server, normal, false, level).untyped(),
            load_repeating_with_tier(&server, surface, false, level).untyped(),
        ]);
        let ground = ground_maps(*detail);
        for [albedo, normal, surface] in [ground.grass, ground.earth] {
            assets.0.extend([
                load_repeating_with_tier(&server, albedo, true, level).untyped(),
                load_repeating_with_tier(&server, normal, false, level).untyped(),
                load_repeating_with_tier(&server, surface, false, level).untyped(),
            ]);
        }
        // The rest of the procedural maps: the asphalt and mud the terrain binds, the buildings'
        // plaster and bitumen, the hangar walls' paint and the vehicles' rust, each loaded with the tier's sampler and held here so the
        // splash waits for them (a material with an unloaded image is not drawn at all).
        for [albedo, normal, surface] in [
            [
                SURFACE_ASPHALT_ALBEDO,
                SURFACE_ASPHALT_NORMAL,
                SURFACE_ASPHALT_SURFACE,
            ],
            [SURFACE_MUD_ALBEDO, SURFACE_MUD_NORMAL, SURFACE_MUD_SURFACE],
            [
                SURFACE_PLASTER_ALBEDO,
                SURFACE_PLASTER_NORMAL,
                SURFACE_PLASTER_SURFACE,
            ],
            [
                SURFACE_BITUMEN_ALBEDO,
                SURFACE_BITUMEN_NORMAL,
                SURFACE_BITUMEN_SURFACE,
            ],
            [
                SURFACE_PAINTED_STEEL_ALBEDO,
                SURFACE_PAINTED_STEEL_NORMAL,
                SURFACE_PAINTED_STEEL_SURFACE,
            ],
            [
                SURFACE_RUST_ALBEDO,
                SURFACE_RUST_NORMAL,
                SURFACE_RUST_SURFACE,
            ],
        ] {
            assets.0.extend([
                load_repeating_with_tier(&server, albedo, true, level).untyped(),
                load_repeating_with_tier(&server, normal, false, level).untyped(),
                load_repeating_with_tier(&server, surface, false, level).untyped(),
            ]);
        }
        // The shell's grime is read with the loader's default sampler, as the shell loads it.
        assets
            .0
            .push(server.load::<Image>(HANGAR_SHELL_GRIME).untyped());
    }
    assets.0.extend([
        server.load::<Image>(SPLASH_HANGAR).untyped(),
        server.load::<Shader>(TERRAIN_SHADER).untyped(),
        server.load::<Shader>(WATER_SHADER).untyped(),
        server.load::<Shader>(CUTAWAY_SHADER).untyped(),
        server.load::<Shader>(COLLOID_SHADER).untyped(),
        server.load::<Shader>(RAMP_CUT_SHADER).untyped(),
        server.load::<Shader>(GROUND_FOG_SHADER).untyped(),
        server.load::<Shader>(PLANT_WIND_SHADER).untyped(),
        server.load::<Shader>(LEAF_FALL_SHADER).untyped(),
        server.load::<Shader>(LASER_BEAM_SHADER).untyped(),
        server.load::<Shader>(FERROFLUID_SHADER).untyped(),
        server.load::<Shader>(GOLDEN_SPHERE_SHADER).untyped(),
    ]);
}

pub(crate) fn load_vehicle_scene(server: &AssetServer, path: &'static str) -> Handle<WorldAsset> {
    // The PreStartup preload holds the scene and establishes its sampler.
    load_vehicle_scene_with_tier(server, path, TierLevel::default())
}

fn load_vehicle_scene_with_tier(
    server: &AssetServer,
    path: &'static str,
    level: TierLevel,
) -> Handle<WorldAsset> {
    server
        .load_builder()
        .with_settings(move |settings: &mut GltfLoaderSettings| {
            settings.default_sampler = Some(vehicle_sampler(level));
        })
        .load(GltfAssetLabel::Scene(0).from_asset(path))
}

fn vehicle_sampler(level: TierLevel) -> ImageSamplerDescriptor {
    ImageSamplerDescriptor {
        anisotropy_clamp: anisotropy(level, 8),
        ..ImageSamplerDescriptor::linear()
    }
}

/// Loads a color atlas that vehicle GLBs share by URI, with the settings
/// their glTF loads give it (the vehicle sampler, repeating as glTF does by
/// default): the asset server keeps the first load's settings, so either
/// way the vehicles get the same single image.
fn load_vehicle_atlas(server: &AssetServer, path: &'static str, level: TierLevel) -> Handle<Image> {
    server
        .load_builder()
        .with_settings(move |settings: &mut ImageLoaderSettings| {
            settings.is_srgb = true;
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                address_mode_u: ImageAddressMode::Repeat,
                address_mode_v: ImageAddressMode::Repeat,
                ..vehicle_sampler(level)
            });
        })
        .load(path)
}

/// A clamped, filtered sheet; the usual image system builds its mip chain once.
pub(crate) fn load_hangar_poster(server: &AssetServer) -> Handle<Image> {
    server
        .load_builder()
        .with_settings(|settings: &mut ImageLoaderSettings| {
            settings.is_srgb = true;
            settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                anisotropy_clamp: 4,
                ..ImageSamplerDescriptor::linear()
            });
        })
        .load(HANGAR_ANOMALY_POSTER)
}

/// Loads the shared mesh and material of a single-primitive GLB.
pub(crate) fn load_single_primitive(
    server: &AssetServer,
    path: &'static str,
) -> (Handle<Mesh>, Handle<GltfMaterial>) {
    (
        server.load(
            GltfAssetLabel::Primitive {
                mesh: 0,
                primitive: 0,
            }
            .from_asset(path),
        ),
        server.load(
            GltfAssetLabel::Material {
                index: 0,
                is_scale_inverted: false,
            }
            .from_asset(path),
        ),
    )
}

/// The hangar floor's albedo, normal and surface maps at `detail`: today's
/// 128 px swatch in `Classic`, the baked `steel_plate` set otherwise.
pub(crate) fn hangar_floor_maps(detail: SurfaceDetail) -> [&'static str; 3] {
    match detail {
        SurfaceDetail::Classic => [
            HANGAR_FLOOR_ALBEDO,
            HANGAR_FLOOR_NORMAL,
            HANGAR_FLOOR_SURFACE,
        ],
        SurfaceDetail::Procedural | SurfaceDetail::Unfiltered => [
            SURFACE_STEEL_PLATE_ALBEDO,
            SURFACE_STEEL_PLATE_NORMAL,
            SURFACE_STEEL_PLATE_SURFACE,
        ],
    }
}

/// Loads a tiling texture: repeating, anisotropically filtered.
pub(crate) fn load_repeating(
    server: &AssetServer,
    path: &'static str,
    is_srgb: bool,
) -> Handle<Image> {
    // The retained preload has already selected the tier's sampler.
    load_repeating_with_tier(server, path, is_srgb, TierLevel::default())
}

fn load_repeating_with_tier(
    server: &AssetServer,
    path: &'static str,
    is_srgb: bool,
    level: TierLevel,
) -> Handle<Image> {
    server
        .load_builder()
        .with_settings(move |settings: &mut ImageLoaderSettings| {
            settings.is_srgb = is_srgb;
            settings.sampler = ImageSampler::Descriptor(repeating_sampler(level));
        })
        .load(path)
}

fn repeating_sampler(level: TierLevel) -> ImageSamplerDescriptor {
    ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        ..vehicle_sampler(level)
    }
}

#[test]
fn the_open_ground_draws_the_baked_sets_only_when_procedural() {
    let classic = ground_maps(SurfaceDetail::Classic);
    for path in classic.grass.into_iter().chain(classic.earth) {
        assert!(path.starts_with("textures/terrain/"), "{path}");
    }
    for detail in [SurfaceDetail::Procedural, SurfaceDetail::Unfiltered] {
        let procedural = ground_maps(detail);
        for path in procedural.grass.into_iter().chain(procedural.earth) {
            assert!(path.starts_with("textures/surface/"), "{path}");
            assert!(path.ends_with(".ktx2"), "{path}");
        }
        assert_ne!(procedural, classic);
    }
}

#[test]
fn sampler_settings_by_tier() {
    for (level, gltf, explicit) in [
        (TierLevel::Modest, 1, 8),
        (TierLevel::Strong, 1, 8),
        (TierLevel::Exceptional, 1, 8),
        (TierLevel::Ultra, 16, 16),
    ] {
        let gltf_sampler = gltf_sampler(level);
        let vehicle_sampler = vehicle_sampler(level);
        assert_eq!(gltf_sampler.anisotropy_clamp, gltf);
        assert_eq!(vehicle_sampler.anisotropy_clamp, explicit);
        let repeating = repeating_sampler(level);
        assert_eq!(repeating.anisotropy_clamp, explicit);
        assert_eq!(repeating.address_mode_u, ImageAddressMode::Repeat);
        assert_eq!(repeating.address_mode_v, ImageAddressMode::Repeat);
        if level == TierLevel::Ultra {
            use bevy::image::ImageFilterMode;
            for sampler in [gltf_sampler, vehicle_sampler, repeating] {
                assert_eq!(sampler.mag_filter, ImageFilterMode::Linear);
                assert_eq!(sampler.min_filter, ImageFilterMode::Linear);
                assert_eq!(sampler.mipmap_filter, ImageFilterMode::Linear);
            }
        }
    }
}

#[test]
fn only_ultra_replaces_the_default_gltf_sampler() {
    use bevy::ecs::system::RunSystemOnce;

    for level in [
        TierLevel::Modest,
        TierLevel::Strong,
        TierLevel::Exceptional,
        TierLevel::Ultra,
    ] {
        let mut world = World::new();
        world.insert_resource(GpuTier::fallback(6.0, Some(level)));
        let original = ImageSamplerDescriptor {
            anisotropy_clamp: 4,
            ..ImageSamplerDescriptor::linear()
        };
        world.insert_resource(DefaultGltfImageSampler::new(&original));
        world.run_system_once(configure_gltf_sampler).expect("runs");
        let actual = world.resource::<DefaultGltfImageSampler>().get();
        assert_eq!(
            actual.anisotropy_clamp,
            if level == TierLevel::Ultra { 16 } else { 4 }
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn uhd_paths_use_the_ram_source_on_native() {
    use bevy::asset::io::AssetSourceId;

    let path = uhd("models/trees/uhd/tree_birch.glb");
    assert_eq!(path.source(), &AssetSourceId::from(gt_stream::RAM_SOURCE));
    assert_eq!(
        path.path(),
        std::path::Path::new("models/trees/uhd/tree_birch.glb")
    );
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn the_fill_is_configured_with_roadsides_values() {
    let fill = ram_fill();
    assert_eq!(fill.loading, AppState::Loading);
    assert_eq!(fill.root, "assets");
    assert_eq!(fill.headroom_bytes, 4 << 30);
    assert_eq!(fill.reads_in_flight, 4);
    assert_eq!((fill.log_noun, fill.log_nouns), ("UHD file", "UHD files"));
}

pub mod zone;

/// A Zone model's two tiers in one shared frame: `near` (`medium/`, with its
/// texture) and `far` (`low/`, no texture: drawn with the near material).
/// Which prop each serves, and at what scale, is `zone::ZoneProp::model`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct ZoneFiles {
    pub near: &'static str,
    pub far: &'static str,
}

macro_rules! zone_files {
    ($name:literal) => {
        ZoneFiles {
            near: concat!("models/zone/medium/", $name, ".glb"),
            far: concat!("models/zone/low/", $name, ".glb"),
        }
    };
}

/// The marsh kit's small stump, reused as a stash stump (`world::marsh` loads the kit by number).
pub const MARSH_STUMP: ZoneFiles = ZoneFiles {
    near: "models/swamp/uhd/swamp_76.glb",
    far: "models/swamp/medium/swamp_76.glb",
};
/// The smallest rock, reused as a cairn stone (`world::rocks` loads the set by size).
pub const SMALL_ROCK: ZoneFiles = ZoneFiles {
    near: "models/rocks/medium/rock-2m.glb",
    far: "models/rocks/low/rock-2m.glb",
};

// The warehouse, restored from its source (tools/derive_zone_models.py).
pub const ZONE_WAREHOUSE: ZoneFiles = zone_files!("warehouse");
// Rolling stock cut from the train scan (tools/derive_zone_models.py), in
// meters; the four share one map, `models/zone/medium/textures/rolling_stock.ktx2`.
pub const ZONE_BOXCAR: ZoneFiles = zone_files!("boxcar");
pub const ZONE_TANKER: ZoneFiles = zone_files!("tanker");
pub const ZONE_TANK_WAGON: ZoneFiles = zone_files!("tank_wagon");
pub const ZONE_BOGIE_WRECK: ZoneFiles = zone_files!("bogie_wreck");

// Anomaly remains and dropped gear (Blender: tools/build_zone_props.py).
pub const ZONE_CANDLE_FIGURE: ZoneFiles = zone_files!("candle_figure");
pub const ZONE_BOOT: ZoneFiles = zone_files!("boot");
pub const ZONE_BOOT_PAIR: ZoneFiles = zone_files!("boot_pair");
pub const ZONE_BOOT_SOFTENED: ZoneFiles = zone_files!("boot_softened");
pub const ZONE_GAS_MASK: ZoneFiles = zone_files!("gas_mask");
pub const ZONE_GAS_MASK_CRACKED: ZoneFiles = zone_files!("gas_mask_cracked");
pub const ZONE_RUBBER_SUIT: ZoneFiles = zone_files!("rubber_suit");
pub const ZONE_CERAMIC_CONTAINER: ZoneFiles = zone_files!("ceramic_container");
pub const ZONE_LEAD_CANISTER: ZoneFiles = zone_files!("lead_canister");
pub const ZONE_AMPOULE_BUNDLE: ZoneFiles = zone_files!("ampoule_bundle");
pub const ZONE_BURST_BOTTLES: ZoneFiles = zone_files!("burst_bottles");
pub const ZONE_PAPERS_AND_BOARDS: ZoneFiles = zone_files!("papers_and_boards");
pub const ZONE_HUMAN_SKELETON: ZoneFiles = zone_files!("human_skeleton");
pub const ZONE_PARTIAL_SKELETON: ZoneFiles = zone_files!("partial_skeleton");
pub const ZONE_DOG_SKELETON: ZoneFiles = zone_files!("dog_skeleton");
pub const ZONE_BIRD_CARCASS: ZoneFiles = zone_files!("bird_carcass");
pub const ZONE_FLATTENED_BIRD: ZoneFiles = zone_files!("flattened_bird");
pub const ZONE_METAL_SCRAP: ZoneFiles = zone_files!("metal_scrap");
// The flatbed, infrastructure and interiors (Blender).
pub const ZONE_FLATBED: ZoneFiles = zone_files!("flatbed");
pub const ZONE_HYDRAULIC_LIFT: ZoneFiles = zone_files!("hydraulic_lift");
pub const ZONE_TABLE_CLUTTER: ZoneFiles = zone_files!("table_clutter");
pub const ZONE_PYLON: ZoneFiles = zone_files!("pylon");
pub const ZONE_TOPPLED_PYLON: ZoneFiles = zone_files!("toppled_pylon");
pub const ZONE_WATCHTOWER: ZoneFiles = zone_files!("watchtower");
pub const ZONE_SEARCHLIGHT: ZoneFiles = zone_files!("searchlight");
pub const ZONE_ACOUSTIC_POLE: ZoneFiles = zone_files!("acoustic_pole");
pub const ZONE_MOTION_POLE: ZoneFiles = zone_files!("motion_pole");

// Tripo generations, framed in meters and slimmed (tools/derive_zone_models.py).
pub const ZONE_STATION_WAGON: ZoneFiles = zone_files!("station_wagon");
/// The Zone's flat decals, one 4 x 4 atlas painted by
/// tools/paint_zone_decals.py; its cells are `zone::ZoneDecal`.
pub const ZONE_DECALS: &str = "textures/zone/decals.ktx2";
