//! The routes dump (see `crate::dump`): every route a vehicle drives as the
//! game builds it, with its movers' footprints from their own constants.

use std::fs;

use crate::dump::{Mover, Route, out_dir, routes_json};
use crate::world::{Terrain, crater_ramp, quarry_ramp};

use super::{CAR, carrier, patrol, traffic};

/// The haul ramps the car climbs on click orders: their centerlines.
fn ramps() -> Vec<Route> {
    [
        ("quarry_ramp", quarry_ramp()),
        ("golden_crater_ramp", crater_ramp()),
    ]
    .into_iter()
    .map(|(name, points)| Route {
        name,
        closed: false,
        movers: vec![Mover {
            name: "car",
            half_size: CAR.half_size,
        }],
        lane_offset: 0.0,
        waypoints: points.clone(),
        points,
    })
    .collect()
}

fn routes() -> Vec<Route> {
    let mut routes = ramps();
    routes.extend(carrier::dumped_routes());
    routes.extend(traffic::dumped_routes());
    routes.extend(patrol::dumped_routes());
    routes
}

/// `routes.json`: each route's movers and the path they drive.
#[test]
#[ignore = "writes a world dump for the offline analysis tools"]
fn dump_routes() {
    let terrain = Terrain::new();
    let routes = routes();
    let path = out_dir().join("routes.json");
    let json = routes_json(&routes, |at| terrain.height_at(at.x, at.y));
    fs::write(&path, json).expect("write routes.json");
    println!("wrote {} routes to {}", routes.len(), path.display());
}

#[test]
fn every_route_has_a_path_and_a_mover() {
    let routes = routes();
    for name in [
        "quarry_ramp",
        "golden_crater_ramp",
        "expedition_out",
        "patrol",
    ] {
        assert!(routes.iter().any(|route| route.name == name), "{name}");
    }
    for route in &routes {
        assert!(route.points.len() >= 2, "{}", route.name);
        assert!(!route.movers.is_empty(), "{}", route.name);
    }
    // The car's footprint is its own constant, not a copy.
    let ramp = &routes[0];
    assert_eq!(ramp.movers[0].half_size, super::HALF_EXTENTS);
}
