//! Golden trace of the sound law, recorded on today's code before the
//! `gt_sound` floor swap and compared line for line after it.
//!
//! [`rows`] runs Roadside's own [`falloff::gain`] for every reach class: the
//! twelve named ones and `Within` at 3, 6, 10, 15, 20 and 25 m (the anomaly
//! size classes' voices, the two smallest of which are under 8 m, where the
//! 1 m floor matters). It needs no adapter: the swap rewrites the body of
//! `gain`, and this calls it before and after. All floats are written as hex
//! bit patterns.
//!
//! Rows, per class:
//!
//! ```text
//! class,<Reach>,<metres bits>,<floor bits>
//! grid,<Reach>,<FNV-1a of the bits of gain at d = 0.0..=1000.0 step 0.25>
//! edge,<Reach>,<d>,<gain bits>      the two floats on each side of the floor and of the reach, and each of them
//! sample,<Reach>,<d>,<gain bits>    every 50th distance of the grid
//! ```
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the keep-clear and floor swaps" --nocapture --ignored record_gain_trace
//! grep -h '^TRACE gain ' <job log> | cut -d' ' -f3- > tests/fixtures/gain_trace.csv
//! ```
//!
//! and compares it with `pwq test gain_trace_matches_the_fixture`. The
//! comparison is of strings, exact by design: the swap must give the same
//! loudness to the last bit.

use std::path::Path;

use gt_playtest::golden::{assert_lines_match, fnv1a, print_recording, read_fixture};

use super::falloff::{Reach, gain};

/// Every class, in the order the rows list them.
const CLASSES: [Reach; 18] = [
    Reach::Footstep,
    Reach::Impact,
    Reach::Wings,
    Reach::Whine,
    Reach::Voice,
    Reach::Yelp,
    Reach::Growl,
    Reach::BirdCall,
    Reach::Clink,
    Reach::Gun,
    Reach::Blast,
    Reach::Rotor,
    Reach::Within(3.0),
    Reach::Within(6.0),
    Reach::Within(10.0),
    Reach::Within(15.0),
    Reach::Within(20.0),
    Reach::Within(25.0),
];

/// The grid: 0 to 1,000 m in quarter metres (4,001 distances).
const GRID: usize = 4_001;
/// The metres between two grid distances (a power of two, so exact).
const STEP: f32 = 0.25;
/// A sample row for every this many grid distances.
const SAMPLE_EVERY: usize = 50;

/// The distances one grid point at a time.
fn grid_distance(i: usize) -> f32 {
    i as f32 * STEP
}

/// The distances that straddle `at`: two floats each side, and `at`.
fn around(at: f32) -> [f32; 5] {
    let below = at.next_down();
    let above = at.next_up();
    [below.next_down(), below, at, above, above.next_up()]
}

/// The rows of one class.
fn class_rows(reach: Reach) -> Vec<String> {
    let mut rows = vec![format!(
        "class,{reach:?},{:08x},{:08x}",
        reach.metres().to_bits(),
        reach.floor().to_bits()
    )];
    let bytes: Vec<u8> = (0..GRID)
        .flat_map(|i| gain(grid_distance(i), reach).to_bits().to_le_bytes())
        .collect();
    rows.push(format!("grid,{reach:?},{:016x}", fnv1a(&bytes)));
    for at in [reach.floor(), reach.metres()] {
        for d in around(at) {
            rows.push(format!(
                "edge,{reach:?},{d},{:08x}",
                gain(d, reach).to_bits()
            ));
        }
    }
    for i in (0..GRID).step_by(SAMPLE_EVERY) {
        let d = grid_distance(i);
        rows.push(format!(
            "sample,{reach:?},{d},{:08x}",
            gain(d, reach).to_bits()
        ));
    }
    rows
}

/// Every row in the fixture's order.
fn rows() -> Vec<String> {
    CLASSES.into_iter().flat_map(class_rows).collect()
}

/// Prints the rows, each marked for the controller's `grep` and `cut`.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_gain_trace() {
    print_recording("gain", rows());
}

/// Today's law against the committed recording, line for line.
#[test]
fn gain_trace_matches_the_fixture() {
    let path = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/gain_trace.csv"
    ));
    let recorded = read_fixture(
        path,
        "pwq test --single \"golden baseline before the keep-clear and floor swaps\" \
         --nocapture --ignored record_gain_trace",
    );
    assert_lines_match("gain_trace.csv", &recorded, &rows());
}

/// Two runs give the same rows.
#[test]
fn gain_trace_is_deterministic() {
    assert_eq!(rows(), rows());
}

/// The recording's size: per class a class row, a grid row, ten edge rows and
/// the samples (every 50th of the 4,001 distances, 81).
#[test]
fn gain_trace_has_the_planned_rows() {
    let samples = GRID.div_ceil(SAMPLE_EVERY);
    assert_eq!(samples, 81);
    assert_eq!(rows().len(), CLASSES.len() * (1 + 1 + 10 + samples));
}

/// The classes are told apart by their grids, and the edges say what the
/// law's ends are: full at the floor, gone at the reach.
#[test]
fn every_class_has_its_own_grid_and_the_edges_say_where_the_law_ends() {
    let rows = rows();
    let mut grids: Vec<&str> = rows
        .iter()
        .filter(|row| row.starts_with("grid,"))
        .filter_map(|row| row.rsplit(',').next())
        .collect();
    assert_eq!(grids.len(), CLASSES.len());
    grids.sort_unstable();
    grids.dedup();
    assert_eq!(grids.len(), CLASSES.len(), "no two classes share a grid");
    for reach in CLASSES {
        assert_eq!(gain(reach.floor(), reach), 1.0, "{reach:?} at its floor");
        assert_eq!(gain(reach.metres(), reach), 0.0, "{reach:?} at its reach");
    }
}
