use super::*;
use crate::world::in_zone;
use crate::zone::AnomalyKind;
use crate::zone::artifacts::ARTIFACTS;
use crate::zone::field::footprint_offset;
use crate::zone::placements;

#[test]
fn seeded_streaming_neighborhood_budget() {
    let mut tiles = HashMap::<IVec2, (usize, usize)>::default();
    for piece in PIECES {
        let (pieces, meshes) = tiles.entry(tile_of(piece.row.at)).or_default();
        *pieces += 1;
        *meshes += match piece.row.look {
            Look::Prop(prop) => 1 + usize::from(prop.model().far.is_some()),
            Look::Symbol(_) => 1,
            _ => panic!("unexpected seeded look"),
        };
    }
    let centers: Vec<_> = tiles.keys().copied().collect();
    let mut max_pieces = 0;
    let mut max_meshes = 0;
    let mut documented_center = (0, 0);
    for center in neighborhoods(&centers, STREAM_TILES) {
        let (pieces, meshes) = neighborhoods(&[center], STREAM_TILES)
            .filter_map(|tile| tiles.get(&tile))
            .fold((0, 0), |(p, m), (pieces, meshes)| (p + pieces, m + meshes));
        max_pieces = max_pieces.max(pieces);
        max_meshes = max_meshes.max(meshes);
        if center == IVec2::new(-1, -1) {
            documented_center = (pieces, meshes);
        }
    }
    assert_eq!(tiles.values().map(|&(pieces, _)| pieces).max(), Some(6));
    assert_eq!((max_pieces, max_meshes), (33, 59));
    assert_eq!(documented_center, (33, 59));
}

#[test]
fn the_baked_rows_match_their_digest() {
    assert_ne!(rows::SOURCE, "", "baked from a DressingLab run");
    assert_eq!(bake::digest(&ROWS), rows::DIGEST, "rows.rs was hand-edited");
}

#[test]
fn every_row_lies_in_the_zone_in_its_tile() {
    assert!(!ROWS.is_empty());
    let mut next = 0;
    for tile in TILES {
        assert_eq!(
            usize::from(tile.start),
            next,
            "tiles cover the rows in order"
        );
        assert!(
            tile.end > tile.start && tile.end - tile.start <= 160,
            "{tile:?} capped"
        );
        next = usize::from(tile.end);
        for row in tile.rows() {
            assert_eq!(tile_of(row.at), tile.key(), "{row:?} in {tile:?}");
            assert!(in_zone(row.at), "{row:?} in the Zone");
        }
    }
    assert_eq!(next, ROWS.len());
}

#[test]
fn a_tile_boundary_belongs_to_the_tile_east_and_south() {
    assert_eq!(tile_of(Vec2::new(0.0, 0.0)), IVec2::ZERO);
    assert_eq!(tile_of(Vec2::new(-0.01, 127.99)), IVec2::new(-1, 0));
    assert_eq!(tile_of(Vec2::new(-128.0, 128.0)), IVec2::new(-1, 1));
}

#[test]
fn nothing_lies_on_an_artifact() {
    for row in ROWS {
        for artifact in ARTIFACTS {
            assert!(
                row.at.distance(artifact.at) >= bake::ARTIFACT_CLEARANCE,
                "{row:?} on the artifact at {}",
                artifact.at
            );
        }
    }
}

#[test]
// Only a bald's own tells and pancakes (`inside_kinds`) lie inside an anomaly's
// baked outline: DressingLab keeps every other row out of the true shape.
fn nothing_lies_inside_an_anomaly_but_by_a_balds_design() {
    let all = placements(&Terrain::new());
    for row in ROWS {
        for anomaly in all.iter().filter(|a| a.kind != AnomalyKind::MosquitoBald) {
            let partner = anomaly.link.map(|link| all[usize::from(link)].at.xz());
            let (offset, _) =
                footprint_offset(anomaly.at, partner, Vec3::new(row.at.x, 0.0, row.at.y));
            assert!(
                anomaly.footprint().edge(offset) >= 0.0,
                "{row:?} inside the {:?} at {}",
                anomaly.kind,
                anomaly.at
            );
        }
    }
}

#[test]
// A long wagon on a slope rests on the lowest ground under it: no end
// floats, and its rise (a sink, a mount) is kept.
fn a_solid_row_rests_on_the_lowest_ground_under_its_footprint() {
    let terrain = Terrain::new();
    let footprint = Rect::new(-1.5, -7.0, 1.5, 7.0);
    let row = Row::new(Look::Prop(ZoneProp::Boxcar), -1152.0, 84.0, -0.8, 0.6, 1.0);
    let pose = row.pose(&terrain, Some(footprint));
    let base = pose.translation.y + 0.8;
    for corner in [
        footprint.min,
        footprint.max,
        Vec2::new(-1.5, 7.0),
        Vec2::new(1.5, -7.0),
    ] {
        let at = pose
            .transform_point(Vec3::new(corner.x, 0.0, corner.y))
            .xz();
        assert!(base <= terrain.mesh_height_at(at) + 1e-3, "floats at {at}");
    }
    assert!(base <= terrain.mesh_height_at(row.at) + 1e-3);
}

#[test]
fn the_bogs_are_mud_underfoot() {
    let bogs: Vec<Bog> = ROWS.iter().filter_map(Bog::of).collect();
    assert_eq!(bogs, BOGS, "one mire per bog row");
    assert!(!BOGS.is_empty());
    let terrain = Terrain::new();
    for bog in BOGS {
        assert!(in_bog(bog.at));
        assert_eq!(terrain.footing_at(bog.at), Footing::Mud);
        assert!(!in_bog(bog.at + Vec2::X * (bog.radius + 0.1)) || BOGS.len() > 1);
    }
}

#[test]
fn every_used_look_has_its_files_or_is_built() {
    for row in ROWS {
        let built = matches!(row.look, Look::Nut | Look::Symbol(_));
        assert!(built || row.look.base_scale() > 0.0);
        if let Look::Symbol(decal) = row.look {
            assert!(
                matches!(
                    decal,
                    ZoneDecal::SymbolArrow
                        | ZoneDecal::SymbolDanger
                        | ZoneDecal::SymbolStash
                        | ZoneDecal::SymbolAnomaly
                ),
                "no drawn outline marks an anomaly: {decal:?}"
            );
        }
    }
}

#[test]
// A saved prop is found by where it was baked: its own row while it still
// lies there, the row now lying there after a renumbering rebake, and none
// once no carryable row lies there.
fn a_saved_prop_resolves_by_its_baked_spot() {
    let table = [
        Row::new(Look::Prop(ZoneProp::Boot), 0.0, 0.0, 0.0, 0.0, 1.0),
        Row::new(Look::Prop(ZoneProp::GasMask), 10.0, 0.0, 0.0, 0.0, 1.0),
        Row::new(Look::Prop(ZoneProp::Sedan), 20.0, 0.0, 0.0, 0.0, 1.0),
        Row::new(Look::Prop(ZoneProp::CairnStone), 10.3, 0.0, 0.0, 0.0, 1.0),
    ];
    assert_eq!(resolve_in(&table, 1, Vec2::new(10.0, 0.0)), Some(1));
    // Saved as row 0 at the mask's spot: a rebake moved the mask to row 1.
    assert_eq!(resolve_in(&table, 0, Vec2::new(10.04, 0.0)), Some(1));
    assert_eq!(resolve_in(&table, 900, Vec2::new(0.2, 0.1)), Some(0));
    // Two within the slack: its own id wins, else the nearest.
    assert_eq!(resolve_in(&table, 3, Vec2::new(10.1, 0.0)), Some(3));
    assert_eq!(resolve_in(&table, 2, Vec2::new(10.25, 0.0)), Some(3));
    assert_eq!(
        resolve_in(&table, 2, Vec2::new(20.0, 0.0)),
        None,
        "a car stays put"
    );
    assert_eq!(resolve_in(&table, 0, Vec2::new(5.0, 5.0)), None, "gone");
    let stone = (0..row_count())
        .find(|&id| carryable(id).is_some())
        .expect("a carryable row");
    let spot = baked_spot(stone).expect("baked");
    assert_eq!(resolve_prop(stone, spot), Some(stone));
}

#[test]
// The hangar's loose props are carryable rows past every baked one: a save
// finds one by its id and spot, a wrong spot or an id past the table finds
// none, and a baked id still resolves as before.
fn a_hangar_prop_resolves_by_its_id_and_spot() {
    let first = LOOSE_FIRST;
    let spot = baked_spot(first).expect("the first loose prop");
    assert_eq!(resolve_prop(first, spot), Some(first));
    assert_eq!(resolve_prop(first, spot + Vec2::X * 0.4), Some(first));
    assert_eq!(resolve_prop(first, spot + Vec2::X * 3.0), None, "moved");
    assert_eq!(resolve_prop(u16::MAX, spot), None, "no such prop");
    assert_eq!(carryable(u16::MAX), None);
    let last = LOOSE_FIRST + u16::try_from(LOOSE_PROPS.len()).expect("few") - 1;
    assert!(carryable(last).is_some());
    assert!(carryable(last + 1).is_none(), "one past the table");
}

#[test]
// A hangar prop is put down and taken up through `PlacedProps` like a baked
// one, and a big one gets its pillars back wherever it lies.
fn a_hangar_prop_can_be_placed_and_a_big_one_is_solid() {
    use crate::zone::carry::{Placed, PlacedProps};
    let small = (LOOSE_FIRST..)
        .zip(LOOSE_PROPS)
        .find(|(id, _)| carryable(*id).is_some_and(|(_, weight)| weight == Weight::Small))
        .map(|(id, _)| id)
        .expect("a small loose prop");
    let big = (LOOSE_FIRST..)
        .zip(LOOSE_PROPS)
        .find(|(id, _)| carryable(*id).is_some_and(|(_, weight)| weight == Weight::Big))
        .map(|(id, _)| id)
        .expect("a big loose prop");
    let mut placed = PlacedProps::default();
    for row in [small, big] {
        assert!(placed.put(Placed {
            row,
            at: Vec2::new(5.0, 6.0),
            yaw: 0.5,
        }));
    }
    assert!(placed.contains(small) && placed.contains(big));
    assert!(
        row_pillars(small).is_none(),
        "a small one is stepped through"
    );
    assert!(row_pillars(big).is_some(), "a big one stands solid");
    assert!(placed.lift(big) && !placed.contains(big));
}
