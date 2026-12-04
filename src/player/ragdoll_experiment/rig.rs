//! Physical pose bridge for the experiment only. The shipped animation rig is read,
//! never modified on disk. Physics bodies live outside the scaled skin hierarchy.
use avian3d::prelude::*;
use bevy::prelude::*;

const DENSITY: f32 = 800.0;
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
    previous: Pose,
    current: Pose,
}

pub(super) struct Rig {
    root: Entity,
    bind: Vec<(Entity, Transform)>,
    bind_rotations: Vec<Quat>,
    bodies: Vec<Body>,
    joints: Vec<Entity>,
    pub(super) raw_angular_peak: f32,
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

impl Rig {
    pub(super) fn resolve(world: &World, root: Entity) -> Option<Self> {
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
            bodies: Vec::new(),
            joints: Vec::new(),
            raw_angular_peak: 0.0,
        })
    }

    pub(super) fn bind_pose(&self) -> Vec<(Entity, Transform)> {
        self.bind.clone()
    }

    pub(super) fn activate(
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
        self.raw_angular_peak = 0.0;
        for (index, part) in PARTS.iter().enumerate() {
            let pose = global(world, self.bind[part.bone].0)
                .expect("resolved bone")
                .compute_transform();
            let center = part.center * pose.scale;
            let position = pose.translation + pose.rotation * center;
            let rotation = pose.rotation.normalize();
            let collider = shape(part, pose.scale.x);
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
                    LinearDamping(0.5),
                    AngularDamping(5.0),
                    Friction::new(0.8),
                    Restitution::new(0.0),
                    // Keep distant limb contacts. A fixed layer per physical segment
                    // suffices for the single experimental avatar.
                    body_layers(index),
                ))
                .id();
            let pose = Pose { position, rotation };
            self.bodies.push(Body {
                entity,
                center,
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
                            .with_hinge_axis(if part.bone == 14 || part.bone == 17 {
                                -Vec3::X
                            } else {
                                Vec3::X
                            })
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
        let delta_angular =
            frame * ((frame.inverse() * lever.cross(impulse)) / props.principal_angular_inertia);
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

    pub(super) fn sample(&mut self, world: &World) {
        for body in &mut self.bodies {
            if let Some(pose) = read_body(world, body.entity) {
                body.previous = body.current;
                body.current = pose;
            }
            if let Some(w) = world.get::<AngularVelocity>(body.entity) {
                self.raw_angular_peak = self.raw_angular_peak.max(w.0.length());
            }
        }
    }

    pub(super) fn write_pose(&self, world: &mut World, alpha: f32) {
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

    pub(super) fn hips(&self, world: &World) -> Option<Transform> {
        let body = self.bodies.first()?;
        let pose = read_body(world, body.entity)?;
        Some(
            Transform::from_translation(pose.position - pose.rotation * body.center)
                .with_rotation(pose.rotation),
        )
    }

    pub(super) fn speed(&self, world: &World) -> (f32, f32) {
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

    pub(super) fn teardown(&mut self, world: &mut World) {
        for entity in self.joints.drain(..) {
            world.despawn(entity);
        }
        for body in self.bodies.drain(..) {
            world.despawn(body.entity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avatar_impact_rigid_velocity_transfer() {
        assert_eq!(transfer_velocity(Vec3::X, Vec3::Y, Vec3::Z), 2.0 * Vec3::X);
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
}
