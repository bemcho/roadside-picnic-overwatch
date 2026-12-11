//! World environment: terrain, lighting, atmosphere, ambience.

#[cfg(test)]
mod atmos_trace;
mod base;
#[cfg(test)]
mod blast_trace;
mod borscht;
mod canopy;
mod collision;
mod cordon;
mod crush;
pub(crate) mod dressing;
#[cfg(test)]
mod dump;
mod footing;
mod golden_sphere;
mod ground_fog;
#[cfg(test)]
mod guard_trace;
mod guards;
mod helicopters;
mod hydrology;
mod indoors;
mod institute;
mod landscape;
mod map;
mod marsh;
mod places;
mod plants;
#[cfg(test)]
mod pylons;
mod quarry_ramp;
mod railway;
mod ramp_cut;
mod rescue;
mod roads;
mod rocks;
mod scenery;
mod shroud;
mod site_covers;
mod sites;
mod sky;
mod surface_sync;
mod terrain;
mod terrain_material;
mod town;
mod townsfolk;
mod tree_fall;
mod trees;
mod turrets;
mod water;
mod weathering;
mod wildlife;

pub(crate) use base::{ArtifactDisplay, parked_car};
pub use collision::{Body, Collider, Crusher, Pillar, Unclimbable, Weight, posed_pillars};
pub(crate) use collision::{PILLARS, STEP_HEIGHT};
#[cfg(test)]
pub(crate) use cordon::PERIMETER_X;
#[cfg(test)]
pub(crate) use cordon::ZONE_DEPTH_FADE;
pub(crate) use cordon::{Boom, InstitutePass, PATROL_RADIUS, PATROL_TURNS};
#[cfg(test)]
pub(crate) use cordon::{CRAWL_HOLE, PERIMETER_GATE};
pub(crate) use cordon::{in_zone, inside_yard, zone_depth_gain};
#[cfg(any(
    test,
    all(feature = "experimental-ragdoll", not(target_arch = "wasm32"))
))]
pub(crate) use dressing::BOGS;
#[cfg(test)]
pub(crate) use dressing::LOOSE_FIRST;
pub(crate) use dressing::{Carryable, DressingKit, baked_spot, carryable, resolve_prop};
#[cfg(test)]
pub(crate) use dressing::{heft, prop_spots, row_count as dressing_row_count};
#[cfg(test)]
pub(crate) use dump::{
    Ground, grade, in_yard, metal_distance, near_site, polyline_distance, seeded_clearance_pillars,
    zone_footprints,
};
pub(crate) use footing::contact_under;
pub use footing::{Footing, Underfoot, footing_under};
pub(crate) use golden_sphere::{SPHERE_LAYER, SPHERE_SHADOW_LAYER};
pub(crate) use ground_fog::{
    CAMERA_FAR, VAPOR_SOURCES, VaporFog, camera_distance_fog, camera_fog, fog_tendency,
};
pub(crate) use gt_atmos::SkySun as Sun;
pub use gt_atmos::{Sky, Weather, Wind, WorldClock};
pub(crate) use gt_vfx::{Blast, Smoulder};
pub(crate) use helicopters::Helicopter;
#[cfg(test)]
pub(crate) use hydrology::SWAMP;
pub(crate) use indoors::Indoors;
#[cfg(test)]
pub(crate) use map::RAILWAY;
#[cfg(test)]
pub(crate) use map::sheet_pixel;
pub(crate) use map::{MAP_SIZE, METERS_PER_PIXEL, PAINTED_AT, SHEET_SIZE, map, sheet_world};
#[cfg(test)]
pub(crate) use places::SURVEY_CELL;
pub use places::{Describe, Explored, Place, SURVEY_RANGE, SitesFound, place_at, structure_on_ray};
pub(crate) use places::{new_survey, survey_from_cells};
pub(crate) use plants::PlantsGrowing;
#[cfg(test)]
pub(crate) use pylons::{PYLON_LINE, PylonLine};
#[cfg(test)]
pub(crate) use quarry_ramp::CutScan;
pub(crate) use rescue::{Errand, Recoverable, RescueMenu, Slung, drop_spot, landing_spot};
pub(crate) use roads::{chapter_four_track, chapter_one_road, expedition_route, traffic_routes};
#[cfg(test)]
pub(crate) use site_covers::AUTHORED_MARKS;
pub(crate) use site_covers::SITE_COVERS;
#[cfg(test)]
pub(crate) use site_covers::SITE_LETTERING;
pub(crate) use sites::{borscht, garage_pose, golden_sphere_spot};
#[cfg(test)]
pub(crate) use sites::{crater_ramp, cut_scan, quarry_ramp};
pub(crate) use terrain::BASE;
pub(crate) use terrain::lattice_hash;
pub use terrain::{HALF_SIZE as TERRAIN_HALF_SIZE, SPAWN, Terrain};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use terrain::{MeshPatch, TILE_RADIUS, TILE_SIZE};
pub(crate) use townsfolk::BODY as TOWNSFOLK_BODY;
pub(crate) use townsfolk::Pedestrian;
pub(crate) use turrets::{Gun, GunSound};
pub(crate) use weathering::{WreckLook, WreckLookKind, wreck_lane};
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use wildlife::placing;
pub(crate) use wildlife::{CreatureSound, Cue as CreatureCue, Kind as CreatureKind};
pub(crate) use wildlife::{FLY_DAYLIGHT, Swarm};

use bevy::app::AnimationSystems;
use bevy::camera::visibility::VisibilityRange;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::mesh::allocator::MeshAllocatorSettings;
use bevy::render::slab_allocator::SlabAllocatorSettings;
use bevy::transform::TransformSystems;
use bevy::world_serialization::WorldInstanceReady;

use crate::assets::UhdFiles;
use crate::render::SurfaceDetail;
use crate::states::{AppState, InGamePhase};

use canopy::CanopyModels;
use landscape::{Landscape, LandscapeSource, prepare_landscape, stream_ground_detail};
use scenery::{Scenery, stream_scenery};
use terrain_material::{TerrainMaterial, load_terrain_material, mipmap_filtered_textures};
use water::WaterMaterial;

const MIB: u64 = 1024 * 1024;

/// Spawns the base world (terrain, sun, ambience) when entering the Zone,
/// and tears it down when leaving.
pub struct WorldPlugin;

/// Root marker for everything spawned by this plugin's OnEnter.
#[derive(Component)]
struct WorldRoot;

#[derive(Resource)]
struct LandscapeMaterials {
    terrain: Handle<TerrainMaterial>,
    water: Handle<WaterMaterial>,
    foliage: Handle<StandardMaterial>,
}

impl Plugin for WorldPlugin {
    fn build(&self, app: &mut App) {
        if let Some(render_app) = app.get_sub_app_mut(RenderApp) {
            render_app.insert_resource(mesh_allocator_settings());
        }
        let terrain = Terrain::new();
        app.add_plugins((
            MaterialPlugin::<TerrainMaterial>::default(),
            MaterialPlugin::<WaterMaterial>::default(),
            MaterialPlugin::<base::CutawayMaterial>::default(),
            MaterialPlugin::<ramp_cut::RampCutMaterial>::default(),
            MaterialPlugin::<plants::PlantMaterial>::default(),
            weathering::WeatheringPlugin,
            MaterialPlugin::<wildlife::ColloidMaterial>::default(),
            gt_atmos::AtmosPlugin {
                plant_wind: Some(gt_atmos::WindBend::default()),
                fog: Some(gt_atmos::FogPass {
                    fragment: gt_atmos::FogFragment::Path(crate::assets::GROUND_FOG_SHADER),
                    look: ground_fog::look(),
                }),
                ..gt_atmos::AtmosPlugin::new(sky::atmos())
            },
            shroud::ShroudPlugin,
            turrets::TurretPlugin,
            golden_sphere::GoldenSpherePlugin,
            dressing::DressingPlugin,
        ))
        .add_observer(indoors::go_indoors)
        .add_observer(indoors::go_outdoors)
        .init_asset::<Landscape>()
        .insert_resource(terrain.clone())
        // The ground a blast's sparks and shards meet is the drawn surface; the clone shares
        // the open ground's caches.
        .add_plugins(gt_vfx::VfxPlugin::new(move |[x, z]| {
            terrain.mesh_height_at(Vec2::new(x, z))
        }))
        .init_resource::<crush::Trampled>()
        .init_resource::<PlantsGrowing>()
        .init_resource::<RescueMenu>()
        .insert_resource(UhdFiles(uhd_files()))
        .add_message::<tree_fall::TreeBreak>()
        .add_systems(
            Startup,
            (
                (load_landscape_materials, prepare_landscape).chain(),
                canopy::preload_canopies,
                canopy::pin_tree_scans,
                wildlife::preload_wildlife,
                wildlife::preload_dog,
                cordon::preload_cordon,
                sites::preload_sites,
                base::preload_concrete,
                town::preload_town,
                railway::preload_railway,
                plants::preload_plants,
                marsh::preload_marsh,
                rocks::preload_rocks,
                guards::preload_guards,
                townsfolk::preload_townsfolk,
            ),
        )
        .add_systems(
            OnEnter(AppState::InGame),
            (
                (canopy::prepare_canopy_materials, spawn_world).chain(),
                (gt_atmos::start_clock, sky::spawn_sky).chain(),
                places::start_survey,
                base::spawn_base,
                (
                    institute::spawn_institute_lights,
                    borscht::spawn_borscht_windows,
                ),
                plants::prepare_plant_looks,
                tree_fall::start_break_clock,
                (wildlife::prepare_dog, wildlife::spawn_wildlife).chain(),
                cordon::prepare_cordon,
                cordon::spawn_booms,
                cordon::spawn_hole_sign,
                (ramp_cut::prepare_ramp_cut, sites::spawn_sites).chain(),
                town::spawn_town,
                railway::spawn_railway,
                marsh::spawn_marsh,
                rocks::spawn_rocks,
                guards::spawn_guards,
                (helicopters::spawn_helicopters, rescue::spawn_rescue),
                townsfolk::spawn_townsfolk,
            ),
        )
        .add_systems(Update, mipmap_filtered_textures)
        // In any state: the settings screen changes the preset while paused.
        .add_systems(
            Update,
            surface_sync::sync_surface_detail.run_if(resource_exists_and_changed::<SurfaceDetail>),
        )
        // Paused too: a load while paused changes the clock.
        .add_systems(
            Update,
            surface_sync::sync_surface_weather.run_if(in_state(AppState::InGame)),
        )
        // Paused too: the plants' motion vectors settle with the wind.
        .configure_sets(
            Update,
            gt_atmos::AtmosSystems::Bend.run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            Update,
            (
                plants::sway_full_plants,
                places::survey_around_stalker,
                places::find_sites.run_if(resource_exists::<places::SitesFound>),
                rescue::offer_rescue.before(crate::player::move_player),
                rescue::flash_pad_beacons,
                borscht::light_borscht_windows,
                ground_fog::follow_terrain_fog,
                ground_fog::update_distance_fog,
                base::update_cutaway,
            )
                .chain()
                .after(gt_atmos::AtmosSystems::Sky)
                .run_if(in_state(InGamePhase::Running)),
        )
        // The clock, the weather, the wind and the sky's light run while the
        // game does, the T key's rate first.
        .configure_sets(
            Update,
            gt_atmos::AtmosSystems::Sky.run_if(in_state(InGamePhase::Running)),
        )
        // The ground fog's two feeds must see the same camera and focus, after both
        // have been placed. Give the crate the ground under the view and fill the
        // mist's lanes before it calculates the overview fade.
        .configure_sets(Update, ViewPlacement.after(gt_camera::OrbitCameraPlace))
        .configure_sets(
            Update,
            gt_atmos::AtmosSystems::Fog.run_if(in_state(InGamePhase::Running)),
        )
        .add_systems(
            Update,
            ground_fog::feed_zone_fog
                .after(gt_atmos::AtmosSystems::Sky)
                .after(ViewPlacement)
                .before(gt_atmos::AtmosSystems::Fog)
                .run_if(in_state(InGamePhase::Running)),
        )
        .add_systems(
            Update,
            sky::set_clock_rate
                .before(gt_atmos::AtmosSystems::Sky)
                .run_if(in_state(InGamePhase::Running)),
        )
        .add_systems(
            PreUpdate,
            (
                (
                    stream_scenery,
                    scenery::unload_stale_tiles,
                    plants::finish_growing_plants,
                    plants::spawn_grown_plants,
                    plants::note_growing_plants,
                )
                    .chain(),
                stream_ground_detail,
                (
                    cordon::stream_wall_view,
                    cordon::stream_wall_solids,
                    cordon::show_with_wall,
                )
                    .chain(),
                sites::stream_full_sites,
            )
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            PostUpdate,
            wildlife::reset_waves
                .after(crate::save::RestoreProgress)
                .before(wildlife::launch_machines)
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            PostUpdate,
            (
                (
                    // Wait for restoration, then reset before launching or marching.
                    wildlife::launch_machines
                        .run_if(not(resource_exists::<crate::save::SavedProgress>))
                        .before(wildlife::march_machines),
                    wildlife::move_wildlife,
                    wildlife::mutant_steps(),
                    (wildlife::dress_swarms, wildlife::buzz_swarms).chain(),
                ),
                wildlife::pose_wildlife,
                (
                    helicopters::fly_helicopters,
                    rescue::run_rescue,
                    helicopters::spin_rotors,
                )
                    .chain(),
            )
                .chain()
                .before(TransformSystems::Propagate)
                .run_if(in_state(InGamePhase::Running)),
        )
        // Blasts after the creatures a gun brings down, before they are posed.
        .configure_sets(
            PostUpdate,
            gt_vfx::VfxSystems
                .after(wildlife::fell_downed)
                .before(wildlife::pose_wildlife)
                .run_if(in_state(InGamePhase::Running)),
        )
        .add_systems(
            PostUpdate,
            (
                wildlife::animate_dogs
                    .after(wildlife::move_mutants)
                    .after(wildlife::fell_downed)
                    .after(wildlife::take_mutants)
                    .before(AnimationSystems),
                wildlife::pose_dogs
                    .after(AnimationSystems)
                    .before(TransformSystems::Propagate),
                wildlife::wring_dogs.after(wildlife::pose_dogs),
                wildlife::ground_fallen_dogs
                    .after(wildlife::wring_dogs)
                    .before(TransformSystems::Propagate),
            )
                .run_if(in_state(AppState::InGame)),
        )
        .add_systems(
            PostUpdate,
            (
                crush::trample_plants,
                crush::knock_down_light_solids,
                plants::stream_full_plants,
                base::stream_full_artifacts,
                base::animate_artifacts,
                tree_fall::animate_falling_trees,
                tree_fall::pick_tree_to_break,
                tree_fall::break_selected_trees,
                canopy::update_canopy_motion,
                canopy::stream_close_trees,
            )
                .chain()
                .before(TransformSystems::Propagate)
                .run_if(in_state(InGamePhase::Running)),
        )
        .add_systems(
            Update,
            (
                // The townsfolk walk on `gt_npc` (added with the guards'):
                // who is a body and who is held at a kerb before it steers,
                // the points, the hiding and the step after.
                townsfolk::hold_systems(),
                (
                    townsfolk::walk_systems(),
                    townsfolk::animate_townsfolk,
                    townsfolk::follow_near_animators,
                )
                    .chain(),
                cordon::lift_booms,
                cordon::notice_crawl_hole,
            )
                .run_if(in_state(InGamePhase::Running)),
        )
        .add_systems(
            PostUpdate,
            townsfolk::share_sight_with_leaders
                .after(gt_anim::UnseenRigSystems::Note)
                .before(gt_anim::UnseenRigSystems::Freeze),
        )
        .add_systems(
            OnExit(AppState::InGame),
            (despawn_world, gt_vfx::clear_blasts),
        )
        // The guards' beats and their motor, held with the game's pause.
        .configure_sets(
            Update,
            gt_npc::NpcSystems
                .run_if(in_state(InGamePhase::Running))
                // Before the stalker's own move: the crate reads Red's
                // `GlobalTransform` and mark from the frame before, which is
                // what `mark_red_trail` and `move_player` write.
                .before(crate::player::PlayerMotion),
        )
        .configure_sets(
            Update,
            guards::GuardSystems.run_if(in_state(InGamePhase::Running)),
        );
        guards::add_guards(app);
        app.add_systems(
            Update,
            guards::animate_guards
                .after(guards::move_guards)
                .in_set(guards::GuardSystems),
        );
    }
}

/// Extra reach for every detail range, so the tactical camera's zoomed-out view
/// (up to 90 m from the stalker) still shows the ground detail around its focus.
const STRATEGY_REACH: f32 = 75.0;

/// Fades detail out `distance` meters (plus the strategy reach) from the camera.
/// The world streams nearby detail (collision, plants, ground meshes, walls)
/// around every anchor: the stalker, and the camera focus when zoomed in.
#[derive(Component, Default)]
pub struct StreamAnchor;

/// A group of entities spawned and dropped by tile as anchors move (a scenery
/// tile, a stretch of the wall's posts), so tools can tell the streamed world
/// from what stands for the whole game.
#[derive(Component, Default)]
pub struct Streamed;

/// The point the camera looks at; the fog layers follow its ground height.
#[derive(Component, Default)]
pub struct ViewFocus;

/// Places the view focus after the orbit camera, so consumers can read both
/// transforms from the same frame.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ViewPlacement;

/// Terrain tiles holding a stream anchor, sorted so unchanged sets compare equal.
fn anchor_tiles<'a>(anchors: impl IntoIterator<Item = &'a Transform>) -> Vec<IVec2> {
    let mut tiles: Vec<IVec2> = anchors
        .into_iter()
        .map(|at| {
            (at.translation.xz() / terrain::TILE_SIZE)
                .floor()
                .as_ivec2()
        })
        .collect();
    tiles.sort_unstable_by_key(|tile| (tile.x, tile.y));
    tiles.dedup();
    tiles
}

/// Every tile within `radius` tiles of an anchor tile (overlaps repeat).
fn neighborhoods(anchors: &[IVec2], radius: i32) -> impl Iterator<Item = IVec2> + '_ {
    anchors.iter().flat_map(move |&anchor| {
        (-radius..=radius)
            .flat_map(move |z| (-radius..=radius).map(move |x| anchor + IVec2::new(x, z)))
    })
}

/// Whether `tile` lies within `radius` tiles of any anchor tile.
fn near_anchor(tile: IVec2, anchors: &[IVec2], radius: i32) -> bool {
    anchor_distance(tile, anchors) <= radius
}

/// How many tiles `tile` lies from the nearest anchor tile (`i32::MAX` with none).
fn anchor_distance(tile: IVec2, anchors: &[IVec2]) -> i32 {
    anchors
        .iter()
        .map(|anchor| (tile - *anchor).abs().max_element())
        .min()
        .unwrap_or(i32::MAX)
}

/// Every UHD file the game can show, each once, in RAM fill order: the trees,
/// the plants, then the sites nearest the hangar first. The hangar's artifacts
/// keep their preloaded handles until their 4K scans arrive.
pub(crate) fn uhd_files() -> Vec<&'static str> {
    let mut files = Vec::new();
    let all = canopy::uhd_files()
        .chain(plants::uhd_files())
        .chain(sites::uhd_files())
        .chain(base::artifact_uhd_files());
    for path in all {
        if !files.contains(&path) {
            files.push(path);
        }
    }
    files
}

/// Bevy decides per allocation: a mesh's vertex data, and separately its index
/// data, gets a buffer of its own when it is 4 MiB or more (`>=` the
/// threshold), and smaller ones share slabs of at most 128 MiB. Every site and
/// landmark UHD scan is one primitive with 16-50 MiB of vertex data and 7-22
/// MiB of index data, most near 20 and 9 MiB, so both are their own buffers:
/// exact size, no growth copies, freed when the scan unloads. So are the
/// single-primitive tree and plant scans (45-52 MiB vertex, 21-23 MiB index)
/// and the largest parts of the multipart burdock, elder, juniper and thistle
/// scans (4.7-6.9 MiB). Their other parts and the town buildings, roads,
/// railway and props stay batched in slabs. With the old 32 MiB threshold most
/// scans shared slabs that grew 1.5x by copy, and a 4 GB T1200 ran out of
/// memory while streaming sites.
fn mesh_allocator_settings() -> MeshAllocatorSettings {
    MeshAllocatorSettings {
        slab_allocator_settings: SlabAllocatorSettings {
            max_slab_size: 128 * MIB,
            large_threshold: 4 * MIB,
            ..default()
        },
        ..default()
    }
}

pub(crate) fn detail_range(distance: f32, fade: f32) -> VisibilityRange {
    let distance = distance + STRATEGY_REACH;
    VisibilityRange {
        end_margin: distance..distance + fade,
        use_aabb: true,
        ..default()
    }
}

pub(crate) fn range_scene_meshes(
    ready: On<WorldInstanceReady>,
    roots: Query<&VisibilityRange>,
    children: Query<&Children>,
    meshes: Query<(), With<Mesh3d>>,
    mut commands: Commands,
) {
    let Ok(range) = roots.get(ready.entity) else {
        return;
    };
    for child in children.iter_descendants(ready.entity) {
        if meshes.contains(child) {
            commands.entity(child).insert(range.clone());
        }
    }
}

fn load_landscape_materials(
    mut commands: Commands,
    asset_server: Res<AssetServer>,
    terrain: Res<Terrain>,
    mut materials: ResMut<Assets<TerrainMaterial>>,
    mut water_materials: ResMut<Assets<WaterMaterial>>,
    mut standard: ResMut<Assets<StandardMaterial>>,
    (mut images, detail): (ResMut<Assets<Image>>, Res<SurfaceDetail>),
) {
    commands.insert_resource(gt_atmos::FogOverlay(shroud::new_mask(&mut images)));
    let influence = crate::zone::influence::GroundInfluence::new(&terrain, &mut images);
    commands.insert_resource(LandscapeMaterials {
        terrain: materials.add(load_terrain_material(
            &asset_server,
            &terrain.roads,
            &influence,
            &mut images,
            *detail,
        )),
        water: water_materials.add(water::material()),
        foliage: standard.add(scenery::foliage_material(&mut images)),
    });
    commands.insert_resource(influence);
}

fn spawn_world(
    mut commands: Commands,
    source: Res<LandscapeSource>,
    mut landscapes: ResMut<Assets<Landscape>>,
    (mut meshes, mut images): (ResMut<Assets<Mesh>>, ResMut<Assets<Image>>),
    materials: Res<LandscapeMaterials>,
    canopies: Res<CanopyModels>,
) {
    let mut landscape = landscapes
        .get_mut(&source.0)
        .expect("landscape loaded before entering the Zone");
    landscape.upload(&mut meshes, &mut images);
    commands.insert_resource(gt_atmos::FogField(landscape.fog_field()));
    let root = commands
        .spawn((WorldRoot, Transform::default(), Visibility::default()))
        .id();
    commands.insert_resource(landscape.scenery(root));
    commands.entity(root).with_children(|world| {
        landscape.spawn(
            world,
            &materials.terrain,
            &materials.water,
            &materials.foliage,
            &canopies,
        );
    });
}

fn despawn_world(mut commands: Commands, roots: Query<Entity, With<WorldRoot>>) {
    for root in &roots {
        commands.entity(root).despawn();
    }
    commands.remove_resource::<Scenery>();
    commands.remove_resource::<cordon::Cordon>();
    commands.remove_resource::<plants::PlantLooks>();
    commands.remove_resource::<tree_fall::TreeBreakClock>();
    commands.insert_resource(crush::Trampled::default());
}

#[cfg(test)]
mod tests {
    use bevy::asset::AssetPlugin;
    use bevy::camera::CameraPlugin;
    use bevy::ecs::schedule::{IntoSystemSet, NodeId};
    use bevy::mesh::MeshPlugin;
    use bevy::render::storage::ShaderBuffer;
    use bevy::shader::Shader;
    use bevy::state::app::StatesPlugin;

    use super::*;

    /// Inspect the registered Update graph rather than relying on the
    /// executor's incidental order on a particular machine.
    #[test]
    fn fog_feeds_follow_camera_and_focus_placement() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default(), StatesPlugin))
            .init_asset::<Shader>()
            .init_asset::<ShaderBuffer>()
            .add_plugins((WorldPlugin, crate::player::PlayerPlugin));

        let graph = app.get_schedule(Update).expect("game Update").graph();
        let set_node = |set: bevy::ecs::schedule::InternedSystemSet| {
            NodeId::Set(graph.system_sets.get_key(set).expect("registered set"))
        };
        let hierarchy = graph.hierarchy().graph();
        let system_node = |set| {
            hierarchy
                .neighbors(set_node(set))
                .next()
                .expect("registered system")
        };
        let camera = set_node(gt_camera::OrbitCameraPlace.intern());
        let placement = set_node(ViewPlacement.intern());
        let sky = set_node(gt_atmos::AtmosSystems::Sky.intern());
        let fog = set_node(gt_atmos::AtmosSystems::Fog.intern());
        let zone = system_node(ground_fog::feed_zone_fog.into_system_set().intern());
        let ground = system_node(gt_atmos::feed_ground_fog.into_system_set().intern());
        let dependencies = graph
            .dependency()
            .clone()
            .analyze()
            .expect("acyclic Update dependencies");
        let ordered = dependencies.transitive_closure();

        assert!(
            ordered.contains_edge(camera, placement),
            "place the camera before the focus"
        );
        assert!(
            ordered.contains_edge(placement, zone),
            "the zone fog must see this frame's camera and focus"
        );
        assert!(
            hierarchy
                .neighbors(placement)
                .any(|node| matches!(node, NodeId::System(_))),
            "the focus placement set must contain its system"
        );
        assert!(ordered.contains_edge(sky, zone));
        assert!(ordered.contains_edge(zone, fog));
        assert!(hierarchy.contains_edge(fog, ground));
    }

    #[test]
    fn uhd_files_list_each_scan_once_trees_first() {
        let files = uhd_files();
        let unique: std::collections::HashSet<_> = files.iter().collect();
        assert_eq!(unique.len(), files.len(), "a UHD file is listed twice");
        assert_eq!(
            files[..3],
            [
                crate::assets::TREE_SMALL_UHD,
                crate::assets::TREE_BIRCH_UHD,
                crate::assets::TREE_DEAD_UHD,
            ]
        );
        // The showcase's scans come last: they show only beside their tables,
        // over previews. The Golden Sphere's UHD scan is listed only on
        // exceptional GPUs (`golden_sphere::list_uhd_sphere`).
        assert_eq!(files[files.len() - 6..], crate::assets::ARTIFACT_SCANS);
        assert!(!files.contains(&crate::assets::GOLDEN_SPHERE_UHD));
    }

    #[test]
    fn uhd_files_list_the_sites_together_nearest_the_hangar_first() {
        let files = uhd_files();
        let first_site = files
            .iter()
            .position(|path| sites::distance_from_base(path).is_some())
            .expect("the sites' scans are listed");
        let distances: Vec<f32> = files[first_site..]
            .iter()
            .map_while(|path| sites::distance_from_base(path))
            .collect();
        let rest = &files[first_site + distances.len()..];
        assert!(
            rest.iter()
                .all(|path| path.starts_with("models/artifacts/")),
            "a site listed after the showcase: {rest:?}"
        );
        assert!(
            distances.is_sorted(),
            "sites out of order by distance: {distances:?}"
        );
    }

    #[test]
    fn anchor_distance_counts_tiles_to_the_nearest_anchor() {
        let anchors = [IVec2::ZERO, IVec2::new(2, 0)];
        assert_eq!(anchor_distance(IVec2::new(3, -1), &anchors), 1);
        assert_eq!(anchor_distance(IVec2::ZERO, &[]), i32::MAX);
    }

    #[test]
    fn distant_detail_and_objects_behind_the_camera_are_culled() {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins,
            AssetPlugin::default(),
            TransformPlugin,
            MeshPlugin,
            CameraPlugin,
        ));
        let world = app.world_mut();
        let mesh = world.resource_mut::<Assets<Mesh>>().add(Cuboid::default());
        let camera = world.spawn((Camera3d::default(), Transform::IDENTITY)).id();
        let mut prop = |z| {
            world
                .spawn((
                    Mesh3d(mesh.clone()),
                    Transform::from_xyz(0.0, 0.0, z),
                    detail_range(100.0, 15.0),
                ))
                .id()
        };
        let front = prop(-14.0);
        let behind = prop(14.0);
        let distant = prop(-(175.0 + STRATEGY_REACH));
        let visible = |world: &World, entity| {
            world
                .get::<ViewVisibility>(entity)
                .expect("mesh visibility")
                .get()
        };
        app.update();
        assert!(visible(app.world(), front));
        assert!(!visible(app.world(), behind));
        assert!(!visible(app.world(), distant));

        app.world_mut()
            .get_mut::<Transform>(camera)
            .expect("camera")
            .rotation = Quat::from_rotation_y(std::f32::consts::PI);
        app.update();
        assert!(!visible(app.world(), front));
        assert!(visible(app.world(), behind));
    }
}
