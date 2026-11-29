//! Chapter 1's cut scenes, shot by shot. Every scene but the last shows the
//! Zone's danger: setting off toward the wall, the shimmer crawling at the
//! road, a nut taken by the bald, the jelly pit by the Garage's door. In the
//! Garage the camera holds, silent, on Kirill backing past the canisters
//! while the threads part on him; it never says what that means. The last
//! scene is the epilogue: two cards, then the Borscht, where the colour
//! drains out as Dick gives Red the news.

use bevy::prelude::*;

use super::Stage;
use super::cutscene::{Mark, Shot};
use crate::ui::text;
use crate::zone::garage;

/// Who is where as a scene begins, and the spots it looks at.
pub(super) struct Cast {
    pub stalker: (Entity, Vec3),
    pub galosh: (Entity, Vec3),
    pub kirill: (Entity, Vec3),
    pub shimmer: Option<(Entity, Vec3)>,
    /// Where the shimmer crosses the marked road.
    pub crossing: Vec3,
    /// The marked road's first marker, the way into the Zone.
    pub zone_way: Vec3,
    pub bald: Vec3,
    /// The Borscht's middle, and the junction it faces, on the ground.
    pub borscht: (Vec3, Vec3),
}

const UP: Vec3 = Vec3::Y;

/// The ground-level unit direction from `from` toward `to`, and its left.
fn heading(from: Vec3, to: Vec3) -> (Vec3, Vec3) {
    let ahead = (to - from).xz().normalize_or(Vec2::X);
    (ahead.extend(0.0).xzy(), ahead.perp().extend(0.0).xzy())
}

/// The cut scene a stage opens with, if any.
pub(super) fn scene(stage: Stage, cast: &Cast) -> Vec<Shot> {
    match stage {
        Stage::Outbound => setting_off(cast),
        Stage::Shimmer => the_shimmer(cast),
        Stage::Bald => the_bald(cast),
        Stage::Garage => the_garage(),
        Stage::Lifting => the_cobweb(cast),
        Stage::Done => the_news(cast),
        _ => Vec::new(),
    }
}

/// Boarding: behind the galosh, then up over it toward the Zone.
fn setting_off(cast: &Cast) -> Vec<Shot> {
    let (galosh, at) = cast.galosh;
    let (ahead, left) = heading(at, cast.zone_way);
    vec![
        Shot::moving(
            4.5,
            [
                Mark::on(galosh, -ahead * 8.0 + left * 3.0 + UP * 3.0),
                Mark::on(galosh, -ahead * 6.0 + left * 2.0 + UP * 4.5),
            ],
            [Mark::on(galosh, ahead * 15.0 + UP * 2.0); 2],
        )
        .saying(text::CHAPTER_ONE_LINES[Stage::Outbound as usize]),
        Shot::moving(
            6.0,
            [
                Mark::at(at - ahead * 4.0 + UP * 10.0),
                Mark::at(at + ahead * 30.0 + UP * 24.0),
            ],
            [Mark::at(at + ahead * 60.0), Mark::at(at + ahead * 160.0)],
        )
        .saying(text::SCENE_THE_ZONE),
    ]
}

/// The galosh stops; across the road, the shimmer crawls toward it.
fn the_shimmer(cast: &Cast) -> Vec<Shot> {
    let (galosh, at) = cast.galosh;
    let road = cast.crossing;
    let (ahead, _) = heading(at, road);
    let mut shots = vec![
        Shot::held(
            3.5,
            Mark::on(galosh, -ahead * 7.0 + UP * 3.5),
            Mark::at(road + UP),
        )
        .saying(text::CHAPTER_ONE_LINES[Stage::Shimmer as usize]),
    ];
    if let Some((shimmer, there)) = cast.shimmer {
        // From the road's side, over the weeds, pushing in on it.
        let (toward, side) = heading(road, there);
        shots.push(
            Shot::moving(
                7.0,
                [
                    Mark::on(shimmer, -toward * 14.0 + side * 4.0 + UP * 3.2),
                    Mark::on(shimmer, -toward * 9.0 + side * 3.0 + UP * 2.8),
                ],
                [Mark::on(shimmer, UP * 1.6); 2],
            )
            .saying(text::SCENE_THE_SHIMMER),
        );
    }
    shots
}

/// Red throws a nut toward the bald (`cue_cutscene` throws it); it drops.
fn the_bald(cast: &Cast) -> Vec<Shot> {
    let (stalker, at) = cast.stalker;
    let (ahead, left) = heading(at, cast.bald);
    vec![
        Shot::moving(
            3.5,
            [
                Mark::on(stalker, -ahead * 3.5 + left * 0.8 + UP * 2.2),
                Mark::on(stalker, -ahead * 3.0 + left * 0.6 + UP * 2.6),
            ],
            [Mark::at(cast.bald + UP * 0.3); 2],
        )
        .saying(text::SCENE_THE_NUT),
        Shot::moving(
            4.0,
            [
                Mark::at(cast.bald + left * 10.0 + UP * 3.0),
                Mark::at(cast.bald + left * 8.0 + UP * 2.5),
            ],
            [Mark::at(cast.bald); 2],
        )
        .saying(text::CHAPTER_ONE_LINES[Stage::Bald as usize]),
    ]
}

/// From the apron: the jelly pit by the door, then the full empty.
fn the_garage() -> Vec<Shot> {
    let (pit, empty) = (garage::jelly_pit(), garage::full_empty());
    let (out, _) = heading(garage::canisters(), empty);
    vec![
        Shot::moving(
            5.0,
            [
                Mark::at(pit + out * 7.0 + UP * 1.6),
                Mark::at(pit + out * 5.0 + UP * 1.1),
            ],
            [Mark::at(pit - out * 2.0 + UP * 0.6); 2],
        )
        .saying(text::SCENE_THE_JELLY),
        Shot::moving(
            4.5,
            [
                Mark::at(empty + out * 3.2 + UP * 1.6),
                Mark::at(empty + out * 2.2 + UP * 1.2),
            ],
            [Mark::at(empty + UP * 0.25); 2],
        )
        .saying(text::SCENE_THE_EMPTY),
    ]
}

/// Silent: Kirill steps round the empty, eyes on it, backs in among the
/// threads over the canisters, and they part on him. From the side, Red at
/// the edge of the picture; then a while on where the threads were.
fn the_cobweb(cast: &Cast) -> Vec<Shot> {
    let kirill = cast.kirill.0;
    let (canisters, empty) = (garage::canisters(), garage::full_empty());
    let (_, left) = heading(canisters, empty);
    let middle = canisters.midpoint(empty);
    let side = |away: f32, rise: f32| Mark::at(middle + left * away + UP * rise);
    vec![
        Shot::moving(
            6.0,
            [side(4.2, 1.7), side(3.4, 1.5)],
            [Mark::on(kirill, UP * 1.2); 2],
        ),
        Shot::held(3.0, side(3.4, 1.5), Mark::at(canisters + UP * 1.3)),
    ]
}

/// The epilogue: decontamination and the bonus on cards, then the Borscht,
/// drained grey for Dick's news, a silence, and black.
fn the_news(cast: &Cast) -> Vec<Shot> {
    let (borscht, junction) = cast.borscht;
    let at = |toward: f32, rise: f32| Mark::at(junction.lerp(borscht, toward) + UP * rise);
    let front = Mark::at(borscht + UP * 3.0);
    let [cleaned, paid, evening, news] = text::CHAPTER_ONE_EPILOGUE;
    vec![
        Shot::card(6.0, cleaned, borscht),
        Shot::card(5.0, paid, borscht),
        Shot::moving(7.0, [at(0.0, 5.0), at(0.12, 4.0)], [front; 2]).saying(evening),
        Shot::moving(6.0, [at(0.12, 4.0), at(0.18, 3.6)], [front; 2])
            .saying(news)
            .drained(1.0),
        Shot::held(4.0, at(0.18, 3.6), front).drained(1.0),
        Shot::card(3.0, "", borscht).drained(1.0),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cast() -> Cast {
        let one = Entity::from_raw_u32(1).expect("an index");
        Cast {
            stalker: (one, Vec3::ZERO),
            galosh: (one, Vec3::ZERO),
            kirill: (one, garage::full_empty()),
            shimmer: Some((one, Vec3::new(30.0, 0.0, 0.0))),
            crossing: Vec3::new(0.0, 0.0, 20.0),
            zone_way: Vec3::new(-100.0, 0.0, 0.0),
            bald: Vec3::new(14.0, 0.0, 0.0),
            borscht: (Vec3::new(50.0, 0.0, 0.0), Vec3::new(50.0, 0.0, 30.0)),
        }
    }

    #[test]
    fn the_danger_scenes_and_the_epilogue_play_and_others_do_not() {
        let cast = cast();
        for stage in [
            Stage::Outbound,
            Stage::Shimmer,
            Stage::Bald,
            Stage::Garage,
            Stage::Lifting,
            Stage::Done,
        ] {
            let shots = scene(stage, &cast);
            let seconds: f32 = shots.iter().map(|shot| shot.seconds).sum();
            assert!((5.0..40.0).contains(&seconds), "{stage:?}: {seconds} s");
        }
        assert!(scene(Stage::Markers, &cast).is_empty());
        assert!(scene(Stage::Briefing, &cast).is_empty());
    }

    #[test]
    fn the_cobweb_is_shown_and_never_named() {
        let shots = scene(Stage::Lifting, &cast());
        assert!(shots.iter().all(|shot| shot.caption.is_empty()));
        // The news drains the colour; nothing before it does.
        let news = scene(Stage::Done, &cast());
        let first_grey = news.iter().position(|shot| shot.drain > 0.0);
        assert_eq!(
            first_grey.map(|i| news[i].caption),
            Some(text::CHAPTER_ONE_EPILOGUE[3])
        );
    }
}
