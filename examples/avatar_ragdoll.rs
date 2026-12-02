//! Headless feasibility proof, not a game integration.
//!
//! Run with `cargo run --profile playtest --example avatar_ragdoll` and test
//! with `cargo test --example avatar_ragdoll`.
//! The fixture follows the names, parentage, +Y up, +Z forward and +X left
//! conventions of `tools/rig_stalker.py` and `player/animation/death_rig.rs`.
//! Its dimensions and neutral bone frames are approximate; it is not the GLB.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use avian3d::prelude::*;
use bevy::app::{TaskPoolOptions, TaskPoolPlugin};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use bevy::tasks::{AsyncComputeTaskPool, ComputeTaskPool, IoTaskPool};
use bevy::time::TimeUpdateStrategy;

const STEP: Duration = Duration::from_nanos(8_333_333);
const MODEL_HEIGHT: f32 = 0.977_325;
const MODEL_SCALE: f32 = 1.84;
const MAX_ANGULAR_SPEED: f32 = 20.0;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Role {
    Hips,
    Spine,
    Chest,
    Head,
    UpperArmL,
    ForearmL,
    UpperArmR,
    ForearmR,
    ThighL,
    ShinL,
    FootL,
    ThighR,
    ShinR,
    FootR,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::Hips => "hips",
            Self::Spine => "spine",
            Self::Chest => "chest",
            Self::Head => "head",
            Self::UpperArmL => "upper_arm.L",
            Self::ForearmL => "forearm.L",
            Self::UpperArmR => "upper_arm.R",
            Self::ForearmR => "forearm.R",
            Self::ThighL => "thigh.L",
            Self::ShinL => "shin.L",
            Self::FootL => "foot.L",
            Self::ThighR => "thigh.R",
            Self::ShinR => "shin.R",
            Self::FootR => "foot.R",
        }
    }

    fn from_name(name: &str) -> Option<Self> {
        ROLES.into_iter().find(|role| role.name() == name)
    }
}

const ROLES: [Role; 14] = [
    Role::Hips,
    Role::Spine,
    Role::Chest,
    Role::Head,
    Role::UpperArmL,
    Role::ForearmL,
    Role::UpperArmR,
    Role::ForearmR,
    Role::ThighL,
    Role::ShinL,
    Role::FootL,
    Role::ThighR,
    Role::ShinR,
    Role::FootR,
];

#[derive(Clone, Copy)]
enum Shape {
    Box(Vec3),
    Capsule { radius: f32, length: f32 },
    Sphere(f32),
}

#[derive(Clone, Copy)]
enum Limit {
    Ball(f32),
    Hinge { min: f32, max: f32 },
}

#[derive(Clone, Copy)]
struct Part {
    role: Role,
    parent: Option<Role>,
    center: Vec3,
    shape: Shape,
    limit: Limit,
}

use Role::*;

// Offsets and dimensions are fractions of the source model's height.
const PARTS: [Part; 12] = [
    Part {
        role: Hips,
        parent: None,
        center: Vec3::new(0.0, 0.04, 0.0),
        shape: Shape::Box(Vec3::new(0.22, 0.12, 0.14)),
        limit: Limit::Ball(0.0),
    },
    Part {
        role: Spine,
        parent: Some(Hips),
        center: Vec3::new(0.0, 0.05, 0.0),
        shape: Shape::Box(Vec3::new(0.18, 0.12, 0.13)),
        limit: Limit::Ball(0.35),
    },
    Part {
        role: Chest,
        parent: Some(Spine),
        center: Vec3::new(0.0, 0.055, 0.0),
        shape: Shape::Box(Vec3::new(0.24, 0.13, 0.16)),
        limit: Limit::Ball(0.35),
    },
    Part {
        role: Head,
        parent: Some(Chest),
        center: Vec3::new(0.0, 0.075, 0.0),
        shape: Shape::Sphere(0.075),
        limit: Limit::Ball(0.5),
    },
    Part {
        role: UpperArmL,
        parent: Some(Chest),
        center: Vec3::new(0.0, 0.0725, 0.0),
        shape: Shape::Capsule {
            radius: 0.035,
            length: 0.145,
        },
        limit: Limit::Ball(1.1),
    },
    Part {
        role: ForearmL,
        parent: Some(UpperArmL),
        center: Vec3::new(0.0, 0.0725, 0.0),
        shape: Shape::Capsule {
            radius: 0.032,
            length: 0.145,
        },
        limit: Limit::Hinge {
            min: -1.4,
            max: 0.15,
        },
    },
    Part {
        role: UpperArmR,
        parent: Some(Chest),
        center: Vec3::new(0.0, 0.0725, 0.0),
        shape: Shape::Capsule {
            radius: 0.035,
            length: 0.145,
        },
        limit: Limit::Ball(1.1),
    },
    Part {
        role: ForearmR,
        parent: Some(UpperArmR),
        center: Vec3::new(0.0, 0.0725, 0.0),
        shape: Shape::Capsule {
            radius: 0.032,
            length: 0.145,
        },
        limit: Limit::Hinge {
            min: -1.4,
            max: 0.15,
        },
    },
    Part {
        role: ThighL,
        parent: Some(Hips),
        center: Vec3::new(0.0, 0.11, 0.0),
        shape: Shape::Capsule {
            radius: 0.05,
            length: 0.22,
        },
        limit: Limit::Ball(1.0),
    },
    Part {
        role: ShinL,
        parent: Some(ThighL),
        center: Vec3::new(0.0, 0.0975, 0.0),
        shape: Shape::Capsule {
            radius: 0.04,
            length: 0.195,
        },
        limit: Limit::Hinge {
            min: -0.15,
            max: 1.25,
        },
    },
    Part {
        role: ThighR,
        parent: Some(Hips),
        center: Vec3::new(0.0, 0.11, 0.0),
        shape: Shape::Capsule {
            radius: 0.05,
            length: 0.22,
        },
        limit: Limit::Ball(1.0),
    },
    Part {
        role: ShinR,
        parent: Some(ThighR),
        center: Vec3::new(0.0, 0.0975, 0.0),
        shape: Shape::Capsule {
            radius: 0.04,
            length: 0.195,
        },
        limit: Limit::Hinge {
            min: -0.15,
            max: 1.25,
        },
    },
];

// The unrepresented neck, shoulders, hands and feet remain in the hierarchy.
const BONE_TREE: [(&str, &str, Vec3); 19] = [
    ("hips", "model", Vec3::new(0.0, 0.50, 0.0)),
    ("spine", "hips", Vec3::new(0.0, 0.08, 0.0)),
    ("chest", "spine", Vec3::new(0.0, 0.10, 0.0)),
    ("neck", "chest", Vec3::new(0.0, 0.11, 0.0)),
    ("head", "neck", Vec3::new(0.0, 0.05, 0.0)),
    ("shoulder.L", "chest", Vec3::new(0.03, 0.095, 0.0)),
    ("upper_arm.L", "shoulder.L", Vec3::new(0.0, 0.15, 0.0)),
    ("forearm.L", "upper_arm.L", Vec3::new(0.0, 0.145, 0.0)),
    ("hand.L", "forearm.L", Vec3::new(0.0, 0.145, 0.0)),
    ("shoulder.R", "chest", Vec3::new(-0.03, 0.095, 0.0)),
    ("upper_arm.R", "shoulder.R", Vec3::new(0.0, 0.15, 0.0)),
    ("forearm.R", "upper_arm.R", Vec3::new(0.0, 0.145, 0.0)),
    ("hand.R", "forearm.R", Vec3::new(0.0, 0.145, 0.0)),
    ("thigh.L", "hips", Vec3::new(0.09, 0.0, 0.0)),
    ("shin.L", "thigh.L", Vec3::new(0.0, 0.22, 0.0)),
    ("foot.L", "shin.L", Vec3::new(0.0, 0.195, 0.0)),
    ("thigh.R", "hips", Vec3::new(-0.09, 0.0, 0.0)),
    ("shin.R", "thigh.R", Vec3::new(0.0, 0.22, 0.0)),
    ("foot.R", "shin.R", Vec3::new(0.0, 0.195, 0.0)),
];

fn bind_rotation(name: &str) -> Quat {
    use std::f32::consts::{FRAC_PI_2, PI};
    match name {
        "shoulder.L" | "upper_arm.L" => Quat::from_rotation_z(-FRAC_PI_2),
        "shoulder.R" | "upper_arm.R" => Quat::from_rotation_z(FRAC_PI_2),
        "thigh.L" | "thigh.R" => Quat::from_rotation_x(PI),
        "foot.L" | "foot.R" => Quat::from_rotation_x(-FRAC_PI_2),
        _ => Quat::IDENTITY,
    }
}

#[derive(Component)]
struct Puppet {
    model: Entity,
    bones: Vec<(Role, Entity)>,
    bodies: Vec<(Role, Entity)>,
    joints: Vec<(Role, Role, Entity)>,
}

#[derive(Component, Clone, Copy)]
struct BindPose(Transform);

fn by_role(items: &[(Role, Entity)], role: Role) -> Entity {
    items
        .iter()
        .find_map(|&(found, entity)| (found == role).then_some(entity))
        .expect("fixture contains every role")
}

#[derive(Component, Clone, Copy)]
struct Knockdown {
    linear: Vec3,
    angular: Vec3,
}

#[derive(Component, Clone, Copy)]
struct BodyBone {
    avatar: Entity,
    role: Role,
    bone: Entity,
    center: Vec3,
}

#[derive(SystemParam)]
struct NearbyBodyHooks<'w, 's> {
    bodies: Query<'w, 's, &'static BodyBone>,
}

impl CollisionHooks for NearbyBodyHooks<'_, '_> {
    fn filter_pairs(&self, a: Entity, b: Entity, _commands: &mut Commands) -> bool {
        let Ok([a, b]) = self.bodies.get_many([a, b]) else {
            return true;
        };
        if a.avatar != b.avatar {
            return true;
        }
        let parent = |role| {
            PARTS
                .iter()
                .find(|part| part.role == role)
                .and_then(|part| part.parent)
        };
        let a_parent = parent(a.role);
        let b_parent = parent(b.role);
        let two_joints_apart = (a_parent.is_some() && a_parent == b_parent)
            || a_parent.and_then(parent) == Some(b.role)
            || b_parent.and_then(parent) == Some(a.role);
        let torso = |role| matches!(role, Hips | Spine | Chest);
        let arm = |role| matches!(role, UpperArmL | ForearmL | UpperArmR | ForearmR);
        let arm_against_torso = (arm(a.role) && torso(b.role)) || (torso(a.role) && arm(b.role));
        !two_joints_apart && !arm_against_torso
    }
}

#[derive(Component)]
struct CaptureLaunch;

#[derive(Component, Clone, Copy)]
struct Launch {
    position: Vec3,
    rotation: Quat,
    linear: Vec3,
    angular: Vec3,
}

#[derive(Resource, Default)]
struct AngularGuardStats {
    raw_peak: f32,
    capped: usize,
}

fn cap_angular_velocity(
    mut bodies: Query<(&mut AngularVelocity, &MaxAngularSpeed), With<BodyBone>>,
    mut stats: ResMut<AngularGuardStats>,
) {
    // Avian's MaxAngularSpeed is applied before XPBD can project new velocity.
    for (mut angular, limit) in &mut bodies {
        let speed = angular.0.length();
        stats.raw_peak = stats.raw_peak.max(speed);
        if speed > limit.0 {
            stats.capped += 1;
            angular.0 = angular.0.clamp_length_max(limit.0);
        }
    }
}

fn global(world: &World, mut entity: Entity) -> GlobalTransform {
    let mut result = GlobalTransform::from(*world.get::<Transform>(entity).expect("transform"));
    while let Some(parent) = world.get::<ChildOf>(entity) {
        entity = parent.parent();
        result = *world.get::<Transform>(entity).expect("parent transform") * result;
    }
    result
}

fn bind_global(world: &World, mut entity: Entity) -> GlobalTransform {
    let local = |entity| {
        world
            .get::<BindPose>(entity)
            .map(|bind| bind.0)
            .unwrap_or_else(|| *world.get::<Transform>(entity).expect("transform"))
    };
    let mut result = GlobalTransform::from(local(entity));
    while let Some(parent) = world.get::<ChildOf>(entity) {
        entity = parent.parent();
        result = local(entity) * result;
    }
    result
}

fn collider(shape: Shape, scale: f32) -> Collider {
    let scale = scale * MODEL_HEIGHT;
    match shape {
        Shape::Box(size) => Collider::cuboid(size.x * scale, size.y * scale, size.z * scale),
        Shape::Capsule { radius, length } => {
            Collider::capsule(radius * scale, (length - 2.0 * radius) * scale)
        }
        Shape::Sphere(radius) => Collider::sphere(radius * scale),
    }
}

fn activate_requested(world: &mut World) {
    let pending: Vec<_> = world
        .query::<(Entity, &Knockdown, &Puppet)>()
        .iter(world)
        .filter(|(_, _, puppet)| puppet.bodies.is_empty())
        .map(|(entity, request, puppet)| (entity, *request, puppet.model, puppet.bones.clone()))
        .collect();

    for (avatar, request, model, bones) in pending {
        let root = global(world, avatar).compute_transform();
        let model_rotation = global(world, model).compute_transform().rotation;
        let mut bodies = Vec::with_capacity(PARTS.len());
        for part in PARTS {
            let bone = by_role(&bones, part.role);
            let pose = global(world, bone).compute_transform();
            let center = part.center * MODEL_HEIGHT;
            let position = pose.translation + pose.rotation * (center * pose.scale);
            let body = world
                .spawn((
                    RigidBody::Dynamic,
                    collider(part.shape, pose.scale.x),
                    Position(position),
                    Rotation(pose.rotation),
                    Transform::from_translation(position).with_rotation(pose.rotation),
                    LinearVelocity(
                        request.linear + request.angular.cross(position - root.translation),
                    ),
                    AngularVelocity(request.angular),
                    ColliderDensity(800.0),
                    LinearDamping(0.35),
                    AngularDamping(16.0),
                    Friction::new(0.8),
                    Restitution::new(0.0),
                    (
                        SleepingDisabled,
                        ActiveCollisionHooks::FILTER_PAIRS,
                        MaxAngularSpeed(MAX_ANGULAR_SPEED),
                    ),
                    BodyBone {
                        avatar,
                        role: part.role,
                        bone,
                        center,
                    },
                    CaptureLaunch,
                ))
                .id();
            bodies.push((part.role, body));
        }

        let mut joints = Vec::with_capacity(PARTS.len() - 1);
        for part in PARTS {
            let Some(parent_role) = part.parent else {
                continue;
            };
            let parent = by_role(&bodies, parent_role);
            let child = by_role(&bodies, part.role);
            let anchor = global(world, by_role(&bones, part.role)).translation();
            let local_anchor = |body: Entity| {
                let position = world.get::<Position>(body).expect("body position").0;
                let rotation = world.get::<Rotation>(body).expect("body rotation").0;
                rotation.inverse() * (anchor - position)
            };
            let anchor1 = local_anchor(parent);
            let anchor2 = local_anchor(child);
            let parent_bind = bind_global(world, by_role(&bones, parent_role))
                .compute_transform()
                .rotation;
            let child_bind = bind_global(world, by_role(&bones, part.role))
                .compute_transform()
                .rotation;
            let basis1 = parent_bind.inverse() * model_rotation;
            let basis2 = child_bind.inverse() * model_rotation;

            // Limits are in bind-model axes, not re-zeroed at the live pose.
            let joint = match part.limit {
                Limit::Ball(limit) => {
                    // Avian 0.8's XPBD axes do not match its asymmetric
                    // swing/twist description in the driven shoulder probe.
                    world
                        .spawn((
                            SphericalJoint::new(parent, child)
                                .with_local_anchor1(anchor1)
                                .with_local_anchor2(anchor2)
                                .with_local_basis1(basis1)
                                .with_local_basis2(basis2)
                                .with_swing_limits(-limit, limit)
                                .with_twist_limits(-limit, limit),
                            JointCollisionDisabled,
                            JointDamping {
                                linear: 0.0,
                                angular: 3.0,
                            },
                        ))
                        .id()
                }
                Limit::Hinge { min, max } => world
                    .spawn((
                        RevoluteJoint::new(parent, child)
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
            joints.push((parent_role, part.role, joint));
        }
        let mut puppet = world.get_mut::<Puppet>(avatar).expect("avatar puppet");
        puppet.bodies = bodies;
        puppet.joints = joints;
        world.entity_mut(avatar).remove::<Knockdown>();
    }
}

fn capture_launch(world: &mut World) {
    let launches: Vec<_> = world
        .query_filtered::<(
            Entity,
            &Position,
            &Rotation,
            &LinearVelocity,
            &AngularVelocity,
        ), With<CaptureLaunch>>()
        .iter(world)
        .map(|(entity, position, rotation, linear, angular)| {
            (
                entity,
                Launch {
                    position: position.0,
                    rotation: rotation.0,
                    linear: linear.0,
                    angular: angular.0,
                },
            )
        })
        .collect();
    for (entity, launch) in launches {
        world
            .entity_mut(entity)
            .remove::<CaptureLaunch>()
            .insert(launch);
    }
}

fn write_physics_pose(world: &mut World) {
    let bodies: Vec<_> = world
        .query::<&Puppet>()
        .iter(world)
        .flat_map(|puppet| puppet.bodies.iter().map(|(_, entity)| *entity))
        .collect();

    // PARTS is parent-first. Recompute from local transforms, not stale
    // GlobalTransform components, when several fixed ticks share a frame.
    for body in bodies {
        let link = *world.get::<BodyBone>(body).expect("body link");
        let position = world.get::<Position>(body).expect("body position").0;
        let rotation = world.get::<Rotation>(body).expect("body rotation").0;
        let local_scale = world
            .get::<Transform>(link.bone)
            .expect("bone transform")
            .scale;
        let scale = global(world, link.bone).compute_transform().scale;
        let parent = world
            .get::<ChildOf>(link.bone)
            .expect("bone parent")
            .parent();
        let desired = Transform {
            translation: position - rotation * (link.center * scale),
            rotation,
            scale,
        };
        let mut local = GlobalTransform::from(desired).reparented_to(&global(world, parent));
        local.rotation = local.rotation.normalize();
        local.scale = local_scale;
        *world
            .get_mut::<Transform>(link.bone)
            .expect("bone transform") = local;
    }
}

#[derive(Clone, Copy, Debug)]
struct BodyState {
    role: Role,
    position: Vec3,
    rotation: Quat,
    linear: Vec3,
    angular: Vec3,
    bone_world: Transform,
    center_offset: Vec3,
    aabb_min: Vec3,
    aabb_max: Vec3,
}

#[derive(Clone, Copy, Debug)]
struct JointState {
    parent: Role,
    child: Role,
    parent_anchor: Vec3,
    child_anchor: Vec3,
    parent_basis: Quat,
    child_basis: Quat,
}

struct Snapshot {
    bodies: Vec<BodyState>,
    joints: Vec<JointState>,
}

impl Snapshot {
    fn body(&self, role: Role) -> BodyState {
        *self
            .bodies
            .iter()
            .find(|body| body.role == role)
            .expect("the requested role has a body")
    }

    fn joint(&self, child: Role) -> JointState {
        *self
            .joints
            .iter()
            .find(|joint| joint.child == child)
            .expect("the requested role has a joint")
    }
}

struct Proof {
    app: App,
    ground: Entity,
}

impl Proof {
    fn new() -> Self {
        let mut app = App::new();
        app.add_plugins((
            MinimalPlugins.set(TaskPoolPlugin {
                task_pool_options: TaskPoolOptions::with_num_threads(2),
            }),
            TransformPlugin,
            PhysicsPlugins::default().with_collision_hooks::<NearbyBodyHooks>(),
        ))
        .insert_resource(Time::<Fixed>::from_duration(STEP))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::ZERO))
        .insert_resource(SubstepCount(6))
        .init_resource::<AngularGuardStats>()
        .add_systems(FixedPreUpdate, activate_requested)
        .add_systems(
            FixedPostUpdate,
            (
                capture_launch.in_set(PhysicsSystems::First),
                (cap_angular_velocity, write_physics_pose)
                    .chain()
                    .in_set(PhysicsSystems::Last),
            ),
        );
        app.finish();
        app.cleanup();
        let ground = app
            .world_mut()
            .spawn((
                RigidBody::Static,
                Collider::cuboid(40.0, 0.2, 40.0),
                Transform::from_xyz(0.0, -0.1, 0.0),
                Friction::new(0.8),
                Restitution::new(0.0),
            ))
            .id();
        app.update();
        Self { app, ground }
    }

    fn spawn(&mut self, root: Transform) -> Entity {
        let world = self.app.world_mut();
        let avatar = world.spawn(root).id();
        let model = world
            .spawn((
                Name::new("model"),
                Transform::from_scale(Vec3::splat(MODEL_SCALE)),
                ChildOf(avatar),
            ))
            .id();
        let mut names = HashMap::from([("model", model)]);
        let mut bones = Vec::with_capacity(ROLES.len());
        for (name, parent_name, translation) in BONE_TREE {
            let parent = *names.get(parent_name).expect("parent comes first");
            let bind = Transform::from_translation(translation * MODEL_HEIGHT)
                .with_rotation(bind_rotation(name));
            let bone = world
                .spawn((Name::new(name), bind, BindPose(bind), ChildOf(parent)))
                .id();
            names.insert(name, bone);
            if let Some(role) = Role::from_name(name) {
                bones.push((role, bone));
            }
        }
        world.entity_mut(avatar).insert(Puppet {
            model,
            bones,
            bodies: Vec::new(),
            joints: Vec::new(),
        });
        avatar
    }

    fn turn_bone(&mut self, avatar: Entity, role: Role, turn: Quat) {
        let world = self.app.world_mut();
        let bone = by_role(&world.get::<Puppet>(avatar).expect("avatar").bones, role);
        let bind = world.get::<BindPose>(bone).expect("bind pose").0.rotation;
        world.get_mut::<Transform>(bone).expect("bone").rotation = bind * turn;
    }

    fn request(&mut self, avatar: Entity, linear: Vec3, angular: Vec3) {
        self.app
            .world_mut()
            .entity_mut(avatar)
            .insert(Knockdown { linear, angular });
    }

    fn advance(&mut self, dt: Duration) {
        *self.app.world_mut().resource_mut::<TimeUpdateStrategy>() =
            TimeUpdateStrategy::ManualDuration(dt);
        self.app.update();
    }

    fn is_active(&self, avatar: Entity) -> bool {
        !self
            .app
            .world()
            .get::<Puppet>(avatar)
            .expect("avatar")
            .bodies
            .is_empty()
    }

    fn handoff(&self, avatar: Entity, role: Role) -> Option<Launch> {
        let world = self.app.world();
        let puppet = world.get::<Puppet>(avatar).expect("avatar");
        let body = by_role(&puppet.bodies, role);
        world.get::<Launch>(body).copied()
    }

    #[cfg(test)]
    fn set_gravity(&mut self, gravity: Vec3) {
        self.app.insert_resource(Gravity(gravity));
    }

    #[cfg(test)]
    fn set_angular_velocity(&mut self, avatar: Entity, role: Role, velocity: Vec3) {
        let world = self.app.world_mut();
        let body = by_role(&world.get::<Puppet>(avatar).expect("avatar").bodies, role);
        world.get_mut::<AngularVelocity>(body).expect("body").0 = velocity;
    }

    #[cfg(test)]
    fn touching(&self, a: (Entity, Role), b: (Entity, Role)) -> bool {
        let world = self.app.world();
        let body =
            |(avatar, role)| by_role(&world.get::<Puppet>(avatar).expect("avatar").bodies, role);
        world
            .resource::<ContactGraph>()
            .get(body(a), body(b))
            .is_some_and(|(_, pair)| pair.is_touching())
    }

    fn touching_ground(&self, avatar: Entity) -> bool {
        let world = self.app.world();
        let graph = world.resource::<ContactGraph>();
        world
            .get::<Puppet>(avatar)
            .expect("avatar")
            .bodies
            .iter()
            .any(|(_, body)| {
                graph
                    .get(*body, self.ground)
                    .is_some_and(|(_, pair)| pair.is_touching())
            })
    }

    fn snapshot(&self, avatar: Entity) -> Snapshot {
        let world = self.app.world();
        let puppet = world.get::<Puppet>(avatar).expect("avatar");
        let bodies = PARTS
            .into_iter()
            .map(|part| {
                let bone = by_role(&puppet.bones, part.role);
                let bone_world = global(world, bone).compute_transform();
                let center_offset = part.center * MODEL_HEIGHT;
                if puppet.bodies.is_empty() {
                    let position = bone_world.translation
                        + bone_world.rotation * (center_offset * bone_world.scale);
                    return BodyState {
                        role: part.role,
                        position,
                        rotation: bone_world.rotation,
                        linear: Vec3::ZERO,
                        angular: Vec3::ZERO,
                        bone_world,
                        center_offset,
                        aabb_min: position,
                        aabb_max: position,
                    };
                }
                let body = by_role(&puppet.bodies, part.role);
                let position = world.get::<Position>(body).expect("body").0;
                let rotation = world.get::<Rotation>(body).expect("body").0;
                let aabb = world
                    .get::<Collider>(body)
                    .expect("collider")
                    .aabb(position, rotation, 0.0);
                BodyState {
                    role: part.role,
                    position,
                    rotation,
                    linear: world.get::<LinearVelocity>(body).expect("body").0,
                    angular: world.get::<AngularVelocity>(body).expect("body").0,
                    bone_world,
                    center_offset,
                    aabb_min: aabb.min,
                    aabb_max: aabb.max,
                }
            })
            .collect();
        let joints = puppet
            .joints
            .iter()
            .map(|&(parent, child, entity)| {
                let (anchor1, anchor2, basis1, basis2) =
                    if let Some(joint) = world.get::<RevoluteJoint>(entity) {
                        (
                            joint.local_anchor1(),
                            joint.local_anchor2(),
                            joint.local_basis1(),
                            joint.local_basis2(),
                        )
                    } else {
                        let joint = world.get::<SphericalJoint>(entity).expect("joint");
                        (
                            joint.local_anchor1(),
                            joint.local_anchor2(),
                            joint.local_basis1(),
                            joint.local_basis2(),
                        )
                    };
                JointState {
                    parent,
                    child,
                    parent_anchor: anchor1.expect("local anchor"),
                    child_anchor: anchor2.expect("local anchor"),
                    parent_basis: basis1.expect("local basis"),
                    child_basis: basis2.expect("local basis"),
                }
            })
            .collect();
        Snapshot { bodies, joints }
    }
}

#[cfg(target_os = "linux")]
fn process_cpu_ticks() -> Option<u64> {
    let stat = std::fs::read_to_string("/proc/self/stat").ok()?;
    // The parenthesized process name may itself contain spaces.
    let fields: Vec<_> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    let user: u64 = fields.get(11)?.parse().ok()?;
    let system: u64 = fields.get(12)?.parse().ok()?;
    Some(user + system)
}

#[cfg(not(target_os = "linux"))]
fn process_cpu_ticks() -> Option<u64> {
    None
}

#[cfg(target_os = "linux")]
fn clock_ticks_per_second() -> Option<f64> {
    let output = std::process::Command::new("getconf")
        .arg("CLK_TCK")
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    String::from_utf8(output.stdout).ok()?.trim().parse().ok()
}

#[cfg(not(target_os = "linux"))]
fn clock_ticks_per_second() -> Option<f64> {
    None
}

fn measure(proof: &mut Proof, label: &str, steps: usize, clock_hz: Option<f64>) {
    let cpu_start = process_cpu_ticks();
    let mut wall_ms = Vec::with_capacity(steps);
    for _ in 0..steps {
        let start = Instant::now();
        proof.advance(STEP);
        wall_ms.push(start.elapsed().as_secs_f64() * 1_000.0);
    }
    let cpu_end = process_cpu_ticks();
    let cpu_ms_per_step = cpu_start
        .zip(cpu_end)
        .zip(clock_hz)
        .map(|((start, end), hz)| (end - start) as f64 * 1_000.0 / hz / steps as f64);
    let mean = wall_ms.iter().sum::<f64>() / steps as f64;
    wall_ms.sort_unstable_by(f64::total_cmp);
    let percentile = |p: usize| wall_ms[(steps - 1) * p / 100];
    match cpu_ms_per_step {
        Some(cpu) => println!(
            "{label}: {steps} steps, process CPU {cpu:.4} ms/step; \
             wall mean {mean:.4} p50 {:.4} p95 {:.4} p99 {:.4} ms/step",
            percentile(50),
            percentile(95),
            percentile(99)
        ),
        None => println!(
            "{label}: {steps} steps, process CPU unavailable; \
             wall mean {mean:.4} p50 {:.4} p95 {:.4} p99 {:.4} ms/step",
            percentile(50),
            percentile(95),
            percentile(99)
        ),
    }
}

fn main() {
    let mut proof = Proof::new();
    let avatar = proof.spawn(
        Transform::from_xyz(0.0, 1.8, 0.0)
            .with_rotation(Quat::from_rotation_y(0.7) * Quat::from_rotation_z(0.2)),
    );
    proof.turn_bone(avatar, Role::ThighL, Quat::from_rotation_x(0.4));
    proof.request(avatar, Vec3::new(0.4, 0.0, 0.8), Vec3::new(0.0, 0.0, 0.35));
    proof.advance(STEP);
    assert!(proof.is_active(avatar), "takeover did not occur");
    let launch = proof
        .handoff(avatar, Role::ThighL)
        .expect("launch captured");
    let start_y = proof.snapshot(avatar).body(Role::Hips).position.y;
    let mut max_gap = 0.0_f32;
    let mut min_y = f32::INFINITY;
    let mut max_linear = 0.0_f32;
    let mut max_angular = 0.0_f32;
    let mut max_pose_error = 0.0_f32;
    let mut contacted_ground = false;
    let mut tail_angles = Vec::new();
    for tick in 0..1200 {
        proof.advance(STEP);
        let snapshot = proof.snapshot(avatar);
        for body in &snapshot.bodies {
            assert!(body.position.is_finite() && body.rotation.is_finite());
            assert!(body.linear.is_finite() && body.angular.is_finite());
            assert!(body.aabb_min.cmple(body.aabb_max).all());
            min_y = min_y.min(body.aabb_min.y);
            max_linear = max_linear.max(body.linear.length());
            max_angular = max_angular.max(body.angular.length());
            if tick >= 960 {
                tail_angles.push(body.angular.length());
            }
            let source_center = body.bone_world.translation
                + body.bone_world.rotation * (body.center_offset * body.bone_world.scale);
            max_pose_error = max_pose_error.max(body.position.distance(source_center));
            assert!(body.rotation.dot(body.bone_world.rotation).abs() > 1.0 - 1e-5);
        }
        for joint in &snapshot.joints {
            let a = snapshot.body(joint.parent);
            let b = snapshot.body(joint.child);
            max_gap = max_gap.max(
                (a.position + a.rotation * joint.parent_anchor)
                    .distance(b.position + b.rotation * joint.child_anchor),
            );
        }
        contacted_ground |= proof.touching_ground(avatar);
    }
    let end = proof.snapshot(avatar);
    let drop = start_y - end.body(Role::Hips).position.y;
    let final_linear = end
        .bodies
        .iter()
        .map(|b| b.linear.length())
        .fold(0.0, f32::max);
    let final_angular = end
        .bodies
        .iter()
        .map(|b| b.angular.length())
        .fold(0.0, f32::max);
    let knee = end.joint(Role::ShinL);
    let parent_frame = end.body(knee.parent).rotation * knee.parent_basis;
    let child_frame = end.body(knee.child).rotation * knee.child_basis;
    let knee_axis_alignment = (parent_frame * Vec3::X).dot(child_frame * Vec3::X);
    tail_angles.sort_unstable_by(f32::total_cmp);
    let tail_mean = tail_angles.iter().sum::<f32>() / tail_angles.len() as f32;
    let tail_p95 = tail_angles[tail_angles.len() * 95 / 100];
    let tail_max = tail_angles[tail_angles.len() - 1];
    println!(
        "Avian 0.8.0 / Bevy 0.20.1: 120 Hz, 6 substeps, 12 bodies, 11 joints, \
         gravity 9.81 m/s², sleep disabled; fixture height {:.3} m",
        MODEL_HEIGHT * MODEL_SCALE
    );
    println!(
        "damping: linear 0.35/s, angular 16/s, joint angular 3/s; \
         filter: adjacent, two joints apart, and same-rig arm/torso pairs"
    );
    println!(
        "Bevy task pools: compute {}, async {}, IO {}; Avian parallel feature disabled",
        ComputeTaskPool::get().thread_num(),
        AsyncComputeTaskPool::get().thread_num(),
        IoTaskPool::get().thread_num()
    );
    println!(
        "takeover thigh.L: position {:?}, rotation {:?}, linear {:?} m/s, angular {:?} rad/s",
        launch.position, launch.rotation, launch.linear, launch.angular
    );
    println!(
        "10 s proof: hip drop {drop:.4} m, ground contact {contacted_ground}, \
         max joint gap {max_gap:.5} m, minimum collider y {min_y:.5} m"
    );
    println!(
        "max speed {max_linear:.3} m/s / {max_angular:.3} rad/s; \
         final maxima {final_linear:.4} m/s / {final_angular:.4} rad/s; \
         max pose error {max_pose_error:.6} m; knee-axis dot {knee_axis_alignment:.5}"
    );
    println!("last 2 s angular mean/p95/max {tail_mean:.3}/{tail_p95:.3}/{tail_max:.3} rad/s");
    let guard = proof.app.world().resource::<AngularGuardStats>();
    println!(
        "angular guard: {:.0} rad/s post-solver cap; raw peak {:.3} rad/s; {} body-ticks capped",
        MAX_ANGULAR_SPEED, guard.raw_peak, guard.capped
    );
    assert!(drop > 0.6 && contacted_ground && max_gap < 0.03 && min_y > -0.05);
    assert!(max_linear < 30.0 && max_angular < 50.0);
    assert!(final_linear < 0.3 && max_pose_error < 0.001);
    assert!(tail_mean < 0.7 && tail_p95 < 1.3 && tail_max < 2.5);
    assert!(guard.raw_peak.is_finite() && guard.raw_peak < 150.0);

    let clock_hz = clock_ticks_per_second();
    println!(
        "CPU timing: Linux process user+system ticks at {:?} Hz; \
         headless App::update includes physics, pose writeback and schedule overhead",
        clock_hz
    );
    let mut empty = Proof::new();
    for _ in 0..120 {
        empty.advance(STEP);
    }
    measure(&mut empty, "ground-only baseline", 1_800, clock_hz);
    let mut active = Proof::new();
    for _ in 0..120 {
        active.advance(STEP);
    }
    let rig = active.spawn(Transform::from_xyz(0.0, 1.8, 0.0));
    active.request(rig, Vec3::new(0.4, 0.0, 0.8), Vec3::new(0.0, 0.0, 0.35));
    active.advance(STEP);
    measure(&mut active, "fall and initial settling", 600, clock_hz);
    for _ in 0..600 {
        active.advance(STEP);
    }
    measure(&mut active, "after 10 s, sleep disabled", 1_800, clock_hz);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gap(snapshot: &Snapshot, joint: JointState) -> f32 {
        let parent = snapshot.body(joint.parent);
        let child = snapshot.body(joint.child);
        (parent.position + parent.rotation * joint.parent_anchor)
            .distance(child.position + child.rotation * joint.child_anchor)
    }

    fn near(a: Vec3, b: Vec3, tolerance: f32) -> bool {
        a.distance(b) < tolerance
    }

    fn same_rotation(a: Quat, b: Quat) -> bool {
        a.dot(b).abs() > 1.0 - 1e-5
    }

    fn overlap(proof: &mut Proof, avatar: Entity, moved: Role, target: Role) {
        let world = proof.app.world_mut();
        let puppet = world.get::<Puppet>(avatar).expect("avatar");
        let moved = by_role(&puppet.bodies, moved);
        let target = by_role(&puppet.bodies, target);
        let position = world.get::<Position>(target).expect("body").0;
        world.get_mut::<Position>(moved).expect("body").0 = position;
        world.get_mut::<Transform>(moved).expect("body").translation = position;
    }

    #[test]
    fn avatar_ragdoll_joint_limits_and_finite_pose() {
        let mut proof = Proof::new();
        let avatar = proof
            .spawn(Transform::from_xyz(0.0, 1.8, 0.0).with_rotation(Quat::from_rotation_z(0.2)));
        proof.request(avatar, Vec3::new(0.4, 0.0, 0.8), Vec3::new(0.0, 0.0, 0.35));
        proof.advance(STEP);
        let start = proof.snapshot(avatar).body(Role::Hips).position.y;
        let mut worst_gap = 0.0_f32;
        let mut fastest_linear = 0.0_f32;
        let mut fastest_angular = 0.0_f32;
        let mut lowest = f32::INFINITY;
        let mut hit_ground = false;
        let mut tail_angles = Vec::new();
        for tick in 0..1200 {
            proof.advance(STEP);
            let snapshot = proof.snapshot(avatar);
            for body in &snapshot.bodies {
                assert!(body.position.is_finite() && body.rotation.is_finite());
                assert!(body.linear.is_finite() && body.angular.is_finite());
                if tick >= 960 {
                    tail_angles.push(body.angular.length());
                }
                fastest_linear = fastest_linear.max(body.linear.length());
                fastest_angular = fastest_angular.max(body.angular.length());
                lowest = lowest.min(body.aabb_min.y);
            }
            for joint in &snapshot.joints {
                worst_gap = worst_gap.max(gap(&snapshot, *joint));
            }
            hit_ground |= proof.touching_ground(avatar);
        }
        let end = proof.snapshot(avatar);
        let drop = start - end.body(Role::Hips).position.y;
        tail_angles.sort_unstable_by(f32::total_cmp);
        let tail_mean = tail_angles.iter().sum::<f32>() / tail_angles.len() as f32;
        let tail_p95 = tail_angles[tail_angles.len() * 95 / 100];
        let tail_max = tail_angles[tail_angles.len() - 1];
        let guard = proof.app.world().resource::<AngularGuardStats>();
        println!(
            "drop={drop:.3} m, max joint gap={worst_gap:.5} m, min y={lowest:.5} m, \
             tail angular mean/p95/max={tail_mean:.3}/{tail_p95:.3}/{tail_max:.3} rad/s, \
             raw solver peak={:.3} rad/s, guarded body-ticks={}",
            guard.raw_peak, guard.capped
        );
        assert!(drop > 0.6, "the body must fall under gravity, drop={drop}");
        assert_eq!(end.bodies.len(), 12);
        assert_eq!(end.joints.len(), 11);
        assert!(hit_ground, "the body must contact the ground");
        assert!(worst_gap < 0.03, "joint separation {worst_gap} m");
        assert!(fastest_linear < 30.0, "linear speed={fastest_linear} m/s");
        assert!(
            fastest_angular < 50.0,
            "angular speed={fastest_angular} rad/s"
        );
        assert!(lowest > -0.05, "ground penetration: min y={lowest} m");
        assert!(guard.raw_peak.is_finite() && guard.raw_peak < 150.0);
        assert!(
            guard.capped > 0,
            "the impact must exercise the angular guard"
        );
        assert!(
            tail_mean < 0.7 && tail_p95 < 1.3 && tail_max < 2.5,
            "residual motion did not settle"
        );
        for body in end.bodies {
            assert!(
                body.linear.length() < 0.3,
                "{:?}: {:?}",
                body.role,
                body.linear
            );
            assert!(
                body.angular.length() < 1.0,
                "{:?}: {:?}",
                body.role,
                body.angular
            );
        }
    }

    #[test]
    fn avatar_ragdoll_fixed_step_pose_and_velocity_handoff() {
        let mut proof = Proof::new();
        let root = Transform::from_xyz(2.0, 2.0, -3.0).with_rotation(Quat::from_rotation_y(0.7));
        let avatar = proof.spawn(root);
        let leg_turn = Quat::from_rotation_x(0.4);
        let linear = Vec3::new(1.0, 0.2, -0.4);
        let angular = Vec3::new(0.0, 0.7, 0.3);
        proof.request(avatar, linear, angular);

        let fixed_before = proof.app.world().resource::<Time<Fixed>>().elapsed();
        proof.advance(STEP / 4);
        assert!(!proof.is_active(avatar), "no fixed tick means no takeover");
        proof.turn_bone(avatar, Role::ThighL, leg_turn);
        proof.advance(STEP * 3);
        assert!(
            proof.is_active(avatar),
            "takeover happens on the fixed tick"
        );
        assert_eq!(
            proof.app.world().resource::<Time<Fixed>>().elapsed(),
            fixed_before + STEP * 3
        );

        let at_takeover = proof
            .handoff(avatar, Role::ThighL)
            .expect("captured handoff");
        let scale = MODEL_HEIGHT * MODEL_SCALE;
        let bone_position = root.translation + root.rotation * Vec3::new(0.09, 0.5, 0.0) * scale;
        let rotation = root.rotation * Quat::from_rotation_x(std::f32::consts::PI) * leg_turn;
        let center = bone_position + rotation * Vec3::new(0.0, 0.11 * scale, 0.0);
        assert!(near(at_takeover.position, center, 1e-4));
        assert!(same_rotation(at_takeover.rotation, rotation));
        assert!(near(
            at_takeover.linear,
            linear + angular.cross(center - root.translation),
            1e-4
        ));
        assert!(near(at_takeover.angular, angular, 1e-5));

        let arm = proof.handoff(avatar, Role::UpperArmL).expect("arm handoff");
        let arm_origin = root.translation + root.rotation * Vec3::new(0.18, 0.775, 0.0) * scale;
        let arm_rotation = root.rotation * Quat::from_rotation_z(-std::f32::consts::PI);
        let arm_center = arm_origin + arm_rotation * Vec3::new(0.0, 0.0725 * scale, 0.0);
        assert!(near(arm.position, arm_center, 1e-4));
        assert!(same_rotation(arm.rotation, arm_rotation));

        let live_entities = |proof: &mut Proof| {
            let world = proof.app.world_mut();
            let mut bodies: Vec<_> = world
                .query::<(Entity, &BodyBone)>()
                .iter(world)
                .filter_map(|(entity, link)| (link.avatar == avatar).then_some(entity))
                .collect();
            let mut joints: Vec<_> = world
                .query_filtered::<Entity, Or<(With<SphericalJoint>, With<RevoluteJoint>)>>()
                .iter(world)
                .collect();
            bodies.sort_unstable();
            joints.sort_unstable();
            (bodies, joints)
        };
        let (bodies, joints) = live_entities(&mut proof);
        assert_eq!(bodies.len(), PARTS.len());
        assert_eq!(joints.len(), PARTS.len() - 1);
        proof.advance(STEP * 2);
        assert_eq!(live_entities(&mut proof), (bodies, joints));
        for body in proof.snapshot(avatar).bodies {
            let expected_center = body.bone_world.translation
                + body.bone_world.rotation * (body.center_offset * body.bone_world.scale);
            assert!(
                near(body.position, expected_center, 2e-4),
                "{:?}: physics {:?}, source {:?}",
                body.role,
                body.position,
                expected_center
            );
            assert!(same_rotation(body.rotation, body.bone_world.rotation));
        }
    }

    #[test]
    fn avatar_ragdoll_rotated_bent_pose_stays_synchronized_while_falling() {
        let mut proof = Proof::new();
        let root = Transform::from_xyz(0.0, 1.8, 0.0)
            .with_rotation(Quat::from_rotation_y(0.7) * Quat::from_rotation_z(0.2));
        let avatar = proof.spawn(root);
        proof.turn_bone(avatar, Role::ThighL, Quat::from_rotation_x(0.4));
        proof.request(avatar, Vec3::new(0.4, 0.0, 0.8), Vec3::new(0.0, 0.0, 0.35));
        let mut tail_angles = Vec::new();
        for tick in 0..1200 {
            proof.advance(STEP);
            for body in proof.snapshot(avatar).bodies {
                let dot = body.rotation.dot(body.bone_world.rotation).abs();
                let center = body.bone_world.translation
                    + body.bone_world.rotation * (body.center_offset * body.bone_world.scale);
                assert!(near(body.position, center, 2e-4));
                assert!(
                    near(body.bone_world.scale, Vec3::splat(MODEL_SCALE), 1e-4),
                    "tick {tick}, {:?}: scale drifted to {:?}",
                    body.role,
                    body.bone_world.scale
                );
                assert!(
                    dot > 1.0 - 1e-5,
                    "tick {tick}, {:?}: body {:?}, bone {:?}, scale {:?}, dot {dot}",
                    body.role,
                    body.rotation,
                    body.bone_world.rotation,
                    body.bone_world.scale
                );
                if tick >= 960 {
                    tail_angles.push(body.angular.length());
                }
            }
        }
        tail_angles.sort_unstable_by(f32::total_cmp);
        let mean = tail_angles.iter().sum::<f32>() / tail_angles.len() as f32;
        let p95 = tail_angles[tail_angles.len() * 95 / 100];
        let max = tail_angles[tail_angles.len() - 1];
        assert!(mean < 0.7 && p95 < 1.3 && max < 2.5);
    }

    #[test]
    fn avatar_ragdoll_knee_hinge_restricts_motion() {
        let mut proof = Proof::new();
        proof.set_gravity(Vec3::ZERO);
        let avatar = proof.spawn(Transform::from_xyz(0.0, 5.0, 0.0));
        proof.request(avatar, Vec3::ZERO, Vec3::ZERO);
        proof.advance(STEP);
        assert!(
            proof.is_active(avatar),
            "the backend must create the jointed body"
        );
        let mut max_angle = 0.0_f32;
        let mut min_angle = 0.0_f32;
        for drive in [18.0, -18.0] {
            for _ in 0..180 {
                proof.set_angular_velocity(avatar, Role::ShinL, Vec3::X * drive);
                proof.advance(STEP);
                let snapshot = proof.snapshot(avatar);
                let knee = snapshot.joint(Role::ShinL);
                let parent = snapshot.body(knee.parent);
                let child = snapshot.body(knee.child);
                let parent_frame = parent.rotation * knee.parent_basis;
                let child_frame = child.rotation * knee.child_basis;
                let relative = parent_frame.inverse() * child_frame;
                let angle = 2.0 * relative.x.atan2(relative.w);
                max_angle = max_angle.max(angle);
                min_angle = min_angle.min(angle);
                assert!(
                    (parent_frame * Vec3::X).dot(child_frame * Vec3::X) > 0.98,
                    "hinge axes diverged"
                );
            }
        }
        println!("knee angle min={min_angle:.4} rad max={max_angle:.4} rad");
        assert!(
            max_angle > 1.0,
            "the upper stop was not reached: {max_angle}"
        );
        assert!(
            max_angle < 1.5,
            "the knee exceeded its upper stop: {max_angle}"
        );
        assert!(
            min_angle > -0.4,
            "the knee exceeded its lower stop: {min_angle}"
        );
        assert!(
            min_angle < -0.05,
            "the lower stop was not reached: {min_angle}"
        );
    }

    #[test]
    fn avatar_ragdoll_shoulder_limits_all_axes_under_sustained_drive() {
        for axis in [Vec3::Y, Vec3::X, Vec3::Z] {
            let mut proof = Proof::new();
            proof.set_gravity(Vec3::ZERO);
            let avatar = proof.spawn(Transform::from_xyz(0.0, 5.0, 0.0));
            proof.request(avatar, Vec3::ZERO, Vec3::ZERO);
            proof.advance(STEP);
            let mut max_angle = 0.0_f32;
            for _ in 0..180 {
                proof.set_angular_velocity(avatar, Role::UpperArmL, axis * 18.0);
                proof.advance(STEP);
                let snapshot = proof.snapshot(avatar);
                let shoulder = snapshot.joint(Role::UpperArmL);
                let parent = snapshot.body(shoulder.parent);
                let child = snapshot.body(shoulder.child);
                let parent_frame = parent.rotation * shoulder.parent_basis;
                let child_frame = child.rotation * shoulder.child_basis;
                let relative = parent_frame.inverse() * child_frame;
                let angle = 2.0 * relative.xyz().dot(axis).atan2(relative.w);
                max_angle = max_angle.max(angle.abs());
            }
            println!("shoulder {axis:?} maximum angle={max_angle:.4} rad");
            assert!(
                max_angle > 0.8,
                "the shoulder is too constrained on {axis:?}"
            );
            assert!(
                max_angle < 1.4,
                "shoulder {axis:?} exceeded its stop: {max_angle}"
            );
        }
    }

    #[test]
    fn avatar_ragdoll_avian_08_twist_axis_uses_the_swing_bound() {
        let mut proof = Proof::new();
        proof.set_gravity(Vec3::ZERO);
        let world = proof.app.world_mut();
        let parent = world
            .spawn((
                RigidBody::Static,
                Collider::sphere(0.1),
                Transform::from_xyz(0.0, 5.0, 0.0),
            ))
            .id();
        let child = world
            .spawn((
                RigidBody::Dynamic,
                Collider::sphere(0.1),
                Transform::from_xyz(0.0, 5.0, 0.0),
                AngularVelocity::ZERO,
                AngularDamping(16.0),
                MaxAngularSpeed(MAX_ANGULAR_SPEED),
                SleepingDisabled,
            ))
            .id();
        world.spawn((
            SphericalJoint::new(parent, child)
                .with_swing_limits(-1.1, 1.1)
                .with_twist_limits(-0.6, 0.6),
            JointCollisionDisabled,
        ));
        let mut peak = 0.0_f32;
        for _ in 0..180 {
            proof
                .app
                .world_mut()
                .get_mut::<AngularVelocity>(child)
                .expect("child")
                .0 = Vec3::Y * 18.0;
            proof.advance(STEP);
            let rotation = proof.app.world().get::<Rotation>(child).expect("child").0;
            peak = peak.max((2.0 * rotation.y.atan2(rotation.w)).abs());
        }
        println!("raw Avian 0.8 asymmetric twist peak={peak:.5} rad");
        assert!(peak > 1.0 && peak < 1.2);
    }

    #[test]
    fn avatar_ragdoll_adjacent_filter_keeps_cross_avatar_contacts() {
        let mut proof = Proof::new();
        let a = proof.spawn(Transform::from_xyz(0.0, 3.0, 0.0));
        let b = proof.spawn(Transform::from_xyz(0.18, 3.0, 0.0));
        proof.request(a, Vec3::ZERO, Vec3::ZERO);
        proof.request(b, Vec3::ZERO, Vec3::ZERO);
        proof.advance(STEP);
        assert!(
            proof.touching((a, Role::Hips), (b, Role::Hips)),
            "different avatars' overlapping bodies must collide"
        );
        let a_state = proof.snapshot(a);
        let hips = a_state.body(Role::Hips);
        let spine = a_state.body(Role::Spine);
        assert!(
            hips.aabb_min.cmple(spine.aabb_max).all() && spine.aabb_min.cmple(hips.aabb_max).all(),
            "the adjacent shapes must overlap for this filter check"
        );
        assert!(
            !proof.touching((a, Role::Hips), (a, Role::Spine)),
            "adjacent jointed bodies must not collide"
        );
    }

    #[test]
    fn avatar_ragdoll_nearby_joint_filter_keeps_distant_self_contacts() {
        let mut proof = Proof::new();
        let avatar = proof.spawn(Transform::from_xyz(0.0, 3.0, 0.0));
        proof.request(avatar, Vec3::ZERO, Vec3::ZERO);
        proof.advance(STEP);
        overlap(&mut proof, avatar, Role::UpperArmR, Role::Spine);
        overlap(&mut proof, avatar, Role::ForearmR, Role::ShinL);
        proof.advance(STEP);

        assert!(
            !proof.touching((avatar, Role::UpperArmR), (avatar, Role::Spine)),
            "bodies two joints apart must not fight the joints"
        );
        assert!(
            proof.touching((avatar, Role::ForearmR), (avatar, Role::ShinL)),
            "distant limbs of the same avatar must still collide"
        );
        overlap(&mut proof, avatar, Role::ForearmR, Role::Hips);
        proof.advance(STEP);
        assert!(
            !proof.touching((avatar, Role::ForearmR), (avatar, Role::Hips)),
            "a forearm embedded in its own torso must not fight the joints"
        );
    }

    #[test]
    fn avatar_ragdoll_shared_world_keeps_controlled_rig_and_ground_independent() {
        let mut proof = Proof::new();
        let a = proof.spawn(Transform::from_xyz(-2.0, 1.5, 0.0));
        let b = proof.spawn(Transform::from_xyz(2.0, 1.5, 0.0));
        let before = proof.snapshot(b).body(Role::Hips).bone_world;
        proof.request(a, Vec3::ZERO, Vec3::ZERO);
        for _ in 0..120 {
            proof.advance(STEP);
        }
        assert!(proof.is_active(a), "the requested rig becomes dynamic");
        assert!(!proof.is_active(b), "another rig stays controlled");
        let untouched = proof.snapshot(b).body(Role::Hips).bone_world;
        assert!(near(before.translation, untouched.translation, 1e-6));
        assert!(same_rotation(before.rotation, untouched.rotation));

        proof.request(b, Vec3::ZERO, Vec3::ZERO);
        let mut ground_a = false;
        let mut ground_b = false;
        for _ in 0..600 {
            proof.advance(STEP);
            ground_a |= proof.touching_ground(a);
            ground_b |= proof.touching_ground(b);
        }
        assert!(proof.is_active(b));
        assert!(
            ground_a && ground_b,
            "both rigs must contact the shared ground"
        );
        for rig in [a, b] {
            let snapshot = proof.snapshot(rig);
            assert_eq!(snapshot.joints.len(), 11);
            assert!(
                snapshot
                    .bodies
                    .iter()
                    .all(|body| { body.position.is_finite() && body.linear.length() < 0.3 })
            );
        }
    }

    #[test]
    fn avatar_ragdoll_unrepresented_foot_follows_its_simulated_shin() {
        let mut proof = Proof::new();
        let avatar = proof.spawn(Transform::from_xyz(0.0, 1.5, 0.0));
        let world = proof.app.world();
        let puppet = world.get::<Puppet>(avatar).expect("avatar");
        let foot = by_role(&puppet.bones, Role::FootL);
        let initial = *world.get::<Transform>(foot).expect("foot");
        proof.request(avatar, Vec3::new(0.5, 0.0, 0.0), Vec3::ZERO);
        for _ in 0..180 {
            proof.advance(STEP);
        }
        let world = proof.app.world();
        let foot_local = *world.get::<Transform>(foot).expect("foot");
        let foot_global = global(world, foot).compute_transform();
        assert!(near(initial.translation, foot_local.translation, 1e-5));
        assert!(same_rotation(initial.rotation, foot_local.rotation));
        assert!(foot_global.translation.is_finite());
        assert!(
            foot_global.translation.y < 1.5,
            "the foot must follow the fall"
        );
    }
}
