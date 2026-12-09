//! Golden trace of Roadside's scan books, recorded on today's code before the
//! `gt_stream` swap and compared bit for bit after it.
//!
//! [`rows`] drives one [`GpuScans`] through a seeded run of four thousand
//! mixed calls (asks, pins, prefills, estimates, landings, plans, driver
//! readings, the extra reserve, the entry curtain and relocations), then
//! through four scripted scenes: the entry curtain, a death and its respawn,
//! the ten-minute watchdog, the shadow reserve, and a free the driver never
//! gives back. Every call is one row: the call, its answer and the books'
//! state after it.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_stream swap" --nocapture --ignored record_stream_trace
//! grep -h '^TRACE stream ' <job log> | cut -d' ' -f3- > tests/fixtures/stream_trace.csv
//! ```
//!
//! and compares it with `pwq test stream_trace_matches_the_fixture`. The
//! comparison is of strings, exact by design: the crate must give the same
//! numbers, to the last bit. Only the [`adapter`] module is ported.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Display;

use super::{GpuScans, VramReading};

const MIB: u64 = 1 << 20;

/// The fill order the prefill walks; twelve files, `m00` to `m11`.
const ORDER: [&str; 12] = [
    "m00", "m01", "m02", "m03", "m04", "m05", "m06", "m07", "m08", "m09", "m10", "m11",
];

/// GPU bytes per file byte, as the books estimate a model not yet measured.
const BYTES_PER_FILE_BYTE: f32 = 1.65;

/// Everything the `gt_stream` swap rewrites: the calls whose names change.
mod adapter {
    use bevy::prelude::Handle;

    use super::GpuScans;

    pub fn still_relocating(books: &mut GpuScans, now: f32) {
        books.mourning(now);
    }

    pub fn relocated(books: &mut GpuScans, now: f32) {
        books.respawned(now);
    }

    pub fn relocation_room(books: &GpuScans) -> bool {
        books.respawn_room()
    }

    pub fn is_relocating(books: &GpuScans) -> bool {
        !books.is_idle_of_relocation()
    }

    pub fn extra_room(books: &GpuScans, bytes: u64, cap_gb: Option<f32>) -> bool {
        books.shadow_room(bytes, cap_gb)
    }

    pub fn reserve_extra(books: &mut GpuScans, bytes: u64, cap_gb: Option<f32>) -> bool {
        books.reserve_shadows(bytes, cap_gb)
    }

    pub fn extra_reserved(books: &GpuScans) -> bool {
        books.shadows_reserved()
    }

    pub fn release_extra(books: &mut GpuScans) {
        books.release_shadows();
    }

    /// The load finished with `bytes` on the GPU and the render world confirmed it.
    pub fn land(books: &mut GpuScans, path: &'static str, bytes: u64) {
        books.measured(path, Some(bytes));
        books.insert_resident(path, Handle::default());
    }

    pub fn last_shown(books: &GpuScans, path: &'static str) -> Option<f32> {
        books.last_shown(path)
    }
}

/// GiB as bytes, as the books count them.
fn gib(gb: f32) -> u64 {
    (gb.max(0.0) * (1u64 << 30) as f32) as u64
}

/// A linear congruential generator. Its low bits repeat with a short period,
/// so every draw takes the high ones.
struct Lcg(u32);

impl Lcg {
    fn below(&mut self, n: u32) -> u32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) % n
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u32) as usize]
    }
}

fn shown<T: Display>(value: Option<T>) -> String {
    value.map_or_else(|| "-".to_string(), |value| value.to_string())
}

fn list(paths: &[&str]) -> String {
    if paths.is_empty() {
        "-".to_string()
    } else {
        paths.join(";")
    }
}

/// A book and the rows of the calls made on it, one row a call.
struct Recorder {
    kind: &'static str,
    now: f32,
    books: GpuScans,
    rows: Vec<String>,
    /// Models a plan started loading that have not landed or left.
    loading: BTreeSet<&'static str>,
    /// What each estimate says the GPU holds, for the landings.
    sizes: BTreeMap<&'static str, u64>,
}

impl Recorder {
    fn new(kind: &'static str, books: GpuScans) -> Self {
        Self {
            kind,
            now: 0.0,
            books,
            rows: Vec::new(),
            loading: BTreeSet::new(),
            sizes: BTreeMap::new(),
        }
    }

    fn advance(&mut self, seconds: f32) {
        self.now += seconds;
    }

    fn set_now(&mut self, now: f32) {
        self.now = now;
    }

    /// The books as the row leaves them; `path` is the call's model, if it had one.
    fn state(&self, path: Option<&'static str>) -> String {
        let books = &self.books;
        format!(
            "b={}|u={}|r={}|du={}|set={}|rr={}|rel={}|x={}|np={}|ls={}",
            books.budget(),
            books.used(),
            books.resident_bytes(),
            shown(books.driver_usage()),
            books.settled(),
            adapter::relocation_room(books),
            adapter::is_relocating(books),
            adapter::extra_reserved(books),
            shown(books.next_prefill(&ORDER)),
            shown(path.and_then(|path| adapter::last_shown(books, path))),
        )
    }

    fn row(&mut self, op: &str, args: String, result: String, path: Option<&'static str>) {
        let line = format!(
            "{},{},{},{},{},{},{}",
            self.kind,
            self.rows.len(),
            self.now,
            op,
            args,
            result,
            self.state(path),
        );
        self.rows.push(line);
    }

    fn idle(&mut self, op: &str) {
        self.row(op, "-".into(), "-".into(), None);
    }

    fn want(&mut self, path: &'static str, distance: f32) {
        self.books.want(path, distance);
        self.row("want", format!("{path};{distance}"), "-".into(), Some(path));
    }

    fn pin(&mut self, path: &'static str) {
        self.books.pin(path);
        self.row("pin", path.into(), "-".into(), Some(path));
    }

    /// Prefills what the books propose, if they propose anything.
    fn prefill_next(&mut self) {
        let next = self.books.next_prefill(&ORDER);
        if let Some(path) = next {
            self.books.prefill(path);
        }
        self.row("prefill", shown(next), "-".into(), next);
    }

    fn near(&mut self, path: &'static str, distance: f32) {
        self.books.near(path, distance);
        self.row("near", format!("{path};{distance}"), "-".into(), Some(path));
    }

    fn estimate(&mut self, path: &'static str, file_len: u64) {
        self.books.estimate(path, file_len);
        self.sizes
            .insert(path, (file_len as f32 * BYTES_PER_FILE_BYTE) as u64);
        self.row(
            "estimate",
            format!("{path};{file_len}"),
            "-".into(),
            Some(path),
        );
    }

    fn plan(&mut self) {
        let admission = self.books.plan(self.now);
        self.loading.extend(admission.load.iter().copied());
        for path in &admission.evict {
            self.loading.remove(path);
        }
        let result = format!(
            "load={};evict={}",
            list(&admission.load),
            list(&admission.evict)
        );
        self.row("plan", "-".into(), result, None);
    }

    /// The model's load finished with `bytes` and the render world confirmed it;
    /// nothing happens to a model the plans did not start loading.
    fn land(&mut self, path: Option<&'static str>, bytes: u64) {
        let landed = path.filter(|path| self.loading.remove(path));
        if let Some(path) = landed {
            adapter::land(&mut self.books, path, bytes);
        }
        let result = if landed.is_some() { "landed" } else { "none" };
        self.row(
            "land",
            format!("{};{bytes}", shown(path)),
            result.into(),
            path,
        );
    }

    /// Lands the model loading first at the size its estimate gave.
    fn land_first(&mut self) {
        let first = self.loading.first().copied();
        let bytes = first.and_then(|path| self.sizes.get(path)).copied();
        self.land(first, bytes.unwrap_or(0));
    }

    /// A driver reading of `usage` bytes in a `budget` bytes heap, taken whole.
    fn reading(&mut self, usage: u64, budget: u64, cap: Option<u64>) {
        let reading = VramReading {
            budget,
            usage,
            card: gib(6.0),
        };
        self.books.note_usage(usage, budget);
        let taken = self.books.apply_reading(reading, cap, self.now);
        self.row(
            "reading",
            format!("{usage};{budget};{}", shown(cap)),
            taken.to_string(),
            None,
        );
    }

    /// A reading with `rest` bytes in use beside the resident models.
    fn rest_reading(&mut self, rest: u64, budget: u64, cap: Option<u64>) {
        self.reading(self.books.resident_bytes() + rest, budget, cap);
    }

    /// Only the usage the driver shows; the budget stays what it was.
    fn usage(&mut self, usage: u64, budget: u64) {
        self.books.note_usage(usage, budget);
        self.row("usage", format!("{usage};{budget}"), "-".into(), None);
    }

    fn extra_room(&mut self, bytes: u64, cap_gb: Option<f32>) {
        let fits = adapter::extra_room(&self.books, bytes, cap_gb);
        self.row(
            "extra_room",
            format!("{bytes};{}", shown(cap_gb)),
            fits.to_string(),
            None,
        );
    }

    fn reserve_extra(&mut self, bytes: u64, cap_gb: Option<f32>) {
        let fits = adapter::reserve_extra(&mut self.books, bytes, cap_gb);
        self.row(
            "reserve_extra",
            format!("{bytes};{}", shown(cap_gb)),
            fits.to_string(),
            None,
        );
    }

    fn release_extra(&mut self) {
        adapter::release_extra(&mut self.books);
        self.idle("release_extra");
    }

    fn allocation_room(&mut self, bytes: u64, cap_gb: Option<f32>) {
        let fits = self.books.allocation_room(bytes, cap_gb);
        self.row(
            "allocation_room",
            format!("{bytes};{}", shown(cap_gb)),
            fits.to_string(),
            None,
        );
    }

    fn entered(&mut self) {
        self.books.entered();
        self.idle("entered");
    }

    fn relocating(&mut self) {
        self.books.relocating(self.now);
        self.idle("relocating");
    }

    fn still_relocating(&mut self) {
        adapter::still_relocating(&mut self.books, self.now);
        self.idle("still_relocating");
    }

    fn relocated(&mut self) {
        adapter::relocated(&mut self.books, self.now);
        self.idle("relocated");
    }
}

/// Four thousand seeded calls on twelve models in 3 GiB, behind the entry curtain.
fn seeded() -> Vec<String> {
    let mut rec = Recorder::new("seeded", GpuScans::entering(gib(3.0)));
    let mut rng = Lcg(0x2545_F491);
    for path in ORDER {
        let file_len = (u64::from(rng.below(400)) + 20) << 20;
        rec.estimate(path, file_len);
    }
    for _ in 0..4_000 {
        rec.advance(rng.pick(&[0.05, 0.25, 1.0, 2.0]));
        let path = rng.pick(&ORDER);
        match rng.below(100) {
            0..=24 => rec.want(path, rng.pick(&[-5.0, 0.0, 10.0, 39.0, 120.0])),
            25..=27 => rec.pin(path),
            28..=32 => rec.prefill_next(),
            33..=37 => rec.near(path, rng.pick(&[0.0, 250.0, 499.0, 600.0, f32::INFINITY])),
            38..=39 => rec.estimate(path, (u64::from(rng.below(400)) + 20) << 20),
            40..=49 => seeded_land(&mut rec, &mut rng),
            50..=63 => rec.plan(),
            64..=71 => seeded_reading(&mut rec, &mut rng),
            72..=75 => seeded_extra(&mut rec, &mut rng),
            76..=77 => {
                let bytes = u64::from(256 + rng.below(769)) * MIB;
                rec.allocation_room(bytes, rng.pick(&[None, Some(4.5)]));
            }
            78 => rec.entered(),
            79..=81 => rec.relocating(),
            82..=84 => rec.still_relocating(),
            85..=87 => rec.relocated(),
            88..=93 => rec.idle("idle"),
            _ => {
                rec.advance(10.0 + rng.below(61) as f32);
                rec.idle("jump");
            }
        }
    }
    rec.rows
}

/// Lands one of the models the plans started loading, off its estimate by up to 63 MiB.
fn seeded_land(rec: &mut Recorder, rng: &mut Lcg) {
    let waiting = rec.loading.len();
    let path = (waiting > 0)
        .then(|| rec.loading.iter().nth(rng.below(waiting as u32) as usize))
        .flatten()
        .copied();
    let estimate = path
        .and_then(|path| rec.sizes.get(path))
        .copied()
        .unwrap_or(0);
    let off = u64::from(rng.below(64)) << 20;
    let bytes = if rng.below(2) == 0 {
        estimate + off
    } else {
        estimate.saturating_sub(off)
    };
    rec.land(path, bytes);
}

/// A reading with 1.5 to 2.5 GiB beside the models in a heap of 5.5 to 6 GiB, the player's cap on or off.
fn seeded_reading(rec: &mut Recorder, rng: &mut Lcg) {
    let rest = gib(1.5) + u64::from(rng.below(1024)) * MIB;
    let budget = gib(5.5) + u64::from(rng.below(512)) * MIB;
    let cap = rng.pick(&[None, Some(gib(4.5))]);
    rec.rest_reading(rest, budget, cap);
}

fn seeded_extra(rec: &mut Recorder, rng: &mut Lcg) {
    let bytes = u64::from(256 + rng.below(769)) * MIB;
    let cap_gb = rng.pick(&[None, Some(4.5)]);
    match rng.below(4) {
        0 => rec.extra_room(bytes, cap_gb),
        1 | 2 => rec.reserve_extra(bytes, cap_gb),
        _ => rec.release_extra(),
    }
}

/// Behind the entry curtain: prefills fill the room the headroom leaves, the
/// curtain lifts, and wants fill the rest.
fn curtain() -> Vec<String> {
    let mut rec = Recorder::new("curtain", GpuScans::entering(gib(2.0)));
    let models = &ORDER[..5];
    for &path in models {
        rec.estimate(path, 300 * MIB);
    }
    for _ in 0..20 {
        rec.advance(1.0);
        rec.prefill_next();
        rec.plan();
        rec.land_first();
    }
    rec.entered();
    for _ in 0..10 {
        rec.advance(1.0);
        for &path in models {
            rec.want(path, 0.0);
        }
        rec.plan();
        rec.land_first();
    }
    rec.rows
}

/// A death with three models on the GPU: they leave while the driver shows too
/// little free, a model wanted through the splash waits, and the respawn
/// settles for three seconds.
fn death() -> Vec<String> {
    let mut rec = Recorder::new("death", GpuScans::new(gib(2.0)));
    for &path in &ORDER[..3] {
        rec.estimate(path, 200 * MIB);
        rec.want(path, 0.0);
        rec.plan();
        rec.land_first();
        rec.advance(1.0);
    }
    let waiting = ORDER[3];
    rec.estimate(waiting, 200 * MIB);
    rec.set_now(10.0);
    rec.relocating();
    for frame in 0..30 {
        rec.advance(1.0);
        let usage = if frame < 8 { gib(5.5) } else { gib(5.2) };
        rec.usage(usage, gib(6.0));
        if (5..=20).contains(&frame) {
            rec.still_relocating();
        }
        rec.plan();
    }
    rec.set_now(40.0);
    rec.relocated();
    for _ in 0..6 {
        rec.advance(1.0);
        rec.want(waiting, 0.0);
        rec.plan();
    }
    rec.rows
}

/// A death whose splash never shows: the hold releases itself after ten minutes.
fn watchdog() -> Vec<String> {
    let mut rec = Recorder::new("watchdog", GpuScans::new(gib(2.0)));
    let waiting = ORDER[0];
    rec.estimate(waiting, 200 * MIB);
    rec.relocating();
    for _ in 0..700 {
        rec.advance(1.0);
        rec.want(waiting, 0.0);
        rec.plan();
    }
    rec.rows
}

/// A model wanted while the extra reserve holds 1 GiB of the room it needs,
/// and again once the reserve is released.
fn extra() -> Vec<String> {
    let mut rec = Recorder::new("extra", GpuScans::new(gib(3.0)));
    for &path in &ORDER[..2] {
        rec.estimate(path, 400 * MIB);
        rec.want(path, 0.0);
        rec.plan();
        rec.land_first();
        rec.advance(1.0);
    }
    let late = ORDER[2];
    rec.estimate(late, 500 * MIB);
    let (rest, budget) = (gib(2.0), gib(5.5));
    rec.rest_reading(rest, budget, None);
    rec.extra_room(gib(1.0), None);
    for _ in 0..10 {
        rec.advance(1.0);
        rec.rest_reading(rest, budget, None);
        rec.reserve_extra(gib(1.0), None);
        rec.want(late, 0.0);
        rec.plan();
    }
    rec.release_extra();
    for _ in 0..2 {
        rec.advance(1.0);
        rec.rest_reading(rest, budget, None);
        rec.want(late, 0.0);
        rec.plan();
    }
    rec.rows
}

/// A model the budget dropped whose bytes the driver keeps in its usage for
/// forty seconds: a wanted model loads into that room, and the next readings
/// show it reused, then not.
fn stuck() -> Vec<String> {
    let mut rec = Recorder::new("stuck", GpuScans::new(250 * MIB));
    let [a, b, c, d, e, ..] = ORDER;
    for (path, at) in [(a, 0.0), (b, 10.0)] {
        rec.set_now(at);
        rec.estimate(path, 60 * MIB);
        rec.want(path, 0.0);
        rec.plan();
        rec.land(Some(path), 100 * MIB);
    }
    let usage = gib(2.5) + 200 * MIB;
    let full = usage + gib(0.5);
    let tighter = full - 50 * MIB;
    rec.set_now(20.0);
    rec.reading(usage, full, None);
    rec.set_now(21.0);
    rec.reading(usage, tighter, None);
    rec.plan();
    for _ in 0..8 {
        rec.advance(5.0);
        rec.reading(usage, tighter, None);
    }
    rec.estimate(c, 18 * MIB);
    rec.want(c, 0.0);
    rec.plan();
    rec.land(Some(c), 30 * MIB);
    // The driver's usage did not rise: c took over some of a's bytes.
    rec.advance(1.0);
    rec.reading(usage, tighter, None);
    rec.estimate(d, 6 * MIB);
    rec.want(d, 0.0);
    rec.plan();
    rec.land(Some(d), 10 * MIB);
    // The usage rose by all of it: they went to new blocks.
    let fresh = usage + 40 * MIB;
    rec.advance(1.0);
    rec.reading(fresh, tighter, None);
    rec.estimate(e, 6 * MIB);
    rec.want(e, 0.0);
    rec.plan();
    rec.advance(30.0);
    rec.reading(fresh, tighter, None);
    rec.want(e, 0.0);
    rec.plan();
    rec.rows
}

/// Every row of the trace: the seeded run (12 estimates and 4,000 calls),
/// then the scenes (136, 103, 1,402, 58 and 35 rows).
fn rows() -> Vec<String> {
    [seeded(), curtain(), death(), watchdog(), extra(), stuck()].concat()
}

// --- the tests ---

/// Prints the fixture, each line marked for the controller's `grep` and `cut`.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_stream_trace() {
    // The harness may have left its own words on the line.
    println!();
    for line in rows() {
        println!("TRACE stream {line}");
    }
}

/// The trace is as long as it was laid out to be, and reaches what it is
/// there to pin: a trace that never evicted would compare equal and prove
/// nothing about eviction.
#[test]
fn the_trace_reaches_what_it_pins() {
    let rows = rows();
    assert_eq!(rows.len(), 4_012 + 136 + 103 + 1_402 + 58 + 35);
    let some = |kind: &str, op: &str, needle: &str| {
        rows.iter().any(|row| {
            let mut fields = row.split(',');
            fields.next() == Some(kind) && fields.nth(2) == Some(op) && row.contains(needle)
        })
    };
    assert!(some("seeded", "plan", "load=m"), "a plan loads");
    assert!(some("seeded", "plan", "evict=m"), "a plan evicts");
    assert!(some("seeded", "reading", ",true,"), "a reading is taken");
    assert!(
        some("extra", "reserve_extra", ",true,"),
        "a reserve is held"
    );
    assert!(some("extra", "plan", "x=true"), "the reserve stands");
    assert!(some("death", "plan", "evict=m"), "a death drops models");
    assert!(some("death", "plan", "rel=false"), "a relocation ends");
    assert!(some("watchdog", "plan", "rel=true"), "the hold stands");
    assert!(
        some("watchdog", "plan", "rel=false"),
        "the watchdog lets go"
    );
}

/// Today's books against the committed recording, line for line.
#[test]
fn stream_trace_matches_the_fixture() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/stream_trace.csv"
    );
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no stream trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_stream swap\" --nocapture \
             --ignored record_stream_trace"
        )
    });
    let recorded: Vec<&str> = text.lines().collect();
    let replayed = rows();
    for (line, (golden, new)) in recorded.iter().zip(&replayed).enumerate() {
        assert_eq!(new, golden, "stream_trace.csv, line {}", line + 1);
    }
    assert_eq!(
        replayed.len(),
        recorded.len(),
        "the lines of stream_trace.csv"
    );
}
