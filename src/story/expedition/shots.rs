//! Chapter 4's cut scenes, shot by shot: the briefing at the Borscht's door,
//! the dawn card on the marsh, the sacrifice at the quarry's rim and Red's
//! words before the Sphere. The sacrifice is shown, never explained: Arthur
//! shouts and runs, the camera loses him to black as he reaches the grinder,
//! and holds on Red.

use bevy::prelude::*;

use super::Leg;
use super::arthur::PANIC_SPEED;
use crate::story::cutscene::{Mark, Shot};
use crate::ui::text;

/// Who is where as a scene begins, and the spots it looks at.
pub(in crate::story) struct WalkCast {
    pub red: (Entity, Vec3),
    /// Arthur, until the grinder has him.
    pub arthur: Option<(Entity, Vec3)>,
    /// The ramp grinder at the quarry's way down, on the ground.
    pub grinder: Vec3,
    pub sphere: Vec3,
}

const UP: Vec3 = Vec3::Y;
/// The sacrifice's shout over his first strides, and the grinder held in
/// view as he reaches it, in seconds.
const SHOUT: f32 = 2.5;
const LAST_STRIDES: f32 = 1.5;

/// The ground-level unit direction from `from` toward `to`, and its left.
fn heading(from: Vec3, to: Vec3) -> (Vec3, Vec3) {
    let ahead = (to - from).xz().normalize_or(Vec2::X);
    (ahead.extend(0.0).xzy(), ahead.perp().extend(0.0).xzy())
}

/// The cut scene a leg opens with, if any. The Rim's plays not on arriving
/// but once Red nears the grinder (`cue_sacrifice`).
pub(in crate::story) fn scene(leg: Leg, cast: &WalkCast) -> Vec<Shot> {
    match leg {
        Leg::Staging => the_briefing(cast),
        Leg::Marsh => vec![Shot::card(3.5, text::DAWN, cast.red.1)],
        Leg::Rim => the_sacrifice(cast),
        Leg::Done => the_last_words(cast),
        _ => Vec::new(),
    }
}

/// At the Borscht's door: the two of them, then over them toward the Zone.
fn the_briefing(cast: &WalkCast) -> Vec<Shot> {
    let (red, at) = cast.red;
    let him = cast.arthur.map_or(at, |(_, there)| there);
    let middle = at.midpoint(him);
    let (across, side) = heading(at, him);
    vec![
        Shot::moving(
            6.0,
            [
                Mark::at(middle + side * 4.0 - across * 0.5 + UP * 1.9),
                Mark::at(middle + side * 3.2 + UP * 1.7),
            ],
            [Mark::at(middle + UP * 1.5); 2],
        )
        .saying(text::CHAPTER_FOUR_LINES[Leg::Staging as usize]),
        Shot::moving(
            4.0,
            [
                Mark::on(red, -side * 3.0 + UP * 3.0),
                Mark::on(red, -side * 5.0 + UP * 9.0),
            ],
            // West, over the town, to the Perimeter and the Zone past it.
            [Mark::at(at - Vec3::X * 80.0 + UP * 4.0); 2],
        ),
    ]
}

/// Arthur sees the Sphere, shouts and runs for it down the ramp; the
/// camera holds on the grinder as he reaches it, cuts to black, and finds
/// Red standing where he stopped.
fn the_sacrifice(cast: &WalkCast) -> Vec<Shot> {
    let Some((arthur, at)) = cast.arthur else {
        return Vec::new();
    };
    let (red, red_at) = cast.red;
    let grinder = cast.grinder;
    let (down, side) = heading(at, grinder);
    let run = at.xz().distance(grinder.xz()) / PANIC_SPEED;
    let following = (run - SHOUT - LAST_STRIDES).max(0.5);
    let (toward, _) = heading(red_at, grinder);
    vec![
        Shot::held(
            SHOUT,
            Mark::on(arthur, -down * 2.5 + side * 1.0 + UP * 1.9),
            Mark::at(cast.sphere + UP * 3.0),
        )
        .saying(text::ARTHUR_SHOUT),
        Shot::moving(
            following,
            [
                Mark::on(arthur, side * 6.0 + UP * 2.5),
                Mark::on(arthur, side * 5.0 - down * 3.0 + UP * 3.0),
            ],
            [Mark::on(arthur, UP * 1.2); 2],
        ),
        Shot::held(
            LAST_STRIDES,
            Mark::at(grinder + side * 9.0 - down * 4.0 + UP * 3.0),
            Mark::at(grinder + UP * 0.8),
        )
        .drained(0.8),
        Shot::card(2.0, "", grinder),
        // From the grinder's side, so it stays behind the camera.
        Shot::held(
            5.0,
            Mark::on(red, toward * 3.0 + side * 1.0 + UP * 1.5),
            Mark::on(red, UP * 1.1),
        )
        .drained(0.6),
    ]
}

/// Red before the Sphere, then his words on black, then nothing answers.
fn the_last_words(cast: &WalkCast) -> Vec<Shot> {
    let (red, at) = cast.red;
    let (ahead, side) = heading(at, cast.sphere);
    vec![
        Shot::moving(
            4.0,
            [
                Mark::on(red, -ahead * 4.0 + side * 1.5 + UP * 2.0),
                Mark::on(red, -ahead * 3.0 + side * 1.0 + UP * 1.8),
            ],
            [Mark::at(cast.sphere + UP * 2.5); 2],
        ),
        Shot::card(8.0, text::RED_LAST_WORDS, cast.sphere),
        Shot::card(3.0, "", cast.sphere),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cast() -> WalkCast {
        let one = Entity::from_raw_u32(1).expect("an index");
        let two = Entity::from_raw_u32(2).expect("an index");
        WalkCast {
            red: (one, Vec3::new(20.0, 0.0, 0.0)),
            arthur: Some((two, Vec3::new(30.0, 0.0, 0.0))),
            grinder: Vec3::ZERO,
            sphere: Vec3::new(-60.0, -20.0, 0.0),
        }
    }

    #[test]
    fn the_walk_scenes_play_on_their_legs() {
        let cast = cast();
        let briefing = scene(Leg::Staging, &cast);
        let line = text::CHAPTER_FOUR_LINES[Leg::Staging as usize];
        assert!(briefing.iter().any(|shot| shot.caption == line));
        let dawn = scene(Leg::Marsh, &cast);
        assert!(
            dawn.iter()
                .any(|shot| shot.card && shot.caption == text::DAWN)
        );
        let end = scene(Leg::Done, &cast);
        assert!(
            end.iter()
                .any(|shot| shot.card && shot.caption == text::RED_LAST_WORDS)
        );
        for leg in [
            Leg::Waiting,
            Leg::Breach,
            Leg::Suburbs,
            Leg::Embankment,
            Leg::Ridge,
            Leg::Sphere,
        ] {
            assert!(scene(leg, &cast).is_empty(), "{leg:?}");
        }
    }

    #[test]
    fn the_sacrifice_loses_arthur_to_black_as_he_reaches_the_grinder() {
        let shots = scene(Leg::Rim, &cast());
        assert_eq!(shots[0].caption, text::ARTHUR_SHOUT);
        // He runs 30 m to the grinder; the card falls just as he gets there.
        let to_black: f32 = shots
            .iter()
            .take_while(|shot| !shot.card)
            .map(|shot| shot.seconds)
            .sum();
        assert!((to_black - 30.0 / PANIC_SPEED).abs() < 0.05, "{to_black}");
        assert!(shots[1..].iter().all(|shot| shot.caption.is_empty()));
        assert!(shots.iter().any(|shot| shot.card));
        // Without Arthur there is nothing to show.
        let alone = WalkCast {
            arthur: None,
            ..cast()
        };
        assert!(scene(Leg::Rim, &alone).is_empty());
    }
}
