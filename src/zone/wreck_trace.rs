//! Golden trace of Roadside's wreck bends, recorded on today's code before the
//! `gt_vfx` swap and compared line for line after it.
//!
//! [`wreck_rows`] writes, one row per line: the seed hash (`mix`, `unit`); what
//! `choose` gives every anomaly kind on two boxes at eight seeds; the four
//! point bends at 64 hashed points, degenerate axes and lengths included; and
//! each fixed and chosen deformation run over two vertex sets (a lattice and a
//! hashed cloud) at six progresses and three placements, as a hash of every
//! attribute's bits; and the same deformations through `deformed_mesh`. Every
//! row is a pure function of its inputs, so one flipped bit shows.
//!
//! The controller records the fixture:
//!
//! ```text
//! pwq test --single "golden baseline before the gt_vfx swap" --nocapture --ignored record_wreck_trace
//! grep -h '^TRACE wreck ' <job log> | cut -d' ' -f3- > tests/fixtures/wreck_trace.csv
//! ```
//!
//! and compares it with `pwq test wreck_trace_matches_the_fixture`. The
//! comparison is of strings, exact by design: the crate must bend every vertex
//! the same, to the last bit. Only the [`adapter`] module is ported.

use bevy::asset::RenderAssetUsages;
use bevy::math::Affine3A;
use bevy::mesh::{Indices, MeshVertexAttribute, PrimitiveTopology};
use bevy::prelude::*;

use super::AnomalyKind;
use crate::world::lattice_hash;

/// Everything the `gt_vfx` swap rewrites: where the bends and `choose` come from.
mod adapter {
    // Roadside's own bends before the swap; `gt_vfx`'s since.
    use super::super::AnomalyKind;
    pub(super) use super::super::wreck::{Encounter, Hull};
    use gt_vfx::Footprint;
    pub(super) use gt_vfx::{
        Deformation, VertexData, deformed_mesh, mix, sag, scorch, squash, twist, unit,
    };

    /// Today `Deformation::choose`; after R3 `wreck::choose`.
    pub(super) fn choose(kind: AnomalyKind, at: &Encounter) -> Option<Deformation> {
        super::super::wreck::choose(kind, at)
    }

    /// The four deformations of today's tests.
    pub(super) fn fixed() -> [Deformation; 4] {
        use bevy::prelude::{Vec2, Vec3};
        [
            Deformation::Squash {
                footprint: Footprint {
                    center: Vec2::new(0.0, 2.0),
                    radius: 1.5,
                },
                top: 1.8,
                ground: 0.0,
            },
            Deformation::Twist {
                origin: Vec3::new(0.0, 0.9, -2.5),
                axis: Vec3::Z,
                len: 5.0,
                turns: 1.25,
            },
            Deformation::Sag {
                center: Vec3::new(0.9, 0.35, 1.6),
                depth: 0.5,
            },
            Deformation::Scorch {
                amount: 0.8,
                seed: 7,
            },
        ]
    }

    /// `squash cx cz r top ground` | `twist ox oy oz ax ay az len turns` |
    /// `sag x y z depth` | `scorch amount seed`.
    pub(super) fn describe(deformation: &Deformation) -> String {
        match *deformation {
            Deformation::Squash {
                footprint,
                top,
                ground,
            } => format!(
                "squash {} {} {} {top} {ground}",
                footprint.center.x, footprint.center.y, footprint.radius
            ),
            Deformation::Twist {
                origin,
                axis,
                len,
                turns,
            } => format!(
                "twist {} {} {} {} {} {} {len} {turns}",
                origin.x, origin.y, origin.z, axis.x, axis.y, axis.z
            ),
            Deformation::Sag { center, depth } => {
                format!("sag {} {} {} {depth}", center.x, center.y, center.z)
            }
            Deformation::Scorch { amount, seed } => format!("scorch {amount} {seed}"),
        }
    }
}

use adapter::{Deformation, Encounter, Hull, VertexData};

/// The seeds `choose` and the seed hash are asked at.
const SEEDS: [u64; 8] = [0, 1, 2, 7, 42, 12_345, 1 << 40, u64::MAX];
/// How far through its wreck each bend is taken.
const PROGRESSES: [f32; 6] = [0.0, 0.25, 0.5, 0.999, 1.0, 1.5];
/// Points in each primitive's cloud, and vertices in the bent cloud.
const POINTS: i32 = 64;
const CLOUD: i32 = 2_000;

/// FNV-1a over `bytes`.
fn fnv1a(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// FNV-1a over the bits of each float, in order.
fn bits(values: impl IntoIterator<Item = f32>) -> u64 {
    let bytes: Vec<u8> = values
        .into_iter()
        .flat_map(|value| value.to_bits().to_le_bytes())
        .collect();
    fnv1a(&bytes)
}

fn hash_vec3s(vectors: &[Vec3]) -> u64 {
    bits(vectors.iter().flat_map(|v| v.to_array()))
}

fn hash_vec4s(vectors: &[Vec4]) -> u64 {
    bits(vectors.iter().flat_map(|v| v.to_array()))
}

fn hash_colors(colors: &[[f32; 4]]) -> u64 {
    bits(colors.iter().flatten().copied())
}

/// `seed,<x>,<mix(x)>,<unit(mix(x))>`.
fn seed_rows() -> Vec<String> {
    SEEDS
        .iter()
        .map(|&x| {
            format!(
                "seed,{x},{},{}",
                adapter::mix(x),
                adapter::unit(adapter::mix(x))
            )
        })
        .collect()
}

/// The two boxes `choose` is asked on: a long one and a wide one.
fn boxes() -> [(&'static str, Hull, Vec2); 2] {
    [
        (
            "long",
            Hull {
                min: Vec3::new(-1.0, 0.0, -2.5),
                max: Vec3::new(1.0, 1.8, 2.5),
            },
            Vec2::new(0.0, 1.0),
        ),
        (
            "wide",
            Hull {
                min: Vec3::new(-3.0, 0.0, -1.0),
                max: Vec3::new(3.0, 1.0, 1.0),
            },
            Vec2::new(2.0, 0.0),
        ),
    ]
}

fn encounter(hull: Hull, center: Vec2, seed: u64) -> Encounter {
    Encounter {
        hull,
        center,
        radius: AnomalyKind::MosquitoBald.radius(),
        wheel: Vec3::new(0.9, 0.35, 1.6),
        seed,
    }
}

/// `choose,<box>,<kind>,<seed>,<description or none>`.
fn choose_rows() -> Vec<String> {
    let mut rows = Vec::new();
    for (name, hull, center) in boxes() {
        for kind in AnomalyKind::ALL {
            for seed in SEEDS {
                let described = adapter::choose(kind, &encounter(hull, center, seed))
                    .map_or_else(|| "none".to_string(), |d| adapter::describe(&d));
                rows.push(format!("choose,{name},{kind:?},{seed},{described}"));
            }
        }
    }
    rows
}

/// 64 points over and around the test hull, from the lattice hash.
fn points() -> Vec<Vec3> {
    (0..POINTS)
        .map(|i| {
            Vec3::new(
                -3.0 + 6.0 * lattice_hash(i, 0, 11),
                -0.5 + 3.0 * lattice_hash(i, 1, 11),
                -4.0 + 8.0 * lattice_hash(i, 2, 11),
            )
        })
        .collect()
}

/// `prim,<name>,<i>,<x>,<y>,<z>` (and `,<r>,<g>,<b>,<a>` for a scorch).
fn primitive_rows() -> Vec<String> {
    let axis_origin = Vec3::new(0.0, 0.9, -2.5);
    let bends: [(&str, Box<dyn Fn(Vec3) -> Vec3>); 5] = [
        (
            "squash",
            Box::new(|p| adapter::squash(p, 0.4, |q| q.x - 0.5)),
        ),
        (
            "twist-slanted",
            Box::new(move |p| adapter::twist(p, axis_origin, Vec3::new(0.3, 0.1, 1.0), 1.3, 5.0)),
        ),
        (
            "twist-no-axis",
            Box::new(move |p| adapter::twist(p, axis_origin, Vec3::ZERO, 1.0, 5.0)),
        ),
        (
            "twist-no-length",
            Box::new(move |p| adapter::twist(p, axis_origin, Vec3::Z, -0.4, 0.0)),
        ),
        (
            "sag",
            Box::new(|p| adapter::sag(p, Vec3::new(0.9, 0.35, 1.6), 0.5)),
        ),
    ];
    let points = points();
    let mut rows = Vec::new();
    for (name, bend) in &bends {
        for (i, &p) in points.iter().enumerate() {
            let q = bend(p);
            rows.push(format!("prim,{name},{i},{},{},{}", q.x, q.y, q.z));
        }
    }
    for (name, amount, seed) in [("scorch-a", 0.8, 7), ("scorch-b", 0.3, 12_345)] {
        for (i, &p) in points.iter().enumerate() {
            let [r, g, b, a] = adapter::scorch(p, amount, seed);
            rows.push(format!(
                "prim,{name},{i},{},{},{},{r},{g},{b},{a}",
                p.x, p.y, p.z
            ));
        }
    }
    rows
}

/// Vertices over the hull with assorted normals and baked tangents, as the
/// tests' lattice.
fn lattice() -> VertexData {
    let normals = [
        Vec3::X,
        Vec3::Y,
        Vec3::NEG_Z,
        Vec3::new(1.0, 2.0, 3.0).normalize(),
        Vec3::new(-2.0, 1.0, -1.0).normalize(),
    ];
    let mut data = VertexData::default();
    let mut tangents = Vec::new();
    for xi in 0..5 {
        for yi in 0..5 {
            for zi in 0..11 {
                let n = normals[(xi + yi + zi) % normals.len()];
                data.positions.push(Vec3::new(
                    -1.0 + 0.5 * xi as f32,
                    0.1 + 0.4 * yi as f32,
                    -2.4 + 0.48 * zi as f32,
                ));
                data.normals.push(n);
                tangents.push(n.any_orthonormal_vector().extend(1.0));
            }
        }
    }
    data.tangents = Some(tangents);
    data
}

/// 2,000 vertices scattered over the same space, with tangents of both parities.
fn cloud() -> VertexData {
    let mut data = VertexData::default();
    let mut tangents = Vec::new();
    for i in 0..CLOUD {
        data.positions.push(Vec3::new(
            -3.0 + 6.0 * lattice_hash(i, 0, 21),
            -0.5 + 3.0 * lattice_hash(i, 0, 22),
            -4.0 + 8.0 * lattice_hash(i, 0, 23),
        ));
        let n = Vec3::new(
            lattice_hash(i, 0, 24) - 0.5,
            lattice_hash(i, 0, 25) - 0.5,
            lattice_hash(i, 0, 26) - 0.5,
        )
        .normalize_or(Vec3::Y);
        data.normals.push(n);
        let parity = if i % 2 == 0 { 1.0 } else { -1.0 };
        tangents.push(n.any_orthonormal_vector().extend(parity));
    }
    data.tangents = Some(tangents);
    data
}

/// The four fixed deformations, then every one `choose` gives the long box at
/// seeds 0, 7 and 42, named `fixed-<k>` and `<kind>-<seed>`.
fn bend_cases() -> Vec<(String, Deformation)> {
    let mut cases: Vec<_> = adapter::fixed()
        .into_iter()
        .enumerate()
        .map(|(k, deformation)| (format!("fixed-{k}"), deformation))
        .collect();
    let [(_, hull, center), _] = boxes();
    for kind in AnomalyKind::ALL {
        for seed in [0, 7, 42] {
            if let Some(deformation) = adapter::choose(kind, &encounter(hull, center, seed)) {
                cases.push((format!("{kind:?}-{seed}"), deformation));
            }
        }
    }
    cases
}

/// `bend,<set>,<case>,<progress>,<placement>,<count>,<positions>,<normals>,<tangents or ->,<colors or ->`,
/// each a hash of the bits.
fn bend_rows() -> Vec<String> {
    let moved =
        Affine3A::from_rotation_translation(Quat::from_rotation_y(0.7), Vec3::new(0.3, 0.2, -0.4));
    let placements = [
        ("identity", Affine3A::IDENTITY),
        ("moved", moved),
        ("scaled", Affine3A::from_scale(Vec3::splat(0.01)) * moved),
    ];
    let cases = bend_cases();
    let mut rows = Vec::new();
    for (set, source) in [("lattice", lattice()), ("cloud", cloud())] {
        for (case, deformation) in &cases {
            for progress in PROGRESSES {
                for (placement, to_hull) in placements {
                    let bent = source.deformed(deformation, progress, to_hull);
                    let tangents = bent
                        .tangents
                        .as_ref()
                        .map_or("-".to_string(), |t| format!("{:016x}", hash_vec4s(t)));
                    let colors = bent
                        .colors
                        .as_ref()
                        .map_or("-".to_string(), |c| format!("{:016x}", hash_colors(c)));
                    rows.push(format!(
                        "bend,{set},{case},{progress},{placement},{},{:016x},{:016x},{tangents},{colors}",
                        bent.positions.len(),
                        hash_vec3s(&bent.positions),
                        hash_vec3s(&bent.normals),
                    ));
                }
            }
        }
    }
    rows
}

/// The lattice as a mesh, with UVs and indices, as the tests' `lattice_mesh`.
fn lattice_mesh() -> Mesh {
    let data = lattice();
    let uvs: Vec<[f32; 2]> = data
        .positions
        .iter()
        .map(|p| [p.x * 0.5 + 0.5, p.z * 0.2 + 0.5])
        .collect();
    let mut mesh = Mesh::new(PrimitiveTopology::PointList, RenderAssetUsages::default());
    data.write_to(&mut mesh)
        .expect("a fresh mesh takes attributes");
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
    mesh.insert_indices(Indices::U32(
        (0..data.positions.len() as u32).collect::<Vec<_>>(),
    ));
    mesh
}

/// `mesh,<case>,<attribute>,<hash>`: FNV-1a over an attribute's bytes after
/// `deformed_mesh`, `-` where the attribute is absent.
fn mesh_rows() -> Vec<String> {
    let moved =
        Affine3A::from_rotation_translation(Quat::from_rotation_y(0.7), Vec3::new(0.3, 0.2, -0.4));
    let attributes: [(&str, MeshVertexAttribute); 4] = [
        ("POSITION", Mesh::ATTRIBUTE_POSITION),
        ("NORMAL", Mesh::ATTRIBUTE_NORMAL),
        ("TANGENT", Mesh::ATTRIBUTE_TANGENT),
        ("COLOR", Mesh::ATTRIBUTE_COLOR),
    ];
    let mut rows = Vec::new();
    for (k, deformation) in adapter::fixed().iter().enumerate() {
        let mesh = adapter::deformed_mesh(&lattice_mesh(), deformation, 0.8, moved)
            .expect("the lattice mesh has its data");
        for (name, attribute) in &attributes {
            let hash = mesh
                .attribute(*attribute)
                .map_or("-".to_string(), |values| {
                    format!("{:016x}", fnv1a(values.get_bytes()))
                });
            rows.push(format!("mesh,fixed-{k},{name},{hash}"));
        }
    }
    rows
}

/// Every row of the trace, in order.
fn wreck_rows() -> Vec<String> {
    [
        seed_rows(),
        choose_rows(),
        primitive_rows(),
        bend_rows(),
        mesh_rows(),
    ]
    .concat()
}

/// Prints the rows, each marked for the controller's `grep` and `cut`.
#[test]
#[ignore = "records the fixture; the controller runs it"]
fn record_wreck_trace() {
    // The harness may have left its own words on the line.
    println!();
    for line in wreck_rows() {
        println!("TRACE wreck {line}");
    }
}

/// The trace itself must not depend on anything but its inputs.
#[test]
fn wreck_trace_is_deterministic() {
    assert_eq!(wreck_rows(), wreck_rows());
}

/// Today's bends against the committed recording, line for line.
#[test]
fn wreck_trace_matches_the_fixture() {
    let replayed = wreck_rows();
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/wreck_trace.csv"
    );
    let text = std::fs::read_to_string(path).unwrap_or_else(|error| {
        panic!(
            "no wreck trace at {path} ({error}). Record it with:\n\
             pwq test --single \"golden baseline before the gt_vfx swap\" --nocapture \
             --ignored record_wreck_trace"
        )
    });
    let recorded: Vec<&str> = text.lines().collect();
    for (line, (golden, new)) in recorded.iter().zip(&replayed).enumerate() {
        assert_eq!(new, golden, "wreck_trace.csv, line {}", line + 1);
    }
    assert_eq!(
        replayed.len(),
        recorded.len(),
        "the lines of wreck_trace.csv"
    );
}
