//! Golden trace of the surface bake's files, recorded on today's code before
//! the `gt_surface` swap and compared line for line after it.
//!
//! [`bake_rows`] bakes every stock set at three (size, seed) runs into a
//! scratch folder and writes a row per file: the set, the size, the seed, the
//! file's name, its length in bytes and an FNV-1a hash of its bytes. The bake
//! is a pure function of its seed, so one flipped bit in one texel shows. The
//! composed shaders have their own trace in `tests/terrain_shader.rs`.
//!
//! Roadside's own sets (`sets::ROADSIDE`) have a trace of their own, `surface_bake_trace_roadside.csv`,
//! below: the stock fixture and its test are untouched, and the new sets are never rows of it.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_surface swap" --nocapture --ignored record_surface_bake_trace
//! grep -h '^TRACE bake ' <job log> | cut -d' ' -f3- > tests/fixtures/surface_bake_trace.csv
//! ```
//!
//! and compares it with `pwq test surface_bake_trace_matches_the_fixture`
//! (run it on the recording's commit as the determinism check). The comparison
//! is of strings, exact by design: the crate must write the same bytes, to the
//! last bit. Only the [`adapter`] module is ported.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Everything the `gt_surface` swap rewrites: where the stock sets and the writer come from.
mod adapter {
    use std::io;
    use std::path::Path;

    // Roadside's own bake before the swap; gt_surface's since.
    use gt_surface::bake::{RECIPES, write_set};

    use crate::surface::sets::ROADSIDE;

    /// The stock sets' names, in their order.
    pub(super) fn set_names() -> Vec<&'static str> {
        RECIPES.iter().map(|recipe| recipe.name).collect()
    }

    /// Writes set `index` baked at `size` texels from `seed` into `dir`.
    pub(super) fn bake_set(dir: &Path, index: usize, size: usize, seed: u32) -> io::Result<()> {
        let recipe = &RECIPES[index];
        write_set(dir, recipe, &recipe.bake(size, seed))
    }

    /// Roadside's own sets' names, in their order.
    pub(super) fn roadside_names() -> Vec<&'static str> {
        ROADSIDE.iter().map(|recipe| recipe.name).collect()
    }

    /// Writes Roadside's set `index` baked at `size` texels from `seed` into `dir`.
    pub(super) fn bake_roadside_set(
        dir: &Path,
        index: usize,
        size: usize,
        seed: u32,
    ) -> io::Result<()> {
        let recipe = &ROADSIDE[index];
        write_set(dir, recipe, &recipe.bake(size, seed))
    }
}

/// The (size in texels, seed) of each baked run: two sizes of one seed, and the shipped seed.
const RUNS: [(usize, u32); 3] = [(64, 9), (256, 9), (64, 1972)];

/// The fixture's header line.
const HEADER: &str = "set,size,seed,file,bytes,fnv64";

/// FNV-1a over `bytes`.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// How a set is baked into a folder: `adapter::bake_set` or `adapter::bake_roadside_set`.
type Baker = fn(&Path, usize, usize, u32) -> io::Result<()>;

/// The rows of one baked set: a row per file in a fresh scratch folder, by file name.
fn set_rows(bake: Baker, index: usize, set: &str, size: usize, seed: u32) -> Vec<String> {
    let dir: PathBuf = std::env::temp_dir().join(format!(
        "surface-trace-{}-{set}-{size}-{seed}",
        std::process::id()
    ));
    // A folder left by an earlier run of this process is not this run's.
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create the scratch folder");
    bake(&dir, index, size, seed).expect("write the set");
    let mut files: Vec<_> = fs::read_dir(&dir)
        .expect("list the scratch folder")
        .map(|entry| entry.expect("read an entry").path())
        .collect();
    files.sort();
    let rows = files
        .iter()
        .map(|path| {
            let bytes = fs::read(path).expect("read a baked file");
            let file = path
                .file_name()
                .expect("a file has a name")
                .to_string_lossy();
            format!(
                "{set},{size},{seed},{file},{},{:016x}",
                bytes.len(),
                fnv1a(&bytes)
            )
        })
        .collect();
    fs::remove_dir_all(&dir).expect("remove the scratch folder");
    rows
}

/// The header, then every run's every set: 7 sets x 3 runs x 6 files plus one.
fn bake_rows() -> Vec<String> {
    let mut rows = vec![HEADER.to_string()];
    for (size, seed) in RUNS {
        for (index, set) in adapter::set_names().into_iter().enumerate() {
            rows.extend(set_rows(adapter::bake_set, index, set, size, seed));
        }
    }
    rows
}

/// Prints the fixture's lines for the controller to keep.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_surface_bake_trace() {
    // The harness may have left its own words on the line.
    println!();
    for row in bake_rows() {
        println!("TRACE bake {row}");
    }
}

/// Today's bake against the committed recording, line for line.
#[test]
fn surface_bake_trace_matches_the_fixture() {
    let replayed = bake_rows();
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/surface_bake_trace.csv"
    );
    let text = fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no surface bake trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_surface swap\" --nocapture \
             --ignored record_surface_bake_trace"
        )
    });
    let recorded: Vec<&str> = text.lines().collect();
    for (line, (golden, new)) in recorded.iter().zip(&replayed).enumerate() {
        assert_eq!(new, golden, "surface_bake_trace.csv, line {}", line + 1);
    }
    assert_eq!(
        replayed.len(),
        recorded.len(),
        "the lines of surface_bake_trace.csv"
    );
}

/// The header, then every run's every Roadside set: 3 sets x 3 runs x 6 files plus one.
fn roadside_rows() -> Vec<String> {
    let mut rows = vec![HEADER.to_string()];
    for (size, seed) in RUNS {
        for (index, set) in adapter::roadside_names().into_iter().enumerate() {
            rows.extend(set_rows(adapter::bake_roadside_set, index, set, size, seed));
        }
    }
    rows
}

/// Prints Roadside's sets' fixture lines for the controller to keep:
///
/// ```text
/// pwq test --single "record: Roadside surface sets" --nocapture --ignored record_surface_bake_trace_roadside
/// grep -h '^TRACE bake-roadside ' <job log> | cut -d' ' -f3- > tests/fixtures/surface_bake_trace_roadside.csv
/// ```
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_surface_bake_trace_roadside() {
    // The harness may have left its own words on the line.
    println!();
    for row in roadside_rows() {
        println!("TRACE bake-roadside {row}");
    }
}

/// Roadside's sets' bake against the committed recording, line for line.
// The controller removes the `ignore` with the recording, then runs it twice (determinism).
#[test]
#[ignore = "fixture recorded at integration"]
fn surface_bake_trace_roadside_matches_the_fixture() {
    let replayed = roadside_rows();
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/surface_bake_trace_roadside.csv"
    );
    let text = fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no Roadside surface bake trace at {path} ({error}). Record it with:\n\
             pwq test --single \"record: Roadside surface sets\" --nocapture \
             --ignored record_surface_bake_trace_roadside"
        )
    });
    let recorded: Vec<&str> = text.lines().collect();
    for (line, (golden, new)) in recorded.iter().zip(&replayed).enumerate() {
        assert_eq!(
            new,
            golden,
            "surface_bake_trace_roadside.csv, line {}",
            line + 1
        );
    }
    assert_eq!(
        replayed.len(),
        recorded.len(),
        "the lines of surface_bake_trace_roadside.csv"
    );
}
