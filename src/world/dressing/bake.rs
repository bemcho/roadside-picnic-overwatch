//! Bakes DressingLab's `dressing.csv` into the generated tables the game
//! reads: `dressing/rows.rs` (models, by tile), `dressing/particles/rows.rs`
//! (the ambient particle spots), and the stashes'
//! append-only `zone/stash/rows.rs`.
//!
//! Why bake rather than parse at runtime: the rows are fixed data, so the
//! game should not read, parse or validate a CSV on every entry (and the
//! web build has no file system); the generated Rust is type-checked
//! against `ZoneProp` and `ZoneDecal`, and its digest catches a hand edit.
//!
//! `cargo test --release bake_dressing -- --ignored --nocapture` reads
//! `$WORLD_DUMP_DIR/dressing/dressing.csv` (default
//! `target/world-dump/dressing/`); see **Zone dressing** in
//! `doc/world-reference.md` for the whole regeneration.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use bevy::prelude::*;

use crate::assets::zone::{ZoneDecal, ZoneProp};
use crate::world::Terrain;
use crate::zone::artifacts::ARTIFACTS;

use super::particles::{Kind, ParticleRow};
use super::{Bog, Look, Row, tile_of};

/// How near a drawn row may lie to a baked artifact: DressingLab does not
/// know the artifacts, so the bake clears any row on one.
pub(super) const ARTIFACT_CLEARANCE: f32 = 1.0;

fn on_an_artifact(row: &Row) -> bool {
    ARTIFACTS
        .iter()
        .any(|artifact| row.at.distance(artifact.at) < ARTIFACT_CLEARANCE)
}

/// Whether DressingLab sinks or mounts this look on purpose (its
/// catalogue's `sink_m`, `mount_m`): any other row's rise is the 8 m dump
/// grid's error against the rendered ground, and it stands on the ground.
fn rises(look: Look) -> bool {
    matches!(
        look,
        Look::Prop(ZoneProp::QuarryTruck | ZoneProp::Searchlight) | Look::Symbol(_)
    )
}

/// What a CSV row becomes.
#[derive(Clone, Debug, PartialEq)]
enum Item {
    Drawn(Row),
    /// A stash: drawn as a hollow stump, and its loot keyed by its anchor.
    Stash {
        row: Row,
        key: String,
    },
    Particle(ParticleRow),
    /// An item with no model yet (crows, the living dead).
    Skipped(String),
}

/// The fields of a row: `id,item,x,y,z,yaw,scale,variant,anchor,tile_x,tile_z`.
struct Fields<'a> {
    item: &'a str,
    variant: &'a str,
    anchor: &'a str,
    x: f32,
    y: f32,
    z: f32,
    yaw: f32,
    scale: f32,
    tile: IVec2,
}

fn fields(line: &str) -> Result<Fields<'_>, String> {
    let cells: Vec<&str> = line.split(',').collect();
    let [
        _,
        item,
        x,
        y,
        z,
        yaw,
        scale,
        variant,
        anchor,
        tile_x,
        tile_z,
    ] = cells[..]
    else {
        return Err(format!("{} fields, not 11: {line}", cells.len()));
    };
    let number = |cell: &str| {
        cell.parse::<f32>()
            .ok()
            .filter(|value| value.is_finite())
            .ok_or(format!("not a number: {cell} in {line}"))
    };
    let tile = |cell: &str| {
        cell.parse::<i32>()
            .map_err(|_| format!("not a tile: {line}"))
    };
    Ok(Fields {
        item,
        variant,
        anchor,
        x: number(x)?,
        y: number(y)?,
        z: number(z)?,
        yaw: number(yaw)?,
        scale: number(scale)?,
        tile: IVec2::new(tile(tile_x)?, tile(tile_z)?),
    })
}

/// A catalogue prop by its DressingLab name (`human_skeleton`).
fn prop(name: &str) -> Option<ZoneProp> {
    ZoneProp::ALL
        .into_iter()
        .find(|prop| snake(&format!("{prop:?}")) == name)
}

fn decal(name: &str) -> Option<ZoneDecal> {
    ZoneDecal::ALL
        .into_iter()
        .find(|decal| snake(&format!("{decal:?}")) == name)
}

fn snake(camel: &str) -> String {
    let mut out = String::new();
    for (index, letter) in camel.chars().enumerate() {
        if letter.is_uppercase() && index > 0 {
            out.push('_');
        }
        out.push(letter.to_ascii_lowercase());
    }
    out
}

/// The look a DressingLab item and variant draw with; `None` for an item
/// with no model yet.
fn look(item: &str, variant: &str) -> Option<Look> {
    Some(match item {
        "pale_weeds" => Look::Weed,
        "glassy_tree" => Look::GlassyTree,
        "mud_bog" => Look::MudBog,
        "oil_bog" => Look::OilBog,
        "dead_grove" | "maze_plug" => Look::DeadGrove,
        "nut_trail" => Look::Nut,
        "painted_symbol" => Look::Symbol(decal(variant)?),
        _ => Look::Prop(prop(variant)?),
    })
}

/// Reads one CSV row; `ground` is the rendered ground height at a point.
fn parse(line: &str, ground: impl Fn(Vec2) -> f32) -> Result<Item, String> {
    let fields = fields(line)?;
    let at = Vec2::new(fields.x, fields.z);
    if tile_of(at) != fields.tile {
        return Err(format!("tile {} is not where it lies: {line}", fields.tile));
    }
    if let Some(kind) = Kind::from_item(fields.item) {
        return Ok(Item::Particle(ParticleRow::new(kind, fields.x, fields.z)));
    }
    let Some(look) = look(fields.item, fields.variant) else {
        return Ok(Item::Skipped(fields.item.to_string()));
    };
    let rise = if rises(look) {
        fields.y - ground(at)
    } else {
        0.0
    };
    let row = Row::new(look, fields.x, fields.z, rise, fields.yaw, fields.scale);
    Ok(if fields.item == "stash" {
        Item::Stash {
            row,
            key: fields.anchor.to_string(),
        }
    } else {
        Item::Drawn(row)
    })
}

/// FNV-1a over each row's debug line: pins the table to what was baked.
pub(super) fn digest<'a>(rows: impl IntoIterator<Item = &'a Row>) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for row in rows {
        for byte in format!("{row:?}\n").bytes() {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// FNV-1a over kind bytes and the little-endian IEEE-754 coordinate bits.
/// Unlike formatting a float, this is independent of decimal spelling.
pub(super) fn particle_digest(rows: &[ParticleRow]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for row in rows {
        let kind = match row.kind {
            Kind::Leaves => 0,
            Kind::Flies => 1,
        };
        for byte in std::iter::once(kind)
            .chain(row.at.x.to_le_bytes())
            .chain(row.at.y.to_le_bytes())
        {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    hash
}

/// Current static geometry available without spawning a streamed world.
/// Include the models from the CSV being baked (or the pinned model table
/// for the import test), and the sites' actual cut-aware solid pillars.
pub(super) fn particle_solids(terrain: &Terrain, rows: &[Row]) -> Vec<super::Pillar> {
    let mut pillars = crate::world::sites::posed_site_pillars();
    pillars.extend(
        rows.iter()
            .flat_map(|row| super::posed_row_pillars(terrain, row)),
    );
    pillars
}

/// Reject anchors outside playable land, in water too deep to wade, or
/// inside a known solid at the effect's height. This tests the anchor, not
/// each moving leaf/fly; streamed/dynamic collision isn't available here.
pub(super) fn particle_rejection(
    row: ParticleRow,
    terrain: &Terrain,
    pillars: &[super::Pillar],
) -> Option<&'static str> {
    let at = row.at;
    if !at.is_finite() || at.abs().max_element() > crate::world::terrain::HALF_SIZE {
        return Some("outside map");
    }
    if !crate::world::in_zone(at) {
        return Some("outside Zone");
    }
    // Same depth as the on-foot traversal limit (WADE_DEPTH).
    if terrain.water_depth_at(at.x, at.y) > 1.05 {
        return Some("deep water");
    }
    // A positive clearance: the checkpoint test compares strictly, so zero
    // would pass a point lying inside a checkpoint's rectangle.
    if crate::world::cordon::near_wall_or_checkpoint(at, 0.01) {
        return Some("cordon");
    }
    let ground = terrain.mesh_height_at(at);
    let height = match row.kind {
        Kind::Leaves => 3.5,
        Kind::Flies => 0.8,
    };
    if pillars.iter().any(|p| {
        p.bottom < ground + height
            && p.top > ground
            && at.distance_squared(p.xz()) < p.radius.powi(2)
    }) {
        return Some("solid");
    }
    None
}

/// Keep accepted anchors exactly as imported; count every rejected row.
fn retain_particle_anchors(
    particles: &mut Vec<ParticleRow>,
    terrain: &Terrain,
    solids: &[super::Pillar],
) -> BTreeMap<&'static str, usize> {
    let mut dropped = BTreeMap::<&str, usize>::new();
    particles.retain(|&row| {
        if let Some(reason) = particle_rejection(row, terrain, solids) {
            println!("drop particle {row:?}: {reason}");
            *dropped.entry(reason).or_default() += 1;
            false
        } else {
            true
        }
    });
    dropped
}

/// A stash row of the append-only table: key, x, z, yaw.
type StashLine = (String, f32, f32, f32);

/// The table's rows kept in place (their IDs are in saves), with the
/// newly placed keys appended.
fn merge_stashes(old: Vec<StashLine>, new: &[StashLine]) -> Vec<StashLine> {
    let mut merged = old;
    for line in new {
        if !merged.iter().any(|kept| kept.0 == line.0) {
            merged.push(line.clone());
        }
    }
    merged
}

/// Reads back the stash table's rows from its generated file.
fn read_stashes(text: &str) -> Vec<StashLine> {
    text.lines()
        .filter_map(|line| line.trim().strip_prefix("Stash::new(\""))
        .filter_map(|rest| {
            let (key, numbers) = rest.split_once("\",")?;
            let numbers: Vec<f32> = numbers
                .trim_end_matches("),")
                .split(',')
                .filter_map(|cell| cell.trim().parse().ok())
                .collect();
            let [x, z, yaw] = numbers[..] else {
                return None;
            };
            Some((key.to_string(), x, z, yaw))
        })
        .collect()
}

const HEADER: &str = "// @generated by `bake_dressing` (src/world/dressing/bake.rs) from DressingLab's\n// dressing.csv. Regenerate, never hand-edit: see **Zone dressing** in\n// doc/world-reference.md.\n";

fn write_rows(source: &str, rows: &[Row], skipped: &BTreeMap<String, u16>) -> String {
    let mut out = format!(
        "{HEADER}\nuse crate::assets::zone::{{ZoneDecal, ZoneProp}};\n\nuse super::{{Bog, Look, Row, Tile}};\n\n"
    );
    let _ = writeln!(
        out,
        "/// The DressingLab run baked.\npub(crate) const SOURCE: &str = {source:?};"
    );
    let _ = writeln!(
        out,
        "/// `bake::digest` of `ROWS`.\n#[cfg(test)]\npub(crate) const DIGEST: u64 = {:#018x};",
        digest(rows)
    );
    out.push_str("/// The items with no model yet, and their rows.\npub(crate) const SKIPPED: &[(&str, u16)] = &[\n");
    for (item, count) in skipped {
        let _ = writeln!(out, "    ({item:?}, {count}),");
    }
    out.push_str("];\n\n");
    let _ = writeln!(out, "pub(crate) const ROWS: [Row; {}] = [", rows.len());
    for row in rows {
        let look = match row.look {
            Look::Prop(prop) => format!("Look::Prop(ZoneProp::{prop:?})"),
            Look::Symbol(decal) => format!("Look::Symbol(ZoneDecal::{decal:?})"),
            other => format!("Look::{other:?}"),
        };
        let _ = writeln!(
            out,
            "    Row::new({look}, {:?}, {:?}, {:?}, {:?}, {:?}),",
            row.at.x, row.at.y, row.rise, row.yaw, row.scale
        );
    }
    out.push_str("];\n\n");
    let tiles = tiles(rows);
    let _ = writeln!(out, "pub(crate) const TILES: [Tile; {}] = [", tiles.len());
    for (key, start, end) in tiles {
        let _ = writeln!(
            out,
            "    Tile {{ x: {}, z: {}, start: {start}, end: {end} }},",
            key.x, key.y
        );
    }
    out.push_str("];\n\n");
    let bogs: Vec<Bog> = rows.iter().filter_map(Bog::of).collect();
    let _ = writeln!(out, "pub(crate) const BOGS: [Bog; {}] = [", bogs.len());
    for bog in bogs {
        let _ = writeln!(
            out,
            "    Bog::new({:?}, {:?}, {:?}),",
            bog.at.x, bog.at.y, bog.radius
        );
    }
    out.push_str("];\n");
    out
}

/// The tiles of rows sorted by tile: each tile's key and row range.
fn tiles(rows: &[Row]) -> Vec<(IVec2, usize, usize)> {
    let mut tiles: Vec<(IVec2, usize, usize)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let key = tile_of(row.at);
        match tiles.last_mut() {
            Some(last) if last.0 == key => last.2 = index + 1,
            _ => tiles.push((key, index, index + 1)),
        }
    }
    tiles
}

fn write_stashes(stashes: &[StashLine]) -> String {
    let mut out = format!(
        "{HEADER}// Append-only: a stash's ID is its row, and saves keep it.\n\nuse super::Stash;\n\n"
    );
    let _ = writeln!(
        out,
        "pub(crate) const STASHES: [Stash; {}] = [",
        stashes.len()
    );
    for (key, x, z, yaw) in stashes {
        let _ = writeln!(out, "    Stash::new({key:?}, {x:?}, {z:?}, {yaw:?}),");
    }
    out.push_str("];\n");
    out
}

fn write_particles(source: &str, particles: &[ParticleRow]) -> String {
    let mut out = format!(
        "// Generated by bake_dressing; source: {source}. Do not hand-edit.\n\nuse super::{{Kind, ParticleRow}};\n\npub(in crate::world::dressing) const SOURCE: &str = {source:?};\n#[cfg(test)]\npub(in crate::world::dressing) const DIGEST: u64 = {:#018x};\n\npub(in crate::world::dressing) const PARTICLES: [ParticleRow; {}] = [\n",
        particle_digest(particles),
        particles.len()
    );
    for row in particles {
        let _ = writeln!(
            out,
            "    ParticleRow::new(Kind::{:?}, {:?}, {:?}),",
            row.kind, row.at.x, row.at.y
        );
    }
    out.push_str("];\n");
    out
}

#[test]
#[ignore = "bakes the dressing tables from DressingLab's CSV"]
fn bake_dressing() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let csv = crate::dump::out_dir().join("dressing/dressing.csv");
    let text = fs::read_to_string(&csv).expect("DressingLab's dressing.csv");
    let mut lines = text.lines();
    let source = lines
        .next()
        .and_then(|line| line.strip_prefix("# "))
        .expect("the DressingLab header line");
    assert!(lines.next().is_some_and(|line| line.starts_with("id,item")));
    let terrain = Terrain::new();
    let ground = |at: Vec2| terrain.mesh_height_at(at);
    let mut rows = Vec::new();
    let mut stashes = Vec::new();
    let mut particles = Vec::new();
    let mut skipped: BTreeMap<String, u16> = BTreeMap::new();
    let mut cleared = 0;
    for line in lines.filter(|line| !line.is_empty()) {
        match parse(line, ground).unwrap_or_else(|error| panic!("{error}")) {
            Item::Drawn(row) if on_an_artifact(&row) => cleared += 1,
            Item::Drawn(row) => rows.push(row),
            Item::Stash { row, key } => {
                stashes.push((key, row.at.x, row.at.y, row.yaw));
                rows.push(row);
            }
            Item::Particle(row) => particles.push(row),
            Item::Skipped(item) => *skipped.entry(item).or_default() += 1,
        }
    }
    let key = |row: &Row| {
        let tile = tile_of(row.at);
        (tile.x, tile.y)
    };
    rows.sort_by_key(key);
    let solids = particle_solids(&terrain, &rows);
    let dropped = retain_particle_anchors(&mut particles, &terrain, &solids);
    println!("particle rows dropped: {dropped:?}");
    let rows_path = manifest.join("src/world/dressing/rows.rs");
    fs::write(&rows_path, write_rows(source, &rows, &skipped)).expect("write rows.rs");
    let particle_path = manifest.join("src/world/dressing/particles/rows.rs");
    fs::write(particle_path, write_particles(source, &particles)).expect("write particle rows");
    let stash_path = manifest.join("src/zone/stash/rows.rs");
    let old =
        fs::read_to_string(&stash_path).map_or_else(|_| Vec::new(), |text| read_stashes(&text));
    let merged = merge_stashes(old, &stashes);
    fs::write(&stash_path, write_stashes(&merged)).expect("write the stash rows");
    println!(
        "baked {} rows in {} tiles, {} particle rows, {} stashes ({} kept), {cleared} cleared off artifacts, skipped {skipped:?}",
        rows.len(),
        tiles(&rows).len(),
        particles.len(),
        merged.len(),
        merged.len() - stashes.len().min(merged.len()),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    const FLAT: fn(Vec2) -> f32 = |_| 2.0;

    #[test]
    fn a_row_reads_its_look_pose_and_rise() {
        let line = "evacuation_convoy/road:3/1,evacuation_convoy,-520.000,2.000,130.500,1.25,1.000,sedan,road:3,-5,1";
        assert_eq!(
            parse(line, FLAT),
            Ok(Item::Drawn(Row::new(
                Look::Prop(ZoneProp::Sedan),
                -520.0,
                130.5,
                0.0,
                1.25,
                1.0
            )))
        );
        let lamp = "searchlight/t/1,searchlight,-10.0,10.760,-10.0,0.0,1.0,searchlight,t,-1,-1";
        let Ok(Item::Drawn(row)) = parse(lamp, FLAT) else {
            panic!("a lamp row");
        };
        assert!((row.rise - 8.76).abs() < 1e-4, "mounted on its tower");
        let boots = "discarded_gear/a/1,discarded_gear,-10.0,1.1,-10.0,0.0,1.0,boot_pair,a,-1,-1";
        let Ok(Item::Drawn(row)) = parse(boots, FLAT) else {
            panic!("a gear row");
        };
        assert_eq!(row.rise, 0.0, "the dump grid's error is not a sink");
        let mark = "painted_symbol/w/1,painted_symbol,1.0,3.6,1.0,0.0,1.0,symbol_danger,w,0,0";
        assert!(matches!(
            parse(mark, FLAT),
            Ok(Item::Drawn(Row {
                look: Look::Symbol(ZoneDecal::SymbolDanger),
                ..
            }))
        ));
    }

    #[test]
    fn stashes_keep_their_anchor_and_modelless_items_are_skipped() {
        let stash = "stash/stash:-336:496/1,stash,-336.000,2.0,496.000,1.9,1.000,hollow_stump,stash:-336:496,-3,3";
        assert!(matches!(
            parse(stash, FLAT),
            Ok(Item::Stash { key, row }) if key == "stash:-336:496" && row.look == Look::Prop(ZoneProp::HollowStump)
        ));
        let crow = "crow_perch/x/1,crow_perch,-10.0,2.0,-10.0,0.0,1.0,raven,x,-1,-1";
        assert_eq!(parse(crow, FLAT), Ok(Item::Skipped("crow_perch".into())));
    }

    #[test]
    fn particle_bake_drops_and_counts_bad_anchors_without_moving_good_ones() {
        let terrain = Terrain::new();
        let good = super::super::particles::PARTICLES[4];
        let blocked = super::super::particles::PARTICLES[41];
        let ground = terrain.mesh_height_at(blocked.at);
        let solid = super::super::Pillar {
            x: blocked.at.x,
            z: blocked.at.y,
            radius: 0.5,
            bottom: ground,
            top: ground + 2.0,
        };
        let mut particles = vec![good, blocked, ParticleRow::new(Kind::Leaves, f32::MAX, 0.0)];
        let dropped = retain_particle_anchors(&mut particles, &terrain, &[solid]);
        assert_eq!(particles, [good]);
        assert_eq!(dropped, BTreeMap::from([("outside map", 1), ("solid", 1)]));
    }

    #[test]
    fn particles_keep_their_baked_spot_and_are_not_model_skips() {
        for (name, kind) in [
            ("suspended_leaves", Kind::Leaves),
            ("insect_swarm", Kind::Flies),
        ] {
            let line = format!("particle/a/1,{name},-10.0,2.0,-12.0,0.0,1.0,particle,a,-1,-1");
            assert_eq!(
                parse(&line, FLAT),
                Ok(Item::Particle(ParticleRow::new(kind, -10.0, -12.0)))
            );
        }
    }

    #[test]
    fn a_malformed_row_is_an_error() {
        for bad in [
            // A comma inside the anchor, as DressingLab once wrote.
            "mud_bog/sink:-524,1/1,mud_bog,-524.0,2.0,1.0,0.0,1.0,mud_bog,sink:-524,1,-5,0",
            "mud_bog/a/1,mud_bog,x,2.0,1.0,0.0,1.0,mud_bog,a,-5,0",
            // Its tile is not where it lies.
            "mud_bog/a/1,mud_bog,-524.0,2.0,1.0,0.0,1.0,mud_bog,a,-4,0",
        ] {
            assert!(parse(bad, FLAT).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_stash_table_only_grows() {
        let line = |key: &str, x: f32| (key.to_string(), x, 0.0, 0.0);
        let old = vec![line("stash:1:1", 1.0), line("stash:2:2", 2.0)];
        let merged = merge_stashes(old, &[line("stash:3:3", 3.0), line("stash:1:1", 9.0)]);
        assert_eq!(
            merged,
            [
                line("stash:1:1", 1.0),
                line("stash:2:2", 2.0),
                line("stash:3:3", 3.0)
            ]
        );
        assert_eq!(read_stashes(&write_stashes(&merged)), merged);
    }
}
