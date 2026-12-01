//! The story's dump (see `crate::dump`), for DressingLab: both chapters'
//! complete routes, leg by leg, as the game lays them. The vehicle routes
//! (`routes.json`) hold neither: Chapter 1 flies the galosh along the marked
//! road and then walks, Chapter 4 walks from the Borscht to the Sphere.

use std::fmt::Write as _;
use std::fs;

use bevy::prelude::*;

use crate::dump::{out_dir, source};
use crate::world::{
    chapter_four_track, chapter_one_road, crater_ramp, golden_sphere_spot, in_zone, quarry_ramp,
};
use crate::zone::garage;
use crate::zone::markers::{MARKERS, marked_road, marker};

use super::expedition::borscht_door;

/// One stretch of a chapter, travelled one way.
struct Leg {
    name: &'static str,
    /// How it is travelled: `galosh`, or `foot`.
    mode: &'static str,
    /// Along the Institute's marked road.
    marked: bool,
    points: Vec<Vec2>,
}

/// A chapter's whole way, its legs end to start.
struct StoryRoute {
    name: &'static str,
    chapter: u8,
    legs: Vec<Leg>,
}

/// `points` up to the point of them nearest `at`, then `at` itself.
fn up_to(points: &[Vec2], at: Vec2) -> Vec<Vec2> {
    let nearest = |pair: &[Vec2]| {
        let (a, b) = (pair[0], pair[1]);
        let t = ((at - a).dot(b - a) / (b - a).length_squared().max(f32::EPSILON)).clamp(0.0, 1.0);
        at.distance(a.lerp(b, t))
    };
    let leg = points
        .windows(2)
        .enumerate()
        .min_by(|(_, a), (_, b)| nearest(a).total_cmp(&nearest(b)))
        .map_or(0, |(i, _)| i);
    points[..=leg].iter().copied().chain([at]).collect()
}

/// `points` split where they cross into the Zone: up to and including the
/// first point on the Perimeter, and from it on.
fn split_at_perimeter(points: &[Vec2]) -> (Vec<Vec2>, Vec<Vec2>) {
    let crossing = points
        .iter()
        .position(|&at| in_zone(at - Vec2::X))
        .expect("the route crosses into the Zone");
    (points[..=crossing].to_vec(), points[crossing..].to_vec())
}

/// Chapter 1: the galosh out of the yard and through the Institute gate,
/// marker to marker along the highway, then unmarked from the 27th marker
/// toward the Garage's landing (where the barring bald lies), and on foot to
/// the full empty.
fn chapter_one() -> StoryRoute {
    let road = chapter_one_road();
    let marked = marked_road();
    let gate = road
        .iter()
        .position(|&at| at == marked[0])
        .expect("the marked road is the chapter's road");
    let (last_marker, _) = marker(MARKERS);
    let landing = garage::landing();
    StoryRoute {
        name: "chapter_one",
        chapter: 1,
        legs: vec![
            Leg {
                name: "harmont",
                mode: "galosh",
                marked: false,
                points: road[..=gate].to_vec(),
            },
            Leg {
                name: "marked",
                mode: "galosh",
                marked: true,
                points: up_to(&marked, last_marker),
            },
            Leg {
                name: "unmarked",
                mode: "galosh",
                marked: false,
                points: vec![last_marker, landing],
            },
            Leg {
                name: "garage",
                mode: "foot",
                marked: false,
                points: vec![landing, garage::full_empty().xz()],
            },
        ],
    }
}

/// Chapter 4: from the Borscht's door to the crawl hole under the walled-up
/// breach, along the track through the suburbs, over the embankment, along
/// the marsh and through the pass to the quarry, down its haul road, and
/// down the crater's to the Sphere.
fn chapter_four() -> StoryRoute {
    let track: Vec<_> = [borscht_door()]
        .into_iter()
        .chain(chapter_four_track().iter().copied())
        .collect();
    let (harmont, zone) = split_at_perimeter(&track);
    let quarry = quarry_ramp();
    let mut crater = crater_ramp();
    crater.push(golden_sphere_spot());
    let foot = |name, points| Leg {
        name,
        mode: "foot",
        marked: false,
        points,
    };
    StoryRoute {
        name: "chapter_four",
        chapter: 4,
        legs: vec![
            foot("harmont", harmont),
            foot("zone_track", zone),
            foot("quarry_ramp", quarry),
            foot("crater_ramp", crater),
        ],
    }
}

fn story_routes() -> Vec<StoryRoute> {
    vec![chapter_one(), chapter_four()]
}

/// The routes as JSON, each leg's points `[x, z]` in world meters, in the
/// direction travelled.
fn story_routes_json(routes: &[StoryRoute]) -> String {
    let xz = |p: &Vec2| format!("[{:.3}, {:.3}]", p.x, p.y);
    let mut out = format!("{{\n  \"source\": \"{}\",\n  \"routes\": [\n", source());
    for (i, route) in routes.iter().enumerate() {
        let legs: Vec<_> = route
            .legs
            .iter()
            .map(|leg| {
                format!(
                    "        {{\"leg\": \"{}\", \"mode\": \"{}\", \"marked\": {}, \"points\": [{}]}}",
                    leg.name,
                    leg.mode,
                    leg.marked,
                    leg.points.iter().map(xz).collect::<Vec<_>>().join(", ")
                )
            })
            .collect();
        let _ = write!(
            out,
            "    {{\n      \"name\": \"{}\",\n      \"chapter\": {},\n      \"legs\": [\n{}\n      ]\n    }}{}\n",
            route.name,
            route.chapter,
            legs.join(",\n"),
            if i + 1 < routes.len() { "," } else { "" },
        );
    }
    out.push_str("  ]\n}\n");
    out
}

/// `story_routes.json`: both chapters' complete routes.
#[test]
#[ignore = "writes a world dump for the offline analysis tools"]
fn dump_story_routes() {
    let routes = story_routes();
    let path = out_dir().join("story_routes.json");
    fs::write(&path, story_routes_json(&routes)).expect("write story_routes.json");
    println!("wrote {} story routes to {}", routes.len(), path.display());
}

#[test]
fn each_chapter_runs_unbroken_from_its_start_to_its_goal() {
    use crate::world::{golden_sphere_spot, in_zone};
    use crate::zone::garage;

    let routes = story_routes();
    let names: Vec<_> = routes.iter().map(|route| route.name).collect();
    assert_eq!(names, ["chapter_one", "chapter_four"]);
    for route in &routes {
        for pair in route.legs.windows(2) {
            let (end, start) = (pair[0].points.last(), pair[1].points.first());
            assert_eq!(
                end, start,
                "{}: {} -> {}",
                route.name, pair[0].name, pair[1].name
            );
        }
        for leg in &route.legs {
            assert!(leg.points.len() >= 2, "{}: {}", route.name, leg.name);
        }
        // Each starts in Harmont and crosses into the Zone.
        let first = route.legs[0].points[0];
        assert!(!in_zone(first), "{}", route.name);
        assert!(route.legs[1].points.iter().skip(1).all(|&at| in_zone(at)));
    }
    let goal = |route: &StoryRoute| {
        *route
            .legs
            .last()
            .and_then(|leg| leg.points.last())
            .expect("a goal")
    };
    assert_eq!(goal(&routes[0]), garage::full_empty().xz());
    assert_eq!(goal(&routes[1]), golden_sphere_spot());
    // Chapter 1's marked leg ends at the 27th marker; the unmarked one starts there.
    let marked = &routes[0].legs[1];
    assert!(marked.marked && !routes[0].legs[2].marked);
    let (last, _) = crate::zone::markers::marker(crate::zone::markers::MARKERS);
    assert!(marked.points.last().expect("a marked end").distance(last) < 1e-3);
}

#[test]
fn the_story_routes_json_names_every_leg() {
    let routes = story_routes();
    let json = story_routes_json(&routes);
    for route in &routes {
        assert!(json.contains(&format!("\"name\": \"{}\"", route.name)));
        for leg in &route.legs {
            assert!(
                json.contains(&format!("\"leg\": \"{}\"", leg.name)),
                "{}",
                leg.name
            );
        }
    }
    assert!(json.contains("\"mode\": \"galosh\""));
    assert!(json.contains("\"mode\": \"foot\""));
}
