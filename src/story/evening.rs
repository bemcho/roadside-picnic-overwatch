//! The epilogue's evening at the Borscht, as a script: the shots, and what
//! each of the people does when, on one clock (the reel's seconds).
//!
//! 1G, the afternoon: Red on a stool at the bar, buying, Ernest wiping and
//! pouring, a veteran stalker drinking alone in a booth. 1H, the evening:
//! Dick steers Gutalin in; at the window table Gutalin preaches against the
//! Zone's goods and falls asleep, and Dick lets drop that a man at the
//! Metropole wants witch's jelly; Ernest calls Dick to the telephone. 1I, the
//! news: Kirill is dead; the colour goes, Red drinks to him, the room fills
//! with silver threads, Red sends Creon home, and a cut to black stands for
//! the fight. 1J, the street: Red limps home and Guta meets him.
//!
//! Set-local places are meters in the hall (`tools/place_borscht_hall.py`):
//! x along the window wall (-Z), z toward the bar (+Z), the floor at 0.
//! Street places are meters from the Borscht's middle: `y` toward the
//! junction it faces, `x` to that line's left.

use bevy::prelude::*;

use super::borscht::{Clip, Ground, INDOORS, Who, set_origin};
use super::cutscene::{Mark, Shot};
use super::shots::Cast;
use crate::ui::text;

/// Where each part of the evening starts on the reel, after the two cards.
pub(super) const AFTERNOON: f32 = 11.0;
pub(super) const EVENING: f32 = 44.0;
pub(super) const NEWS: f32 = 80.0;
pub(super) const STREET: f32 = 113.0;
/// The street keeps some of its colour after the news.
const STREET_GREY: f32 = 0.4;
/// The silver threads show for one shot, from `COBWEB_SHOWS.0` to `.1`.
const COBWEB_SHOWS: (f32, f32) = (96.0, 104.0);

/// One step of a person's part: from `from` seconds on the reel, at `at`
/// (walking on to `to` by the next beat), `rise` above the floor, facing
/// along `face` (or along the walk when it is zero), playing `clip`.
#[derive(Clone, Copy, Debug)]
pub(super) struct Beat {
    from: f32,
    at: Vec2,
    to: Vec2,
    rise: f32,
    face: Vec2,
    clip: Clip,
    shown: bool,
}

/// Where a person is and what they do at a moment of the reel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Pose {
    pub at: Vec2,
    pub rise: f32,
    pub face: Vec2,
    pub clip: Clip,
}

const fn stay(from: f32, at: Vec2, rise: f32, face: Vec2, clip: Clip) -> Beat {
    Beat {
        from,
        at,
        to: at,
        rise,
        face,
        clip,
        shown: true,
    }
}

const fn walk(from: f32, at: Vec2, to: Vec2) -> Beat {
    Beat {
        from,
        at,
        to,
        rise: 0.0,
        face: Vec2::ZERO,
        clip: Clip::Walk,
        shown: true,
    }
}

const fn gone(from: f32) -> Beat {
    Beat {
        from,
        at: Vec2::ZERO,
        to: Vec2::ZERO,
        rise: 0.0,
        face: Vec2::ZERO,
        clip: Clip::Idle,
        shown: false,
    }
}

/// Where a part has its person at `now`, or `None` while they are not on.
pub(super) fn pose_at(beats: &[Beat], now: f32) -> Option<Pose> {
    let index = beats.iter().rposition(|beat| beat.from <= now)?;
    let beat = beats[index];
    if !beat.shown {
        return None;
    }
    let until = beats.get(index + 1).map_or(f32::INFINITY, |next| next.from);
    let done = ((now - beat.from) / (until - beat.from)).clamp(0.0, 1.0);
    let face = if beat.face == Vec2::ZERO {
        (beat.to - beat.at).normalize_or(Vec2::Y)
    } else {
        beat.face
    };
    Some(Pose {
        at: beat.at.lerp(beat.to, done),
        rise: beat.rise,
        face,
        clip: beat.clip,
    })
}

const fn v(x: f32, z: f32) -> Vec2 {
    Vec2::new(x, z)
}

// Facings, set-local.
const TO_BAR: Vec2 = v(0.0, 1.0);
const TO_ROOM: Vec2 = v(0.0, -1.0);
const TO_DOOR: Vec2 = v(-1.0, 0.0);

// Seats and spots in the hall. A chair's seat is 0.43 m high, as the clips
// are posed for; a bar stool's 0.70 m, so who sits on one rises the rest.
const STOOL: Vec2 = v(0.22, 1.78);
const STOOL_RISE: f32 = 0.27;
const BEHIND_BAR: Vec2 = v(0.2, 0.92);
/// The window table (T3): its booth seats under the window and the chair facing them.
const BOOTH_LEFT: Vec2 = v(0.45, -1.30);
const BOOTH_RIGHT: Vec2 = v(1.15, -1.30);
const T3_CHAIR: Vec2 = v(0.90, -0.32);
const T1_BOOTH: Vec2 = v(-1.66, -1.30);
const T2_CHAIR: Vec2 = v(-0.49, -0.32);
const PHONE: Vec2 = v(0.0, -1.22);
const DOOR: Vec2 = v(-2.3, -0.75);
/// Where Dick stands to tell Red, across the corner of the table.
const DICK_BY_RED: Vec2 = v(0.35, -0.6);
/// The aisle between the tables' chairs and the bar's.
const AISLE: f32 = 0.08;

const RED: &[Beat] = &[
    stay(AFTERNOON, STOOL, STOOL_RISE, TO_ROOM, Clip::SitDrink),
    stay(24.0, STOOL, STOOL_RISE, TO_ROOM, Clip::SitTalk),
    stay(38.0, STOOL, STOOL_RISE, TO_ROOM, Clip::SitDrink),
    stay(EVENING, T3_CHAIR, 0.0, TO_ROOM, Clip::Sit),
    stay(70.0, T3_CHAIR, 0.0, TO_ROOM, Clip::SitTalk),
    stay(75.0, T3_CHAIR, 0.0, TO_ROOM, Clip::Sit),
    stay(91.0, T3_CHAIR, 0.0, TO_ROOM, Clip::SitDrink),
    stay(96.0, T3_CHAIR, 0.0, TO_ROOM, Clip::Sit),
    stay(104.0, T3_CHAIR, 0.0, TO_ROOM, Clip::SitTalk),
    gone(110.0),
];

const ERNEST: &[Beat] = &[
    stay(AFTERNOON, BEHIND_BAR, 0.0, TO_BAR, Clip::Wipe),
    stay(18.0, BEHIND_BAR, 0.0, TO_BAR, Clip::Pour),
    stay(24.0, BEHIND_BAR, 0.0, TO_BAR, Clip::Wipe),
    stay(38.0, BEHIND_BAR, 0.0, TO_BAR, Clip::Lean),
    stay(EVENING, BEHIND_BAR, 0.0, TO_BAR, Clip::Wipe),
    stay(75.0, BEHIND_BAR, 0.0, TO_ROOM, Clip::Idle),
    stay(80.0, BEHIND_BAR, 0.0, TO_BAR, Clip::Wipe),
    stay(96.0, BEHIND_BAR, 0.0, TO_ROOM, Clip::Lean),
    gone(110.0),
];

const NOONAN: &[Beat] = &[
    walk(EVENING, DOOR, v(-1.3, AISLE)),
    walk(46.0, v(-1.3, AISLE), v(1.5, AISLE)),
    stay(50.0, BOOTH_RIGHT, 0.0, TO_BAR, Clip::Sit),
    stay(62.0, BOOTH_RIGHT, 0.0, TO_BAR, Clip::SitTalk),
    stay(70.0, BOOTH_RIGHT, 0.0, TO_BAR, Clip::SitDrink),
    walk(76.5, BOOTH_RIGHT, v(0.2, -1.0)),
    stay(80.0, PHONE, 0.0, TO_ROOM, Clip::Idle),
    walk(85.0, v(0.1, -1.1), DICK_BY_RED),
    stay(87.0, DICK_BY_RED, 0.0, v(0.9, 0.45), Clip::Idle),
    gone(110.0),
];

const GUTALIN: &[Beat] = &[
    walk(44.5, DOOR, v(-1.3, AISLE + 0.1)),
    walk(46.5, v(-1.3, AISLE + 0.1), v(1.0, AISLE + 0.1)),
    stay(50.0, BOOTH_LEFT, 0.0, TO_BAR, Clip::SitTalk),
    stay(57.0, BOOTH_LEFT, 0.0, TO_BAR, Clip::SitDrink),
    stay(66.0, BOOTH_LEFT, 0.0, TO_BAR, Clip::Asleep),
    gone(110.0),
];

const CREON: &[Beat] = &[
    stay(EVENING, T2_CHAIR, 0.0, TO_ROOM, Clip::SitDrink),
    walk(97.0, T2_CHAIR, v(1.5, 0.15)),
    stay(103.0, v(1.5, 0.15), 0.0, v(-0.6, -0.8), Clip::Idle),
    gone(110.0),
];

const STALKER: &[Beat] = &[
    stay(AFTERNOON, T1_BOOTH, 0.0, TO_BAR, Clip::SitDrink),
    stay(EVENING, T1_BOOTH, 0.0, TO_BAR, Clip::Asleep),
    stay(NEWS, T1_BOOTH, 0.0, TO_BAR, Clip::SitDrink),
    gone(110.0),
];

const WAITRESS: &[Beat] = &[
    stay(AFTERNOON, v(2.25, -0.25), 0.0, TO_DOOR, Clip::Idle),
    walk(50.0, v(2.25, -0.25), v(1.9, 0.0)),
    stay(52.0, v(1.9, 0.0), 0.0, v(-0.7, -0.7), Clip::Idle),
    walk(57.0, v(1.9, 0.0), v(2.35, 0.3)),
    stay(59.0, v(2.35, 0.3), 0.0, TO_DOOR, Clip::Wipe),
    stay(NEWS, v(2.35, 0.3), 0.0, TO_DOOR, Clip::Idle),
    gone(110.0),
];

// The street, in meters from the Borscht's middle toward the junction.
const RED_HOME: &[Beat] = &[
    walk(STREET, v(1.5, 9.0), v(1.0, 13.0)),
    stay(119.0, v(1.0, 13.0), 0.0, v(-1.0, 0.0), Clip::Idle),
    gone(132.0),
];

const GUTA: &[Beat] = &[
    stay(STREET, v(-1.5, 14.0), 0.0, v(1.0, -0.6), Clip::Idle),
    stay(119.0, v(-0.2, 13.0), 0.0, v(1.0, 0.0), Clip::Idle),
    gone(132.0),
];

/// Everyone's part: who, where, and their beats.
pub(super) const PARTS: &[(Who, Ground, &[Beat])] = &[
    (Who::Red, Ground::Hall, RED),
    (Who::Ernest, Ground::Hall, ERNEST),
    (Who::Noonan, Ground::Hall, NOONAN),
    (Who::Gutalin, Ground::Hall, GUTALIN),
    (Who::Creon, Ground::Hall, CREON),
    (Who::Stalker, Ground::Hall, STALKER),
    (Who::Waitress, Ground::Hall, WAITRESS),
    (Who::Red, Ground::Street, RED_HOME),
    (Who::Guta, Ground::Street, GUTA),
];

/// The silver threads across the room at the news, set-local (from, to):
/// from where Creon crosses to the people, the lamps, the window and the door.
pub(super) const COBWEB: [(Vec3, Vec3); 12] = {
    const HUB: Vec3 = Vec3::new(0.5, 1.35, -0.05);
    [
        (HUB, Vec3::new(0.9, 1.05, -0.32)),
        (HUB, Vec3::new(0.45, 0.95, -1.3)),
        (HUB, Vec3::new(0.35, 1.5, -0.6)),
        (HUB, Vec3::new(0.2, 1.45, 0.92)),
        (HUB, Vec3::new(-1.66, 1.0, -1.3)),
        (HUB, Vec3::new(2.35, 1.4, 0.3)),
        (HUB, Vec3::new(-0.78, 1.7, -1.49)),
        (HUB, Vec3::new(-2.48, 1.5, -0.93)),
        (HUB, Vec3::new(0.82, 2.2, -0.9)),
        (HUB, Vec3::new(-0.5, 2.25, 1.3)),
        (Vec3::new(-1.66, 1.0, -1.3), Vec3::new(-0.78, 1.7, -1.49)),
        (Vec3::new(0.2, 1.45, 0.92), Vec3::new(1.0, 2.25, 1.3)),
    ]
};

/// Whether the threads show at `now`.
pub(super) fn cobweb_shows(now: f32) -> bool {
    (COBWEB_SHOWS.0..COBWEB_SHOWS.1).contains(&now)
}

/// The window's afternoon sun and the bulbs at `now`, each 0 to 1: the sun
/// fades from Ernest's long look to Gutalin's sermon, the lamps come up.
pub(super) fn light(now: f32) -> (f32, f32) {
    let dusk = ((now - 38.0) / (52.0 - 38.0)).clamp(0.0, 1.0);
    let dusk = dusk * dusk * (3.0 - 2.0 * dusk);
    (1.0 - dusk, 0.3 + 0.7 * dusk)
}

/// The epilogue's reel: the two cards, the evening in the hall, the street.
pub(super) fn shots(cast: &Cast) -> Vec<Shot> {
    let (borscht, junction) = cast.borscht;
    let origin = set_origin(borscht);
    let set = |x: f32, y: f32, z: f32| Mark::at(origin + Vec3::new(x, y, z));
    let ahead = (junction - borscht).xz().normalize_or(Vec2::Y);
    let left = ahead.perp();
    let street = |x: f32, along: f32, rise: f32| {
        let at = borscht.xz() + ahead * along + left * x;
        Mark::at(at.extend(borscht.y + rise).xzy())
    };
    let [cleaned, paid] = text::CHAPTER_ONE_EPILOGUE;
    let [
        afternoon,
        pours,
        varnish,
        future,
        look,
        evening,
        sermon,
        one_more,
        jelly,
        nobody,
        telephone,
        died,
        malta,
        mother,
        now_what,
    ] = text::BORSCHT_EVENING;
    let inside = |shot: Shot| shot.inside(INDOORS);
    let cards = [
        Shot::card(6.0, cleaned, borscht),
        Shot::card(5.0, paid, borscht),
    ];
    let afternoon = [
        // Across the room from the open side: the windows' sun on the tables.
        Shot::moving(
            7.0,
            [set(2.7, 1.8, 1.0), set(2.5, 1.7, 0.7)],
            [set(-0.8, 1.0, -0.4), set(-1.0, 1.0, -0.6)],
        )
        .saying(afternoon),
        // Over Red's shoulder at the bar, Ernest pouring.
        Shot::held(6.0, set(0.9, 1.5, 3.0), set(0.2, 1.3, 1.1)).saying(pours),
        Shot::held(6.0, set(1.4, 1.5, 2.6), set(-0.1, 1.3, 1.35)).saying(varnish),
        Shot::moving(
            8.0,
            [set(1.0, 1.5, 3.1), set(0.6, 1.45, 2.6)],
            [set(0.22, 1.3, 1.78); 2],
        )
        .saying(future),
        // Ernest's long look, the sun going.
        Shot::moving(
            6.0,
            [set(0.95, 1.55, 2.6), set(0.8, 1.5, 2.4)],
            [set(0.2, 1.5, 0.92); 2],
        )
        .saying(look),
    ];
    let evening_shots = [
        // The door: Dick and Gutalin come in and cross the room.
        Shot::moving(
            6.0,
            [set(3.4, 1.7, 1.0), set(3.2, 1.7, 0.8)],
            [set(-1.8, 1.1, -0.3), set(0.6, 1.1, -0.2)],
        )
        .saying(evening),
        // The window table from the open side.
        Shot::moving(
            7.0,
            [set(2.7, 1.4, -0.5), set(2.4, 1.35, -0.6)],
            [set(0.7, 1.0, -1.0); 2],
        )
        .saying(sermon),
        Shot::held(5.0, set(1.6, 1.2, -0.3), set(0.45, 1.0, -1.3)).saying(one_more),
        Shot::moving(
            8.0,
            [set(2.2, 1.3, -1.0), set(2.0, 1.25, -1.0)],
            [set(1.15, 1.05, -1.3); 2],
        )
        .saying(jelly),
        Shot::held(5.0, set(0.95, 1.35, -0.95), set(0.9, 1.15, -0.32)).saying(nobody),
        // From the bar's end: Ernest calls, Dick goes to the telephone.
        Shot::held(5.0, set(2.6, 1.6, 1.4), set(0.8, 1.2, -0.6)).saying(telephone),
    ];
    let news = [
        Shot::held(5.0, set(1.4, 1.5, 0.2), set(0.0, 1.5, -1.3)),
        Shot::moving(
            6.0,
            [set(2.1, 1.45, -0.1), set(1.9, 1.45, -0.2)],
            [set(0.6, 1.35, -0.5); 2],
        )
        .saying(died)
        .drained(0.6),
        // Red drinks to Kirill, alone at the table.
        Shot::moving(
            5.0,
            [set(1.25, 1.3, -0.95), set(1.15, 1.28, -0.9)],
            [set(0.8, 1.15, -0.32); 2],
        )
        .drained(1.0),
        // The threads: the whole room, from the open side.
        Shot::moving(
            8.0,
            [set(4.2, 1.9, 0.2), set(3.6, 1.8, -0.1)],
            [set(0.3, 1.3, -0.2), set(0.6, 1.3, -0.2)],
        )
        .drained(1.0),
        Shot::held(6.0, set(2.1, 1.45, -0.9), set(0.9, 1.3, -0.05))
            .saying(malta)
            .drained(1.0),
        Shot::card(3.0, "", borscht).drained(1.0),
    ];
    let home = [
        Shot::moving(
            6.0,
            [street(3.2, 14.5, 1.9), street(2.8, 15.5, 1.8)],
            [street(1.4, 10.0, 1.3), street(1.0, 12.8, 1.3)],
        )
        .drained(STREET_GREY),
        Shot::held(7.0, street(1.7, 14.3, 1.65), street(-0.2, 13.0, 1.5))
            .saying(mother)
            .drained(STREET_GREY),
        Shot::moving(
            6.0,
            [street(-1.0, 14.0, 1.65), street(-0.9, 13.8, 1.62)],
            [street(1.0, 13.0, 1.5); 2],
        )
        .saying(now_what)
        .drained(STREET_GREY),
        Shot::card(3.0, "", borscht).drained(1.0),
    ];
    let mut reel = cards.to_vec();
    reel.extend(afternoon.map(inside));
    reel.extend(evening_shots.map(inside));
    reel.extend(news.map(|shot| if shot.card { shot } else { inside(shot) }));
    reel.extend(home);
    reel
}

#[cfg(test)]
mod tests {
    use super::*;

    fn starts(shots: &[Shot]) -> Vec<f32> {
        shots
            .iter()
            .scan(0.0, |at, shot| {
                let start = *at;
                *at += shot.seconds;
                Some(start)
            })
            .collect()
    }

    fn cast() -> Cast {
        let one = Entity::from_raw_u32(1).expect("an index");
        Cast {
            stalker: (one, Vec3::ZERO),
            galosh: (one, Vec3::ZERO),
            kirill: (one, Vec3::ZERO),
            shimmer: None,
            crossing: Vec3::ZERO,
            zone_way: Vec3::ZERO,
            bald: Vec3::ZERO,
            borscht: (Vec3::new(50.0, 0.0, 0.0), Vec3::new(50.0, 0.0, 30.0)),
        }
    }

    #[test]
    fn each_part_of_the_evening_begins_on_a_cut() {
        let shots = shots(&cast());
        let starts = starts(&shots);
        for part in [
            AFTERNOON,
            EVENING,
            NEWS,
            STREET,
            COBWEB_SHOWS.0,
            COBWEB_SHOWS.1,
        ] {
            assert!(
                starts.iter().any(|&start| (start - part).abs() < 1e-3),
                "nothing cuts at {part} s: {starts:?}"
            );
        }
        let length: f32 = shots.iter().map(|shot| shot.seconds).sum();
        assert!((120.0..180.0).contains(&length), "{length} s");
    }

    #[test]
    fn the_hall_is_indoors_and_the_street_and_cards_are_not() {
        let shots = shots(&cast());
        for (start, shot) in starts(&shots).into_iter().zip(&shots) {
            let indoors = !shot.card && (AFTERNOON..STREET).contains(&start);
            assert_eq!(shot.indoors.is_some(), indoors, "the shot at {start} s");
        }
    }

    #[test]
    fn the_news_drains_the_colour_and_nothing_before_it() {
        let shots = shots(&cast());
        let first_grey = shots.iter().position(|shot| shot.drain > 0.0);
        assert_eq!(
            first_grey.map(|i| shots[i].caption.as_str()),
            Some(text::BORSCHT_EVENING[11])
        );
    }

    #[test]
    fn people_move_between_beats_and_leave_when_gone() {
        let at = |now| pose_at(NOONAN, now);
        assert_eq!(at(EVENING - 1.0), None);
        let entering = at(EVENING + 1.0).expect("Dick comes in");
        assert_eq!(entering.clip, Clip::Walk);
        assert!(entering.at.distance(DOOR) > 0.1 && entering.at.x < -1.3);
        assert!(entering.face.x > 0.0, "walks toward the room");
        assert_eq!(at(NEWS + 1.0).map(|pose| pose.at), Some(PHONE));
        assert_eq!(at(120.0), None);
    }

    #[test]
    fn the_bar_lights_up_as_the_sun_goes() {
        let (sun, lamps) = light(AFTERNOON);
        assert!(sun > 0.99 && lamps < 0.5);
        let (sun, lamps) = light(EVENING + 10.0);
        assert!(sun < 0.01 && lamps > 0.99);
    }

    #[test]
    fn everyone_is_on_only_while_their_place_is_filmed() {
        for &(who, ground, beats) in PARTS {
            let (on, off) = match ground {
                Ground::Hall => (AFTERNOON, STREET),
                Ground::Street => (STREET, f32::INFINITY),
            };
            for beat in beats.iter().filter(|beat| beat.shown) {
                assert!(
                    (on..off).contains(&beat.from),
                    "{who:?} at {} s, off the {ground:?}",
                    beat.from
                );
            }
        }
    }
}
