//! Golden trace of Roadside's blasts and smouldering wrecks, recorded on
//! today's code before the `gt_vfx` swap and compared line for line after it.
//!
//! Four runs, each a fresh app with Roadside's `Terrain`, stepped by a fixed
//! `Time` advance: `single` (one blast), `pair` (two blasts in one frame and
//! a third later), `uneven` (a `dt` that cycles through 1/30, 1/144, 0, 1/60
//! and 0.1, which covers the paused early return) and `smoulder` (one seen and
//! one hidden `Smoulder`, and a blast in their midst). Frames count from 0:
//! a blast is written before its frame's update, and the kit is made by one
//! update with no time before frame 0.
//!
//! Rows: `material` and `mesh` when a handle is first seen (numbered in order
//! of first sight in the run), a `frame` row every frame (roots, parts, parts
//! shown, each flash's intensity and a hash of every part's pose, visibility,
//! material and mesh) and a `part` row for every part each 60th frame. So the
//! look, the kit and the motion are all pinned.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_vfx swap" --nocapture --ignored record_blast_trace
//! grep -h '^TRACE blast ' <job log> | cut -d' ' -f3- > tests/fixtures/blast_trace.csv
//! ```
//!
//! and compares it with `pwq test blast_trace_matches_the_fixture`. The
//! comparison is of strings, exact by design: the crate must move every part
//! the same, to the last bit. Only the [`adapter`] module is ported.

use std::time::Duration;

use bevy::asset::AssetId;
use bevy::prelude::*;

use super::Terrain;

/// Everything the `gt_vfx` swap rewrites: how a blast is wired into the app.
mod adapter {
    use bevy::prelude::*;

    use super::super::Terrain;
    use super::super::explosions::{
        burn_blasts, prepare_blast_kit, set_off_blasts, smoulder_wrecks,
    };
    // Roadside's own blasts before the swap; `gt_vfx`'s since.
    pub(super) use super::super::explosions::{Blast, BlastRoot, Smoulder};

    /// Today: `terrain` as the resource, `prepare_blast_kit` at `Startup` and
    /// `(set_off_blasts, smoulder_wrecks, burn_blasts).chain()` in `Update`.
    pub(super) fn add_blasts(app: &mut App, terrain: Terrain) {
        app.insert_resource(terrain)
            .add_message::<Blast>()
            .add_systems(Startup, prepare_blast_kit)
            .add_systems(
                Update,
                (set_off_blasts, smoulder_wrecks, burn_blasts).chain(),
            );
    }
}

use adapter::{Blast, BlastRoot, Smoulder};

/// How far above the ground each blast is set off, in meters.
const BLAST_HEIGHT: f32 = 1.0;
/// A part row is written every this many frames.
const PART_EVERY: usize = 60;

/// FNV-1a over `bytes`.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// What one run has met so far: the roots, materials and meshes in order of
/// first sight.
#[derive(Default)]
struct Seen {
    roots: Vec<Entity>,
    materials: Vec<AssetId<StandardMaterial>>,
    meshes: Vec<AssetId<Mesh>>,
}

/// The place of `id` among `seen`, and whether it was just added.
fn number<T: PartialEq>(seen: &mut Vec<T>, id: T) -> (usize, bool) {
    match seen.iter().position(|known| *known == id) {
        Some(k) => (k, false),
        None => {
            seen.push(id);
            (seen.len() - 1, true)
        }
    }
}

/// Writes the rows of one frame: first sights, the frame's summary and, on
/// every 60th, each part.
fn record(world: &mut World, seen: &mut Seen, run: &str, frame: usize, rows: &mut Vec<String>) {
    let mut alive: Vec<Entity> = world
        .query_filtered::<Entity, With<BlastRoot>>()
        .iter(world)
        .collect();
    alive.sort();
    for root in &alive {
        if !seen.roots.contains(root) {
            seen.roots.push(*root);
        }
    }
    let world: &World = world;
    let mut texts = Vec::new();
    let mut flashes = Vec::new();
    let mut shown = 0;
    for (r, &root) in seen.roots.iter().enumerate() {
        if !alive.contains(&root) {
            continue;
        }
        let children = world
            .get::<Children>(root)
            .map(|children| children.to_vec())
            .unwrap_or_default();
        let mut child = 0;
        for entity in children {
            let part = world.entity(entity);
            if let Some(light) = part.get::<PointLight>() {
                flashes.push(light.intensity.to_string());
                continue;
            }
            let pose = part.get::<Transform>().expect("a part has a pose");
            let visibility = part.get::<Visibility>().expect("a part has visibility");
            let material = part
                .get::<MeshMaterial3d<StandardMaterial>>()
                .expect("a part has a material");
            let mesh = part.get::<Mesh3d>().expect("a part has a mesh");
            let (material, fresh) = number(&mut seen.materials, material.0.id());
            if fresh {
                let id = seen.materials[material];
                let values = world
                    .resource::<Assets<StandardMaterial>>()
                    .get(id)
                    .expect("the material is stored");
                rows.push(format!(
                    "material,{run},{material},{:?},{:?},{:?},{},{},{},{}",
                    values.base_color,
                    values.emissive,
                    values.alpha_mode,
                    values.metallic,
                    values.perceptual_roughness,
                    values.reflectance,
                    values.fog_enabled
                ));
            }
            let (mesh, fresh) = number(&mut seen.meshes, mesh.0.id());
            if fresh {
                let id = seen.meshes[mesh];
                let values = world
                    .resource::<Assets<Mesh>>()
                    .get(id)
                    .expect("the mesh is stored");
                let positions = values
                    .attribute(Mesh::ATTRIBUTE_POSITION)
                    .expect("the mesh has positions");
                rows.push(format!(
                    "mesh,{run},{mesh},{},{:016x}",
                    values.count_vertices(),
                    fnv1a(positions.get_bytes())
                ));
            }
            if *visibility != Visibility::Hidden {
                shown += 1;
            }
            let (t, q, s) = (pose.translation, pose.rotation, pose.scale);
            texts.push(format!(
                "{r},{child},{},{},{},{},{},{},{},{},{},{},{visibility:?},{material},{mesh}",
                t.x, t.y, t.z, q.x, q.y, q.z, q.w, s.x, s.y, s.z
            ));
            child += 1;
        }
    }
    rows.push(format!(
        "frame,{run},{frame},{},{},{shown},{},{:016x}",
        alive.len(),
        texts.len(),
        flashes.join(";"),
        fnv1a(texts.join("\n").as_bytes())
    ));
    if frame % PART_EVERY == 0 {
        rows.extend(
            texts
                .iter()
                .map(|text| format!("part,{run},{frame},{text}")),
        );
    }
}

/// A blast to write before a frame: its frame, place on the ground and size.
type Planned = (usize, f32, f32, f32);

/// The rows of one run: `frames` updates, each advanced by `dt(frame)` seconds,
/// with `blasts` written before their frames and `wrecks` spawned at the start
/// (each a `Smoulder` seed, a place and whether it is seen).
fn run_rows(
    run: &str,
    frames: usize,
    dt: impl Fn(usize) -> f64,
    blasts: &[Planned],
    wrecks: &[(u64, f32, f32, bool)],
) -> Vec<String> {
    let terrain = Terrain::new();
    let mut app = App::new();
    app.insert_resource(Time::<()>::default())
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>();
    adapter::add_blasts(&mut app, terrain.clone());
    for &(seed, x, z, seen) in wrecks {
        let ground = terrain.mesh_height_at(Vec2::new(x, z));
        let pose = Transform::from_xyz(x, ground, z).with_scale(Vec3::new(2.0, 2.3, 2.0));
        app.world_mut().spawn((
            Smoulder::new(seed),
            GlobalTransform::from(pose),
            if seen {
                InheritedVisibility::VISIBLE
            } else {
                InheritedVisibility::HIDDEN
            },
        ));
    }
    app.update();
    let mut seen = Seen::default();
    let mut rows = Vec::new();
    for frame in 0..frames {
        for &(_, x, z, size) in blasts.iter().filter(|blast| blast.0 == frame) {
            let height = terrain.mesh_height_at(Vec2::new(x, z)) + BLAST_HEIGHT;
            let at = Vec3::new(x, height, z);
            app.world_mut().write_message(Blast { at, size });
        }
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs_f64(dt(frame)));
        app.update();
        record(app.world_mut(), &mut seen, run, frame, &mut rows);
    }
    rows
}

/// Every row of the trace, in order.
fn blast_rows() -> Vec<String> {
    let steady = |_| 1.0 / 60.0;
    let uneven = [1.0 / 30.0, 1.0 / 144.0, 0.0, 1.0 / 60.0, 0.1];
    [
        run_rows("single", 660, steady, &[(0, -480.0, 210.0, 2.3)], &[]),
        run_rows(
            "pair",
            700,
            steady,
            &[
                (0, -1200.0, -640.0, 1.0),
                (0, -1193.0, -644.0, 3.5),
                (45, -1210.0, -630.0, 2.3),
            ],
            &[],
        ),
        run_rows(
            "uneven",
            400,
            |frame| uneven[frame % uneven.len()],
            &[(0, -480.0, 210.0, 2.3)],
            &[],
        ),
        run_rows(
            "smoulder",
            1_800,
            |_| 1.0 / 30.0,
            &[(100, -680.0, 100.0, 2.3)],
            &[(7, -700.0, 90.0, true), (12_345, -690.0, 95.0, false)],
        ),
    ]
    .concat()
}

/// Prints the rows, each marked for the controller's `grep` and `cut`.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_blast_trace() {
    // The harness may have left its own words on the line.
    println!();
    for line in blast_rows() {
        println!("TRACE blast {line}");
    }
}

/// The trace itself must not depend on anything but its inputs.
#[test]
fn blast_trace_is_deterministic() {
    assert_eq!(blast_rows(), blast_rows());
}

/// Today's blasts against the committed recording, line for line.
#[test]
fn blast_trace_matches_the_fixture() {
    let replayed = blast_rows();
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/blast_trace.csv"
    );
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no blast trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_vfx swap\" --nocapture \
             --ignored record_blast_trace"
        )
    });
    let recorded: Vec<&str> = text.lines().collect();
    for (line, (golden, new)) in recorded.iter().zip(&replayed).enumerate() {
        assert_eq!(new, golden, "blast_trace.csv, line {}", line + 1);
    }
    assert_eq!(
        replayed.len(),
        recorded.len(),
        "the lines of blast_trace.csv"
    );
}
