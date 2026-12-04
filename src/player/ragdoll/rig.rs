//! Shared physical pose bridge. The shipped animation rig is read,
//! never modified on disk. Physics bodies live outside the scaled skin hierarchy.
use avian3d::prelude::*;
use bevy::prelude::*;

const DENSITY: f32 = 800.0;
// Capsules represent the thick interior of a clothed character, not its
// full rotational envelope. The experimental effective inertia also damps
// sharp contact projections. On the bind-pose drop probe, increasing from
// 1 to 6 and damping the bodies reduced high contact projections; there
// is deliberately no post-solver speed guard. This is experimental tuning,
// not a measurement of the real character's inertia.
const INERTIA_SCALE: f32 = 6.0;
const NAMES: [&str; 19] = [
    "hips",
    "spine",
    "chest",
    "neck",
    "head",
    "shoulder.L",
    "upper_arm.L",
    "forearm.L",
    "hand.L",
    "shoulder.R",
    "upper_arm.R",
    "forearm.R",
    "hand.R",
    "thigh.L",
    "shin.L",
    "foot.L",
    "thigh.R",
    "shin.R",
    "foot.R",
];

#[derive(Clone, Copy)]
enum Limit {
    Ball { swing: f32, twist: f32 },
    Hinge(f32, f32),
}

#[derive(Clone, Copy)]
enum Shape {
    Box(Vec3),
    Capsule { radius: f32, length: f32 },
    Sphere(f32),
}

struct Part {
    bone: usize,
    parent: Option<usize>,
    center: Vec3,
    shape: Shape,
    limit: Limit,
}

// Dimensions use actual GLB units (bone segment lengths measured from its nodes).
// Parent indices are physical, not glTF parenting indices.
const fn ball(swing: f32, twist: f32) -> Limit {
    Limit::Ball { swing, twist }
}
const fn cuboid(
    bone: usize,
    parent: Option<usize>,
    y: f32,
    dimensions: Vec3,
    limit: Limit,
) -> Part {
    Part {
        bone,
        parent,
        center: Vec3::new(0.0, y, 0.0),
        shape: Shape::Box(dimensions),
        limit,
    }
}
const fn limb(bone: usize, parent: usize, length: f32, radius: f32, limit: Limit) -> Part {
    Part {
        bone,
        parent: Some(parent),
        center: Vec3::new(0.0, length / 2.0, 0.0),
        shape: Shape::Capsule { radius, length },
        limit,
    }
}
const PARTS: [Part; 12] = [
    cuboid(0, None, 0.025, Vec3::new(0.17, 0.12, 0.12), ball(0.0, 0.0)),
    cuboid(
        1,
        Some(0),
        0.048,
        Vec3::new(0.17, 0.10, 0.12),
        ball(0.35, 0.25),
    ),
    cuboid(
        2,
        Some(1),
        0.055,
        Vec3::new(0.23, 0.13, 0.13),
        ball(0.35, 0.25),
    ),
    Part {
        bone: 4,
        parent: Some(2),
        center: Vec3::new(0.0, 0.047, 0.0),
        shape: Shape::Sphere(0.065),
        limit: ball(0.65, 0.45),
    },
    limb(6, 2, 0.145, 0.034, ball(1.3, 0.65)),
    limb(7, 4, 0.155, 0.030, Limit::Hinge(-1.65, 0.25)),
    limb(10, 2, 0.145, 0.034, ball(1.3, 0.65)),
    limb(11, 6, 0.155, 0.030, Limit::Hinge(-1.65, 0.25)),
    limb(13, 0, 0.216, 0.048, ball(1.05, 0.45)),
    limb(14, 8, 0.195, 0.038, Limit::Hinge(-0.18, 1.65)),
    limb(16, 0, 0.216, 0.048, ball(1.05, 0.45)),
    limb(17, 10, 0.195, 0.038, Limit::Hinge(-0.18, 1.65)),
];

#[derive(Clone, Copy)]
struct Pose {
    position: Vec3,
    rotation: Quat,
}

struct Body {
    entity: Entity,
    center: Vec3,
    scale: f32,
    previous: Pose,
    current: Pose,
}

pub(in crate::player) struct Rig {
    root: Entity,
    bind: Vec<(Entity, Transform)>,
    bind_rotations: Vec<Quat>,
    brace: [Option<(Quat, Quat)>; NAMES.len()],
    bodies: Vec<Body>,
    joints: Vec<Entity>,
    pub(in crate::player) raw_angular_peak: f32,
    pub(in crate::player) max_joint_gap: f32,
    pub(in crate::player) max_floor_penetration: f32,
}

fn global(world: &World, mut entity: Entity) -> Option<GlobalTransform> {
    let mut result = GlobalTransform::from(*world.get::<Transform>(entity)?);
    while let Some(parent) = world.get::<ChildOf>(entity) {
        entity = parent.parent();
        result = *world.get::<Transform>(entity)? * result;
    }
    Some(result)
}

fn named_descendant(world: &World, entity: Entity, name: &str) -> Option<Entity> {
    if world
        .get::<Name>(entity)
        .is_some_and(|n| n.as_str() == name)
    {
        return Some(entity);
    }
    world
        .get::<Children>(entity)?
        .iter()
        .find_map(|child| named_descendant(world, child, name))
}

fn shape(part: &Part, scale: f32) -> Collider {
    match part.shape {
        Shape::Box(v) => Collider::cuboid(v.x * scale, v.y * scale, v.z * scale),
        Shape::Capsule { radius, length } => {
            Collider::capsule(radius * scale, (length - 2.0 * radius) * scale)
        }
        Shape::Sphere(r) => Collider::sphere(r * scale),
    }
}

// Bit zero is the environment. Ignore joined neighbours, neighbours two
// joints away, and arms overlapping their own torso proxy.
fn body_layers(index: usize) -> CollisionLayers {
    let parent = PARTS[index].parent;
    let torso = |i: usize| i < 3;
    let arm = |i: usize| (4..=7).contains(&i);
    let mut filter = 1;
    for (other, part) in PARTS.iter().enumerate() {
        let neighbour = parent == Some(other) || part.parent == Some(index);
        let two_away = parent.is_some() && parent == part.parent
            || parent.and_then(|p| PARTS[p].parent) == Some(other)
            || part.parent.and_then(|p| PARTS[p].parent) == Some(index);
        let arms_torso = (torso(index) && arm(other)) || (torso(other) && arm(index));
        if index != other && !neighbour && !two_away && !arms_torso {
            filter |= 1 << (other + 1);
        }
    }
    CollisionLayers::from_bits(1 << (index + 1), filter)
}

fn read_body(world: &World, entity: Entity) -> Option<Pose> {
    Some(Pose {
        position: world.get::<Position>(entity)?.0,
        rotation: world.get::<Rotation>(entity)?.0.normalize(),
    })
}

fn transfer_velocity(linear: Vec3, angular: Vec3, offset: Vec3) -> Vec3 {
    linear + angular.cross(offset)
}

/// Authored get-up landmarks in the source rig's local flexion axes, in
/// degrees. Face-down presses from the forearms into a kneel; face-up moves
/// from tucked knees through a seated plant before rising. The poses meet in
/// a common crouch and end at the evaluated idle, not an arbitrary rest bind.
#[derive(Clone, Copy)]
struct GetUpKey {
    at: f32,
    hips: f32,
    spine: f32,
    thigh: [f32; 2],
    knee: [f32; 2],
    ankle: [f32; 2],
    arm: [f32; 2],
    elbow: [f32; 2],
}

const CROUCH: GetUpKey = GetUpKey {
    at: 0.76,
    hips: 23.0,
    spine: 12.0,
    thigh: [-76.0, -72.0],
    knee: [103.0, 100.0],
    ankle: [-28.0, -26.0],
    arm: [-31.0, -28.0],
    elbow: [-32.0, -30.0],
};
const FACE_UP: [GetUpKey; 3] = [
    GetUpKey {
        at: 0.25,
        hips: -62.0,
        spine: 18.0,
        thigh: [-72.0, -68.0],
        knee: [110.0, 105.0],
        ankle: [-6.0, -8.0],
        arm: [24.0, 18.0],
        elbow: [-48.0, -44.0],
    },
    GetUpKey {
        at: 0.52,
        hips: -20.0,
        spine: 24.0,
        thigh: [-119.0, -105.0],
        knee: [106.0, 100.0],
        ankle: [-22.0, -17.0],
        arm: [-28.0, 15.0],
        elbow: [-40.0, -24.0],
    },
    CROUCH,
];
const FACE_DOWN: [GetUpKey; 3] = [
    GetUpKey {
        at: 0.25,
        hips: 74.0,
        spine: -8.0,
        thigh: [-10.0, -25.0],
        knee: [35.0, 64.0],
        ankle: [-14.0, -24.0],
        arm: [-15.0, -24.0],
        elbow: [-78.0, -70.0],
    },
    GetUpKey {
        at: 0.52,
        hips: 82.0,
        spine: 3.0,
        thigh: [-110.0, -82.0],
        knee: [110.0, 100.0],
        ankle: [-30.0, -20.0],
        arm: [-70.0, -66.0],
        elbow: [-17.0, -19.0],
    },
    CROUCH,
];

impl GetUpKey {
    fn pitch(self, bone: usize) -> f32 {
        match bone {
            0 => self.hips,
            1 | 2 => self.spine * 0.5,
            3 | 4 => -self.spine * 0.25,
            6 => self.arm[0],
            10 => self.arm[1],
            7 => self.elbow[0],
            11 => self.elbow[1],
            13 => self.thigh[0],
            16 => self.thigh[1],
            14 => self.knee[0],
            17 => self.knee[1],
            15 => self.ankle[0],
            18 => self.ankle[1],
            _ => 0.0,
        }
    }
}

fn blend_local(from: Transform, to: Transform, t: f32) -> Transform {
    let t = t.clamp(0.0, 1.0);
    let smooth = t * t * (3.0 - 2.0 * t);
    Transform {
        translation: from.translation.lerp(to.translation, smooth),
        rotation: from.rotation.slerp(to.rotation, smooth).normalize(),
        scale: from.scale,
    }
}

// Lowest point of a physical proxy in the current skin hierarchy. These
// analytic support extents are the same shapes and dimensions as the bodies.
fn part_bottom(pose: Transform, part: &Part) -> Vec3 {
    let center = pose.translation + pose.rotation * (pose.scale * part.center);
    let scale = pose.scale.x;
    let local_up = pose.rotation.inverse() * Vec3::Y;
    match part.shape {
        Shape::Box(size) => {
            let sign = |value: f32| {
                if value.abs() < 1e-6 {
                    0.0
                } else {
                    value.signum()
                }
            };
            let contact = Vec3::new(sign(local_up.x), sign(local_up.y), sign(local_up.z));
            center - pose.rotation * (contact * size * (scale * 0.5))
        }
        Shape::Capsule { radius, length } => {
            let axis = pose.rotation * Vec3::Y;
            let direction = if axis.y.abs() < 1e-6 {
                0.0
            } else {
                axis.y.signum()
            };
            center
                - axis * (direction * (length * 0.5 - radius) * scale)
                - Vec3::Y * (radius * scale)
        }
        Shape::Sphere(radius) => center - Vec3::Y * (radius * scale),
    }
}

impl Rig {
    pub(in crate::player) fn resolve(world: &World, root: Entity) -> Option<Self> {
        let mut bind = Vec::new();
        let mut bind_rotations = Vec::new();
        let root_rotation = global(world, root)?.compute_transform().rotation;
        for name in NAMES {
            let entity = named_descendant(world, root, name)?;
            bind.push((entity, *world.get::<Transform>(entity)?));
            bind_rotations.push(
                root_rotation.inverse() * global(world, entity)?.compute_transform().rotation,
            );
        }
        Some(Self {
            root,
            bind,
            bind_rotations,
            brace: [None; NAMES.len()],
            bodies: Vec::new(),
            joints: Vec::new(),
            raw_angular_peak: 0.0,
            max_joint_gap: 0.0,
            max_floor_penetration: 0.0,
        })
    }

    #[cfg(any(feature = "experimental-ragdoll", test))]
    pub(in crate::player) fn bind_pose(&self) -> Vec<(Entity, Transform)> {
        self.bind.clone()
    }

    /// Snapshot all evaluated local transforms in the resolved bone order.
    /// A partial pose cannot safely start a recovery transition.
    pub(in crate::player) fn current_pose(
        &self,
        world: &World,
    ) -> Option<Vec<(Entity, Transform)>> {
        self.bind
            .iter()
            .map(|(entity, _)| Some((*entity, *world.get::<Transform>(*entity)?)))
            .collect()
    }

    /// Only playable-world segments participate in the streamed collision bridge.
    pub(in crate::player) fn set_collision_regions(&self, world: &mut World) {
        for body in &self.bodies {
            if let Ok(mut entity) = world.get_entity_mut(body.entity) {
                entity.insert(super::collision::RagdollCollisionRegion);
            }
        }
    }

    /// Small non-owning anticipatory brace on the animation-led avatar.
    /// Hands come up and the trunk bends; legs/root remain animation-led so
    /// steering and accepted ground motion are not interrupted. Cache the
    /// base/output pair for an unchanged track to prevent additive drift
    /// on bones that did not receive a fresh animation sample this frame.
    #[cfg(any(feature = "experimental-ragdoll", test))]
    pub(in crate::player) fn brace_pose(&mut self, world: &mut World, strength: f32) {
        const PITCH_DEGREES: [(usize, f32); 8] = [
            (1, 6.0),
            (2, 8.0),
            (3, -3.0),
            (4, -5.0),
            (6, -30.0),
            (7, -28.0),
            (10, -30.0),
            (11, -28.0),
        ];
        if !self.bodies.is_empty() {
            return;
        }
        let strength = strength.clamp(0.0, 1.0);
        for (index, pitch) in PITCH_DEGREES {
            let Some(mut local) = world.get_mut::<Transform>(self.bind[index].0) else {
                continue;
            };
            let current = local.rotation;
            let base = self.brace[index]
                .filter(|(_, output)| output.dot(current).abs() > 0.999999)
                .map_or(current, |(base, _)| base);
            let result = (base * Quat::from_rotation_x(pitch.to_radians() * strength)).normalize();
            local.rotation = result;
            self.brace[index] = if strength > 0.0 {
                Some((base, result))
            } else {
                None
            };
        }
    }

    pub(in crate::player) fn activate(
        &mut self,
        world: &mut World,
        linear: Vec3,
        angular: Vec3,
        contact: Vec3,
        impulse_velocity: Vec3,
    ) {
        if !self.bodies.is_empty() {
            return;
        }
        let root = global(world, self.root)
            .expect("resolved actor")
            .compute_transform();
        // The existing braced source transforms become the first simulated
        // pose; the overlay itself no longer owns anything after handoff.
        self.brace = [None; NAMES.len()];
        self.raw_angular_peak = 0.0;
        self.max_joint_gap = 0.0;
        self.max_floor_penetration = 0.0;
        for (index, part) in PARTS.iter().enumerate() {
            let pose = global(world, self.bind[part.bone].0)
                .expect("resolved bone")
                .compute_transform();
            let center = part.center * pose.scale;
            let position = pose.translation + pose.rotation * center;
            let rotation = pose.rotation.normalize();
            let collider = shape(part, pose.scale.x);
            let mass = collider.mass_properties(DENSITY);
            let inertia = AngularInertia::new_with_local_frame(
                mass.principal_angular_inertia * INERTIA_SCALE,
                mass.local_inertial_frame,
            );
            let entity = world
                .spawn((
                    RigidBody::Dynamic,
                    collider,
                    Position(position),
                    Rotation(rotation),
                    Transform::from_translation(position).with_rotation(rotation),
                    LinearVelocity(transfer_velocity(
                        linear,
                        angular,
                        position - root.translation,
                    )),
                    AngularVelocity(angular),
                    ColliderDensity(DENSITY),
                    (inertia, NoAutoAngularInertia),
                    LinearDamping(0.5),
                    AngularDamping(12.0),
                    SleepThreshold {
                        linear: 0.12,
                        angular: 0.8,
                    },
                    Friction::new(0.8),
                    Restitution::new(0.0),
                    // Keep distant limb contacts. A fixed layer per physical segment
                    // suffices for the single experimental avatar.
                    body_layers(index),
                ))
                .id();
            let pose_scale = pose.scale.x;
            let pose = Pose { position, rotation };
            self.bodies.push(Body {
                entity,
                center,
                scale: pose_scale,
                previous: pose,
                current: pose,
            });
        }
        self.build_joints(world);
        self.apply_hit(world, contact, impulse_velocity);
    }

    fn build_joints(&mut self, world: &mut World) {
        for (index, part) in PARTS.iter().enumerate() {
            let Some(parent_index) = part.parent else {
                continue;
            };
            let parent = &self.bodies[parent_index];
            let child = &self.bodies[index];
            let anchor = global(world, self.bind[part.bone].0)
                .expect("resolved bone")
                .translation();
            let anchor1 = parent.current.rotation.inverse() * (anchor - parent.current.position);
            let anchor2 = child.current.rotation.inverse() * (anchor - child.current.position);
            let parent_bind = self.bind_rotations[PARTS[parent_index].bone];
            let child_bind = self.bind_rotations[part.bone];
            // Both frames coincide at bind; X is a transverse axis and Y follows
            // the actual limb. Avian 0.8 XPBD uses any_orthonormal_vector(twist_axis)
            // for the measured limb/twist axis, not twist_axis itself (A7 probe).
            let basis1 = parent_bind.inverse() * child_bind;
            let basis2 = Quat::IDENTITY;
            let id = match part.limit {
                Limit::Ball { swing, twist } => world
                    .spawn((
                        SphericalJoint::new(parent.entity, child.entity)
                            .with_local_anchor1(anchor1)
                            .with_local_anchor2(anchor2)
                            .with_local_basis1(basis1)
                            .with_local_basis2(basis2)
                            .with_twist_axis(Vec3::X)
                            .with_swing_limits(-swing, swing)
                            .with_twist_limits(-twist, twist),
                        JointCollisionDisabled,
                        JointDamping {
                            linear: 0.0,
                            angular: 3.0,
                        },
                    ))
                    .id(),
                Limit::Hinge(min, max) => world
                    .spawn((
                        RevoluteJoint::new(parent.entity, child.entity)
                            .with_local_anchor1(anchor1)
                            .with_local_anchor2(anchor2)
                            .with_local_basis1(basis1)
                            .with_local_basis2(basis2)
                            .with_hinge_axis(Vec3::X)
                            .with_angle_limits(min, max),
                        JointCollisionDisabled,
                        JointDamping {
                            linear: 0.0,
                            angular: 3.0,
                        },
                    ))
                    .id(),
            };
            self.joints.push(id);
        }
    }

    // Apply one bounded point impulse to the closest physical proxy. Convert the
    // requested whole-body delta velocity into momentum, then use that body's
    // mass and inverse inertia to initialize linear and angular velocity.
    fn apply_hit(&self, world: &mut World, contact: Vec3, velocity: Vec3) {
        if velocity == Vec3::ZERO {
            return;
        }
        let Some(body) = self.bodies.iter().min_by(|a, b| {
            a.current
                .position
                .distance_squared(contact)
                .total_cmp(&b.current.position.distance_squared(contact))
        }) else {
            return;
        };
        let Some(collider) = world.get::<Collider>(body.entity) else {
            return;
        };
        let mass = collider.mass(DENSITY);
        let total_mass: f32 = self
            .bodies
            .iter()
            .filter_map(|b| world.get::<Collider>(b.entity))
            .map(|c| c.mass(DENSITY))
            .sum();
        let impulse = velocity.clamp_length_max(4.0) * total_mass;
        let props = collider.mass_properties(DENSITY);
        let frame = body.current.rotation * props.local_inertial_frame;
        let lever = (contact - body.current.position).clamp_length_max(0.22);
        let delta_angular = frame
            * ((frame.inverse() * lever.cross(impulse))
                / (props.principal_angular_inertia * INERTIA_SCALE));
        // Bound the *input impulse*, not the solver's subsequent motion. A
        // glancing hit on a small proxy must not receive the entire mass's
        // momentum and spin violently. Preserve the same force/torque ratio.
        let fraction = (7.0 * mass / impulse.length())
            .min(14.0 / delta_angular.length().max(f32::EPSILON))
            .min(1.0);
        if let Some(mut v) = world.get_mut::<LinearVelocity>(body.entity) {
            v.0 += impulse * fraction / mass;
        }
        if let Some(mut w) = world.get_mut::<AngularVelocity>(body.entity) {
            w.0 += delta_angular * fraction;
        }
    }

    pub(in crate::player) fn sample(&mut self, world: &World) {
        for body in &mut self.bodies {
            if let Some(pose) = read_body(world, body.entity) {
                body.previous = body.current;
                body.current = pose;
            }
            if let Some(w) = world.get::<AngularVelocity>(body.entity) {
                self.raw_angular_peak = self.raw_angular_peak.max(w.0.length());
            }
        }
        self.max_joint_gap = self.max_joint_gap.max(self.joint_gap(world));
    }

    fn joint_gap(&self, world: &World) -> f32 {
        let mut peak = 0.0_f32;
        for (index, part) in PARTS.iter().enumerate().skip(1) {
            let Some(parent_index) = part.parent else {
                continue;
            };
            let Some(&joint) = self.joints.get(index - 1) else {
                continue;
            };
            let Some(parent) = self.bodies.get(parent_index) else {
                continue;
            };
            let Some(child) = self.bodies.get(index) else {
                continue;
            };
            let anchors = if let Some(ball) = world.get::<SphericalJoint>(joint) {
                ball.local_anchor1().zip(ball.local_anchor2())
            } else if let Some(hinge) = world.get::<RevoluteJoint>(joint) {
                hinge.local_anchor1().zip(hinge.local_anchor2())
            } else {
                None
            };
            if let Some((a, b)) = anchors {
                let p = parent.current;
                let q = child.current;
                peak =
                    peak.max((p.position + p.rotation * a).distance(q.position + q.rotation * b));
            }
        }
        peak
    }

    /// Sample at the physical proxy's lowest world point. The terrain callback
    /// comes from the sandbox's rendered triangle height query, not a plane.
    /// On sloping ground this is a support-point overlap estimate, not an
    /// exact contact manifold penetration.
    pub(in crate::player) fn measure_floor(&mut self, height_at: impl Fn(Vec2) -> f32) {
        for (part, body) in PARTS.iter().zip(&self.bodies) {
            let pose = Transform::from_translation(
                body.current.position - body.current.rotation * body.center,
            )
            .with_rotation(body.current.rotation)
            .with_scale(Vec3::splat(body.scale));
            let support = part_bottom(pose, part);
            self.max_floor_penetration = self
                .max_floor_penetration
                .max(height_at(support.xz()) - support.y);
        }
    }

    pub(in crate::player) fn write_pose(&self, world: &mut World, alpha: f32) {
        for (part, body) in PARTS.iter().zip(&self.bodies) {
            let entity = self.bind[part.bone].0;
            let rotation = body
                .previous
                .rotation
                .slerp(body.current.rotation, alpha.clamp(0.0, 1.0))
                .normalize();
            let position = body
                .previous
                .position
                .lerp(body.current.position, alpha.clamp(0.0, 1.0))
                - rotation * body.center;
            let Some(parent) = world
                .get::<ChildOf>(entity)
                .and_then(|p| global(world, p.parent()))
            else {
                continue;
            };
            let parent_transform = parent.compute_transform();
            if let Some(mut t) = world.get_mut::<Transform>(entity) {
                t.translation = parent.affine().inverse().transform_point3(position);
                t.rotation = (parent_transform.rotation.inverse() * rotation).normalize();
                // The GLB includes tiny non-uniform bind scales: preserve them.
            }
        }
    }

    pub(in crate::player) fn hips(&self, world: &World) -> Option<Transform> {
        let body = self.bodies.first()?;
        let pose = read_body(world, body.entity)?;
        Some(
            Transform::from_translation(pose.position - pose.rotation * body.center)
                .with_rotation(pose.rotation),
        )
    }

    /// Pose-only recovery. Exactly the first and last samples use the live
    /// resting pose and evaluated idle respectively. The intermediate authored
    /// stages use source local axes and are projected onto root-level support.
    pub(in crate::player) fn recovery_pose(
        &self,
        world: &mut World,
        fraction: f32,
        face_up: bool,
        from: &[(Entity, Transform)],
        target: &[(Entity, Transform)],
    ) {
        if from.len() != self.bind.len() || target.len() != self.bind.len() {
            return;
        }
        let fraction = fraction.clamp(0.0, 1.0);
        let keys = if face_up { &FACE_UP } else { &FACE_DOWN };
        let next = keys
            .iter()
            .position(|key| fraction < key.at)
            .unwrap_or(keys.len());
        let previous = next.checked_sub(1).map(|i| keys[i]);
        let following = keys.get(next).copied();
        let start = previous.map_or(0.0, |key| key.at);
        let end = following.map_or(1.0, |key| key.at);
        // Authored local positions use the exact idle bone lengths; ragdoll
        // anchor error is eased out only over the first stage.
        for (index, (entity, bind)) in self.bind.iter().enumerate() {
            let pose_at = |key: GetUpKey| Transform {
                rotation: (bind.rotation * Quat::from_rotation_x(key.pitch(index).to_radians()))
                    .normalize(),
                ..target[index].1
            };
            let a = previous.map_or(from[index].1, pose_at);
            let b = following.map_or(target[index].1, pose_at);
            if let Some(mut local) = world.get_mut::<Transform>(*entity) {
                *local = blend_local(a, b, (fraction - start) / (end - start));
            }
        }
        // Fix support using the same physical proxies plus the hands and boots
        // that are not represented by separate rigid bodies. A fixed root
        // means vertical displacement belongs to the pelvis bone.
        if fraction > 0.0 && fraction < 1.0 {
            self.support_recovery(world, fraction);
        }
    }

    fn support_recovery(&self, world: &mut World, fraction: f32) {
        let Some(root) = global(world, self.root).map(|g| g.translation()) else {
            return;
        };
        let hip = self.bind[0].0;
        let Some(parent) = world
            .get::<ChildOf>(hip)
            .and_then(|p| global(world, p.parent()))
        else {
            return;
        };
        let support = self.recovery_points(world);
        let floor = support.iter().map(|v| v.y).fold(f32::INFINITY, f32::min);
        if !floor.is_finite() {
            return;
        }
        // Blend out correction near the exact captured endpoints. Never
        // lift/snap the body on transition from physics.
        let envelope = (fraction / 0.12)
            .min((1.0 - fraction) / 0.12)
            .clamp(0.0, 1.0);
        let mut shift = Vec3::Y * (root.y - floor) * envelope;
        // As the knees gather beneath the torso, hold the midpoint of the
        // boot contact samples near the standing root. The pelvis shifts
        // over them instead of being lifted before weight reaches the feet.
        let plant =
            ((fraction - 0.36) / 0.30).clamp(0.0, 1.0) * ((1.0 - fraction) / 0.12).clamp(0.0, 1.0);
        if let [.., ankle_l, toe_l, ankle_r, toe_r] = support.as_slice() {
            let boots = (*ankle_l + *toe_l + *ankle_r + *toe_r) * 0.25;
            let desired = root - boots;
            shift += Vec3::new(desired.x, 0.0, desired.z) * plant;
        }
        if let Some(mut pose) = world.get_mut::<Transform>(hip) {
            pose.translation += parent.affine().inverse().transform_vector3(shift);
        }
    }

    /// Correct the root-level authored support plane for the actual sloping
    /// surface without moving the standing root. The caller calculates the
    /// maximum terrain-minus-sample height and still checks solid clearance.
    pub(in crate::player) fn align_recovery_support(
        &self,
        world: &mut World,
        fraction: f32,
        height_delta: f32,
    ) {
        if !(0.0..1.0).contains(&fraction) || fraction == 0.0 || !height_delta.is_finite() {
            return;
        }
        let hip = self.bind[0].0;
        let Some(parent) = world
            .get::<ChildOf>(hip)
            .and_then(|p| global(world, p.parent()))
        else {
            return;
        };
        // Keep exact captured endpoints. Interior corrections follow actual
        // support, tapering only just before the animation regains ownership.
        let envelope = (fraction / 0.10)
            .min((1.0 - fraction) / 0.10)
            .clamp(0.0, 1.0);
        let nominal = height_delta * envelope;
        // At the first non-zero recovery sample, distal skin tips (hands and
        // boots) can still extend a little below their physical support proxy.
        // Tapering twice would reject the same rest pose indefinitely. Lift
        // only enough to clear the ordinary 5 cm terrain check, by at most
        // 8 cm beyond the pose-only projection; larger overlaps still fail.
        let correction = if fraction < 0.10 && height_delta > 0.0 {
            nominal.max((height_delta - 0.04).clamp(0.0, 0.08))
        } else {
            nominal
        };
        if let Some(mut pose) = world.get_mut::<Transform>(hip) {
            pose.translation += parent
                .affine()
                .inverse()
                .transform_vector3(Vec3::Y * correction);
        }
    }

    pub(in crate::player) fn recovery_points(&self, world: &World) -> Vec<Vec3> {
        let mut points = Vec::with_capacity(PARTS.len() + 8);
        for part in &PARTS {
            if let Some(pose) = global(world, self.bind[part.bone].0) {
                points.push(part_bottom(pose.compute_transform(), part));
            }
        }
        // Hand and boot contact samples supplement the twelve-body rig; the
        // actual source bone directions and scales determine the endpoints.
        for (index, length, radius) in [
            (8, 0.055, 0.023),
            (12, 0.055, 0.023),
            (15, 0.075, 0.026),
            (18, 0.075, 0.026),
        ] {
            let Some(pose) = global(world, self.bind[index].0) else {
                continue;
            };
            let t = pose.compute_transform();
            points.push(t.translation - Vec3::Y * (radius * t.scale.x));
            points.push(
                t.translation + t.rotation * Vec3::Y * (length * t.scale.x)
                    - Vec3::Y * (radius * t.scale.x),
            );
        }
        points
    }

    /// Conservative sphere samples of the proxy envelope for testing moving
    /// solids along the authored recovery path. Unlike support points, these
    /// include upper-body volume and carry their clearance radii in meters.
    pub(in crate::player) fn recovery_clearance(&self, world: &World) -> Vec<(Vec3, f32)> {
        let mut samples = Vec::new();
        for part in &PARTS {
            let Some(pose) = global(world, self.bind[part.bone].0) else {
                continue;
            };
            let t = pose.compute_transform();
            let center = t.translation + t.rotation * (t.scale * part.center);
            let scale = t.scale.x;
            match part.shape {
                Shape::Box(size) => samples.push((center, size.length() * 0.5 * scale)),
                Shape::Sphere(radius) => samples.push((center, radius * scale)),
                Shape::Capsule { radius, length } => {
                    let reach = t.rotation * Vec3::Y * ((length * 0.5 - radius) * scale);
                    for offset in [-reach, Vec3::ZERO, reach] {
                        samples.push((center + offset, radius * scale));
                    }
                }
            }
        }
        for (index, length, radius) in [
            (8, 0.055, 0.023),
            (12, 0.055, 0.023),
            (15, 0.075, 0.026),
            (18, 0.075, 0.026),
        ] {
            let Some(pose) = global(world, self.bind[index].0) else {
                continue;
            };
            let t = pose.compute_transform();
            samples.push((t.translation, radius * t.scale.x));
            samples.push((
                t.translation + t.rotation * Vec3::Y * (length * t.scale.x),
                radius * t.scale.x,
            ));
        }
        samples
    }

    pub(in crate::player) fn body_basis(&self, world: &World) -> Option<Quat> {
        Some((self.hips(world)?.rotation * self.bind_rotations[0].inverse()).normalize())
    }

    /// All physical segments, not just the pelvis. Store a fixed-window
    /// anchor so numerical velocity chatter cannot conceal real drift.
    pub(in crate::player) fn rest_pose(&self) -> Vec<(Vec3, Quat)> {
        self.bodies
            .iter()
            .map(|body| (body.current.position, body.current.rotation))
            .collect()
    }

    pub(in crate::player) fn rest_pose_change(&self, anchor: &[(Vec3, Quat)]) -> (f32, f32) {
        if self.bodies.len() != anchor.len() || anchor.is_empty() {
            return (f32::INFINITY, f32::INFINITY);
        }
        self.bodies.iter().zip(anchor).zip(PARTS).enumerate().fold(
            (0.0_f32, 0.0_f32),
            |(core, limbs), (index, ((body, (position, rotation)), part))| {
                let radius = match part.shape {
                    Shape::Box(dimensions) => dimensions.length() * 0.5,
                    Shape::Capsule { radius, length } => radius + length * 0.5,
                    Shape::Sphere(radius) => radius,
                } * body.scale;
                let angle = body.current.rotation.angle_between(*rotation);
                // Conservative maximal displacement of a point on the proxy.
                let distance = body.current.position.distance(*position) + radius * angle;
                if index < 4 {
                    (core.max(distance), limbs)
                } else {
                    (core, limbs.max(distance))
                }
            },
        )
    }

    /// Only an actual upward contact with non-avatar world geometry supports
    /// recovery. Being pinned against a wall or stationary mid-air is not rest.
    pub(in crate::player) fn supported(&self, world: &World) -> bool {
        let Some(graph) = world.get_resource::<ContactGraph>() else {
            return false;
        };
        self.bodies.iter().any(|body| {
            graph
                .contact_pairs_with(body.entity)
                .filter(|pair| pair.is_touching())
                .any(|pair| {
                    let (other, direction) = if pair.collider1 == body.entity {
                        (pair.collider2, -1.0)
                    } else {
                        (pair.collider1, 1.0)
                    };
                    world
                        .get::<RigidBody>(other)
                        .is_some_and(|rigid| *rigid != RigidBody::Dynamic)
                        && pair
                            .manifolds
                            .iter()
                            .any(|manifold| direction * manifold.normal.y > 0.5)
                })
        })
    }

    /// Segment-by-segment solver velocity for diagnosing persistent rest chatter.
    pub(in crate::player) fn rest_diagnostics(
        &self,
        world: &World,
    ) -> Vec<(&'static str, f32, f32)> {
        self.bodies
            .iter()
            .zip(PARTS)
            .map(|(body, part)| {
                let linear = world
                    .get::<LinearVelocity>(body.entity)
                    .map_or(0.0, |v| v.0.length());
                let angular = world
                    .get::<AngularVelocity>(body.entity)
                    .map_or(0.0, |v| v.0.length());
                (NAMES[part.bone], linear, angular)
            })
            .collect()
    }

    pub(in crate::player) fn speed(&self, world: &World) -> (f32, f32) {
        self.bodies.iter().fold((0.0_f32, 0.0_f32), |(v, w), b| {
            (
                v.max(
                    world
                        .get::<LinearVelocity>(b.entity)
                        .map_or(0.0, |v| v.0.length()),
                ),
                w.max(
                    world
                        .get::<AngularVelocity>(b.entity)
                        .map_or(0.0, |v| v.0.length()),
                ),
            )
        })
    }

    pub(in crate::player) fn teardown(&mut self, world: &mut World) {
        self.brace = [None; NAMES.len()];
        for entity in self.joints.drain(..) {
            world.despawn(entity);
        }
        for body in self.bodies.drain(..) {
            world.despawn(body.entity);
        }
    }
}

#[cfg(test)]
pub(in crate::player) mod tests {
    use super::*;

    #[test]
    fn avatar_impact_rigid_velocity_transfer() {
        assert_eq!(transfer_velocity(Vec3::X, Vec3::Y, Vec3::Z), 2.0 * Vec3::X);
    }

    #[test]
    fn avatar_recovery_evaluated_snapshot_preserves_all_local_bones() {
        let mut world = World::new();
        let root = stalker_fixture(&mut world);
        let rig = Rig::resolve(&world, root).expect("fixture rig");
        let entity = rig.bind[0].0;
        let altered =
            Transform::from_xyz(0.01, 0.42, 0.16).with_rotation(Quat::from_rotation_x(0.35));
        *world.get_mut::<Transform>(entity).expect("hips") = altered;
        let pose = rig.current_pose(&world).expect("complete evaluated pose");
        assert_eq!(pose.len(), NAMES.len());
        assert_eq!(pose[0], (entity, altered));
        assert_ne!(pose[0], rig.bind_pose()[0]);
        world.despawn(entity);
        assert!(rig.current_pose(&world).is_none());
    }

    #[test]
    fn avatar_recovery_stock_regions_keep_exact_segment_layers() {
        use crate::player::ragdoll::collision::RagdollCollisionRegion;
        let mut app = proof_app();
        let root = stalker_fixture(app.world_mut());
        let mut rig = Rig::resolve(app.world(), root).expect("fixture rig");
        rig.activate(
            app.world_mut(),
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::ZERO,
            Vec3::ZERO,
        );
        for body in &rig.bodies {
            assert!(
                app.world()
                    .get::<RagdollCollisionRegion>(body.entity)
                    .is_none()
            );
        }
        rig.set_collision_regions(app.world_mut());
        for (index, body) in rig.bodies.iter().enumerate() {
            assert!(
                app.world()
                    .get::<RagdollCollisionRegion>(body.entity)
                    .is_some()
            );
            assert_eq!(
                app.world().get::<CollisionLayers>(body.entity),
                Some(&body_layers(index))
            );
        }
        rig.teardown(app.world_mut());
        assert_eq!(
            app.world_mut()
                .query::<&RagdollCollisionRegion>()
                .iter(app.world())
                .count(),
            0
        );
    }

    #[test]
    fn avatar_lifecycle_rig_missing_bones_rejected() {
        let mut world = World::new();
        let root = world.spawn(Transform::IDENTITY).id();
        assert!(Rig::resolve(&world, root).is_none());
    }

    #[test]
    fn avatar_impact_xpbd_axis_remap() {
        assert_eq!(Vec3::X.any_orthonormal_vector(), Vec3::Y);
    }
    // Bind transforms sampled from the shipped GLB (meters at unit scale).
    // Deliberately include nonidentity arm and leg rotations.
    pub(in crate::player) fn stalker_fixture(world: &mut World) -> Entity {
        let root = world.spawn(Transform::from_xyz(0.0, 1.0, 0.0)).id();
        let model = world
            .spawn((Transform::from_scale(Vec3::splat(1.84)), ChildOf(root)))
            .id();
        let rows: [(Option<usize>, [f32; 3], [f32; 4]); 19] = [
            (None, [0.0, 0.488663, 0.0], [0.0, 0.0, 0.0, 1.0]),
            (Some(0), [0.0, 0.078186, 0.0], [0.0, 0.0, 0.0, 1.0]),
            (Some(1), [0.0, 0.097733, 0.0], [0.0, 0.0, 0.0, 1.0]),
            (Some(2), [0.0, 0.107506, 0.0], [0.0, 0.0, 0.0, 1.0]),
            (Some(3), [0.0, 0.048866, 0.0], [0.0, 0.0, 0.0, 1.0]),
            (
                Some(2),
                [0.03, 0.092846, 0.0],
                [-0.573943, -0.413025, -0.413025, 0.573943],
            ),
            (
                Some(5),
                [0.0, 0.113449, 0.0],
                [-0.541227, -0.389481, 0.319863, 0.673101],
            ),
            (
                Some(6),
                [0.0, 0.144935, 0.0],
                [-0.24796, -0.096009, 0.055908, 0.962379],
            ),
            (
                Some(7),
                [0.0, 0.154683, 0.0],
                [0.214809, -0.049017, 0.038138, 0.974679],
            ),
            (
                Some(2),
                [-0.03, 0.092846, 0.0],
                [-0.573943, 0.413025, 0.413025, 0.573943],
            ),
            (
                Some(9),
                [0.0, 0.113449, 0.0],
                [-0.541227, 0.389481, -0.319863, 0.673101],
            ),
            (
                Some(10),
                [0.0, 0.144935, 0.0],
                [-0.24796, 0.096009, -0.055908, 0.962379],
            ),
            (
                Some(11),
                [0.0, 0.154683, 0.0],
                [0.214809, 0.049017, -0.038138, 0.974679],
            ),
            (
                Some(0),
                [0.072949, 0.0, 0.002909],
                [0.998809, 0.024372, 0.024381, 0.034523],
            ),
            (
                Some(13),
                [0.0, 0.215782, 0.0],
                [0.130561, 0.012403, -0.005413, 0.991348],
            ),
            (
                Some(14),
                [0.0, 0.19462, 0.0],
                [-0.573375, -0.045223, 0.012535, 0.817948],
            ),
            (
                Some(0),
                [-0.072949, 0.0, 0.002909],
                [0.998809, -0.024372, -0.024381, 0.034523],
            ),
            (
                Some(16),
                [0.0, 0.215782, 0.0],
                [0.130561, -0.012403, 0.005413, 0.991348],
            ),
            (
                Some(17),
                [0.0, 0.19462, 0.0],
                [-0.573375, 0.045223, -0.012535, 0.817948],
            ),
        ];
        let mut bones = Vec::new();
        for (name, (parent, translation, rotation)) in NAMES.into_iter().zip(rows) {
            let parent = parent.map_or(model, |i| bones[i]);
            bones.push(
                world
                    .spawn((
                        Name::new(name),
                        Transform::from_translation(Vec3::from_array(translation))
                            .with_rotation(Quat::from_array(rotation).normalize()),
                        ChildOf(parent),
                    ))
                    .id(),
            );
        }
        root
    }

    pub(in crate::player) fn proof_app() -> App {
        use bevy::app::{TaskPoolOptions, TaskPoolPlugin};
        use bevy::time::TimeUpdateStrategy;
        use std::time::Duration;
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins.set(TaskPoolPlugin {
                task_pool_options: TaskPoolOptions::with_num_threads(2),
            }),
            TransformPlugin,
            PhysicsPlugins::default(),
        ))
        .insert_resource(Time::<Fixed>::from_hz(120.0))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
        .insert_resource(SubstepCount(6))
        .insert_resource(Gravity(Vec3::ZERO));
        app.finish();
        app.cleanup();
        app.update();
        *app.world_mut().resource_mut::<TimeUpdateStrategy>() =
            TimeUpdateStrategy::ManualDuration(Duration::from_nanos(8_333_334));
        app
    }

    #[test]
    fn avatar_lifecycle_rig_handoff_and_teardown() {
        let mut app = proof_app();
        let root = stalker_fixture(app.world_mut());
        let mut rig = Rig::resolve(app.world(), root).expect("all source bones");
        let initial = rig.bind_pose();
        for _ in 0..3 {
            let world = app.world_mut();
            let arm = initial[6].0;
            world.get_mut::<Transform>(arm).expect("arm").rotation *= Quat::from_rotation_z(0.3);
            let before = global(world, arm).expect("bone world").compute_transform();
            rig.activate(world, Vec3::Z, Vec3::Y, Vec3::ZERO, Vec3::ZERO);
            assert_eq!(rig.bodies.len(), 12);
            assert_eq!(rig.joints.len(), 11);
            for body in &rig.bodies {
                assert!(world.get::<Position>(body.entity).is_some());
                let expected = transfer_velocity(Vec3::Z, Vec3::Y, body.current.position - Vec3::Y);
                assert!(
                    world
                        .get::<LinearVelocity>(body.entity)
                        .expect("velocity")
                        .0
                        .distance(expected)
                        < 1e-5
                );
            }
            rig.write_pose(world, 1.0);
            let after = global(world, arm).expect("bone world").compute_transform();
            assert!(before.translation.distance(after.translation) < 1e-5);
            assert!(before.rotation.dot(after.rotation).abs() > 0.99999);
            let bodies: Vec<_> = rig.bodies.iter().map(|b| b.entity).collect();
            let joints = rig.joints.clone();
            rig.teardown(world);
            assert!(
                bodies
                    .iter()
                    .chain(&joints)
                    .all(|&e| world.get_entity(e).is_err())
            );
            for (entity, pose) in &initial {
                *world.get_mut::<Transform>(*entity).expect("bone") = *pose;
            }
        }
    }

    #[test]
    fn avatar_impact_real_bind_fall_metrics() {
        let mut app = proof_app();
        let world = app.world_mut();
        world.insert_resource(Gravity(Vec3::NEG_Y * 9.81));
        world.spawn((
            RigidBody::Static,
            Collider::cuboid(40.0, 0.2, 40.0),
            Transform::from_xyz(0.0, -0.1, 0.0),
        ));
        let root = stalker_fixture(world);
        let mut rig = Rig::resolve(world, root).expect("rig");
        let start = global(world, rig.bind[0].0).expect("hips").translation();
        rig.activate(world, Vec3::ZERO, Vec3::ZERO, start, 2.5 * Vec3::Z);
        let mut peak_gap = 0.0_f32;
        let mut low = 10.0_f32;
        let mut max_rest = 0.0_f32;
        for tick in 0..960 {
            app.update();
            let world = app.world_mut();
            rig.sample(world);
            rig.measure_floor(|_| 0.0);
            rig.write_pose(world, 1.0);
            for (index, part) in PARTS.iter().enumerate() {
                let body = &rig.bodies[index];
                let pose = read_body(world, body.entity).expect("physical pose");
                let aabb = world.get::<Collider>(body.entity).expect("collider").aabb(
                    pose.position,
                    pose.rotation,
                    0.0,
                );
                low = low.min(aabb.min.y);
                assert!(pose.position.is_finite() && pose.rotation.is_finite());
                let bone = global(world, rig.bind[part.bone].0)
                    .expect("source")
                    .compute_transform();
                assert!(
                    bone.translation
                        .distance(pose.position - pose.rotation * body.center)
                        < 1e-4
                );
                if let Some(parent) = part.parent {
                    let joint = rig.joints[index - 1];
                    let (a, b) = if let Some(j) = world.get::<SphericalJoint>(joint) {
                        (
                            j.local_anchor1().expect("anchor"),
                            j.local_anchor2().expect("anchor"),
                        )
                    } else {
                        let j = world.get::<RevoluteJoint>(joint).expect("hinge");
                        (
                            j.local_anchor1().expect("anchor"),
                            j.local_anchor2().expect("anchor"),
                        )
                    };
                    let parent = rig.bodies[parent].current;
                    let gap = (parent.position + parent.rotation * a)
                        .distance(pose.position + pose.rotation * b);
                    peak_gap = peak_gap.max(gap);
                }
            }
            if tick > 720 {
                max_rest = max_rest.max(rig.speed(world).1);
            }
        }
        let end = rig.hips(app.world()).expect("hips").translation;
        println!(
            "real bind fall: hips {start:?} -> {end:?}, gap {peak_gap:.4}, floor {low:.4}, raw angular peak {:.3}, rest peak {:.3}, final speed {:?}",
            rig.raw_angular_peak,
            max_rest,
            rig.speed(app.world())
        );
        assert!(end.y < start.y - 0.7 && end.z > 0.15);
        assert!(peak_gap < 0.02);
        assert!((rig.max_joint_gap - peak_gap).abs() < 1e-5);
        assert!((rig.max_floor_penetration + low).abs() < 1e-5);
        assert!(low > -0.04);
        assert!(rig.raw_angular_peak < 35.0);
        assert!(max_rest < 0.8);
        assert!(rig.body_basis(app.world()).expect("body basis").is_finite());
        assert!(rig.speed(app.world()).0 < 0.2);
        rig.teardown(app.world_mut());
    }

    #[test]
    fn avatar_recovery_authored_faces_are_distinct_and_supported() {
        for face_up in [true, false] {
            let mut world = World::new();
            let root = stalker_fixture(&mut world);
            let rig = Rig::resolve(&world, root).expect("rig");
            let target = rig.bind_pose();
            let hip = target[0].0;
            world.get_mut::<Transform>(hip).expect("hip").rotation =
                Quat::from_rotation_x(if face_up {
                    -std::f32::consts::FRAC_PI_2
                } else {
                    std::f32::consts::FRAC_PI_2
                });
            rig.support_recovery(&mut world, 0.5);
            let from: Vec<_> = target
                .iter()
                .map(|(e, _)| (*e, *world.get::<Transform>(*e).expect("rest")))
                .collect();
            for tick in 0..=100 {
                let t = tick as f32 / 100.0;
                rig.recovery_pose(&mut world, t, face_up, &from, &target);
                for (index, (id, bind)) in target.iter().enumerate() {
                    let local = world.get::<Transform>(*id).expect("bone");
                    assert!(
                        local.rotation.is_finite() && (local.rotation.length() - 1.0).abs() < 1e-5
                    );
                    assert_eq!(local.scale, bind.scale);
                    if index == 7 || index == 11 || index == 14 || index == 17 {
                        let flex = bind.rotation.inverse() * local.rotation;
                        assert!(flex.angle_between(Quat::IDENTITY) < 2.1);
                    }
                    if tick == 0 || tick == 100 {
                        let exact = if tick == 0 { from[index].1 } else { *bind };
                        assert!(local.translation.distance(exact.translation) < 1e-5);
                        assert!(local.rotation.dot(exact.rotation).abs() > 0.99999);
                    }
                }
                let floor = rig
                    .recovery_points(&world)
                    .iter()
                    .map(|p| p.y)
                    .fold(f32::INFINITY, f32::min);
                // Actor root is 1m high in this fixture. Stage contacts stay
                // on its support plane; endpoint authored idle may differ
                // by the approximation of the boot/skin proxy.
                assert!(floor >= 0.95, "face_up={face_up}, t={t}, floor={floor}");
                if (12..=88).contains(&tick) {
                    assert!((floor - 1.0).abs() < 1e-4);
                }
                let points = rig.recovery_points(&world);
                let clearance = rig.recovery_clearance(&world);
                assert!(
                    clearance
                        .iter()
                        .all(|(center, radius)| center.is_finite() && *radius > 0.0)
                );
                let closest_hand = (points[13].y.min(points[15].y)) - 1.0;
                let closest_boot = (points[17].y.min(points[19].y)) - 1.0;
                if [25, 52, 76].contains(&tick) {
                    let pose = global(&world, hip).expect("hips").compute_transform();
                    let front = pose.rotation * Vec3::Z;
                    println!(
                        "face_up={face_up}, t={t}, pelvis y={:.3}, hand clearance={closest_hand:.3}, boot clearance={closest_boot:.3}",
                        pose.translation.y - 1.0
                    );
                    if tick == 25 {
                        assert_eq!(front.y > 0.0, face_up);
                    }
                    if face_up && tick == 25 {
                        assert!(points[0].y < 1.03, "seat is supported");
                    }
                    if tick == 52 {
                        assert!(closest_hand < 0.04, "hand supports the transition");
                    }
                    if tick == 76 {
                        assert!(closest_boot < 0.02, "a boot supports the crouch");
                    }
                }
                if (66..=88).contains(&tick) {
                    let boots = (points[16] + points[17] + points[18] + points[19]) * 0.25;
                    assert!(
                        boots.x.abs() < 0.01 && boots.z.abs() < 0.01,
                        "planted boot midpoint"
                    );
                }
            }
        }
    }

    #[test]
    fn avatar_recovery_support_aligns_to_sloping_ground() {
        let mut world = World::new();
        let root = stalker_fixture(&mut world);
        let rig = Rig::resolve(&world, root).expect("rig");
        let target = rig.bind_pose();
        let terrain = |p: Vec2| 1.0 + 0.25 * p.y;
        for fraction in [0.25, 0.52, 0.76] {
            for face_up in [true, false] {
                rig.recovery_pose(&mut world, fraction, face_up, &target, &target);
                let overlap = |world: &World| {
                    rig.recovery_points(world)
                        .iter()
                        .map(|p| terrain(p.xz()) - p.y)
                        .fold(f32::NEG_INFINITY, f32::max)
                };
                let correction = overlap(&world);
                rig.align_recovery_support(&mut world, fraction, correction);
                assert!(overlap(&world).abs() < 1e-4);
            }
        }
    }

    #[test]
    fn avatar_impact_brace_is_bounded_and_does_not_accumulate() {
        let mut world = World::new();
        let root = stalker_fixture(&mut world);
        let mut rig = Rig::resolve(&world, root).expect("rig");
        let neutral = rig.bind_pose();
        let arm = neutral[6].0;
        rig.brace_pose(&mut world, 0.9);
        let braced = *world.get::<Transform>(arm).expect("arm");
        assert!(braced.rotation.angle_between(neutral[6].1.rotation) > 0.2);
        assert!(braced.rotation.angle_between(neutral[6].1.rotation) < 0.6);
        for _ in 0..120 {
            rig.brace_pose(&mut world, 0.9);
        }
        assert!(
            world
                .get::<Transform>(arm)
                .expect("arm")
                .rotation
                .dot(braced.rotation)
                .abs()
                > 0.99999
        );
        rig.brace_pose(&mut world, 0.0);
        assert!(
            world
                .get::<Transform>(arm)
                .expect("arm")
                .rotation
                .dot(neutral[6].1.rotation)
                .abs()
                > 0.99999
        );
        // A freshly evaluated animation pose becomes the new base.
        let animated = neutral[6].1.rotation * Quat::from_rotation_z(0.12);
        world.get_mut::<Transform>(arm).expect("arm").rotation = animated;
        rig.brace_pose(&mut world, 0.65);
        rig.brace_pose(&mut world, 0.0);
        assert!(
            world
                .get::<Transform>(arm)
                .expect("arm")
                .rotation
                .dot(animated)
                .abs()
                > 0.99999
        );
        assert_eq!(
            world.get::<Transform>(arm).expect("arm").translation,
            neutral[6].1.translation
        );
    }

    #[test]
    fn avatar_recovery_early_support_does_not_retry_forever() {
        let mut world = World::new();
        let root = stalker_fixture(&mut world);
        let rig = Rig::resolve(&world, root).expect("rig");
        let target = rig.bind_pose();
        let hip = target[0].0;
        world.get_mut::<Transform>(hip).expect("hip").rotation =
            Quat::from_rotation_x(std::f32::consts::FRAC_PI_2);
        rig.support_recovery(&mut world, 0.5);
        // The physical proxy ends at the wrist/ankle. A loose unrepresented
        // hand or boot tip in the resting skin can be slightly below the
        // proxy's floor (the rear-hit prone case). Model 10cm below the
        // approximate support samples at the transition.
        world.get_mut::<Transform>(hip).expect("hip").translation.y -= 0.10 / 1.84;
        let from: Vec<_> = target
            .iter()
            .map(|(e, _)| (*e, *world.get::<Transform>(*e).expect("rest")))
            .collect();
        let fraction = 0.02;
        rig.recovery_pose(&mut world, fraction, false, &from, &target);
        let overlap = |world: &World| {
            rig.recovery_points(world)
                .iter()
                .map(|p| 1.0 - p.y)
                .fold(f32::NEG_INFINITY, f32::max)
        };
        let correction = overlap(&world);
        assert!(
            correction > 0.05 && correction < 0.18,
            "probe overlap={correction}"
        );
        let before = global(&world, hip).expect("hip").translation();
        rig.align_recovery_support(&mut world, fraction, correction);
        let after = global(&world, hip).expect("hip").translation();
        assert!(
            after.y - before.y <= 0.0801,
            "do not abruptly lift more than 8cm"
        );
        assert!(
            overlap(&world) <= 0.045,
            "first-frame support remains unsafe: {}",
            overlap(&world)
        );
    }

    #[test]
    fn avatar_impact_independent_xpbd_swing_twist() {
        for (axis, expected) in [(Vec3::Y, 0.6), (Vec3::X, 1.1), (Vec3::Z, 1.1)] {
            let mut app = proof_app();
            let world = app.world_mut();
            let parent = world
                .spawn((
                    RigidBody::Static,
                    Collider::sphere(0.1),
                    Transform::IDENTITY,
                ))
                .id();
            let child = world
                .spawn((
                    RigidBody::Dynamic,
                    Collider::sphere(0.1),
                    Transform::IDENTITY,
                    AngularVelocity::ZERO,
                    AngularDamping(10.0),
                    SleepingDisabled,
                ))
                .id();
            world.spawn((
                SphericalJoint::new(parent, child)
                    .with_twist_axis(Vec3::X)
                    .with_swing_limits(-1.1, 1.1)
                    .with_twist_limits(-0.6, 0.6),
                JointCollisionDisabled,
            ));
            let mut peak = 0.0_f32;
            for _ in 0..180 {
                app.world_mut()
                    .get_mut::<AngularVelocity>(child)
                    .expect("child")
                    .0 = axis * 12.0;
                app.update();
                let rotation = app.world().get::<Rotation>(child).expect("rotation").0;
                let angle = (2.0 * rotation.xyz().dot(axis).atan2(rotation.w)).abs();
                peak = peak.max(angle);
            }
            println!("remapped spherical axis {axis:?}: peak={peak:.5}");
            assert!(
                (expected - 0.05..expected + 0.1).contains(&peak),
                "axis {axis:?}, expected {expected}, measured {peak}"
            );
        }
    }

    #[test]
    fn avatar_impact_rig_hinges_limit_both_directions() {
        for (part, direction, expected) in [
            (5, -1.0, 1.65),
            (5, 1.0, 0.25),
            (9, -1.0, 0.18),
            (9, 1.0, 1.65),
        ] {
            let mut app = proof_app();
            let world = app.world_mut();
            let parent = world
                .spawn((
                    RigidBody::Static,
                    Collider::sphere(0.1),
                    Transform::IDENTITY,
                ))
                .id();
            let child = world
                .spawn((
                    RigidBody::Dynamic,
                    Collider::sphere(0.1),
                    Transform::IDENTITY,
                    AngularVelocity::ZERO,
                    AngularDamping(10.0),
                    SleepingDisabled,
                ))
                .id();
            let Limit::Hinge(min, max) = PARTS[part].limit else {
                panic!("hinge fixture")
            };
            world.spawn((
                RevoluteJoint::new(parent, child)
                    .with_hinge_axis(Vec3::X)
                    .with_angle_limits(min, max),
                JointCollisionDisabled,
            ));
            let mut peak = 0.0_f32;
            for _ in 0..180 {
                app.world_mut()
                    .get_mut::<AngularVelocity>(child)
                    .expect("child")
                    .0 = Vec3::X * direction * 12.0;
                app.update();
                let rotation = app.world().get::<Rotation>(child).expect("rotation").0;
                peak = peak.max((2.0 * rotation.x.atan2(rotation.w)).abs());
            }
            println!("hinge {part} direction {direction} peak={peak:.5}");
            assert!((expected - 0.05..expected + 0.1).contains(&peak));
        }
    }
}
