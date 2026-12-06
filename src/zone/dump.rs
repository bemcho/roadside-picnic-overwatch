//! The Zone's dumps (see `crate::dump`), for DressingLab: the anomaly table
//! as the game places it, the window the Zone's offline bakes cover, and
//! the model catalogue's files.

use std::fs;
use std::path::Path;

use crate::assets::zone::ZoneProp;
use crate::dump::{out_dir, snake_case, source, write_csv};
use crate::world::Terrain;

use super::anomalies::{Placement, placements};
use super::bake::zone_window;

const ANOMALY_HEADER: &str =
    "index,kind,x,y,z,radius_m,reach_m,obvious,kept_out,link,extent_m,a2,p2,a3,p3,a4,p4,a5,p5";
const PROP_HEADER: &str = "prop,near,far,scale,origin,near_bytes,far_bytes";

/// One row per anomaly, in save order (`placements`): its kind, centre (`y`
/// the ground under it), footprint radius and reach, whether its tell shows
/// from afar (`obvious`), whether a stalker who knows of it keeps clear, a
/// linked bolt's partner row (empty when alone), then its outline: the
/// farthest it reaches and the harmonics (`Footprint`: the reach toward
/// bearing θ, from +X toward +Z, is radius·(1 + Σ a_k·cos(kθ + p_k)).
pub(super) fn anomaly_rows(all: &[Placement]) -> Vec<String> {
    all.iter()
        .enumerate()
        .map(|(index, placement)| {
            let kind = placement.kind;
            let terms = placement.shape.0.map(|term| format!("{term:.4}")).join(",");
            format!(
                "{index},{},{:.3},{:.3},{:.3},{:.3},{:.3},{},{},{},{:.3},{terms}",
                snake_case(&format!("{kind:?}")),
                placement.at.x,
                placement.at.y,
                placement.at.z,
                placement.radius,
                kind.reach(),
                kind.obvious(),
                kind.kept_out(),
                placement
                    .link
                    .map_or_else(String::new, |link| link.to_string()),
                placement.footprint().extent(),
            )
        })
        .collect()
}

/// The window the Zone's bakes place things in: the Zone inside the edge
/// mist (`zone::bake::zone_window`), as `[x, z]` corners.
fn zone_json() -> String {
    let (min, max) = zone_window();
    format!(
        "{{\n  \"source\": \"{}\",\n  \"window\": {{\"min\": [{:.3}, {:.3}], \"max\": [{:.3}, {:.3}]}}\n}}\n",
        source(),
        min.x,
        min.y,
        max.x,
        max.y
    )
}

/// One row per catalogued model (`ZoneProp::ALL`): its near and far files
/// (under `assets/`), scale, origin and the files' sizes in bytes, from which
/// DressingLab estimates their resident cost.
fn prop_rows() -> Vec<String> {
    let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets");
    let bytes = |path: &str| fs::metadata(assets.join(path)).map_or(0, |meta| meta.len());
    ZoneProp::ALL
        .iter()
        .map(|&prop| {
            let model = prop.model();
            let far = model.far.unwrap_or("");
            format!(
                "{},{},{far},{:.3},{},{},{}",
                snake_case(&format!("{prop:?}")),
                model.near,
                model.scale,
                snake_case(&format!("{:?}", model.origin)),
                bytes(model.near),
                if far.is_empty() { 0 } else { bytes(far) },
            )
        })
        .collect()
}

/// `anomalies.csv` and `zone.json`: the anomaly table and the bakes' window.
#[test]
#[ignore = "writes a world dump for the offline analysis tools"]
fn dump_anomalies() {
    let terrain = Terrain::new();
    let rows = anomaly_rows(&placements(&terrain));
    let path = write_csv("anomalies.csv", ANOMALY_HEADER, &rows);
    fs::write(out_dir().join("zone.json"), zone_json()).expect("write zone.json");
    println!("wrote {} anomalies to {}", rows.len(), path.display());
}

/// `zone_props.csv`: the Zone model catalogue's files.
#[test]
#[ignore = "writes a world dump for the offline analysis tools"]
fn dump_zone_props() {
    let rows = prop_rows();
    let path = write_csv("zone_props.csv", PROP_HEADER, &rows);
    println!("wrote {} props to {}", rows.len(), path.display());
}

#[test]
fn the_anomaly_dump_has_a_row_per_placement() {
    let terrain = crate::world::Terrain::new();
    let all = super::anomalies::placements(&terrain);
    let rows = anomaly_rows(&all);
    assert_eq!(rows.len(), all.len());
    assert_eq!(ANOMALY_HEADER.split(',').count(), 19);
    for (index, row) in rows.iter().enumerate() {
        let fields: Vec<_> = row.split(',').collect();
        assert_eq!(fields.len(), 19, "{row}");
        assert_eq!(fields[0], index.to_string());
    }
    assert!(rows[0].starts_with("0,mosquito_bald,"), "{}", rows[0]);
    // A linked bolt names its partner's row.
    let linked = all.iter().position(|placement| placement.link.is_some());
    if let Some(index) = linked {
        let link = all[index].link.map(|link| link.to_string());
        assert_eq!(rows[index].split(',').nth(9), link.as_deref());
    }
}

#[test]
fn the_zone_dump_names_the_bakes_window() {
    let json = zone_json();
    let (min, max) = super::bake::zone_window();
    assert!(json.contains(&format!("\"min\": [{:.3}, {:.3}]", min.x, min.y)));
    assert!(json.contains(&format!("\"max\": [{:.3}, {:.3}]", max.x, max.y)));
}

#[test]
fn the_prop_dump_lists_every_catalogued_model_with_its_file_sizes() {
    use crate::assets::zone::ZoneProp;
    let rows = prop_rows();
    assert_eq!(rows.len(), ZoneProp::ALL.len());
    assert_eq!(PROP_HEADER.split(',').count(), 7);
    for row in &rows {
        let fields: Vec<_> = row.split(',').collect();
        assert_eq!(fields.len(), 7, "{row}");
        let near_bytes: u64 = fields[5].parse().expect("a near file size");
        assert!(near_bytes > 0, "{row}");
    }
    assert!(rows.iter().any(|row| row.starts_with("hollow_stump,")));
}
