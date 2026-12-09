//! What lies at a point of the Zone, for hover descriptions: sites and
//! landmarks, buildings, water and landforms, and the things described where
//! they stand. The stalker surveys the map as they travel; places further out
//! stay unexplored.

use std::collections::BTreeSet;

use bevy::prelude::*;
use gt_map::{MapSurvey, Survey};

use crate::player::Player;

use super::cordon;
use super::hydrology::{Water, Wetlands};
use super::rescue;
use super::sites::{self, Kind as SiteKind};
use super::terrain::{self, BASE, HALF_SIZE, Terrain};
use super::town;
use super::townsfolk::Role as TownsfolkRole;
use super::wildlife::Kind as CreatureKind;

/// A named place or thing the map can describe.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Place {
    Site(SiteKind),
    DerailedTrain,
    Hangar,
    /// The hangar's stash locker.
    Locker,
    Checkpoint,
    Yard,
    Town,
    Quarry,
    BaldHill,
    StagnantFlats,
    Swamp,
    Lake,
    Coast,
    Creature(CreatureKind),
    Vehicle,
    /// A UN soldier guarding a way through a cordon.
    Guard,
    /// The UN armored cars patrolling the Perimeter.
    Patrol,
    /// The Institute's tracked carrier, its official vehicle into the Zone.
    Carrier,
    /// An Institute helicopter flying over the Zone.
    Helicopter,
    /// The yard's rescue helicopter, and the pad it stands on.
    RescueHelicopter,
    Helipad,
    /// Harmont's street sweeper.
    Sweeper,
    /// A Harmont sedan in town traffic.
    Sedan,
    /// The ambulance between the Institute and the Borscht.
    Ambulance,
    /// Harmont's fire engine on the ring street.
    FireTruck,
    /// The black panel van between the Institute and the Borscht.
    PanelVan,
    /// The hole dug under the Perimeter, described only up close.
    CrawlHole,
    /// An automatic gun on top of the Perimeter wall.
    Turret,
    /// The Zone's ambient dressing: what was left there, and what it did.
    Dressing(super::dressing::Sight),
    /// A New Harmont townsperson walking the streets.
    Townsfolk(TownsfolkRole),
    Artifact(usize),
    /// An artifact lying in the Zone, by its `ARTIFACT_COPY` index.
    ZoneArtifact(usize),
    /// The Institute's hover platform.
    Galosh,
    /// Kirill Panov, the Institute's man on Chapter 1's run.
    Kirill,
    /// Tender, the lab assistant along for the ride.
    Tender,
    /// Arthur Burbridge, Red's companion on the last walk.
    Arthur,
    /// A pole of the Institute's marked road into the Zone.
    Marker,
}

/// Describes its entity where it stands, within an upright span of `height`
/// meters above its origin and `radius` meters around it.
#[derive(Component, Clone, Copy, Debug)]
pub struct Describe {
    pub place: Place,
    pub radius: f32,
    pub height: f32,
}

const HALL_HALF_EXTENTS: Vec2 = Vec2::new(19.0, 21.0);

/// Whether `at` lies in the hall's horizontal footprint on its levelled
/// pad, not whether the stalker is literally enclosed by its walls and roof.
/// The box includes some ground beyond the doorway and roof edge, and has
/// no height test. `place_at` names this ground the hall and the tooltip
/// reads that name. The cutaway (`base/cutaway.rs`) uses the same horizontal
/// bounds but also tests the camera's distance, a separate view question.
pub fn inside_hall(at: Vec2) -> bool {
    (at - Vec2::from(BASE)).abs().cmple(HALL_HALF_EXTENTS).all()
}

/// The hall's walls as the tactical view shows them, with the roof cut away.
const HALL_HEIGHT: f32 = 7.0;
const CHECKPOINT_RADIUS: f32 = 7.0;
const CHECKPOINT_HEIGHT: f32 = 9.0;
const CHECKPOINTS: [Vec2; 2] = [cordon::CHECKPOINT, cordon::PERIMETER_CHECKPOINT];

/// How far around them the stalker surveys the land, in meters.
pub const SURVEY_RANGE: f32 = 150.0;
pub const SURVEY_CELL: f32 = 32.0;
pub(super) const SURVEY_CELLS: usize = (2.0 * HALF_SIZE / SURVEY_CELL) as usize + 1;

/// The named place on the ground at `at`.
pub fn place_at(at: Vec2) -> Option<Place> {
    if inside_hall(at) {
        return Some(Place::Hangar);
    }
    if CHECKPOINTS
        .into_iter()
        .any(|checkpoint| at.distance(checkpoint) < CHECKPOINT_RADIUS)
    {
        return Some(Place::Checkpoint);
    }
    if let Some(place) = sites::place_at(at) {
        return Some(place);
    }
    if let Some(water) = Wetlands::at(at.x, at.y).water() {
        return Some(match water {
            Water::Lake => Place::Lake,
            Water::Swamp => Place::Swamp,
            Water::Coast => Place::Coast,
        });
    }
    if rescue::on_pad(at) {
        return Some(Place::Helipad);
    }
    if cordon::inside_yard(at) {
        return Some(Place::Yard);
    }
    if town::contains(at) {
        return Some(Place::Town);
    }
    landform(at)
}

fn landform(at: Vec2) -> Option<Place> {
    let quarry = (at - Vec2::from(terrain::QUARRY_CENTER)) / Vec2::from(terrain::QUARRY_RADII);
    if quarry.length() < 1.1 {
        Some(Place::Quarry)
    } else if at.distance(Vec2::from(terrain::BALD_CENTER)) < terrain::BALD_SIGMA * 2.0 {
        Some(Place::BaldHill)
    } else if terrain::marsh_distance(at.x, at.y) < 1.0 {
        Some(Place::StagnantFlats)
    } else {
        None
    }
}

/// The nearest building or site the ray enters within `reach`: distance along
/// the ray and the place.
pub fn structure_on_ray(terrain: &Terrain, ray: Ray3d, reach: f32) -> Option<(f32, Place)> {
    let checkpoints = CHECKPOINTS.map(|checkpoint| {
        (
            checkpoint,
            CHECKPOINT_RADIUS,
            CHECKPOINT_HEIGHT,
            Place::Checkpoint,
        )
    });
    let floor = Vec2::from(BASE)
        .extend(terrain.mesh_height_at(Vec2::from(BASE)))
        .xzy();
    let corner = HALL_HALF_EXTENTS.extend(0.0).xzy();
    let hall = enter_box(ray, floor - corner, floor + corner + Vec3::Y * HALL_HEIGHT)
        .map(|t| (t, Place::Hangar));
    sites::outlines()
        .chain(town::outlines())
        .chain(checkpoints)
        .filter_map(|(center, radius, height, place)| {
            let base = center.extend(terrain.mesh_height_at(center)).xzy();
            enter_cylinder(ray, base, radius, height).map(|t| (t, place))
        })
        .chain(hall)
        .filter(|&(t, _)| t < reach)
        .min_by(|a, b| a.0.total_cmp(&b.0))
}

/// Where the ray first enters an axis-aligned box (0 if it starts inside).
fn enter_box(ray: Ray3d, min: Vec3, max: Vec3) -> Option<f32> {
    let inverse = ray.direction.recip();
    let a = (min - ray.origin) * inverse;
    let b = (max - ray.origin) * inverse;
    let near = a.min(b).max_element().max(0.0);
    let far = a.max(b).min_element();
    (far >= near).then_some(near)
}

/// Where the ray first enters an upright cylinder standing on `base`.
fn enter_cylinder(ray: Ray3d, base: Vec3, radius: f32, height: f32) -> Option<f32> {
    let from = ray.origin - base;
    let toward = *ray.direction;
    let mut nearest = None::<f32>;
    let mut keep = |t: f32| {
        if t >= 0.0 && nearest.is_none_or(|best| t < best) {
            nearest = Some(t);
        }
    };
    let a = toward.xz().length_squared();
    if a > 1.0e-8 {
        let b = from.xz().dot(toward.xz());
        let c = from.xz().length_squared() - radius * radius;
        let disc = b * b - a * c;
        if disc >= 0.0 {
            let t = (-b - disc.sqrt()) / a;
            if (0.0..=height).contains(&(from.y + toward.y * t)) {
                keep(t);
            }
        }
    }
    if toward.y < 0.0 {
        let t = (height - from.y) / toward.y;
        if (from + toward * t).xz().length_squared() <= radius * radius {
            keep(t);
        }
    }
    nearest
}

/// The parts of the map the stalker has seen up close, on a coarse grid
/// (`gt_map`'s survey, which also paints the M map's fog from it). Harmont,
/// their home side of the Perimeter, is always known; only the Zone starts
/// unsurveyed.
pub type Explored = MapSurvey;

/// A new game's survey: Harmont alone.
pub(crate) fn new_survey() -> Explored {
    let mut survey = blank_survey();
    see_harmont(&mut survey);
    MapSurvey(survey)
}

/// The survey from its cells, row by row from the map's -X, -Z corner, as a
/// save holds them; `None` if they don't cover the grid.
pub(crate) fn survey_from_cells(seen: Vec<bool>) -> Option<Explored> {
    let mut survey = blank_survey().with_cells(seen)?;
    see_harmont(&mut survey);
    Some(MapSurvey(survey))
}

fn blank_survey() -> Survey {
    Survey::new([-HALF_SIZE; 2], SURVEY_CELL, SURVEY_CELLS).expect("the world's grid is usable")
}

/// Surveys every cell reaching onto Harmont, the column the Perimeter wall
/// stands in included, so saves from before Harmont was known load with it too.
fn see_harmont(survey: &mut Survey) {
    let first = ((cordon::PERIMETER_X + HALF_SIZE) / SURVEY_CELL).floor() as usize;
    for row in 0..SURVEY_CELLS {
        for column in first.min(SURVEY_CELLS)..SURVEY_CELLS {
            survey.reveal_cell(column, row);
        }
    }
}

/// How near the stalker comes to a site, from its edge, to know where it
/// lies; the map covers the place of every Zone site until then.
pub const SITE_REACH: f32 = 10.0;

/// The Zone's sites (by their index among the landmarks) the stalker has
/// come within [`SITE_REACH`] of: the map shows only these. Harmont's sites
/// and the hangar are known from the start and never listed.
#[derive(Resource, Clone, Debug, Default, PartialEq, Eq)]
pub struct SitesFound(pub BTreeSet<u8>);

impl SitesFound {
    /// Every Zone site in a surveyed cell: what a save from before this rule
    /// had on its map, since the survey was all it asked.
    pub fn surveyed(explored: &Explored) -> Self {
        Self(
            sites::zone_spots()
                .filter(|&(_, center, _)| explored.contains(center.to_array()))
                .map(|(index, ..)| index)
                .collect(),
        )
    }

    /// The Zone sites still covered on the map: index, middle, radius.
    pub fn covered(&self) -> impl Iterator<Item = (u8, Vec2, f32)> + '_ {
        sites::zone_spots().filter(|(index, ..)| !self.0.contains(index))
    }

    /// Notes every Zone site within reach of the stalker at `at`.
    pub fn reach(&mut self, at: Vec2) {
        for (index, center, radius) in sites::zone_spots() {
            if at.distance(center) - radius <= SITE_REACH {
                self.0.insert(index);
            }
        }
    }
}

pub(super) fn start_survey(mut commands: Commands) {
    commands.insert_resource(new_survey());
    commands.insert_resource(SitesFound::default());
}

pub(super) fn find_sites(players: Query<&Transform, With<Player>>, mut found: ResMut<SitesFound>) {
    let Ok(player) = players.single() else {
        return;
    };
    let at = player.translation.xz();
    let covered = found
        .covered()
        .any(|(_, center, radius)| at.distance(center) - radius <= SITE_REACH);
    if covered {
        found.reach(at);
    }
}

pub(super) fn survey_around_stalker(
    players: Query<&Transform, With<Player>>,
    mut explored: ResMut<Explored>,
    mut last: Local<Option<IVec2>>,
) {
    let Ok(player) = players.single() else {
        return;
    };
    let at = player.translation.xz();
    let cell = (at / SURVEY_CELL).floor().as_ivec2();
    if *last == Some(cell) && !explored.is_added() {
        return;
    }
    *last = Some(cell);
    explored.reveal_around(at.to_array(), SURVEY_RANGE);
}

#[cfg(test)]
mod tests {
    use super::super::hydrology::SWAMP;
    use super::super::sites::LANDMARKS;
    use super::*;

    /// A point `metres` from the edge of the first Zone site, on its -X side.
    fn beside_a_zone_site(metres: f32) -> (u8, Vec2) {
        let (index, center, radius) = sites::zone_spots().next().expect("a Zone site");
        (index, center - Vec2::X * (radius + metres))
    }

    #[test]
    // map-site-tests: nine metres from a site's edge shows it, eleven does not.
    fn a_zone_site_shows_within_ten_metres_of_its_edge() {
        let (index, near) = beside_a_zone_site(9.0);
        let mut found = SitesFound::default();
        found.reach(near);
        assert!(found.0.contains(&index));
        let (index, far) = beside_a_zone_site(11.0);
        let mut found = SitesFound::default();
        found.reach(far);
        assert!(!found.0.contains(&index));
    }

    #[test]
    // map-site-tests: Harmont's sites and the hangar are never covered.
    fn harmont_and_the_hangar_are_never_covered() {
        let covered = SitesFound::default().covered().count();
        assert!(covered > 0 && covered < 32, "only the Zone's sites");
        assert!(
            sites::zone_spots().all(|(_, center, _)| cordon::in_zone(center)),
            "Harmont sites are left out"
        );
        assert!(
            sites::zone_spots().all(|(_, center, _)| center.distance(Vec2::from(BASE)) > 100.0),
            "the hangar is not one"
        );
    }

    #[test]
    // map-site-tests: a save from before the rule shows the sites it surveyed.
    fn an_old_save_shows_the_sites_in_its_surveyed_cells() {
        let (index, center, _) = sites::zone_spots().next().expect("a Zone site");
        let mut explored = new_survey();
        assert!(!SitesFound::surveyed(&explored).0.contains(&index));
        explored.reveal_around(center.to_array(), SURVEY_RANGE);
        assert!(SitesFound::surveyed(&explored).0.contains(&index));
    }

    #[test]
    fn the_hall_footprint_names_the_inside_and_nothing_beyond_it() {
        assert!(inside_hall(Vec2::from(BASE)));
        assert!(
            inside_hall(Vec2::from(terrain::SPAWN)),
            "the run starts inside"
        );
        for (edge, outward) in [
            (Vec2::new(821.0, -113.0), Vec2::NEG_X),
            (Vec2::new(859.0, -113.0), Vec2::X),
            (Vec2::new(840.0, -134.0), Vec2::NEG_Y),
            (Vec2::new(840.0, -92.0), Vec2::Y),
        ] {
            assert!(inside_hall(edge), "the boundary {edge} is included");
            assert_eq!(place_at(edge), Some(Place::Hangar));
            let outside = edge + outward * 0.1;
            assert!(!inside_hall(outside), "{outside} is beyond the footprint");
            assert_ne!(place_at(outside), Some(Place::Hangar));
        }
    }

    #[test]
    fn ground_points_name_the_hangar_water_and_sites() {
        assert_eq!(place_at(Vec2::from(BASE)), Some(Place::Hangar));
        let swamp = (-20..20)
            .map(|x| SWAMP + Vec2::new(x as f32 * 6.0, 0.0))
            .find_map(place_at);
        assert_eq!(swamp, Some(Place::Swamp));
        let site = LANDMARKS[0];
        assert!(matches!(place_at(site.center), Some(Place::Site(_))));
        assert_eq!(
            place_at(Vec2::from(terrain::BALD_CENTER)),
            Some(Place::BaldHill)
        );
    }

    #[test]
    fn a_ray_from_above_enters_the_site_below_it() {
        let terrain = Terrain::new();
        let site = LANDMARKS[0].center;
        let ray = Ray3d::new(site.extend(300.0).xzy(), Dir3::NEG_Y);
        let (distance, place) = structure_on_ray(&terrain, ray, 1.0e4).expect("site hit");
        assert!(matches!(place, Place::Site(_)));
        assert!(distance < 300.0 - terrain.mesh_height_at(site));
        assert_eq!(structure_on_ray(&terrain, ray, 10.0), None);
    }

    #[test]
    fn harmont_starts_surveyed_and_the_zone_hidden() {
        let behind_the_hangar = Vec2::new(1500.0, -900.0);
        let over_the_perimeter = Vec2::new(cordon::PERIMETER_X - 40.0, -113.0);
        for explored in [
            new_survey(),
            survey_from_cells(vec![false; SURVEY_CELLS * SURVEY_CELLS]).expect("a survey"),
        ] {
            assert!(explored.contains(behind_the_hangar.to_array()));
            assert!(explored.contains([cordon::PERIMETER_X + 1.0, 600.0]));
            assert!(!explored.contains(over_the_perimeter.to_array()));
            assert!(!explored.contains(SWAMP.to_array()));
        }
    }

    #[test]
    fn the_stalker_surveys_only_the_land_around_them() {
        let mut explored = new_survey();
        let start = Vec2::from(terrain::SPAWN);
        explored.reveal_around(start.to_array(), SURVEY_RANGE);
        assert!(explored.contains(Vec2::from(BASE).to_array()));
        // Toward the Zone: Harmont, behind the stalker, is known anyway.
        assert!(explored.contains((start - Vec2::new(SURVEY_RANGE * 0.8, 0.0)).to_array()));
        assert!(!explored.contains((start - Vec2::new(SURVEY_RANGE * 1.5, 0.0)).to_array()));
        assert!(!explored.contains(SWAMP.to_array()));
    }

    /// The survey's own loop before it moved to `gt_map`, kept to compare with.
    fn old_survey(seen: &mut [bool], at: Vec2) {
        let cell = |at: Vec2| {
            let cell = ((at + HALF_SIZE) / SURVEY_CELL).floor();
            (cell.min_element() >= 0.0 && cell.max_element() < SURVEY_CELLS as f32)
                .then(|| cell.y as usize * SURVEY_CELLS + cell.x as usize)
        };
        let reach = (SURVEY_RANGE / SURVEY_CELL).ceil() as i32;
        let center = ((at + HALF_SIZE) / SURVEY_CELL).floor().as_ivec2();
        for z in -reach..=reach {
            for x in -reach..=reach {
                let middle = (center + IVec2::new(x, z)).as_vec2() * SURVEY_CELL
                    + SURVEY_CELL * 0.5
                    - HALF_SIZE;
                if middle.distance(at) <= SURVEY_RANGE
                    && let Some(index) = cell(middle)
                {
                    seen[index] = true;
                }
            }
        }
    }

    #[test]
    fn reveal_around_marks_what_the_old_survey_marked() {
        // A 20 x 20 grid over +-1800 m (off the survey too) and 40 points on
        // cell edges and corners.
        let grid = (0..400).map(|i| {
            Vec2::new((i % 20) as f32, (i / 20) as f32) / 19.0 * 3600.0 - Vec2::splat(1800.0)
        });
        let edges = (0..40).map(|i| {
            let corner = Vec2::new((i * 3) as f32, (i * 5 % 109) as f32) * SURVEY_CELL
                - Vec2::splat(HALF_SIZE);
            // Every other point half a cell along, on an edge and not a corner.
            corner + Vec2::X * (i % 2) as f32 * SURVEY_CELL * 0.5
        });
        for at in grid.chain(edges) {
            let mut old = vec![false; SURVEY_CELLS * SURVEY_CELLS];
            old_survey(&mut old, at);
            let mut survey = blank_survey();
            survey.reveal_around(at.to_array(), SURVEY_RANGE);
            assert!(survey.cells().eq(old), "around {at}");
        }
    }
}
