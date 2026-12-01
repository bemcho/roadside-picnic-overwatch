//! The walk's legs: Arthur waiting at the Borscht's door, the eight stages of
//! the outline, and done. A leg opens on what Red has done (`next_leg`, a pure
//! rule): most on how far along the Chapter 4 track Red has come.

use bevy::prelude::*;

use crate::world::{borscht, chapter_four_track, golden_sphere_spot};

/// Where Chapter 4 stands. `Leg as usize` indexes the text arrays.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub(crate) enum Leg {
    /// Arthur waits at the Borscht's door; the chapter has not begun.
    #[default]
    Waiting,
    /// The briefing at the door.
    Staging,
    /// Through the illegal breach in the Perimeter.
    Breach,
    /// The dead suburbs.
    Suburbs,
    /// Over the railway embankment.
    Embankment,
    /// Along the marsh.
    Marsh,
    /// Through the pass on the ridge.
    Ridge,
    /// The quarry's rim, where the grinder waits.
    Rim,
    /// Down to the Sphere.
    Sphere,
    Done,
}

/// Chapter 4's progress: its leg, when it was reached, and the leg whose
/// start `enter_leg` has acted on.
#[derive(Resource, Default, Debug)]
pub(crate) struct Walk {
    pub leg: Leg,
    pub(super) since: f32,
    pub(super) entered: Option<Leg>,
}

impl Walk {
    /// A walk not yet begun: Arthur waits at the door.
    pub(crate) fn starting() -> Self {
        Self::default()
    }

    /// A finished walk, as a save restores it: no epilogue left to show.
    pub(crate) fn finished() -> Self {
        Self {
            leg: Leg::Done,
            since: f32::NEG_INFINITY,
            entered: Some(Leg::Done),
        }
    }

    /// When the leg was reached, in elapsed seconds.
    pub(crate) fn since(&self) -> f32 {
        self.since
    }

    /// From the briefing to the Sphere.
    pub(crate) fn under_way(&self) -> bool {
        (Leg::Staging..=Leg::Sphere).contains(&self.leg)
    }

    /// From the briefing to the rim: while Arthur walks behind Red. Down to
    /// the Sphere he is gone.
    pub(crate) fn followed(&self) -> bool {
        (Leg::Staging..=Leg::Rim).contains(&self.leg)
    }
}

/// What Red has done, as the leg rule sees it.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct WalkFacts {
    pub red: Vec2,
    pub arthur: Option<Vec2>,
    pub chapter_one_done: bool,
    /// The leg's cut scene has played out.
    pub scene_over: bool,
}

/// How near the door counts as at it, in meters.
const AT_DOOR: f32 = 3.0;
/// How near the Sphere's pool ends the walk, in meters.
const AT_SPHERE: f32 = 6.0;
/// Farther than this off the track, Red is on no leg's way, in meters.
const OFF_TRACK: f32 = 40.0;
/// Where the door is: meters out of the Borscht's middle toward its
/// junction, 4 m into the street from the door lamp (`borscht.rs`, 12 m).
const DOOR_OUT: f32 = 16.0;
/// The route metres along the track past which each leg opens; the rim's
/// 20 m short of the quarry, where the track ends (2391 m).
const GATES: [(Leg, Leg, f32); 5] = [
    (Leg::Breach, Leg::Suburbs, 586.0),
    (Leg::Suburbs, Leg::Embankment, 1250.0),
    (Leg::Embankment, Leg::Marsh, 1500.0),
    (Leg::Marsh, Leg::Ridge, 1770.0),
    (Leg::Ridge, Leg::Rim, 2371.0),
];

/// The hour each leg sets the clock to on entering: the night wears on
/// between legs, and stands still within one.
pub(crate) fn hour(leg: Leg) -> Option<f32> {
    match leg {
        Leg::Staging => Some(23.0),
        Leg::Breach => Some(23.5),
        Leg::Suburbs => Some(1.0),
        Leg::Embankment => Some(3.5),
        Leg::Marsh => Some(4.5),
        Leg::Ridge => Some(8.0),
        Leg::Rim => Some(11.0),
        _ => None,
    }
}

/// The ground in the street before the Borscht's door, where Arthur waits.
pub(crate) fn borscht_door() -> Vec2 {
    let (middle, junction) = borscht();
    middle + (junction - middle).normalize_or(Vec2::Y) * DOOR_OUT
}

/// How far along the Chapter 4 track the nearest point to `at` lies, in
/// meters; `None` when `at` is off the track.
pub(crate) fn route_metres(at: Vec2) -> Option<f32> {
    let mut walked = 0.0;
    let mut best: Option<(f32, f32)> = None;
    for pair in chapter_four_track().windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let length = a.distance(b);
        let along = ((at - a).dot(b - a) / (length * length)).clamp(0.0, 1.0);
        let off = at.distance(a.lerp(b, along));
        if best.is_none_or(|(nearest, _)| off < nearest) {
            best = Some((off, walked + along * length));
        }
        walked += length;
    }
    best.filter(|&(off, _)| off < OFF_TRACK)
        .map(|(_, metres)| metres)
}

/// The leg the walk moves on to, if any.
pub(crate) fn next_leg(leg: Leg, facts: &WalkFacts) -> Option<Leg> {
    let past = |metres: f32| route_metres(facts.red).is_some_and(|walked| walked > metres);
    match leg {
        Leg::Waiting if facts.chapter_one_done && facts.red.distance(borscht_door()) < AT_DOOR => {
            Some(Leg::Staging)
        }
        Leg::Staging if facts.scene_over => Some(Leg::Breach),
        // The sacrifice's scene is over once the grinder has Arthur.
        Leg::Rim if facts.scene_over && facts.arthur.is_none() => Some(Leg::Sphere),
        Leg::Sphere if facts.red.distance(golden_sphere_spot()) < AT_SPHERE => Some(Leg::Done),
        _ => GATES
            .iter()
            .find(|&&(from, _, metres)| from == leg && past(metres))
            .map(|&(_, to, _)| to),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The point `metres` along the Chapter 4 track.
    fn along(metres: f32) -> Vec2 {
        let mut left = metres;
        for pair in chapter_four_track().windows(2) {
            let length = pair[0].distance(pair[1]);
            if left <= length {
                return pair[0].lerp(pair[1], left / length);
            }
            left -= length;
        }
        *chapter_four_track().last().expect("a track")
    }

    fn facts(red: Vec2) -> WalkFacts {
        WalkFacts {
            red,
            chapter_one_done: true,
            ..default()
        }
    }

    #[test]
    fn the_walk_waits_until_chapter_one_is_done() {
        let at_door = facts(borscht_door());
        let not_yet = WalkFacts {
            chapter_one_done: false,
            ..at_door
        };
        assert_eq!(next_leg(Leg::Waiting, &not_yet), None);
        assert_eq!(next_leg(Leg::Waiting, &at_door), Some(Leg::Staging));
        let across_the_street = facts(borscht_door() + Vec2::X * 5.0);
        assert_eq!(next_leg(Leg::Waiting, &across_the_street), None);
    }

    #[test]
    fn the_briefing_opens_the_breach_once_its_scene_is_over() {
        let mut briefed = facts(borscht_door());
        assert_eq!(next_leg(Leg::Staging, &briefed), None);
        briefed.scene_over = true;
        assert_eq!(next_leg(Leg::Staging, &briefed), Some(Leg::Breach));
    }

    #[test]
    fn each_leg_opens_past_its_route_metres() {
        for (leg, next, metres) in GATES {
            let short = facts(along(metres - 10.0));
            assert_eq!(
                next_leg(leg, &short),
                None,
                "{leg:?} at {} m",
                metres - 10.0
            );
            let past = facts(along(metres + 1.0));
            assert_eq!(
                next_leg(leg, &past),
                Some(next),
                "{leg:?} at {} m",
                metres + 1.0
            );
            let wide = facts(along(metres + 1.0) + Vec2::new(60.0, 60.0));
            assert_eq!(next_leg(leg, &wide), None, "{leg:?} off the track");
        }
        assert_eq!(
            route_metres(*chapter_four_track().last().expect("a track")).map(f32::round),
            Some(2391.0),
            "the track ends at the quarry, 2391 m on"
        );
    }

    #[test]
    fn the_rim_opens_the_way_down_once_the_sacrifice_is_over() {
        let mut rim = facts(along(2391.0));
        rim.arthur = Some(along(2381.0));
        assert_eq!(next_leg(Leg::Rim, &rim), None);
        // No scene yet (Red is short of the grinder): the rim holds.
        rim.scene_over = true;
        assert_eq!(next_leg(Leg::Rim, &rim), None);
        rim.arthur = None;
        assert_eq!(next_leg(Leg::Rim, &rim), Some(Leg::Sphere));
    }

    #[test]
    fn the_sphere_ends_the_walk_within_6_m() {
        let pool = golden_sphere_spot();
        assert_eq!(next_leg(Leg::Sphere, &facts(pool + Vec2::X * 7.0)), None);
        assert_eq!(
            next_leg(Leg::Sphere, &facts(pool + Vec2::X * 5.0)),
            Some(Leg::Done)
        );
        assert_eq!(next_leg(Leg::Done, &facts(pool)), None);
    }

    #[test]
    fn the_walk_is_under_way_from_the_briefing_to_the_sphere() {
        let walk = |leg| Walk { leg, ..default() };
        assert!(!walk(Leg::Waiting).under_way());
        assert!(walk(Leg::Staging).under_way());
        assert!(walk(Leg::Sphere).under_way());
        assert!(!walk(Leg::Done).under_way());
        assert!(!Walk::finished().under_way());
    }
}
