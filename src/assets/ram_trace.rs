//! Golden trace of Roadside's `ram://` fill, recorded on today's code before
//! the `gt_stream` swap and compared exactly after it.
//!
//! [`trace_rows`] runs the real fill over a scratch `assets/` of known files in
//! five scenes and keeps, one row each (`scene,kind,key,value`):
//!
//! - `two`: two files, both listed;
//! - `ten`: ten files, listed in order (the reads in flight are four at a time);
//! - `unlisted`: two files, the first listed;
//! - `missing`: one file on disk, the list holding it and a file that is not there;
//! - `empty`: one file on disk, an empty list.
//!
//! Per scene: what the splash and the streamer read (`fill,full`, `fill,failed`,
//! a `len` per measured file, a `skipped` per file left on disk); then for every
//! file on disk and every listed path, whether it is in RAM (`ram`), the FNV-1a of
//! its bytes read through the `ram://` source (`read`, or `missing`) and where
//! its `.meta` read answers from (`meta`: `ram`, `disk` or `found`). Last, which
//! source `crate::assets::uhd` names (`uhd,source`), Roadside's own name either
//! side of the swap.
//!
//! Like the fill's own tests, the trace needs 4 GiB of free RAM (the fill leaves
//! that much free and would otherwise `skip` files): the run reads the real
//! `MemAvailable`. The headroom stop is proved by the fill's own tests.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_stream swap" --nocapture --ignored record_ram_trace
//! grep -h '^TRACE ram ' <job log> | cut -d' ' -f3- > tests/fixtures/ram_trace.csv
//! ```
//!
//! (`--ignored record_r` records this trace and the route line's in one job; the
//! ragdoll trace's lines carry another tag and are not cut) and compares it with
//! `pwq test ram_trace_matches_the_fixture`. The comparison is of strings, exact
//! by design: the crate must read the same bytes and say the same things. Only
//! the [`adapter`] module is ported: how the app is built and how the fill is read.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bevy::asset::io::{AssetReaderError, Reader};
use bevy::prelude::*;
use bevy::tasks::block_on;
use gt_playtest::golden::{assert_lines_match, fnv1a, print_recording, read_fixture};

use super::uhd;

/// Everything the `gt_stream` swap changes about building and reading the fill.
mod adapter {
    use std::path::Path;

    use bevy::asset::AssetPlugin;
    use bevy::prelude::*;
    use bevy::state::app::StatesPlugin;

    use gt_stream::{RAM_SOURCE, RamDir, RamFill, RamFillPlugin};

    use crate::assets::UhdFiles;
    use crate::states::AppState;

    /// The source's name, as in `ram://models/trees/uhd/tree_birch.glb`.
    pub const SOURCE: &str = RAM_SOURCE;

    /// What the splash and the streamer read of the fill: whether it is full, the
    /// first file that failed, every file's length and the files left on disk.
    pub type FillState = (
        bool,
        Option<String>,
        Vec<(&'static str, u64)>,
        Vec<&'static str>,
    );

    /// The fill over the folder `root`: the `ram` source, the asset server, the
    /// states and the list, as the game builds them.
    pub fn fill_app(root: &str, listed: Vec<&'static str>) -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugins(RamFillPlugin {
            root: root.into(),
            ..RamFillPlugin::new(AppState::Loading)
        });
        app.add_plugins((
            AssetPlugin {
                file_path: root.into(),
                ..default()
            },
            StatesPlugin,
        ))
        .init_state::<AppState>()
        .insert_resource(UhdFiles(listed));
        app
    }

    pub fn fill_state(app: &App) -> FillState {
        let fill = app.world().resource::<RamFill>();
        (
            fill.is_full(),
            fill.failed().map(str::to_owned),
            fill.file_lens().to_vec(),
            fill.skipped().to_vec(),
        )
    }

    /// Whether the fill put the file in RAM.
    pub fn in_ram(app: &App, path: &str) -> bool {
        app.world()
            .resource::<RamDir>()
            .0
            .get_asset(Path::new(path))
            .is_some()
    }
}

use adapter::{FillState, SOURCE};

/// One scene: the files on disk (their bytes are `{name}-{index}`) and the list.
struct Scene {
    name: &'static str,
    on_disk: Vec<&'static str>,
    listed: Vec<&'static str>,
}

/// Test paths live for the whole run, as the game's list does.
fn leak(path: String) -> &'static str {
    Box::leak(path.into_boxed_str())
}

fn scenes() -> Vec<Scene> {
    let ten: Vec<&'static str> = (0..10)
        .map(|i| leak(format!("models/n/uhd/{i}.glb")))
        .collect();
    vec![
        Scene {
            name: "two",
            on_disk: vec!["models/a/uhd/one.glb", "models/b/uhd/two.glb"],
            listed: vec!["models/a/uhd/one.glb", "models/b/uhd/two.glb"],
        },
        Scene {
            name: "ten",
            on_disk: ten.clone(),
            listed: ten,
        },
        Scene {
            name: "unlisted",
            on_disk: vec!["models/u/uhd/listed.glb", "models/u/uhd/left.glb"],
            listed: vec!["models/u/uhd/listed.glb"],
        },
        Scene {
            name: "missing",
            on_disk: vec!["models/m/uhd/present.glb"],
            listed: vec!["models/m/uhd/present.glb", "models/m/uhd/gone.glb"],
        },
        Scene {
            name: "empty",
            on_disk: vec!["models/e/uhd/alone.glb"],
            listed: vec![],
        },
    ]
}

impl Scene {
    /// Every path the scene names: the files on disk, then the listed ones not
    /// among them.
    fn paths(&self) -> Vec<&'static str> {
        let mut paths = self.on_disk.clone();
        for path in &self.listed {
            if !paths.contains(path) {
                paths.push(path);
            }
        }
        paths
    }

    /// Writes the files into a fresh folder of their own. The folder is unique
    /// to the call: the tests that build the trace run in parallel threads of one
    /// process and would otherwise wipe each other's files mid-scene.
    fn write_files(&self) -> PathBuf {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "roadside-ram-trace-{}-{}-{}",
            std::process::id(),
            self.name,
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&root);
        for (i, path) in self.on_disk.iter().enumerate() {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().expect("a file inside a folder"))
                .expect("create the file's folder");
            std::fs::write(file, format!("{}-{i}", self.name)).expect("write the file");
        }
        root
    }
}

/// Updates until the fill is full or failed, pausing briefly so the IO pool can read.
fn settle(app: &mut App) -> FillState {
    for _ in 0..500 {
        app.update();
        let state = adapter::fill_state(app);
        if state.0 || state.1.is_some() {
            return state;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    panic!("the fill is still not done after 500 updates");
}

/// The file's bytes read through the `ram://` source, or `None` if it has none.
fn read_through_source(app: &App, path: &str) -> Option<Vec<u8>> {
    let server = app.world().resource::<AssetServer>();
    let source = server
        .get_source(SOURCE)
        .expect("the ram source is registered");
    block_on(async {
        let mut reader = source.reader().read(Path::new(path)).await.ok()?;
        let mut bytes = Vec::new();
        Reader::read_to_end(&mut reader, &mut bytes).await.ok()?;
        Some(bytes)
    })
}

/// Where the file's `.meta` read answers from: the bare path of RAM's `NotFound`,
/// the absolute path of the disk's, or the meta itself.
fn meta_source(app: &App, path: &str) -> &'static str {
    let server = app.world().resource::<AssetServer>();
    let source = server
        .get_source(SOURCE)
        .expect("the ram source is registered");
    match block_on(source.reader().read_meta(Path::new(path))) {
        Err(AssetReaderError::NotFound(found)) if found.is_absolute() => "disk",
        Err(AssetReaderError::NotFound(_)) => "ram",
        Err(_) => "error",
        Ok(_) => "found",
    }
}

fn scene_rows(scene: &Scene) -> Vec<String> {
    let root = scene.write_files();
    let mut app = adapter::fill_app(&root.to_string_lossy(), scene.listed.clone());
    let (full, failed, lens, skipped) = settle(&mut app);
    let name = scene.name;
    let mut rows = vec![
        format!("{name},fill,full,{full}"),
        format!("{name},fill,failed,{}", failed.as_deref().unwrap_or("-")),
    ];
    rows.extend(
        lens.iter()
            .map(|(path, len)| format!("{name},len,{path},{len}")),
    );
    rows.extend(
        skipped
            .iter()
            .map(|path| format!("{name},skipped,{path},-")),
    );
    for path in scene.paths() {
        let hash = match read_through_source(&app, path) {
            Some(bytes) => format!("{:016x}", fnv1a(&bytes)),
            None => "missing".to_owned(),
        };
        rows.push(format!("{name},ram,{path},{}", adapter::in_ram(&app, path)));
        rows.push(format!("{name},read,{path},{hash}"));
        rows.push(format!("{name},meta,{path},{}", meta_source(&app, path)));
    }
    let _ = std::fs::remove_dir_all(root);
    rows
}

/// Every row of the trace, in scene order.
fn trace_rows() -> Vec<String> {
    let mut rows: Vec<String> = scenes().iter().flat_map(scene_rows).collect();
    let tree = "models/trees/uhd/tree_birch.glb";
    // Roadside's name for where a scan loads from, on either side of the swap.
    rows.push(format!("uhd,source,{tree},{}", uhd(tree).source()));
    rows
}

const RECORD_WITH: &str = "pwq test --single \"golden baseline before the gt_stream swap\" \
                           --nocapture --ignored record_ram_trace";

#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_ram_trace() {
    print_recording("ram", trace_rows());
}

/// Today's fill against the committed recording, line for line.
#[test]
fn ram_trace_matches_the_fixture() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/ram_trace.csv");
    let recorded = read_fixture(&path, RECORD_WITH);
    assert_lines_match("ram_trace.csv", &recorded, &trace_rows());
}

#[test]
fn a_replay_gives_the_same_ram_rows() {
    assert_eq!(trace_rows(), trace_rows());
}

#[test]
fn the_ram_trace_reaches_what_it_pins() {
    let rows = trace_rows();
    let has = |row: &str| rows.iter().any(|line| line == row);
    let hash = |bytes: &str| format!("{:016x}", fnv1a(bytes.as_bytes()));

    // A listed file is in RAM, reads back its bytes and takes its meta from RAM.
    assert!(has("two,fill,full,true"));
    assert!(has("two,ram,models/a/uhd/one.glb,true"));
    assert!(has(&format!(
        "two,read,models/a/uhd/one.glb,{}",
        hash("two-0")
    )));
    assert!(has("two,meta,models/a/uhd/one.glb,ram"));
    // Ten files, every length measured and none left on disk (given the free RAM).
    assert!(has("ten,len,models/n/uhd/9.glb,5"));
    assert!(rows.iter().all(|line| !line.starts_with("ten,skipped")));
    // A file nobody listed stays on disk: not in RAM, still read, its meta from disk.
    assert!(has("unlisted,ram,models/u/uhd/left.glb,false"));
    assert!(has(&format!(
        "unlisted,read,models/u/uhd/left.glb,{}",
        hash("unlisted-1")
    )));
    assert!(has("unlisted,meta,models/u/uhd/left.glb,disk"));
    // A listed file that is not there fails the fill, and reads as missing.
    assert!(has("missing,fill,full,false"));
    assert!(has("missing,fill,failed,models/m/uhd/gone.glb"));
    assert!(has("missing,read,models/m/uhd/gone.glb,missing"));
    // An empty list gives a full fill with nothing in RAM.
    assert!(has("empty,fill,full,true"));
    assert!(has("empty,ram,models/e/uhd/alone.glb,false"));
    assert!(rows.iter().all(|line| !line.starts_with("empty,len")));
    // Roadside's scans load from the `ram` source.
    assert!(has(
        "uhd,source,models/trees/uhd/tree_birch.glb,AssetSourceId::Name(ram)"
    ));
}
