//! Golden trace of the tooltip's keep-clear placement, recorded on today's
//! code before the `gt_hud` swap and compared line for line after it.
//!
//! [`rows`] runs the placement function ([`adapter::clear_of`]) over the
//! rectangles of the hand-made tooltip tests and over 2,400 seeded cases, and
//! writes a row per case with the answer's four floats as hex bit patterns
//! (`-` for no clear place). A last row hashes every answer. The seeded cases
//! come from a splitmix64 in this file and use no trigonometry, so they are
//! the same on every machine.
//!
//! Rows:
//!
//! ```text
//! case,<name>,<screen>,<panel>,<occupied count>,<answer>
//! seed,<i>,<hash of the inputs' bits>,<answer>
//! hash,<FNV-1a of every answer, case rows first>
//! ```
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the keep-clear and floor swaps" --nocapture --ignored record_keep_clear_trace
//! grep -h '^TRACE keep_clear ' <job log> | cut -d' ' -f3- > tests/fixtures/keep_clear_trace.csv
//! ```
//!
//! and compares it with `pwq test keep_clear_trace_matches_the_fixture`. The
//! comparison is of strings, exact by design: the swap must give the same
//! rectangle to the last bit. Only the [`adapter`] module is ported.

use std::path::Path;

use bevy::prelude::*;
use gt_playtest::golden::{
    FNV_OFFSET, assert_lines_match, fnv1a, fnv1a_from, print_recording, read_fixture,
};

/// Everything the `gt_hud` swap rewrites: the placement function.
mod adapter {
    use bevy::prelude::*;

    /// Roadside's own placement before the swap; `gt_hud`'s since.
    pub(super) fn clear_of(panel: Rect, occupied: &[Rect], screen: Vec2, gap: f32) -> Option<Rect> {
        crate::ui::tooltip::clear_of_notices(panel, occupied, screen, gap)
    }
}

/// The seeded cases after the hand-made ones.
const SEEDED: usize = 2_400;
/// The screens, in physical pixels (the logical 640x360 up to 4K).
const SCREENS: [Vec2; 5] = [
    Vec2::new(640.0, 360.0),
    Vec2::new(1280.0, 720.0),
    Vec2::new(1920.0, 1080.0),
    Vec2::new(2560.0, 1440.0),
    Vec2::new(3840.0, 2160.0),
];
/// Pixels of slack for the rounding of `min + size`.
const ROUNDING: f32 = 0.01;
/// The gaps between a panel and what it keeps clear of.
const GAPS: [f32; 3] = [0.0, 8.0, 12.0];

/// splitmix64: a seed's whole stream, with no platform in it.
struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A float in [0, 1) from 24 bits, so the division is exact.
    fn unit(&mut self) -> f32 {
        (self.next() >> 40) as f32 / 16_777_216.0
    }

    /// A float in [low, low + span).
    fn between(&mut self, low: f32, span: f32) -> f32 {
        low + span * self.unit()
    }

    /// A pick among `len` choices.
    fn pick(&mut self, len: usize) -> usize {
        (self.next() % len as u64) as usize
    }
}

/// One case's inputs.
struct Case {
    screen: Vec2,
    panel: Rect,
    occupied: Vec<Rect>,
    gap: f32,
}

impl Case {
    fn answer(&self) -> Option<Rect> {
        adapter::clear_of(self.panel, &self.occupied, self.screen, self.gap)
    }
}

/// The rectangles of the tooltip's tests, by name (`tooltip.rs`' tests).
fn hand_cases() -> Vec<(&'static str, Case)> {
    let helicopter = |screen: Vec2| {
        let origin = screen * 0.5 + Vec2::new(18.0, 20.0);
        let notice = Rect::from_center_size(
            Vec2::new(screen.x * 0.5, origin.y + 60.0),
            Vec2::new(200.0, 24.0),
        );
        Case {
            screen,
            panel: Rect::from_corners(origin, origin + Vec2::new(320.0, 151.0)),
            occupied: vec![notice],
            gap: 8.0,
        }
    };
    let constrained = vec![
        Rect::new(260.0, 114.0, 380.0, 138.0),
        Rect::new(245.0, 146.0, 395.0, 168.0),
        Rect::new(200.0, 176.0, 440.0, 224.0),
        Rect::new(12.0, 194.0, 605.0, 348.0),
    ];
    let column = vec![
        Rect::new(340.0, 114.0, 460.0, 138.0),
        Rect::new(330.0, 146.0, 470.0, 168.0),
        Rect::new(330.0, 176.0, 470.0, 224.0),
        Rect::new(12.0, 240.0, 605.0, 348.0),
    ];
    let narrow = Vec2::new(800.0, 360.0);
    vec![
        ("helicopter-1280", helicopter(Vec2::new(1280.0, 720.0))),
        ("helicopter-1920", helicopter(Vec2::new(1920.0, 1080.0))),
        (
            "constrained",
            Case {
                screen: SCREENS[0],
                panel: Rect::new(0.0, 200.0, 320.0, 351.0),
                occupied: constrained.clone(),
                gap: 8.0,
            },
        ),
        (
            "constrained-hint-only",
            Case {
                screen: SCREENS[0],
                panel: Rect::new(0.0, 200.0, 320.0, 351.0),
                occupied: constrained[3..].to_vec(),
                gap: 8.0,
            },
        ),
        (
            "free-side",
            Case {
                screen: narrow,
                panel: Rect::new(200.0, 160.0, 520.0, 311.0),
                occupied: column.clone(),
                gap: 8.0,
            },
        ),
        (
            "edge",
            Case {
                screen: narrow,
                panel: Rect::new(0.0, 60.0, 320.0, 211.0),
                occupied: column,
                gap: 8.0,
            },
        ),
        (
            "tall-balloon",
            Case {
                screen: SCREENS[1],
                panel: Rect::new(658.0, 580.0, 978.0, 731.0),
                occupied: Vec::new(),
                gap: 8.0,
            },
        ),
    ]
}

/// The `i`-th seeded case: a screen, a panel of 40 to 340 px a side with its
/// corner anywhere in the screen, 0 to 4 occupied rectangles of 20 to 600 px
/// and a gap.
fn seeded_case(i: usize) -> Case {
    let mut rng = SplitMix(i as u64);
    let screen = SCREENS[rng.pick(SCREENS.len())];
    let size = Vec2::new(rng.between(40.0, 300.0), rng.between(40.0, 300.0));
    let corner = Vec2::new(rng.between(0.0, screen.x), rng.between(0.0, screen.y));
    let occupied = (0..rng.pick(5))
        .map(|_| {
            let size = Vec2::new(rng.between(20.0, 580.0), rng.between(20.0, 580.0));
            let at = Vec2::new(rng.between(0.0, screen.x), rng.between(0.0, screen.y));
            Rect::from_corners(at, at + size)
        })
        .collect();
    Case {
        screen,
        panel: Rect::from_corners(corner, corner + size),
        occupied,
        gap: GAPS[rng.pick(GAPS.len())],
    }
}

/// A rectangle's four floats as hex bit patterns.
fn rect_bits(rect: Rect) -> String {
    let [a, b, c, d] = [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(f32::to_bits);
    format!("{a:08x}:{b:08x}:{c:08x}:{d:08x}")
}

/// An answer's bits, or `-` for no clear place.
fn answer_text(answer: Option<Rect>) -> String {
    answer.map_or_else(|| "-".to_owned(), rect_bits)
}

/// A hash of everything a case is given.
fn inputs_hash(case: &Case) -> u64 {
    let mut text = format!(
        "{:08x}:{:08x}:{:08x} {}",
        case.screen.x.to_bits(),
        case.screen.y.to_bits(),
        case.gap.to_bits(),
        rect_bits(case.panel)
    );
    for rect in &case.occupied {
        text.push(' ');
        text.push_str(&rect_bits(*rect));
    }
    fnv1a(text.as_bytes())
}

/// Every row in the fixture's order.
fn rows() -> Vec<String> {
    let mut rows = Vec::new();
    let mut answers = FNV_OFFSET;
    let mut note = |answer: &str| {
        answers = fnv1a_from(fnv1a_from(answers, answer.as_bytes()), b"\n");
    };
    for (name, case) in hand_cases() {
        let answer = answer_text(case.answer());
        note(&answer);
        rows.push(format!(
            "case,{name},{}x{},{},{},{answer}",
            case.screen.x,
            case.screen.y,
            rect_bits(case.panel),
            case.occupied.len()
        ));
    }
    for i in 0..SEEDED {
        let case = seeded_case(i);
        let answer = answer_text(case.answer());
        note(&answer);
        rows.push(format!("seed,{i},{:016x},{answer}", inputs_hash(&case)));
    }
    rows.push(format!("hash,{answers:016x}"));
    rows
}

/// Prints the rows, each marked for the controller's `grep` and `cut`.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_keep_clear_trace() {
    print_recording("keep_clear", rows());
}

/// Today's placement against the committed recording, line for line.
#[test]
fn keep_clear_trace_matches_the_fixture() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/keep_clear_trace.csv"
    ));
    let recorded = read_fixture(
        path,
        "pwq test --single \"golden baseline before the keep-clear and floor swaps\" \
         --nocapture --ignored record_keep_clear_trace",
    );
    assert_lines_match("keep_clear_trace.csv", &recorded, &rows());
}

/// Two runs give the same rows: nothing in them reads a clock or an order.
#[test]
fn keep_clear_trace_is_deterministic() {
    assert_eq!(rows(), rows());
}

/// The recording's size is the plan's: the hand cases, the seeded ones and
/// the closing hash.
#[test]
fn keep_clear_trace_has_the_planned_rows() {
    assert_eq!(rows().len(), hand_cases().len() + SEEDED + 1);
}

/// What the recording says is a placement: the same size, on the screen (to
/// the rounding of a sum of corners) and clear of everything it was to keep
/// clear of. Not a fixture check: it holds for any correct placement, old or
/// new.
#[test]
fn every_seeded_answer_is_on_screen_and_clear() {
    let mut placed = 0;
    for i in 0..SEEDED {
        let case = seeded_case(i);
        let Some(answer) = case.answer() else {
            continue;
        };
        placed += 1;
        let grown = (answer.size() - case.panel.size()).abs().max_element();
        assert!(grown < ROUNDING, "case {i} keeps its size");
        assert!(
            answer.min.cmpge(Vec2::ZERO).all()
                && answer.max.cmple(case.screen + Vec2::splat(ROUNDING)).all(),
            "case {i} is on the screen"
        );
        assert!(
            case.occupied
                .iter()
                .all(|rect| answer.intersect(*rect).is_empty()),
            "case {i} is clear of the occupied rectangles"
        );
    }
    assert!(placed > 0, "some cases find a place");
}
