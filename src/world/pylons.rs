//! The planned high-voltage line across the Zone: a straight run of towers
//! about 250 m apart from where Harmont's grid crosses the Perimeter wall to
//! an abandoned substation (`landmark-substation`). This file is the one
//! place the alignment lives. The anomaly scatter's burning fluff
//! (`zone::bake`) and DressingLab (`alignments.json`, `world::dump`) both
//! read it, and the towers (design 8 of the anomaly series) will stand on
//! it, so moving it means re-baking both.
//!
//! Test-only until design 8 spawns the towers: nothing reads it at runtime.

use bevy::prelude::*;

use super::cordon::PERIMETER_X;
use super::dump::Ground;
use super::map::map;
use super::sites::{self, Kind};
use super::terrain::Terrain;

/// A straight power line: where it crosses into the Zone, the substation it
/// ends at, and its towers' spacing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PylonLine {
    /// Where it crosses the Perimeter wall, square to it (the shortest
    /// crossing of the guarded strip).
    pub wall: Vec2,
    /// The middle of the abandoned substation it feeds.
    pub substation: Vec2,
    /// Between towers along it, in meters.
    pub spacing: f32,
}

/// Between towers along the line, in meters.
const SPACING: f32 = 250.0;

/// Frozen on 2026-12-01 from `PylonLine::choose` (test
/// `the_frozen_line_is_the_rule_s_choice`): the line to the northern
/// abandoned substation, by the locomotive (1193 m, four towers), stands
/// every tower on open ground; the southern one's (935 m) puts one on a road
/// or by a site. Both cross no site but their own substation's footprint.
pub(crate) const PYLON_LINE: PylonLine = PylonLine::to(map(910.5, 145.5));

impl PylonLine {
    /// The line square to the wall into `substation`.
    const fn to(substation: Vec2) -> Self {
        Self {
            wall: Vec2::new(PERIMETER_X, substation.y),
            substation,
            spacing: SPACING,
        }
    }

    pub(crate) fn length(&self) -> f32 {
        self.wall.distance(self.substation)
    }

    /// How far `at` lies from the line, in meters.
    pub(crate) fn distance(&self, at: Vec2) -> f32 {
        super::dump::polyline_distance(&[self.wall, self.substation], at)
    }

    /// The towers' nominal stations: one every `spacing` meters from the
    /// wall, short of the substation. Design 8 moves a tower off ground it
    /// cannot stand on; the line itself does not move.
    pub(crate) fn towers(&self) -> Vec<Vec2> {
        let heading = (self.substation - self.wall).normalize();
        (1..)
            .map(|k| k as f32 * self.spacing)
            .take_while(|&station| station < self.length())
            .map(|station| self.wall + heading * station)
            .collect()
    }
}

/// Clearance a tower keeps from a site's footprint, in meters.
const TOWER_CLEARANCE: f32 = 10.0;
/// Steps along the line when measuring how much of it crosses sites.
const SPAN_STEP: f32 = 5.0;

/// What a line costs: towers on ground they cannot stand on (water, a road,
/// near a site), then steps of cable over sites; the longer line wins a tie,
/// crossing more of the Zone.
fn cost(line: &PylonLine, terrain: &Terrain) -> (usize, usize, i32) {
    let blocked = line
        .towers()
        .into_iter()
        .filter(|&tower| {
            let ground = Ground::at(terrain, tower);
            ground.water_depth > 0.0
                || ground.road_mask > 0.0
                || sites::clear_footprint(tower, TOWER_CLEARANCE)
        })
        .count();
    let steps = (line.length() / SPAN_STEP) as usize;
    let over_sites = (0..steps)
        .map(|i| line.wall.lerp(line.substation, i as f32 / steps as f32))
        .filter(|&at| sites::clear_footprint(at, 0.0))
        .count();
    (blocked, over_sites, -(line.length() as i32))
}

/// The lines into the Zone's abandoned substations, one each.
fn lines() -> impl Iterator<Item = PylonLine> {
    sites::zone_sites()
        .filter(|(kind, ..)| *kind == Kind::AbandonedSubstation)
        .map(|(_, center, _)| PylonLine::to(center))
}

impl PylonLine {
    /// The rule `PYLON_LINE` was frozen from: of the lines into the Zone's
    /// abandoned substations, the cheapest by `cost`. The bakes assert the
    /// frozen line is still its choice before they read it.
    pub(crate) fn choose(terrain: &Terrain) -> Self {
        lines()
            .min_by_key(|line| cost(line, terrain))
            .expect("the Zone has an abandoned substation")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_frozen_line_is_the_rule_s_choice() {
        let terrain = Terrain::new();
        for line in lines() {
            println!("{:?}: cost {:?}", line.substation, cost(&line, &terrain));
        }
        assert_eq!(PylonLine::choose(&terrain), PYLON_LINE);
    }

    #[test]
    fn the_line_crosses_the_zone_from_the_wall_to_its_substation() {
        assert_eq!(PYLON_LINE.wall.x, PERIMETER_X);
        assert!(crate::world::in_zone(PYLON_LINE.substation));
        let towers = PYLON_LINE.towers();
        assert!(towers.len() >= 3, "{} towers", towers.len());
        for pair in towers.windows(2) {
            assert!((pair[0].distance(pair[1]) - SPACING).abs() < 0.01);
        }
        for tower in towers {
            assert!(crate::world::in_zone(tower) && PYLON_LINE.distance(tower) < 0.01);
        }
    }
}
