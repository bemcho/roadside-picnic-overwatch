//! Vehicle wrecks, part one: the pure deformations that bend a vehicle's own
//! mesh when an anomaly takes its hull (design 4, "Vehicles judged and
//! wrecked").
//!
//! Everything here is plain math over vertex data in the vehicle's local space
//! (+Z front, +Y up): no ECS, no assets mutated. The primitives (`squash`,
//! `twist`, `sag`, `scorch`) move or tint one point; a [`Deformation`] picks
//! one per [`AnomalyKind`] and runs it at a progress from 0 (intact) to 1
//! (wrecked), so an animation is the same call with a growing progress.
//! [`VertexData::deformed`] applies it to a whole mesh and rewrites normals
//! and tangents to follow, and [`deformed_mesh`] does so on a clone, never on
//! the shared GLB asset.
//!
//! The wreck is deterministic: the same [`Encounter`] (seed included) bends
//! the same way every time, so a save needs only the encounter, not vertices.

use std::f32::consts::TAU;

use bevy::math::Affine3A;
use bevy::mesh::{Mesh, MeshAccessError, MeshVertexAttribute, VertexAttributeValues};
use bevy::prelude::*;

use super::AnomalyKind;

/// What a pressed hull keeps of its height above the plane.
const PANCAKE: f32 = 0.12;
/// How far past the footprint's edge a pressed hull still droops (the hook), in meters.
const HOOK_REACH: f32 = 2.5;
/// How far around a sunk wheel the hull follows it down, in meters.
const SAG_REACH: f32 = 3.0;
/// How far the jelly settles a hull, in meters (design 4).
const SETTLE: f32 = 0.5;
/// A grinder wrings a hull this many turns, at least and at most (design 4).
const MIN_TURNS: f32 = 1.0;
const MAX_TURNS: f32 = 1.5;
/// Size of one scorch blotch, in meters.
const BLOTCH: f32 = 0.6;
/// The darkest a scorched surface gets: soot, never a hole.
const SOOT: f32 = 0.9;
/// Step of the finite differences that carry normals and tangents along, in meters.
const PROBE: f32 = 0.01;

/// Presses a point under a gravity plane: whatever lies above `plane_y` is
/// squeezed toward it where the point is inside the footprint, and eases back
/// to its full height over [`HOOK_REACH`] beyond the edge (the hook). Points at
/// or below the plane, and beyond the hook, are returned unchanged.
///
/// `edge` is the point's signed distance from the footprint's edge on the
/// ground plane: negative inside, positive outside. (Design 4 sketched a bool
/// `inside`; the hook needs the distance.)
pub(crate) fn squash(p: Vec3, plane_y: f32, edge: impl Fn(Vec3) -> f32) -> Vec3 {
    let past_edge = edge(p) / HOOK_REACH;
    if p.y <= plane_y || past_edge >= 1.0 {
        return p;
    }
    // PANCAKE of the height above the plane inside, all of it past the hook.
    let keep = 1.0 - (1.0 - PANCAKE) * (1.0 - ease(past_edge));
    Vec3::new(p.x, plane_y + (p.y - plane_y) * keep, p.z)
}

/// Wrings a point about an axis: no turn at `axis_origin`, `turns` full turns
/// `len` along `axis_dir`, held at that angle beyond. Points on the axis stay.
pub(crate) fn twist(p: Vec3, axis_origin: Vec3, axis_dir: Vec3, turns: f32, len: f32) -> Vec3 {
    let Some(axis) = axis_dir.try_normalize() else {
        return p;
    };
    let offset = p - axis_origin;
    let angle = TAU * turns * (offset.dot(axis) / len).clamp(0.0, 1.0);
    // Also keeps NaN out when `len` is 0, and leaves unturned points bit for bit.
    if len <= 0.0 || angle == 0.0 {
        return p;
    }
    axis_origin + Quat::from_axis_angle(axis, angle) * offset
}

/// Sinks a point by `depth` where it lies near the wheel that went in, fading
/// out over [`SAG_REACH`]: the wheel drops fully and the hull lists after it.
pub(crate) fn sag(p: Vec3, wheel_center: Vec3, depth: f32) -> Vec3 {
    let follows = 1.0 - ease(p.distance(wheel_center) / SAG_REACH);
    p - Vec3::Y * (depth * follows)
}

/// The vertex colour of scorched paint at `p`: white at `amount` 0, soot-dark
/// at 1, in blotches that depend only on `p` and `seed`. Multiplies the
/// material's own colour.
pub(crate) fn scorch(p: Vec3, amount: f32, seed: u64) -> [f32; 4] {
    let burn = (amount * (0.4 + 0.6 * blotch(p, seed))).clamp(0.0, 1.0);
    let shade = 1.0 - SOOT * burn;
    [shade, shade, shade, 1.0]
}

/// A circle on the ground plane, in the hull's local x and z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Footprint {
    pub center: Vec2,
    pub radius: f32,
}

impl Footprint {
    /// Distance of `p` past the edge on the ground plane; negative inside.
    fn edge_distance(&self, p: Vec3) -> f32 {
        Vec2::new(p.x, p.z).distance(self.center) - self.radius
    }
}

/// The hull's local bounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Hull {
    pub min: Vec3,
    pub max: Vec3,
}

impl Hull {
    fn center(&self) -> Vec3 {
        (self.min + self.max) * 0.5
    }
}

/// Where an anomaly met a hull, in the hull's local space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Encounter {
    pub hull: Hull,
    /// The anomaly's center on the ground plane (local x, z).
    pub center: Vec2,
    /// The anomaly's own radius (its baked footprint's; a bald's is round).
    pub radius: f32,
    /// The wheel that entered it, for the jelly.
    pub wheel: Vec3,
    /// Fixed per wreck, so it bends the same way on every load.
    pub seed: u64,
}

/// One kind of hull damage, with its final shape. [`apply`](Self::apply) runs
/// it at a progress from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Deformation {
    /// The bald: a gravity plane descends from `top` to `ground`.
    Squash {
        footprint: Footprint,
        top: f32,
        ground: f32,
    },
    /// Wrung about an axis, held at `origin`, `len` long.
    Twist {
        origin: Vec3,
        axis: Vec3,
        len: f32,
        turns: f32,
    },
    /// The jelly: a wheel sinks `depth` and the hull lists after it.
    Sag { wheel: Vec3, depth: f32 },
    /// Lightning and heat: paint scorched to `amount` (0 to 1).
    Scorch { amount: f32, seed: u64 },
}

impl Deformation {
    /// What this anomaly kind does to a hull's mesh, if anything. The match
    /// has no catch-all, so a new kind has to be decided here.
    pub(crate) fn choose(kind: AnomalyKind, at: &Encounter) -> Option<Self> {
        let severity = unit(mix(at.seed));
        match kind {
            AnomalyKind::MosquitoBald => Some(Self::Squash {
                footprint: Footprint {
                    center: at.center,
                    radius: at.radius,
                },
                top: at.hull.max.y,
                ground: at.hull.min.y,
            }),
            AnomalyKind::MeatGrinder => Some(wring(
                at.hull,
                at.center,
                lerp(MIN_TURNS, MAX_TURNS, severity),
            )),
            AnomalyKind::WitchsJelly => Some(Self::Sag {
                wheel: at.wheel,
                depth: SETTLE,
            }),
            // Cars and galoshes flip rigidly; the grounded carrier is
            // twisted around its vertical axis, with the tracks held.
            AnomalyKind::MerryGhost => {
                let center = at.hull.center();
                let direction = if at.seed & 1 == 0 { 1.0 } else { -1.0 };
                Some(Self::Twist {
                    origin: Vec3::new(center.x, at.hull.min.y, center.z),
                    axis: Vec3::Y,
                    len: at.hull.max.y - at.hull.min.y,
                    turns: direction * lerp(0.10, 0.16, severity),
                })
            }
            AnomalyKind::Lightning => Some(Self::Scorch {
                amount: lerp(0.7, 1.0, severity),
                seed: at.seed,
            }),
            AnomalyKind::HeatPatch => Some(Self::Scorch {
                amount: lerp(0.4, 0.8, severity),
                seed: at.seed,
            }),
            AnomalyKind::BurningFluff
            | AnomalyKind::SilverCobweb
            | AnomalyKind::Shadow
            | AnomalyKind::CrawlingShimmer => None,
        }
    }

    /// Where `p` lies once this deformation has run to `progress` (0 to 1).
    pub(crate) fn apply(&self, p: Vec3, progress: f32) -> Vec3 {
        let progress = progress.clamp(0.0, 1.0);
        match *self {
            Self::Squash {
                footprint,
                top,
                ground,
            } => squash(p, lerp(top, ground, progress), |q| {
                footprint.edge_distance(q)
            }),
            Self::Twist {
                origin,
                axis,
                len,
                turns,
            } => twist(p, origin, axis, turns * progress, len),
            Self::Sag { wheel, depth } => sag(p, wheel, depth * progress),
            Self::Scorch { .. } => p,
        }
    }
}

/// Wrings the hull about its long axis, held at the end farther from the
/// anomaly so the part in it turns most (design call: the novel only says the
/// grinder wrings what it takes).
fn wring(hull: Hull, anomaly: Vec2, turns: f32) -> Deformation {
    let center = hull.center();
    let size = hull.max - hull.min;
    let along_x = size.x > size.z;
    let (lo, hi, at) = if along_x {
        (hull.min.x, hull.max.x, anomaly.x)
    } else {
        (hull.min.z, hull.max.z, anomaly.y)
    };
    let (held, direction) = if (at - lo).abs() > (at - hi).abs() {
        (lo, 1.0)
    } else {
        (hi, -1.0)
    };
    let (origin, axis) = if along_x {
        (Vec3::new(held, center.y, center.z), Vec3::X * direction)
    } else {
        (Vec3::new(center.x, center.y, held), Vec3::Z * direction)
    };
    Deformation::Twist {
        origin,
        axis,
        len: hi - lo,
        turns,
    }
}

/// Vertex data of one mesh, ready to deform: what a clone of the mesh's
/// attributes holds, as vectors.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct VertexData {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub tangents: Option<Vec<Vec4>>,
    /// Only a scorch sets these.
    pub colors: Option<Vec<[f32; 4]>>,
}

impl VertexData {
    /// Reads a mesh's positions, normals and, if baked, tangents. `None` if
    /// the mesh lacks positions or normals, or its CPU data was extracted.
    pub(crate) fn from_mesh(mesh: &Mesh) -> Option<Self> {
        let positions = read_vec3s(mesh, Mesh::ATTRIBUTE_POSITION)?;
        let normals = read_vec3s(mesh, Mesh::ATTRIBUTE_NORMAL)?;
        let tangents = match mesh.try_attribute_option(Mesh::ATTRIBUTE_TANGENT).ok()? {
            Some(VertexAttributeValues::Float32x4(values)) => {
                Some(values.iter().map(|&t| Vec4::from(t)).collect::<Vec<_>>())
            }
            _ => None,
        };
        let sound = normals.len() == positions.len()
            && tangents
                .as_ref()
                .is_none_or(|tangents| tangents.len() == positions.len());
        sound.then_some(Self {
            positions,
            normals,
            tangents,
            colors: None,
        })
    }

    /// Writes this data over a mesh's attributes (colors only if set).
    pub(crate) fn write_to(&self, mesh: &mut Mesh) -> Result<(), MeshAccessError> {
        let arrays = |vectors: &[Vec3]| vectors.iter().map(|v| v.to_array()).collect::<Vec<_>>();
        mesh.try_insert_attribute(Mesh::ATTRIBUTE_POSITION, arrays(&self.positions))?;
        mesh.try_insert_attribute(Mesh::ATTRIBUTE_NORMAL, arrays(&self.normals))?;
        if let Some(tangents) = &self.tangents {
            let tangents = tangents.iter().map(|t| t.to_array()).collect::<Vec<_>>();
            mesh.try_insert_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)?;
        }
        if let Some(colors) = &self.colors {
            mesh.try_insert_attribute(Mesh::ATTRIBUTE_COLOR, colors.clone())?;
        }
        Ok(())
    }

    /// This data with `deformation` run to `progress` (0 to 1), as a new
    /// value. `to_hull` places the mesh in the hull's local space (a child
    /// mesh's transform under the vehicle root); positions come back in the
    /// mesh's own space.
    pub(crate) fn deformed(
        &self,
        deformation: &Deformation,
        progress: f32,
        to_hull: Affine3A,
    ) -> Self {
        if let Deformation::Scorch { amount, seed } = *deformation {
            let amount = amount * progress.clamp(0.0, 1.0);
            let colors = self
                .positions
                .iter()
                .map(|&p| scorch(to_hull.transform_point3(p), amount, seed))
                .collect();
            return Self {
                colors: Some(colors),
                ..self.clone()
            };
        }
        let from_hull = to_hull.inverse();
        self.warp(|p| {
            let in_hull = to_hull.transform_point3(p);
            let moved = deformation.apply(in_hull, progress);
            // A point the deformation leaves alone must come back exactly.
            if moved == in_hull {
                p
            } else {
                from_hull.transform_point3(moved)
            }
        })
    }

    /// Moves every vertex through `f` (mesh space to mesh space) and turns
    /// each normal and tangent with the surface. A vertex whose neighbourhood
    /// `f` leaves entirely alone keeps its normal and tangent bit for bit.
    fn warp(&self, f: impl Fn(Vec3) -> Vec3) -> Self {
        let mut out = self.clone();
        for (i, &p) in self.positions.iter().enumerate() {
            out.positions[i] = f(p);
            let Some(jac) = jacobian(&f, p) else {
                continue;
            };
            out.normals[i] = follow_normal(jac, self.normals[i]);
            if let (Some(tangents), Some(original)) = (&mut out.tangents, &self.tangents) {
                tangents[i] = follow_tangent(jac, original[i]);
            }
        }
        out
    }
}

/// A copy of `source` with `deformation` run to `progress`: the source, which
/// every vehicle of the kind shares, is only read. The game bends a slice
/// of vertices at a time (`wreckage::MeshBend`); this is the reference. `None` if its CPU data is
/// missing. The copy's `Aabb` component, if an entity has one, is stale.
#[cfg(test)]
pub(crate) fn deformed_mesh(
    source: &Mesh,
    deformation: &Deformation,
    progress: f32,
    to_hull: Affine3A,
) -> Option<Mesh> {
    let data = VertexData::from_mesh(source)?.deformed(deformation, progress, to_hull);
    let mut mesh = source.clone();
    data.write_to(&mut mesh).ok()?;
    Some(mesh)
}

/// 0 up to `x` = 0, 1 from `x` = 1, smooth between.
fn ease(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Smooth value noise in `[0, 1)`: hashed lattice values, blended.
fn blotch(p: Vec3, seed: u64) -> f32 {
    let scaled = p / BLOTCH;
    let cell = scaled.floor();
    let (ex, ey, ez) = {
        let t = scaled - cell;
        (ease(t.x), ease(t.y), ease(t.z))
    };
    let base = cell.as_ivec3();
    let corner = |dx: i32, dy: i32, dz: i32| lattice_value(seed, base + IVec3::new(dx, dy, dz));
    let along_x = |dy: i32, dz: i32| lerp(corner(0, dy, dz), corner(1, dy, dz), ex);
    let along_y = |dz: i32| lerp(along_x(0, dz), along_x(1, dz), ey);
    lerp(along_y(0), along_y(1), ez)
}

/// A fixed value in `[0, 1)` for one lattice cell and seed.
fn lattice_value(seed: u64, cell: IVec3) -> f32 {
    let hashed = [cell.x, cell.y, cell.z]
        .into_iter()
        .fold(mix(seed), |h, c| mix(h ^ u64::from(c as u32)));
    unit(hashed)
}

/// SplitMix64's finalizer: a stateless, well-spread hash.
pub(crate) fn mix(x: u64) -> u64 {
    let x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    let x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^ (x >> 31)
}

/// The top 24 bits of a hash as a float in `[0, 1)`.
pub(crate) fn unit(hash: u64) -> f32 {
    (hash >> 40) as f32 / (1u64 << 24) as f32
}

/// How `f` stretches space around `p`, by central differences; `None` where
/// `f` leaves the whole neighbourhood alone.
fn jacobian(f: &impl Fn(Vec3) -> Vec3, p: Vec3) -> Option<Mat3> {
    let mut untouched = true;
    let mut column = |axis: Vec3| {
        let (ahead, behind) = (p + axis * PROBE, p - axis * PROBE);
        let (moved_ahead, moved_behind) = (f(ahead), f(behind));
        untouched &= moved_ahead == ahead && moved_behind == behind;
        (moved_ahead - moved_behind) / (2.0 * PROBE)
    };
    let jac = Mat3::from_cols(column(Vec3::X), column(Vec3::Y), column(Vec3::Z));
    (!untouched).then_some(jac)
}

/// The normal of a surface stretched by `jac`: the cofactor matrix times `n`
/// (the inverse transpose without dividing by the determinant, so a hull
/// pressed flat keeps a finite normal).
fn follow_normal(jac: Mat3, n: Vec3) -> Vec3 {
    let (c0, c1, c2) = (jac.x_axis, jac.y_axis, jac.z_axis);
    let cofactor_n = c1.cross(c2) * n.x + c2.cross(c0) * n.y + c0.cross(c1) * n.z;
    let sign = jac.determinant().signum();
    (cofactor_n * sign).try_normalize().unwrap_or(n)
}

/// A tangent, which lies in the surface, stretches with it; the handedness
/// in `w` stays.
fn follow_tangent(jac: Mat3, tangent: Vec4) -> Vec4 {
    let t = tangent.truncate();
    (jac * t).try_normalize().unwrap_or(t).extend(tangent.w)
}

fn read_vec3s(mesh: &Mesh, attribute: MeshVertexAttribute) -> Option<Vec<Vec3>> {
    let values = mesh.try_attribute_option(attribute).ok()??;
    Some(values.as_float3()?.iter().map(|&v| Vec3::from(v)).collect())
}

#[cfg(test)]
mod tests {
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::{Indices, PrimitiveTopology};

    use super::*;

    fn hull() -> Hull {
        Hull {
            min: Vec3::new(-1.0, 0.0, -2.5),
            max: Vec3::new(1.0, 1.8, 2.5),
        }
    }

    fn encounter(seed: u64) -> Encounter {
        Encounter {
            hull: hull(),
            center: Vec2::new(0.0, 1.0),
            radius: AnomalyKind::MosquitoBald.radius(),
            wheel: Vec3::new(0.9, 0.35, 1.6),
            seed,
        }
    }

    /// One of each deformation, placed over the test hull so that part of
    /// every lattice is touched and part is not.
    fn deformations() -> [Deformation; 4] {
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
                wheel: Vec3::new(0.9, 0.35, 1.6),
                depth: 0.5,
            },
            Deformation::Scorch {
                amount: 0.8,
                seed: 7,
            },
        ]
    }

    /// Vertices over the hull with assorted normals and baked tangents. The
    /// spacing keeps them off the kinks of the deformations (the plane, the
    /// ends of the twist), where finite differences are meaningless.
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

    fn lattice_mesh() -> Mesh {
        let data = lattice();
        let uvs: Vec<[f32; 2]> = data
            .positions
            .iter()
            .map(|p| [p.x * 0.5 + 0.5, p.z * 0.2 + 0.5])
            .collect();
        let mut mesh = Mesh::new(PrimitiveTopology::PointList, RenderAssetUsages::default());
        data.write_to(&mut mesh)
            .expect("fresh mesh takes attributes");
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uvs);
        mesh.insert_indices(Indices::U32(
            (0..data.positions.len() as u32).collect::<Vec<_>>(),
        ));
        mesh
    }

    fn assert_near(a: Vec3, b: Vec3, tolerance: f32) {
        assert!(a.distance(b) <= tolerance, "{a} is not near {b}");
    }

    // --- squash ---

    #[test]
    fn squash_presses_a_point_inside_the_footprint_to_a_pancake() {
        let pressed = squash(Vec3::new(-1.0, 1.8, 0.5), 0.0, |p| p.x);
        assert_near(pressed, Vec3::new(-1.0, 1.8 * PANCAKE, 0.5), 1e-6);
    }

    #[test]
    fn squash_leaves_points_below_the_plane_and_beyond_the_hook_alone() {
        let below = Vec3::new(-1.0, 0.2, 0.0);
        assert_eq!(squash(below, 0.5, |p| p.x), below);
        let beyond = Vec3::new(HOOK_REACH + 0.5, 1.8, 0.0);
        assert_eq!(squash(beyond, 0.0, |p| p.x), beyond);
    }

    #[test]
    fn squash_droops_toward_the_edge_without_a_step() {
        let high = |x: f32| squash(Vec3::new(x, 1.8, 0.0), 0.0, |p| p.x).y;
        assert!((high(0.0) - high(-1.0)).abs() < 1e-6, "no step at the edge");
        let mut last = high(0.0);
        for step in 1..=20 {
            let y = high(HOOK_REACH * step as f32 / 20.0);
            assert!(y >= last, "the hook rises away from the edge");
            assert!(y <= 1.8 && y >= 0.0);
            last = y;
        }
        assert_eq!(last, 1.8, "whole again at the end of the hook");
    }

    #[test]
    fn squash_only_moves_points_straight_down() {
        let p = Vec3::new(0.3, 1.5, -0.7);
        let pressed = squash(p, 0.2, |q| q.x - 5.0);
        assert_eq!((pressed.x, pressed.z), (p.x, p.z));
        assert!(pressed.y < p.y && pressed.y >= 0.2);
    }

    // --- twist ---

    #[test]
    fn twist_is_zero_at_the_origin_and_full_at_len() {
        let (origin, len) = (Vec3::ZERO, 5.0);
        let at_origin = Vec3::new(1.0, 0.0, 0.0);
        assert_eq!(twist(at_origin, origin, Vec3::Z, 0.25, len), at_origin);
        // a quarter turn takes +X to +Y
        let at_len = twist(Vec3::new(1.0, 0.0, len), origin, Vec3::Z, 0.25, len);
        assert_near(at_len, Vec3::new(0.0, 1.0, len), 1e-5);
        let halfway = twist(Vec3::new(1.0, 0.0, 2.5), origin, Vec3::Z, 0.25, len);
        let eighth = std::f32::consts::FRAC_PI_4;
        assert_near(halfway, Vec3::new(eighth.cos(), eighth.sin(), 2.5), 1e-5);
    }

    #[test]
    fn twist_holds_its_angle_beyond_the_ends() {
        let before = Vec3::new(1.0, 0.0, -3.0);
        assert_eq!(twist(before, Vec3::ZERO, Vec3::Z, 0.25, 5.0), before);
        let past = twist(Vec3::new(1.0, 0.0, 7.5), Vec3::ZERO, Vec3::Z, 0.25, 5.0);
        assert_near(past, Vec3::new(0.0, 1.0, 7.5), 1e-5);
    }

    #[test]
    fn twist_keeps_the_axis_and_every_radius() {
        let (origin, axis) = (Vec3::new(0.0, 0.9, -2.5), Vec3::Z);
        let on_axis = Vec3::new(0.0, 0.9, 1.0);
        assert_near(twist(on_axis, origin, axis, 1.3, 5.0), on_axis, 1e-6);
        for along in [-1.0_f32, 0.5, 2.0, 4.9, 6.0] {
            let p = Vec3::new(0.8, 1.5, -2.5 + along);
            let wrung = twist(p, origin, axis, 1.3, 5.0);
            let radius = |q: Vec3| Vec2::new(q.x, q.y - 0.9).length();
            assert!((radius(wrung) - radius(p)).abs() < 1e-5);
            assert!((wrung.z - p.z).abs() < 1e-6);
        }
    }

    #[test]
    fn a_grinder_wrings_one_to_one_and_a_half_turns() {
        let mut least = f32::MAX;
        let mut most = f32::MIN;
        for seed in 0..1000 {
            let Some(Deformation::Twist { turns, .. }) =
                Deformation::choose(AnomalyKind::MeatGrinder, &encounter(seed))
            else {
                panic!("the grinder twists");
            };
            assert!((1.0..=1.5).contains(&turns), "{turns} turns");
            least = least.min(turns);
            most = most.max(turns);
        }
        assert!(least < 1.02 && most > 1.48, "seeds span {least}..{most}");
    }

    #[test]
    fn the_far_end_of_a_wrung_hull_has_turned_the_whole_twist() {
        for turns in [1.0, 1.25, 1.5] {
            let wring = Deformation::Twist {
                origin: Vec3::new(0.0, 0.9, -2.5),
                axis: Vec3::Z,
                len: 5.0,
                turns,
            };
            let end = Vec3::new(1.0, 0.9, 2.5);
            let turned = Quat::from_axis_angle(Vec3::Z, turns * TAU) * Vec3::X;
            assert_near(
                wring.apply(end, 1.0),
                Vec3::new(turned.x, 0.9 + turned.y, 2.5),
                1e-5,
            );
            assert_near(wring.apply(end, 0.0), end, 1e-6);
        }
    }

    #[test]
    fn a_grinder_holds_the_end_farther_from_it() {
        let anchor = |center: Vec2, hull: Hull| {
            let at = Encounter {
                hull,
                center,
                ..encounter(3)
            };
            match Deformation::choose(AnomalyKind::MeatGrinder, &at) {
                Some(Deformation::Twist {
                    origin, axis, len, ..
                }) => (origin, axis, len),
                other => panic!("expected a twist, got {other:?}"),
            }
        };
        let (origin, axis, len) = anchor(Vec2::new(0.0, 2.0), hull());
        assert_eq!(
            (origin, axis, len),
            (Vec3::new(0.0, 0.9, -2.5), Vec3::Z, 5.0)
        );
        let (origin, axis, _) = anchor(Vec2::new(0.0, -2.0), hull());
        assert_eq!((origin, axis), (Vec3::new(0.0, 0.9, 2.5), Vec3::NEG_Z));
        let wide = Hull {
            min: Vec3::new(-3.0, 0.0, -1.0),
            max: Vec3::new(3.0, 1.0, 1.0),
        };
        let (origin, axis, len) = anchor(Vec2::new(2.0, 0.0), wide);
        assert_eq!(
            (origin, axis, len),
            (Vec3::new(-3.0, 0.5, 0.0), Vec3::X, 6.0)
        );
    }

    // --- sag ---

    #[test]
    fn sag_drops_the_wheel_fully_and_fades_with_distance() {
        let wheel = Vec3::new(0.9, 0.35, 1.6);
        assert_near(sag(wheel, wheel, 0.5), wheel - Vec3::Y * 0.5, 1e-6);
        let far = wheel + Vec3::new(0.0, 0.0, SAG_REACH);
        assert_eq!(sag(far, wheel, 0.5), far);
        let mut last = 0.5;
        for step in 1..=10 {
            let p = wheel + Vec3::new(0.0, 0.0, SAG_REACH * step as f32 / 10.0);
            let dropped = p.y - sag(p, wheel, 0.5).y;
            assert!(dropped <= last, "the hull follows the wheel less far out");
            last = dropped;
        }
        assert_eq!(sag(wheel, wheel, 0.0), wheel);
    }

    // --- scorch ---

    #[test]
    fn scorch_darkens_with_amount_in_blotches() {
        assert_eq!(scorch(Vec3::new(1.0, 2.0, 3.0), 0.0, 5), [1.0; 4]);
        let mut shades = Vec::new();
        for i in 0..40 {
            let p = Vec3::new(i as f32 * 0.37, 0.5, i as f32 * -0.21);
            let (light, dark) = (scorch(p, 0.4, 5), scorch(p, 1.0, 5));
            assert!(dark[0] <= light[0] && light[0] <= 1.0 && dark[0] >= 0.0);
            assert_eq!(dark[3], 1.0, "scorch never makes paint see-through");
            assert_eq!(scorch(p, 1.0, 5), dark, "deterministic");
            shades.push(dark[0]);
        }
        let (least, most) = shades
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), &s| (lo.min(s), hi.max(s)));
        assert!(most - least > 0.1, "blotchy, not one flat tone");
        let other = (0..40)
            .filter(|&i| {
                let p = Vec3::new(i as f32 * 0.37, 0.5, i as f32 * -0.21);
                scorch(p, 1.0, 5) != scorch(p, 1.0, 6)
            })
            .count();
        assert!(other > 20, "the seed moves the blotches");
    }

    // --- per-kind selection ---

    #[test]
    fn each_kind_picks_its_own_routine() {
        let at = encounter(11);
        for kind in AnomalyKind::ALL {
            let picked = Deformation::choose(kind, &at);
            match kind {
                AnomalyKind::MosquitoBald => assert_eq!(
                    picked,
                    Some(Deformation::Squash {
                        footprint: Footprint {
                            center: at.center,
                            radius: AnomalyKind::MosquitoBald.radius(),
                        },
                        top: 1.8,
                        ground: 0.0,
                    })
                ),
                AnomalyKind::MeatGrinder => {
                    assert!(matches!(picked, Some(Deformation::Twist { .. })))
                }
                AnomalyKind::WitchsJelly => assert_eq!(
                    picked,
                    Some(Deformation::Sag {
                        wheel: at.wheel,
                        depth: 0.5,
                    })
                ),
                AnomalyKind::Lightning | AnomalyKind::HeatPatch => {
                    let Some(Deformation::Scorch { amount, seed }) = picked else {
                        panic!("{kind:?} scorches");
                    };
                    assert!(amount > 0.0 && amount <= 1.0);
                    assert_eq!(seed, at.seed);
                }
                AnomalyKind::MerryGhost => {
                    let bend = picked.expect("the ghost bends a hull it cannot overturn");
                    let roof = at.hull.max;
                    assert!(
                        bend.apply(roof, 1.0).distance(roof) > 0.1,
                        "the battered hull is visibly bent"
                    );
                }
                AnomalyKind::BurningFluff
                | AnomalyKind::SilverCobweb
                | AnomalyKind::Shadow
                | AnomalyKind::CrawlingShimmer => assert_eq!(picked, None, "{kind:?}"),
            }
        }
    }

    #[test]
    fn the_same_seed_picks_the_same_wreck_and_others_differ() {
        for kind in AnomalyKind::ALL {
            assert_eq!(
                Deformation::choose(kind, &encounter(42)),
                Deformation::choose(kind, &encounter(42))
            );
        }
        let wrecks: Vec<_> = (0..50)
            .map(|seed| Deformation::choose(AnomalyKind::MeatGrinder, &encounter(seed)))
            .collect();
        assert!(
            wrecks.iter().any(|w| *w != wrecks[0]),
            "seeds vary the wring"
        );
    }

    // --- whole meshes ---

    #[test]
    fn squash_leaves_distant_vertices_exactly_as_they_were() {
        let source = lattice();
        let [squash, ..] = deformations();
        let Deformation::Squash { footprint, .. } = squash else {
            panic!("first is the squash");
        };
        let pressed = source.deformed(&squash, 1.0, Affine3A::IDENTITY);
        let (mut untouched, mut moved) = (0, 0);
        for (i, p) in source.positions.iter().enumerate() {
            if footprint.edge_distance(*p) >= HOOK_REACH {
                untouched += 1;
                assert_eq!(pressed.positions[i], *p);
                assert_eq!(pressed.normals[i], source.normals[i]);
                assert_eq!(
                    pressed.tangents.as_ref().map(|t| t[i]),
                    source.tangents.as_ref().map(|t| t[i])
                );
            } else if pressed.positions[i] != *p {
                moved += 1;
            }
        }
        assert!(
            untouched > 20 && moved > 20,
            "{untouched} kept, {moved} moved"
        );
    }

    #[test]
    fn progress_zero_changes_nothing_and_one_changes_the_shape() {
        let source = lattice();
        for deformation in deformations() {
            let intact = source.deformed(&deformation, 0.0, Affine3A::IDENTITY);
            for i in 0..source.positions.len() {
                assert_near(intact.positions[i], source.positions[i], 1e-5);
                assert_near(intact.normals[i], source.normals[i], 1e-3);
            }
            let wrecked = source.deformed(&deformation, 1.0, Affine3A::IDENTITY);
            let shape_changed = wrecked.positions != source.positions;
            let is_paint = matches!(deformation, Deformation::Scorch { .. });
            assert_eq!(shape_changed, !is_paint, "{deformation:?}");
        }
    }

    #[test]
    fn deformed_normals_stay_unit_and_follow_the_surface() {
        let source = lattice();
        let tangents = source.tangents.as_ref().expect("lattice has tangents");
        for deformation in deformations() {
            for progress in [0.3, 0.7, 1.0] {
                let f = |p: Vec3| deformation.apply(p, progress);
                let wrecked = source.deformed(&deformation, progress, Affine3A::IDENTITY);
                for i in 0..source.positions.len() {
                    let (p, n) = (source.positions[i], source.normals[i]);
                    let normal = wrecked.normals[i];
                    assert!(
                        (normal.length() - 1.0).abs() < 1e-4,
                        "{deformation:?} at {progress}: {normal}"
                    );
                    // a step along the surface stays perpendicular to the new normal
                    let (u, v) = n.any_orthonormal_pair();
                    for step in [u, v] {
                        let moved = f(p + step * 0.002) - f(p);
                        let slant = normal.dot(moved) / moved.length().max(1e-6);
                        assert!(
                            slant.abs() < 0.05,
                            "{deformation:?} at {progress}, vertex {i}: slant {slant}"
                        );
                    }
                    let tangent = wrecked.tangents.as_ref().expect("tangents kept")[i];
                    assert!((tangent.truncate().length() - 1.0).abs() < 1e-4);
                    assert!(tangent.truncate().dot(normal).abs() < 0.05);
                    assert_eq!(tangent.w, tangents[i].w, "handedness is kept");
                }
            }
        }
    }

    #[test]
    fn a_twisted_wall_turns_its_normals_with_it() {
        let wring = Deformation::Twist {
            origin: Vec3::ZERO,
            axis: Vec3::Z,
            len: 5.0,
            turns: 0.25,
        };
        let wall = VertexData {
            positions: vec![Vec3::new(1.0, 0.0, 6.0)],
            normals: vec![Vec3::X],
            tangents: None,
            colors: None,
        };
        let turned = wall.deformed(&wring, 1.0, Affine3A::IDENTITY);
        assert_near(turned.positions[0], Vec3::new(0.0, 1.0, 6.0), 1e-5);
        assert_near(turned.normals[0], Vec3::Y, 1e-3);
    }

    #[test]
    fn a_child_mesh_deforms_in_the_hulls_space_and_comes_back_in_its_own() {
        let frame = Affine3A::from_rotation_translation(
            Quat::from_rotation_y(0.7),
            Vec3::new(0.3, 0.2, -0.4),
        );
        let sag = deformations()[2];
        let source = lattice();
        let moved = source.deformed(&sag, 0.6, frame);
        for (i, p) in source.positions.iter().enumerate() {
            let expected = frame
                .inverse()
                .transform_point3(sag.apply(frame.transform_point3(*p), 0.6));
            assert_near(moved.positions[i], expected, 1e-5);
            assert!((moved.normals[i].length() - 1.0).abs() < 1e-4);
        }
        assert_ne!(moved.positions, source.positions);
    }

    #[test]
    fn scorching_tints_vertices_and_keeps_the_shape() {
        let source = lattice();
        let [.., scorch] = deformations();
        let paint = source.deformed(&scorch, 1.0, Affine3A::IDENTITY);
        assert_eq!(paint.positions, source.positions);
        assert_eq!(paint.normals, source.normals);
        let colors = paint.colors.expect("scorch sets colors");
        assert_eq!(colors.len(), source.positions.len());
        assert!(colors.iter().any(|c| c[0] < 0.7), "somewhere it is dark");
        let fresh = source.deformed(&scorch, 0.0, Affine3A::IDENTITY);
        assert!(fresh.colors.expect("colors").iter().all(|c| *c == [1.0; 4]));
    }

    #[test]
    fn deforming_is_deterministic_and_leaves_its_input_alone() {
        let source = lattice();
        let snapshot = source.clone();
        for deformation in deformations() {
            let first = source.deformed(&deformation, 0.8, Affine3A::IDENTITY);
            let second = source.deformed(&deformation, 0.8, Affine3A::IDENTITY);
            assert_eq!(first, second);
            assert_eq!(source, snapshot, "{deformation:?} wrote through its input");
        }
    }

    // --- shared source meshes ---

    #[test]
    fn two_vehicles_sharing_a_source_mesh_leave_it_as_loaded() {
        let mut meshes = Assets::<Mesh>::default();
        let source = meshes.add(lattice_mesh());
        let before = meshes.get(&source).expect("source").clone();
        let [squash, twist, ..] = deformations();

        let first = deformed_mesh(
            meshes.get(&source).expect("source"),
            &squash,
            1.0,
            Affine3A::IDENTITY,
        )
        .expect("the lattice has CPU data");
        let second = deformed_mesh(
            meshes.get(&source).expect("source"),
            &twist,
            1.0,
            Affine3A::IDENTITY,
        )
        .expect("the lattice has CPU data");
        let (first, second) = (meshes.add(first), meshes.add(second));

        assert_eq!(
            meshes.get(&source),
            Some(&before),
            "the shared asset is unchanged"
        );
        assert_ne!(first.id(), source.id());
        assert_ne!(first.id(), second.id());
        let (a, b) = (
            meshes.get(&first).expect("first"),
            meshes.get(&second).expect("second"),
        );
        for mesh in [a, b] {
            assert_ne!(mesh, &before);
            assert_eq!(mesh.count_vertices(), before.count_vertices());
            assert_eq!(mesh.indices(), before.indices());
            assert_eq!(
                mesh.attribute(Mesh::ATTRIBUTE_UV_0),
                before.attribute(Mesh::ATTRIBUTE_UV_0)
            );
        }
        assert_ne!(
            a.attribute(Mesh::ATTRIBUTE_POSITION),
            b.attribute(Mesh::ATTRIBUTE_POSITION),
            "each wreck bends its own copy"
        );
    }

    #[test]
    fn a_scorched_copy_gains_vertex_colors_the_source_lacks() {
        let source = lattice_mesh();
        let [.., scorch] = deformations();
        let copy = deformed_mesh(&source, &scorch, 1.0, Affine3A::IDENTITY).expect("deforms");
        assert!(copy.contains_attribute(Mesh::ATTRIBUTE_COLOR));
        assert!(!source.contains_attribute(Mesh::ATTRIBUTE_COLOR));
    }

    #[test]
    fn a_mesh_without_normals_or_cpu_data_is_declined() {
        let bare = Mesh::new(PrimitiveTopology::PointList, RenderAssetUsages::default());
        assert!(VertexData::from_mesh(&bare).is_none());
        let [squash, ..] = deformations();
        assert!(deformed_mesh(&bare, &squash, 1.0, Affine3A::IDENTITY).is_none());
        let mut flat = Mesh::new(PrimitiveTopology::PointList, RenderAssetUsages::default());
        flat.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0, 0.0, 0.0]]);
        assert!(VertexData::from_mesh(&flat).is_none(), "normals are needed");
    }
}
