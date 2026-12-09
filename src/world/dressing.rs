//! The Zone's ambient dressing (design 8): the remains and gear that tell of
//! the anomalies, the evacuation convoys, the rolling stock, the cordon's
//! towers and poles, the pylon line, bogs, nut trails, painted symbols and the
//! rest of `doc/Research-Ambient.txt`. Where each item lies is searched
//! offline by DressingLab (`~/Projects/Hobby/julia-projects/DressingLab`) and
//! baked into the generated table `dressing/rows.rs` (`bake_dressing`), so
//! the game neither searches nor parses anything: it streams the rows by
//! 128 m tile around the anchors, grounded on the rendered terrain.
//!
//! The stashes are collectibles and live with the Zone (`zone/stash.rs`); the
//! bogs slow the stalker who wades into them (`Mired`). The loose props
//! (`heft`) can be carried off with R and put down as markers
//! (`zone/carry.rs`): `moved.rs` hides a row while it is away and draws it
//! where it was put.

mod kit;
mod moved;
mod particles;
// Generated: kept as the bake writes it; a yaw near pi is DressingLab's
// angle, not an approximated constant.
#[rustfmt::skip]
#[allow(
    clippy::large_const_arrays,
    clippy::approx_constant,
    reason = "generated data, read through slices"
)]
mod rows;

#[cfg(test)]
mod bake;
#[cfg(test)]
mod tests;

use bevy::platform::collections::HashMap;
use bevy::prelude::*;

use crate::assets::zone::{ZoneDecal, ZoneProp};
use crate::player::{Mired, Player};
use crate::states::AppState;
use crate::zone::inventory::Weight;
use crate::zone::remains::seeded::{PIECES, SeededPiece};

use super::base::{LOOSE_PROPS, loose_pillars};
use super::collision::{Collider, Pillar, Unclimbable};
use super::footing::{Footing, Underfoot};
use super::places::{Describe, Place};
use super::terrain::Terrain;
use super::{StreamAnchor, Streamed, WorldRoot, anchor_distance, anchor_tiles, neighborhoods};
pub(crate) use kit::DressingKit;
use kit::LookKit;
pub(crate) use rows::BOGS;
use rows::{ROWS, SKIPPED, TILES};

/// What a row draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Look {
    /// A model of the Zone catalogue (`assets::zone`).
    Prop(ZoneProp),
    /// Pale wormwood, overgrowing an anomaly's edge.
    Weed,
    /// A dead tree turned to glass by an anomaly.
    GlassyTree,
    /// A sinking mud bog in a drainage sink.
    MudBog,
    /// An oily bog by the railway or a site (the slime ditch).
    OilBog,
    /// A dead grove by a grinder or a bald.
    DeadGrove,
    /// An old nut of a trail someone threw.
    Nut,
    /// A stalker's painted mark on a wall.
    Symbol(ZoneDecal),
}

/// How far from the camera a look's tiers show, in meters past the tactical
/// reach (`detail_range`): the near tier to the first, the far one to the
/// second. Every far end stays inside the streamed tiles (`STREAM_TILES`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Hand-sized remains, gear and nuts.
    Small,
    /// Cars, poles, weeds, tables, wall marks.
    Medium,
    /// Wagons, towers, pylons, machines and bogs.
    Large,
    /// Glassy trees: their 38k-triangle middle tier near, the crown card
    /// out to the large reach.
    Tree,
}

impl Reach {
    pub(crate) const fn ranges(self) -> (f32, f32) {
        match self {
            Self::Small => (20.0, 60.0),
            Self::Medium => (45.0, 130.0),
            Self::Large => (90.0, 175.0),
            Self::Tree => (45.0, 175.0),
        }
    }
}

/// What a solid look is to the stalker's feet and hands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Solid {
    pub pillars: &'static [Pillar],
    pub footing: Option<Footing>,
    pub unclimbable: bool,
}

const fn solid(pillars: &'static [Pillar], footing: Option<Footing>, unclimbable: bool) -> Solid {
    Solid {
        pillars,
        footing,
        unclimbable,
    }
}

/// Meters per model unit of the looks that are not catalogue props.
const WEED_SCALE: f32 = 1.4;
/// The middle of `canopy`'s dead tree range (9.5 to 14.5).
const TREE_SCALE: f32 = 12.0;
/// The middle of `trees`' stand range (11 to 15), a stand about 12 m across.
const STAND_SCALE: f32 = 13.0;
/// A stand's footprint radius in model units (`trees::FOOTPRINT`), less a
/// margin so the stalker is mired only once in the mud. The bake reads it.
#[cfg(test)]
const BOG_RADIUS: f32 = 0.42;
/// A painted mark's side, in meters.
const SYMBOL_SIZE: f32 = 0.9;

impl Look {
    /// Meters per model unit at a row's scale of 1.
    pub(crate) const fn base_scale(self) -> f32 {
        match self {
            Self::Prop(prop) => prop.model().scale,
            Self::Weed => WEED_SCALE,
            Self::GlassyTree => TREE_SCALE,
            Self::MudBog | Self::OilBog | Self::DeadGrove => STAND_SCALE,
            Self::Nut => 1.0,
            Self::Symbol(_) => SYMBOL_SIZE,
        }
    }

    /// The turn that faces the model +Z.
    const fn model_yaw(self) -> f32 {
        match self {
            Self::Prop(prop) => prop.model().yaw,
            _ => 0.0,
        }
    }

    pub(crate) const fn reach(self) -> Reach {
        use ZoneProp::*;
        match self {
            Self::Prop(
                Boxcar | Tanker | TankWagon | Flatbed | BogieWreck | Warehouse | Pylon
                | ToppledPylon | Watchtower | QuarryTruck | Crawler | Helicopter | Galosh,
            )
            | Self::MudBog
            | Self::OilBog
            | Self::DeadGrove => Reach::Large,
            Self::Prop(
                Sedan | StationWagon | Discdrone | Clawdrone | HydraulicLift | TableClutter
                | Searchlight | AcousticPole | MotionPole | HollowStump,
            )
            | Self::Weed
            | Self::Symbol(_) => Reach::Medium,
            Self::GlassyTree => Reach::Tree,
            Self::Prop(_) | Self::Nut => Reach::Small,
        }
    }

    /// The collider of a solid look, in model units; `None` for what is
    /// walked over or through (gear, remains, weeds, nuts, marks).
    #[allow(
        clippy::approx_constant,
        reason = "generated pillar coordinates, not constants"
    )]
    pub(crate) const fn solid(self) -> Option<Solid> {
        use Footing::{Metal, Rock};
        use ZoneProp::*;
        Some(match self {
            Self::Prop(Sedan) => solid(include!("pillars/zone_sedan.rs"), Some(Metal), false),
            Self::Prop(StationWagon) => solid(
                include!("pillars/zone_station_wagon.rs"),
                Some(Metal),
                false,
            ),
            Self::Prop(QuarryTruck) => {
                solid(include!("pillars/zone_quarry_truck.rs"), Some(Metal), false)
            }
            Self::Prop(Crawler) => solid(include!("pillars/zone_crawler.rs"), Some(Metal), false),
            Self::Prop(Galosh) => solid(include!("pillars/zone_galosh.rs"), Some(Metal), false),
            Self::Prop(Discdrone) => {
                solid(include!("pillars/zone_discdrone.rs"), Some(Metal), false)
            }
            Self::Prop(Clawdrone) => {
                solid(include!("pillars/zone_clawdrone.rs"), Some(Metal), false)
            }
            Self::Prop(Boxcar) => solid(include!("pillars/zone_boxcar.rs"), Some(Metal), false),
            Self::Prop(Tanker) => solid(include!("pillars/zone_tanker.rs"), Some(Metal), false),
            Self::Prop(TankWagon) => {
                solid(include!("pillars/zone_tank_wagon.rs"), Some(Metal), false)
            }
            Self::Prop(Flatbed) => solid(include!("pillars/zone_flatbed.rs"), Some(Metal), false),
            Self::Prop(BogieWreck) => {
                solid(include!("pillars/zone_bogie_wreck.rs"), Some(Metal), false)
            }
            Self::Prop(Warehouse) => solid(include!("pillars/warehouse.rs"), None, false),
            Self::Prop(HydraulicLift) => solid(
                include!("pillars/zone_hydraulic_lift.rs"),
                Some(Metal),
                false,
            ),
            Self::Prop(TableClutter) => {
                solid(include!("pillars/zone_table_clutter.rs"), None, false)
            }
            Self::Prop(Pylon) => solid(include!("pillars/zone_pylon.rs"), Some(Metal), true),
            Self::Prop(ToppledPylon) => solid(
                include!("pillars/zone_toppled_pylon.rs"),
                Some(Metal),
                false,
            ),
            Self::Prop(Watchtower) => {
                solid(include!("pillars/zone_watchtower.rs"), Some(Metal), true)
            }
            Self::Prop(AcousticPole) => {
                solid(include!("pillars/zone_acoustic_pole.rs"), Some(Metal), true)
            }
            Self::Prop(MotionPole) => {
                solid(include!("pillars/zone_motion_pole.rs"), Some(Metal), true)
            }
            Self::Prop(HollowStump) => solid(include!("pillars/zone_hollow_stump.rs"), None, false),
            Self::Prop(CairnStone) => solid(include!("pillars/rock_2m.rs"), Some(Rock), false),
            Self::GlassyTree => solid(super::canopy::DEAD_TRUNKS, None, true),
            Self::MudBog => solid(include!("pillars/vegetation_mud_bog.rs"), None, true),
            Self::OilBog => solid(include!("pillars/vegetation_slime_ditch.rs"), None, true),
            Self::DeadGrove => solid(include!("pillars/vegetation_dead_forest.rs"), None, true),
            _ => return None,
        })
    }

    /// What the tooltip calls it, where it says anything.
    pub(crate) const fn sight(self) -> Option<Sight> {
        use ZoneProp::*;
        Some(match self {
            Self::Prop(Sedan | StationWagon) => Sight::AbandonedCar,
            Self::Prop(QuarryTruck | Crawler | Galosh | Helicopter | Discdrone | Clawdrone) => {
                Sight::Machine
            }
            Self::Prop(Boxcar | Tanker | TankWagon | Flatbed | BogieWreck) => Sight::RollingStock,
            Self::Prop(Warehouse | HydraulicLift | TableClutter) => Sight::Abandoned,
            Self::Prop(Pylon | ToppledPylon) => Sight::Pylon,
            Self::Prop(Watchtower | Searchlight) => Sight::Watchtower,
            Self::Prop(AcousticPole | MotionPole) => Sight::SensorPole,
            Self::Prop(HumanSkeleton | PartialSkeleton | DogSkeleton | CandleFigure) => {
                Sight::Remains
            }
            Self::Prop(BirdCarcass | FlattenedBird) => Sight::DeadBird,
            Self::Prop(CairnStone) => Sight::Cairn,
            Self::Prop(HollowStump) => Sight::Stash,
            Self::Prop(_) => Sight::Gear,
            Self::GlassyTree => Sight::GlassyTree,
            Self::MudBog | Self::OilBog => Sight::Bog,
            Self::DeadGrove => Sight::DeadGrove,
            Self::Symbol(_) => Sight::Mark,
            Self::Weed | Self::Nut => return None,
        })
    }
}

/// How heavy a loose prop is to carry off (`zone/carry.rs`); `None` for what
/// stays put: remains, carcasses, glass, the rubber suit and everything
/// fixed. A 30 cm stone, a boot or a mask is small; lead, a plank of boards
/// or scrap a metre long is big and needs a helper.
pub(crate) const fn heft(prop: ZoneProp) -> Option<Weight> {
    use ZoneProp::*;
    match prop {
        Boot | BootPair | BootSoftened | GasMask | GasMaskCracked | CeramicContainer
        | AmpouleBundle | CairnStone => Some(Weight::Small),
        LeadCanister | PapersAndBoards | MetalScrap => Some(Weight::Big),
        _ => None,
    }
}

/// The first id of the hangar's loose props (`base::LOOSE_PROPS`): they ride
/// the carried, stashed and placed machinery as rows past every baked one, so
/// a rebake renumbers none of them, and a save holds one by its table index.
pub(crate) const LOOSE_FIRST: u16 = 0xFF00;

/// Row `id` of the baked table, or entry `id - LOOSE_FIRST` of the hangar's.
pub(crate) fn baked_row(id: u16) -> Option<Row> {
    match id.checked_sub(LOOSE_FIRST) {
        Some(index) => LOOSE_PROPS.get(usize::from(index)).copied(),
        None => ROWS.get(usize::from(id)).copied(),
    }
}

/// What row `id` stands on once the stalker has put it back: its look's
/// pillars, or a big loose prop's own.
fn row_pillars(id: u16) -> Option<&'static [Pillar]> {
    let look = baked_row(id)?.look;
    match look {
        Look::Prop(prop) if id >= LOOSE_FIRST => loose_pillars(prop),
        _ => look.solid().map(|solid| solid.pillars),
    }
}

/// Row `id`'s prop and weight when it can be carried off; `None` for any
/// other row or no such row.
pub(crate) fn carryable(id: u16) -> Option<(ZoneProp, Weight)> {
    match baked_row(id)?.look {
        Look::Prop(prop) => Some((prop, heft(prop)?)),
        _ => None,
    }
}

/// How far a saved prop's baked spot may lie from its row's: the save
/// writes it to 2 decimals, and a rebake may nudge a row a little.
pub(crate) const SAVED_SPOT_SLACK: f32 = 0.5;

/// Where carryable row `id` was baked: what a save keeps beside the id, so
/// the prop is found again after a rebake renumbers the rows.
pub(crate) fn baked_spot(id: u16) -> Option<Vec2> {
    carryable(id)?;
    baked_row(id).map(|row| row.at)
}

/// The carryable row a save means by `id` baked at `spot`: `id` while that
/// row still lies there, else the carryable row nearest the spot within
/// `SAVED_SPOT_SLACK` (a rebake renumbered them); none when it is gone.
pub(crate) fn resolve_prop(id: u16, spot: Vec2) -> Option<u16> {
    // The hangar's loose props never renumber: found by id or not at all.
    if id >= LOOSE_FIRST {
        return baked_spot(id)
            .filter(|at| at.distance(spot) <= SAVED_SPOT_SLACK)
            .map(|_| id);
    }
    resolve_in(&ROWS, id, spot)
}

/// `resolve_prop` over `rows`. The scan runs only on loading a save whose
/// ids no longer match (after a rebake), once per saved prop: there is
/// nothing to precompute for it.
pub(crate) fn resolve_in(rows: &[Row], id: u16, spot: Vec2) -> Option<u16> {
    let fits = |row: &Row| {
        matches!(row.look, Look::Prop(prop) if heft(prop).is_some())
            && row.at.distance(spot) <= SAVED_SPOT_SLACK
    };
    if rows.get(usize::from(id)).is_some_and(fits) {
        return Some(id);
    }
    rows.iter()
        .enumerate()
        .filter(|(_, row)| fits(row))
        .min_by(|(_, a), (_, b)| a.at.distance(spot).total_cmp(&b.at.distance(spot)))
        .and_then(|(index, _)| u16::try_from(index).ok())
}

/// How many rows the table holds.
#[cfg(test)]
pub(crate) fn row_count() -> u16 {
    u16::try_from(ROWS.len()).expect("under 65 536 rows")
}

/// Where every baked Zone prop stands, for the artifact bake: the cars,
/// wrecks and ruined buildings among them are the places artifacts lie by.
#[cfg(test)]
pub(crate) fn prop_spots() -> impl Iterator<Item = (ZoneProp, Vec2)> {
    ROWS.iter().filter_map(|row| match row.look {
        Look::Prop(prop) => Some((prop, row.at)),
        _ => None,
    })
}

/// A loose prop the stalker can take with R: row `row` of the table, lying
/// where it was baked or, `placed`, where the stalker put it down.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Carryable {
    pub row: u16,
    pub placed: bool,
}

/// What the tooltip says of a dressing item: indexes `text::DRESSING_COPY`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sight {
    AbandonedCar,
    Machine,
    RollingStock,
    Abandoned,
    Pylon,
    Watchtower,
    SensorPole,
    Remains,
    DeadBird,
    Gear,
    Cairn,
    Stash,
    GlassyTree,
    Bog,
    DeadGrove,
    Mark,
}

/// One baked item.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Row {
    pub look: Look,
    /// Where it stands, on the ground plane.
    pub at: Vec2,
    /// Its base above the ground under it: a lamp on a tower's roof, a mark
    /// on a wall, a truck sunk in the quarry floor.
    pub rise: f32,
    pub yaw: f32,
    /// A factor of the look's own scale.
    pub scale: f32,
}

impl Row {
    pub(crate) const fn new(look: Look, x: f32, z: f32, rise: f32, yaw: f32, scale: f32) -> Self {
        Self {
            look,
            at: Vec2::new(x, z),
            rise,
            yaw,
            scale,
        }
    }

    /// Its pose on the rendered ground: the base on the lowest ground under
    /// the footprint's middle and corners (`footprint`, model units), so a
    /// long wagon on a slope sinks at one end rather than floats at the
    /// other.
    pub(crate) fn pose(&self, terrain: &Terrain, footprint: Option<Rect>) -> Transform {
        let scale = self.look.base_scale() * self.scale;
        let turn = Quat::from_rotation_y(self.yaw + self.look.model_yaw());
        let corners = footprint.map_or([Vec2::ZERO; 4], |rect| {
            [
                rect.min,
                rect.max,
                Vec2::new(rect.min.x, rect.max.y),
                Vec2::new(rect.max.x, rect.min.y),
            ]
        });
        let ground = corners
            .into_iter()
            .map(|corner| {
                let offset = turn * Vec3::new(corner.x, 0.0, corner.y) * scale;
                terrain.mesh_height_at(self.at + offset.xz())
            })
            .fold(terrain.mesh_height_at(self.at), f32::min);
        Transform::from_xyz(self.at.x, ground + self.rise, self.at.y)
            .with_rotation(turn)
            .with_scale(Vec3::splat(scale))
    }
}

/// The rows of one 128 m tile: `ROWS[start..end]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Tile {
    pub x: i16,
    pub z: i16,
    pub start: u16,
    pub end: u16,
}

impl Tile {
    pub(crate) fn key(self) -> IVec2 {
        IVec2::new(self.x.into(), self.z.into())
    }

    pub(crate) fn rows(self) -> &'static [Row] {
        &ROWS[usize::from(self.start)..usize::from(self.end)]
    }
}

/// The streaming tile a point lies in, as the terrain and scenery tile it
/// (the bake sorts the rows by it).
pub(crate) fn tile_of(at: Vec2) -> IVec2 {
    (at / super::terrain::TILE_SIZE).floor().as_ivec2()
}

/// A bog's mire: a disc of mud that slows the stalker.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bog {
    pub at: Vec2,
    pub radius: f32,
}

impl Bog {
    pub(crate) const fn new(x: f32, z: f32, radius: f32) -> Self {
        Self {
            at: Vec2::new(x, z),
            radius,
        }
    }

    /// The mire of a bog row, `None` for any other row (the bake's `BOGS`).
    #[cfg(test)]
    pub(crate) fn of(row: &Row) -> Option<Self> {
        matches!(row.look, Look::MudBog | Look::OilBog).then(|| Self {
            at: row.at,
            radius: BOG_RADIUS * row.look.base_scale() * row.scale,
        })
    }
}

/// Every baked row as `spawn_row` poses it, with its collider's pillars in
/// world space (none for an item walked through): what the world dump writes
/// for MazeLab (`world::dump::dump_dressing`).
#[cfg(test)]
pub(crate) fn posed_rows(terrain: &Terrain) -> Vec<(&'static Row, Vec<Pillar>)> {
    ROWS.iter()
        .map(|row| (row, posed_row_pillars(terrain, row)))
        .collect()
}

#[cfg(test)]
fn posed_row_pillars(terrain: &Terrain, row: &Row) -> Vec<Pillar> {
    let Some(solid) = row.look.solid() else {
        return Vec::new();
    };
    let pose = GlobalTransform::from(row.pose(terrain, Some(kit::footprint(solid.pillars))));
    Collider(solid.pillars).posed(&pose).collect()
}

/// Whether `at` lies in a bog's mire.
pub(crate) fn in_bog(at: Vec2) -> bool {
    BOGS.iter()
        .any(|bog| bog.at.distance_squared(at) < bog.radius * bog.radius)
}

/// Tiles of dressing kept around each anchor's tile: the farthest tier's end
/// (`Reach::Large`, 175 m past the 75 m tactical reach) stays inside them.
const STREAM_TILES: i32 = 2;

/// A tile can contain any combination of models, particles and seeded remains.
#[derive(Default)]
pub(crate) struct TileContents {
    models: Option<Tile>,
    particles: Vec<particles::ParticleRow>,
    pub(crate) seeded: Vec<(SeededPiece, Transform)>,
}

pub(crate) fn tile_index(terrain: &Terrain) -> HashMap<IVec2, TileContents> {
    let mut index = HashMap::default();
    for tile in TILES {
        index.insert(
            tile.key(),
            TileContents {
                models: Some(tile),
                ..default()
            },
        );
    }
    for row in particles::PARTICLES {
        index.entry(row.tile()).or_default().particles.push(row);
    }
    // Ground and index the immutable table once on Zone entry; it never uses
    // the saved, movable dressing row IDs, and never joins the victim log.
    for piece in PIECES {
        index
            .entry(tile_of(piece.row.at))
            .or_default()
            .seeded
            .push((*piece, piece.pose(terrain)));
    }
    index
}

fn remaining_skips() -> impl Iterator<Item = (&'static str, u16)> {
    SKIPPED
        .iter()
        .copied()
        .filter(|(name, _)| particles::Kind::from_item(name).is_none())
}

/// The dressing's root and the tiles spawned under it.
#[derive(Resource)]
struct DressingTiles {
    root: Entity,
    index: HashMap<IVec2, TileContents>,
    active: HashMap<IVec2, Entity>,
}

pub(super) struct DressingPlugin;

impl Plugin for DressingPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(bevy::pbr::MaterialPlugin::<particles::LeafMaterial>::default())
            .add_systems(Startup, kit::preload_dressing)
            .add_systems(
                OnEnter(AppState::InGame),
                (start_dressing, particles::prepare_leaves, spawn_loose_props).chain(),
            )
            .add_systems(
                PreUpdate,
                stream_dressing.run_if(resource_exists::<DressingTiles>),
            )
            .add_systems(
                Update,
                mire_in_bogs
                    .before(crate::player::move_player)
                    .run_if(in_state(AppState::InGame)),
            )
            .add_systems(
                Update,
                particles::flutter_leaves
                    .after(gt_atmos::AtmosSystems::Sky)
                    .run_if(in_state(AppState::InGame))
                    .run_if(resource_exists::<particles::LeafKit>),
            )
            .add_systems(OnExit(AppState::InGame), stop_dressing);
        moved::add_systems(app);
    }
}

/// Builds the looks' meshes and materials and the dressing's root, and says
/// once which baked items have no model yet.
fn start_dressing(mut commands: Commands, kit: kit::KitInputs, terrain: Res<Terrain>) {
    let skipped: Vec<_> = remaining_skips().collect();
    if !skipped.is_empty() {
        warn!(
            "zone dressing: {} rows have no model yet and are skipped: {}",
            skipped
                .iter()
                .map(|(_, rows)| usize::from(*rows))
                .sum::<usize>(),
            skipped
                .iter()
                .map(|(item, rows)| format!("{item} {rows}"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    info!(
        "zone dressing: {} particle rows from {}",
        particles::PARTICLES.len(),
        particles::SOURCE
    );
    info!(
        "zone dressing: {} rows in {} tiles, from {}",
        ROWS.len(),
        TILES.len(),
        rows::SOURCE
    );
    commands.insert_resource(kit.build());
    let root = commands
        .spawn((
            WorldRoot,
            Name::new("Zone dressing"),
            Transform::IDENTITY,
            Visibility::default(),
        ))
        .id();
    commands.insert_resource(DressingTiles {
        root,
        index: tile_index(&terrain),
        active: HashMap::default(),
    });
}

/// Exercise the real tile admission system in a save-writer test app, with
/// catalogue handles stubbed so neither a renderer nor asset IO is needed.
#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) fn stage_seeded_tile(app: &mut App) -> IVec2 {
    let piece = PIECES.first().expect("seeded table");
    let tile = tile_of(piece.row.at);
    let world = app.world_mut();
    let index = tile_index(world.resource::<Terrain>());
    let root = world
        .spawn((Transform::IDENTITY, Visibility::default()))
        .id();
    world.spawn((
        StreamAnchor,
        Transform::from_translation(piece.row.at.extend(0.0).xzy()),
    ));
    app.insert_resource(DressingKit::test_seeded_kit(std::iter::empty()))
        .init_resource::<particles::LeafKit>()
        .insert_resource(DressingTiles {
            root,
            index,
            active: HashMap::default(),
        })
        .add_systems(PreUpdate, stream_dressing);
    tile
}

#[cfg(all(test, not(target_arch = "wasm32")))]
pub(crate) fn assert_seeded_tile_inert(world: &mut World, tile: IVec2) {
    use super::wildlife::{Downed, FallenDogGround, Lies, MutantSlot, Swarm};
    use crate::zone::{collect::Collectible, remains::seeded::SeededId};
    let admitted: Vec<_> = world
        .query::<(Entity, &SeededId)>()
        .iter(world)
        .map(|(entity, id)| (entity, *id))
        .collect();
    let expected: Vec<_> = PIECES
        .iter()
        .filter(|p| tile_of(p.row.at) == tile)
        .map(|p| p.id)
        .collect();
    assert!(!expected.is_empty());
    assert_eq!(admitted.len(), expected.len());
    for (entity, id) in admitted {
        assert!(expected.contains(&id));
        let item = world.entity(entity);
        assert!(item.contains::<Mesh3d>(), "admitted {id:?}");
        let mut stack = vec![entity];
        while let Some(entity) = stack.pop() {
            let item = world.entity(entity);
            assert!(!item.contains::<Collectible>());
            assert!(!item.contains::<Carryable>());
            assert!(!item.contains::<Collider>());
            assert!(!item.contains::<Lies>());
            assert!(!item.contains::<Downed>());
            assert!(!item.contains::<FallenDogGround>());
            assert!(!item.contains::<MutantSlot>());
            assert!(!item.contains::<Swarm>());
            if let Some(children) = item.get::<Children>() {
                stack.extend(children.iter());
            }
        }
    }
}

/// Lays the hangar's loose props (`base::LOOSE_PROPS`) once, with the same
/// look, tooltip and `Carryable` a baked row gets; a big one stands solid.
/// A look the kit lacks is skipped, as in the tiles.
fn spawn_loose_props(
    mut commands: Commands,
    terrain: Res<Terrain>,
    kit: Res<DressingKit>,
    tiles: Res<DressingTiles>,
) {
    for (index, row) in (LOOSE_FIRST..).zip(LOOSE_PROPS) {
        let Some(look) = kit.look(row.look) else {
            continue;
        };
        let pose = row.pose(&terrain, look.footprint);
        let mut item = commands.spawn((
            Name::new("loose prop"),
            pose,
            Carryable {
                row: index,
                placed: false,
            },
            ChildOf(tiles.root),
        ));
        dress_item(&mut item, row, pose, look);
        if let Some(pillars) = row_pillars(index) {
            item.insert(Collider(pillars));
        }
    }
}

fn stop_dressing(mut commands: Commands) {
    commands.remove_resource::<DressingTiles>();
    commands.remove_resource::<DressingKit>();
    commands.remove_resource::<particles::LeafKit>();
}

/// Keeps the dressing's tiles within `STREAM_TILES` of every anchor: drops
/// the tiles that left, and spawns at most one new tile a frame, nearest an
/// anchor first (a tile holds at most 160 model rows, plus particles and
/// seeded remains).
fn stream_dressing(
    mut commands: Commands,
    anchors: Query<&Transform, With<StreamAnchor>>,
    terrain: Res<Terrain>,
    kit: Res<DressingKit>,
    mut tiles: ResMut<DressingTiles>,
    leaves: Res<particles::LeafKit>,
) {
    let centers = anchor_tiles(anchors);
    tiles.active.retain(|tile, entity| {
        let near = anchor_distance(*tile, &centers) <= STREAM_TILES;
        if !near {
            commands.entity(*entity).despawn();
        }
        near
    });
    let Some(key) = neighborhoods(&centers, STREAM_TILES)
        .filter(|key| !tiles.active.contains_key(key))
        .filter(|key| tiles.index.contains_key(key))
        .min_by_key(|key| anchor_distance(*key, &centers))
    else {
        return;
    };
    let contents = &tiles.index[&key];
    let entity = commands
        .spawn((
            Name::new("dressing tile"),
            Transform::IDENTITY,
            Visibility::default(),
            Streamed,
            ChildOf(tiles.root),
        ))
        .with_children(|items| {
            if let Some(tile) = contents.models {
                for (id, row) in (tile.start..tile.end).zip(tile.rows()) {
                    if let Some(look) = kit.look(row.look) {
                        let pose = row.pose(&terrain, look.footprint);
                        let mut item = items.spawn((Name::new("dressing"), pose));
                        dress_item(&mut item, row, pose, look);
                        if carryable(id).is_some() {
                            item.insert(Carryable {
                                row: id,
                                placed: false,
                            });
                        }
                    }
                }
            }
            for (piece, pose) in &contents.seeded {
                if let Some(look) = kit.look(piece.row.look) {
                    let mut item =
                        items.spawn((Name::new("seeded anomaly remains"), *pose, piece.id));
                    // No Carryable, Collider or saved ID: these are environmental hints.
                    look.draw(&mut item);
                    if matches!(piece.row.look, Look::Symbol(_)) {
                        item.insert(bevy::light::NotShadowCaster);
                    }
                }
            }
            for row in &contents.particles {
                let mut item = items.spawn(Transform::from_xyz(
                    row.at.x,
                    terrain.mesh_height_at(row.at),
                    row.at.y,
                ));
                row.draw(&mut item, &leaves);
            }
        })
        .id();
    tiles.active.insert(key, entity);
}

/// One item standing at `pose`: its near tier, its far tier as a child, and
/// its collider and tooltip.
fn dress_item(item: &mut EntityCommands, row: &Row, pose: Transform, look: &LookKit) {
    look.draw(item);
    if let Some(solid) = row.look.solid() {
        item.insert(Collider(solid.pillars));
        if let Some(footing) = solid.footing {
            item.insert(Underfoot(footing));
        }
        if solid.unclimbable {
            item.insert(Unclimbable);
        }
    }
    if let (Some(sight), Some(size)) = (row.look.sight(), look.size) {
        let size = size * pose.scale.x;
        item.insert(Describe {
            place: Place::Dressing(sight),
            radius: 0.5 * size.xz().max_element(),
            height: size.y,
        });
    }
}

/// Mires the stalker standing in a bog, and frees them once out.
fn mire_in_bogs(
    mut commands: Commands,
    stalkers: Query<(Entity, &Transform, Has<Mired>), With<Player>>,
) {
    for (stalker, pose, mired) in &stalkers {
        let in_mud = in_bog(pose.translation.xz());
        if in_mud && !mired {
            commands.entity(stalker).insert(Mired);
        } else if !in_mud && mired {
            commands.entity(stalker).remove::<Mired>();
        }
    }
}
